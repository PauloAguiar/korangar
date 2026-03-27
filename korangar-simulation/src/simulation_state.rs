use std::collections::HashMap;
use std::sync::Arc;

use cgmath::Point3;
use korangar_networking::NetworkEvent;
use ragnarok_packets::{ClientTick, Direction, EntityId, TilePosition};

use crate::collision::MapCollisionData;
use crate::entity_state::SimEntityState;
use crate::game_timer::GameTimer;
use crate::network_command::NetworkCommand;
use crate::notification::SimulationNotification;
use crate::pathing::PathFinder;
use crate::sim_thread::{BufferedAction, SimEntityOutput};

/// Result of a single simulation tick.
#[derive(Debug)]
pub struct SimTickResult {
    /// Updated entity states.
    pub entity_states: Vec<SimEntityOutput>,
    /// Whether the simulation has valid data (post-MapReady).
    pub ready: bool,
    /// Network events to forward to the main thread (not consumed by sim).
    pub forwarded_events: Vec<NetworkEvent>,
    /// Notifications for the main thread.
    pub notifications: Vec<SimulationNotification>,
    /// Network commands to send (e.g. PlayerAttack from buffered action).
    pub outgoing_commands: Vec<NetworkCommand>,
    /// Current buffered action target (for UI rendering).
    pub buffered_target: Option<EntityId>,
}

/// Pure simulation state. No threading, no I/O. Testable.
///
/// The sim thread owns one of these and calls `tick()` each iteration.
/// Tests create one directly and feed events/commands manually.
pub struct SimulationState {
    pub(crate) entities: Vec<SimEntityState>,
    pub(crate) collision_data: Option<Arc<MapCollisionData>>,
    pub(crate) current_tick: ClientTick,
    pub(crate) ready: bool,
    pub(crate) buffered_action: Option<BufferedAction>,
    pub(crate) auto_attack: bool,
    pub(crate) path_finder: PathFinder,
    /// Ground items tracked by the sim thread: entity_id → tile position.
    /// Used for pickup distance checks and existence validation.
    pub(crate) ground_items: HashMap<EntityId, TilePosition>,
    /// Game timer for computing client ticks from server sync.
    /// Uses the same proven algorithm as the original main thread GameTimer.
    pub(crate) game_timer: GameTimer,
}

