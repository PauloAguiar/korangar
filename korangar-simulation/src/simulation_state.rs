use std::collections::HashMap;
use std::sync::Arc;

use korangar_networking::NetworkEvent;
use ragnarok_packets::{ClientTick, EntityId, TilePosition};

use crate::collision::MapCollisionData;
use crate::entity_state::SimEntityState;
use crate::game_timer::GameTimer;
use crate::network_command::NetworkCommand;
use crate::notification::SimulationNotification;
use crate::pathing::PathFinder;
use crate::shared_state::SharedGameStateHandle;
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

/// Pure map simulation state. No threading, no I/O. Testable.
///
/// This struct only exists while a character is on a map. It is created
/// when CharacterSelected transitions to map mode, and dropped on disconnect.
/// Login/character selection is handled by the sim thread loop directly
/// (purely reactive, no simulation needed).
pub struct SimulationState {
    pub(crate) entities: Vec<SimEntityState>,
    pub(crate) collision_data: Option<Arc<MapCollisionData>>,
    pub(crate) current_tick: ClientTick,
    pub(crate) ready: bool,
    pub(crate) buffered_action: Option<BufferedAction>,
    pub(crate) auto_attack: bool,
    pub(crate) path_finder: PathFinder,
    pub(crate) ground_items: HashMap<EntityId, TilePosition>,
    pub(crate) game_timer: GameTimer,
    pub(crate) deferred_events: Vec<NetworkEvent>,
    /// Shared state readable by the main/UI thread via RwLock.
    pub(crate) shared_state: SharedGameStateHandle,
}

impl SimulationState {
    pub fn new(shared_state: SharedGameStateHandle) -> Self {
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
            deferred_events: Vec::new(),
            shared_state,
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
                    // Network commands are handled by the thread wrapper.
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
                    if let (Some(cd), Some(player), Some(&item_pos)) = (
                        self.collision_data.as_ref(),
                        self.entities.first(),
                        self.ground_items.get(&entity_id),
                    ) {
                        let player_pos = player.tile_position;
                        let pickup_range = ragnarok_packets::AttackRange(1);

                        if player_pos.x.abs_diff(item_pos.x).max(player_pos.y.abs_diff(item_pos.y)) <= pickup_range.0 {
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

    /// Process map network events. Returns (notifications, forwarded events, outgoing commands).
    /// Only called in Map mode -- login/character events never reach here.
    pub fn process_network_events(&mut self, events: Vec<NetworkEvent>) -> (Vec<SimulationNotification>, Vec<NetworkEvent>, Vec<NetworkCommand>) {
        let mut notifications = Vec::new();
        let mut forwarded = Vec::new();
        let mut outgoing = Vec::new();

        let mut all_events = std::mem::take(&mut self.deferred_events);
        all_events.extend(events);

        for event in all_events {
            // Timer sync is always processed.
            if let NetworkEvent::UpdateClientTick { client_tick, received_at } = &event {
                self.game_timer.set_client_tick(*client_tick, *received_at);
                forwarded.push(event);
                continue;
            }

            // Dispatch to map handler (entity simulation, inventory, etc.)
            self.process_map_event(event, &mut notifications, &mut forwarded, &mut outgoing);
        }

        (notifications, forwarded, outgoing)
    }

    /// Run one simulation update: advance tick, update entities, check buffered actions.
    pub fn update(&mut self) -> (Vec<SimEntityOutput>, Vec<NetworkCommand>) {
        let mut outgoing = Vec::new();

        if self.game_timer.is_synced() {
            self.current_tick = self.game_timer.get_client_tick();
        }

        if let Some(ref cd) = self.collision_data {
            let get_pos = |pos: TilePosition| -> cgmath::Point3<f32> {
                cd.get_world_position(pos).unwrap_or(cgmath::Point3::new(0.0, 0.0, 0.0))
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
                            if self.auto_attack {
                                outgoing.push(NetworkCommand::PlayerContinuousAttack(entity_id));
                                self.buffered_action = Some(BufferedAction::AttackEntity { entity_id });
                            } else {
                                outgoing.push(NetworkCommand::PlayerAttack(entity_id));
                            }
                        }
                        BufferedAction::PickUpItem { entity_id } => {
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

        let buffered_target = self.buffered_action.as_ref().map(|a| match a {
            BufferedAction::AttackEntity { entity_id } => *entity_id,
            BufferedAction::PickUpItem { entity_id } => *entity_id,
        });

        SimTickResult {
            entity_states,
            ready: self.ready,
            forwarded_events,
            notifications,
            outgoing_commands: all_commands,
            buffered_target,
        }
    }
}

impl Default for SimulationState {
    fn default() -> Self {
        Self::new(crate::shared_state::new_shared_game_state())
    }
}