impl SimulationState {
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
            collision_data: None,
            current_tick: ClientTick(0),
            ready: false,
            buffered_action: None,
            auto_attack: false,
            path_finder: PathFinder::default(),
            ground_items: HashMap::new(),
            game_timer: GameTimer::new(),
        }
    }

    /// Set the current tick directly (for tests).
    pub fn set_tick(&mut self, tick: ClientTick) {
        self.current_tick = tick;
    }

    /// Process commands (from the main thread). Returns outgoing network commands.
    pub fn process_commands(&mut self, commands: impl Iterator<Item = crate::sim_thread::SimThreadCommand>) -> Vec<NetworkCommand> {
        let mut outgoing = Vec::new();
        use crate::sim_thread::SimThreadCommand;

        for command in commands {
            match command {
                SimThreadCommand::SetCollisionData(data) => {
                    self.collision_data = Some(data);
                }
                SimThreadCommand::SetPlayerEntity(player) => {
                    if let Some(existing) = self.entities.first_mut() {
                        if existing.entity_id == player.entity_id {
                            existing.position = player.position;
                            existing.tile_position = player.tile_position;
                            existing.movement_speed = player.movement_speed;
                        } else {
                            self.entities.insert(0, player);
                        }
                    } else {
                        self.entities.push(player);
                    }
                }
                SimThreadCommand::Tick(tick) => {
                    self.current_tick = tick;
                }
                SimThreadCommand::ClearEntities => {
                    self.entities.clear();
                    self.ready = false;
                    self.buffered_action = None;
                }
                SimThreadCommand::MapReady => {
                    self.ready = true;
                }
                SimThreadCommand::Network(_) => {
                    // Network commands are handled by the thread wrapper,
                    // not the pure simulation state.
                }
                SimThreadCommand::SetBufferedAction(action) => {
                    self.buffered_action = Some(action);
                }
                SimThreadCommand::ClearBufferedAction => {
                    self.buffered_action = None;
                }
                SimThreadCommand::SetAutoAttack(enabled) => {
                    self.auto_attack = enabled;
                }
                SimThreadCommand::PickUpItemRequest { entity_id } => {
                    // Check if item exists and player can reach it.
                    if let (Some(cd), Some(player), Some(&item_pos)) = (
                        self.collision_data.as_ref(),
                        self.entities.first(),
                        self.ground_items.get(&entity_id),
                    ) {
                        let player_pos = player.tile_position;
                        let pickup_range = ragnarok_packets::AttackRange(1);

                        if player_pos.x.abs_diff(item_pos.x).max(player_pos.y.abs_diff(item_pos.y)) <= pickup_range.0 {
                            // In range -- pick up directly.
                            outgoing.push(NetworkCommand::PickUpItem(entity_id));
                            self.buffered_action = None;
                        } else if let Some(path) = self.path_finder.find_walkable_path_in_range(
                            cd.as_ref(), player_pos, item_pos, pickup_range,
                        ) {
                            if let Some(nearest_tile) = path.last() {
                                outgoing.push(NetworkCommand::PlayerMove(ragnarok_packets::WorldPosition {
                                    x: nearest_tile.x,
                                    y: nearest_tile.y,
                                    direction: ragnarok_packets::Direction::North,
                                }));
                                self.buffered_action = Some(BufferedAction::PickUpItem { entity_id });
                            }
                        } else {
                            self.buffered_action = None;
                        }
                    }
                }
                SimThreadCommand::Shutdown => {}
            }
        }
        outgoing
    }

    /// Process network events. Returns (notifications, forwarded events, outgoing network commands).
    pub fn process_network_events(&mut self, events: Vec<NetworkEvent>) -> (Vec<SimulationNotification>, Vec<NetworkEvent>, Vec<NetworkCommand>) {
        let mut notifications = Vec::new();
        let mut forwarded = Vec::new();
        let mut outgoing = Vec::new();

        for event in events {
            // UpdateClientTick must be handled regardless of collision_data state.
            // It arrives during map transitions (collision_data=None) and must sync
            // the timer before entities appear.
            if let NetworkEvent::UpdateClientTick { client_tick, received_at } = &event {
                self.game_timer.set_client_tick(*client_tick, *received_at);
                forwarded.push(event);
                continue;
            }

            if let Some(ref cd) = self.collision_data {
                match event {
                    NetworkEvent::AddEntity { entity_data } => {
                        let tile_pos = entity_data.position.tile_position();

                        if let Some(existing) = self.entities.iter_mut().find(|e| e.entity_id == entity_data.entity_id) {
                            if let Some(dest) = &entity_data.destination {
                                existing.move_from_to(
                                    cd.as_ref(),
                                    &mut self.path_finder,
                                    tile_pos,
                                    dest.tile_position(),
                                    self.current_tick,
                                );
                            }
                        } else {
                            let world_pos = cd.get_world_position(tile_pos)
                                .unwrap_or(Point3::new(0.0, 0.0, 0.0));
                            let mut new_entity = SimEntityState {
                                entity_id: entity_data.entity_id,
                                position: world_pos,
                                tile_position: tile_pos,
                                direction: Direction::South,
                                movement: None,
                                idle: true,
                                movement_speed: entity_data.movement_speed as usize,
                            };
                            if let Some(dest) = &entity_data.destination {
                                new_entity.move_from_to(
                                    cd.as_ref(),
                                    &mut self.path_finder,
                                    tile_pos,
                                    dest.tile_position(),
                                    self.current_tick,
                                );
                            }
                            self.entities.push(new_entity);
                        }
                        notifications.push(SimulationNotification::EntityCreated { entity_data });
                        continue;
                    }
                    NetworkEvent::RemoveEntity { entity_id, reason } => {
                        self.entities.retain(|e| e.entity_id != entity_id);
                        let targets_removed = self.buffered_action.as_ref().is_some_and(|a| match a {
                            BufferedAction::AttackEntity { entity_id: id } => *id == entity_id,
                            BufferedAction::PickUpItem { entity_id: id } => *id == entity_id,
                        });
                        if targets_removed {
                            self.buffered_action = None;
                        }
                        notifications.push(SimulationNotification::EntityRemoved { entity_id, reason });
                        continue;
                    }
                    NetworkEvent::EntityMove { entity_id, origin, destination, starting_timestamp } => {
                        if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                            entity.move_from_to(
                                cd.as_ref(),
                                &mut self.path_finder,
                                origin.tile_position(),
                                destination.tile_position(),
                                starting_timestamp,
                            );
                        }
                        continue;
                    }
                    NetworkEvent::PlayerMove { origin, destination, starting_timestamp } => {
                        if let Some(player) = self.entities.first_mut() {
                            player.move_from_to(
                                cd.as_ref(),
                                &mut self.path_finder,
                                origin.tile_position(),
                                destination.tile_position(),
                                starting_timestamp,
                            );
                        }
                        continue;
                    }
                    NetworkEvent::PlayerStandUp { entity_id } => {
                        if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                            entity.movement = None;
                            entity.idle = true;
                        }
                        notifications.push(SimulationNotification::EntityStoodUp { entity_id });
                        continue;
                    }
                    NetworkEvent::UpdateEntityDetails { entity_id, name } => {
                        notifications.push(SimulationNotification::EntityDetailsUpdated { entity_id, name });
                        continue;
                    }
                    NetworkEvent::UpdateEntityHealth { entity_id, health_points, maximum_health_points } => {
                        notifications.push(SimulationNotification::EntityHealthUpdated {
                            entity_id, health_points, maximum_health_points,
                        });
                        continue;
                    }
                    NetworkEvent::EntityPickUpItem { entity_id, item_entity_id } => {
                        notifications.push(SimulationNotification::EntityPickedUpItem {
                            entity_id, item_entity_id,
                        });
                        continue;
                    }
                    NetworkEvent::AddGroundItem { entity_id, position, .. } => {
                        self.ground_items.insert(entity_id, position);
                        // Forward to main thread for rendering.
                        forwarded.push(event);
                        continue;
                    }
                    NetworkEvent::RemoveGroundItem { entity_id } => {
                        self.ground_items.remove(&entity_id);
                        // Clear buffered pickup if this item was the target.
                        if let Some(BufferedAction::PickUpItem { entity_id: id }) = &self.buffered_action {
                            if *id == entity_id {
                                self.buffered_action = None;
                            }
                        }
                        // Forward to main thread for rendering.
                        forwarded.push(event);
                        continue;
                    }
                    NetworkEvent::ChangeMap { .. } => {
                        self.entities.clear();
                        self.ready = false;
                        self.buffered_action = None;
                        self.collision_data = None;
                        self.ground_items.clear();
                        forwarded.push(event);
                        continue;
                    }
                    NetworkEvent::AttackFailed { target_entity_id, target_position, player_position, attack_range } => {
                        // Server says target is too far. Walk into range and re-attack.
                        if let Some(path) = self.path_finder.find_walkable_path_in_range(
                            cd.as_ref(), player_position, target_position, attack_range,
                        ) {
                            if let Some(nearest_tile) = path.last() {
                                outgoing.push(NetworkCommand::PlayerMove(ragnarok_packets::WorldPosition {
                                    x: nearest_tile.x,
                                    y: nearest_tile.y,
                                    direction: ragnarok_packets::Direction::North,
                                }));
                                // Buffer the attack so it fires when we arrive.
                                self.buffered_action = Some(BufferedAction::AttackEntity { entity_id: target_entity_id });
                            }
                        }
                        continue;
                    }
                    // UpdateClientTick handled above (outside collision_data check).
                    NetworkEvent::UpdateClientTick { .. } => unreachable!(),
                    NetworkEvent::DamageEffect { destination_entity_id, .. } => {
                        if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == destination_entity_id) {
                            entity.movement = None;
                            entity.idle = true;
                        }
                        forwarded.push(event);
                        continue;
                    }
                    _ => {
                        forwarded.push(event);
                        continue;
                    }
                }
            }
            forwarded.push(event);
        }

        (notifications, forwarded, outgoing)
    }

    /// Run one simulation tick: update current_tick from internal timer,
    /// update entity positions, check buffered actions.
    /// Returns entity states and any outgoing network commands.
    pub fn update(&mut self) -> (Vec<SimEntityOutput>, Vec<NetworkCommand>) {
        let mut outgoing = Vec::new();

        // Compute current tick from the sim thread's GameTimer, but only
        // after the first server sync. Before sync, the timer returns
        // elapsed-since-construction which doesn't match server ticks.
        // Tests use set_tick() which sets current_tick directly and doesn't
        // call set_client_tick(), so first_tick_received stays false.
        if self.game_timer.is_synced() {
            let old = self.current_tick;
            self.current_tick = self.game_timer.get_client_tick();
            if self.ready {
                static CTR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let c = CTR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if c % 60 == 0 {
                    let has_moving = self.entities.iter().any(|e| e.movement.is_some());
                    eprintln!("[TICK] old={} new={} entities={} moving={}",
                        old.0, self.current_tick.0, self.entities.len(), has_moving);
                }
            }
        } else if self.ready {
            static CTR2: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let c = CTR2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if c % 60 == 0 {
                eprintln!("[TICK] NOT SYNCED, current_tick={}, entities={}", self.current_tick.0, self.entities.len());
            }
        }

        if let Some(ref cd) = self.collision_data {
            let get_pos = |pos: TilePosition| -> Point3<f32> {
                cd.get_world_position(pos).unwrap_or(Point3::new(0.0, 0.0, 0.0))
            };

            let mut player_stopped = false;
            for (i, entity) in self.entities.iter_mut().enumerate() {
                let stopped = entity.update(&get_pos, self.current_tick);
                if i == 0 && stopped {
                    player_stopped = true;
                }
            }

            if player_stopped {
                if let Some(action) = self.buffered_action.take() {
                    match action {
                        BufferedAction::AttackEntity { entity_id } => {
                            // Use continuous attack (action 7) when auto-attack is on.
                            // The server handles the attack loop natively.
                            if self.auto_attack {
                                outgoing.push(NetworkCommand::PlayerContinuousAttack(entity_id));
                                self.buffered_action = Some(BufferedAction::AttackEntity { entity_id });
                            } else {
                                outgoing.push(NetworkCommand::PlayerAttack(entity_id));
                            }
                        }
                        BufferedAction::PickUpItem { entity_id } => {
                            // Only pick up if the item still exists on the ground.
                            if self.ground_items.contains_key(&entity_id) {
                                outgoing.push(NetworkCommand::PickUpItem(entity_id));
                            }
                        }
                    }
                }
            }
        }

        let states: Vec<_> = self.entities
            .iter()
            .map(|e| SimEntityOutput {
                entity_id: e.entity_id,
                position: e.position,
                tile_position: e.tile_position,
                direction: e.direction,
                idle: e.movement.is_none(),
            })
            .collect();

        (states, outgoing)
    }

    /// Convenience: run a full tick (commands + events + update).
    pub fn tick(
        &mut self,
        commands: Vec<crate::sim_thread::SimThreadCommand>,
        network_events: Vec<NetworkEvent>,
    ) -> SimTickResult {
        let mut all_commands = self.process_commands(commands.into_iter());
        let (notifications, forwarded_events, event_commands) = self.process_network_events(network_events);
        all_commands.extend(event_commands);
        let (entity_states, update_commands) = self.update();
        all_commands.extend(update_commands);
        let outgoing_commands = all_commands;

        let buffered_target = self.buffered_action.as_ref().map(|a| match a {
            BufferedAction::AttackEntity { entity_id } => *entity_id,
            BufferedAction::PickUpItem { entity_id } => *entity_id,
        });

        SimTickResult {
            entity_states,
            ready: self.ready,
            forwarded_events,
            notifications,
            outgoing_commands,
            buffered_target,
        }
    }
}

impl Default for SimulationState {
    fn default() -> Self {
        Self::new()
    }
}
