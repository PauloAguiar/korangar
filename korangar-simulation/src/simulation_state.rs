use std::sync::Arc;

use korangar_networking::NetworkEvent;
use ragnarok_packets::{ClientTick, EntityId, TilePosition};

use crate::collision::MapCollisionData;
use crate::entity_state::SimEntityState;
use crate::game_timer::GameTimer;
use crate::network_command::NetworkCommand;
use crate::pathing::PathFinder;
use crate::shared_state::{SharedGameStateHandle, SimFrameOutputHandle};
use crate::sim_thread::BufferedAction;
use crate::sim_event::SimEvent;

/// Result of a single simulation tick.
#[derive(Debug)]
pub struct SimTickResult {
    /// Updated entity states.
    pub entity_states: Vec<SimEntityState>,
    /// Whether the simulation has valid data (post-MapReady).
    pub ready: bool,
    /// UI effects for the main thread (particles, dialogs, map changes, etc.).
    pub sim_events: Vec<SimEvent>,
    /// Whether the sim thread should return to the lobby.
    pub return_to_lobby: bool,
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
    /// The player entity, separate from NPCs/monsters to avoid index confusion.
    pub(crate) player: Option<SimEntityState>,
    pub(crate) entities: Vec<SimEntityState>,
    pub(crate) collision_data: Option<Arc<MapCollisionData>>,
    pub(crate) current_tick: ClientTick,
    pub(crate) ready: bool,
    pub(crate) buffered_action: Option<BufferedAction>,
    pub(crate) auto_attack: bool,
    pub(crate) path_finder: PathFinder,
    pub(crate) ground_items: Vec<crate::shared_state::SharedGroundItem>,
    pub(crate) game_timer: GameTimer,
    /// Set when LoggedOut is received. The orchestrator uses this to
    /// transition to Lobby and reconnect to character server.
    pub(crate) logged_out: bool,
    /// Shared state readable by the main/UI thread via RwLock.
    pub(crate) shared_state: SharedGameStateHandle,
    /// One-shot frame output, drained by the main thread each frame.
    pub(crate) frame_output: SimFrameOutputHandle,
}

impl SimulationState {
    pub fn new(shared_state: SharedGameStateHandle, frame_output: SimFrameOutputHandle) -> Self {
        Self {
            player: None,
            entities: Vec::new(),
            collision_data: None,
            current_tick: ClientTick(0),
            ready: false,
            buffered_action: None,
            auto_attack: false,
            path_finder: PathFinder::default(),
            ground_items: Vec::new(),
            game_timer: GameTimer::new(),
            logged_out: false,
            shared_state,
            frame_output,
        }
    }

    /// Set the current tick directly (for tests).
    pub fn set_tick(&mut self, tick: ClientTick) {
        self.current_tick = tick;
    }

    /// Process commands (from the main thread). Returns outgoing network commands.
    pub fn process_commands(&mut self, commands: impl Iterator<Item = crate::sim_thread::SimThreadCommand>, net: &mut impl crate::network_command::NetworkSender) {
        use crate::sim_thread::SimThreadCommand;

        for command in commands {
            match command {
                SimThreadCommand::SetCollisionData(data) => {
                    // Correct world positions for any entities that were added
                    // before collision data was available (they have placeholder
                    // positions). The server shouldn't send entities before
                    // MapLoaded, but this handles edge cases gracefully.
                    if let Some(player) = &mut self.player {
                        if let Some(pos) = data.get_world_position(player.tile_position) {
                            player.position = pos;
                        }
                    }
                    for entity in &mut self.entities {
                        if let Some(pos) = data.get_world_position(entity.tile_position) {
                            entity.position = pos;
                        }
                    }
                    self.collision_data = Some(data);
                }
                SimThreadCommand::Tick(tick) => {
                    self.current_tick = tick;
                }
                SimThreadCommand::MapReady => {
                    self.ready = true;
                    // Tell the server we're ready. Both collision data (sim) and
                    // rendering data (UI) are produced by the same loader, so
                    // MapReady means everything is available.
                    net.send(crate::network_command::NetworkCommand::MapLoaded);
                    net.send(crate::network_command::NetworkCommand::RequestClientTick);
                }
                SimThreadCommand::PlayerInteractRequest { entity_id, auto_attack } => {
                    // Find the entity and determine action from its type.
                    if let Some(entity) = self.entities.iter().find(|e| e.entity_id == entity_id) {
                        use crate::entity_state::EntityType;
                        match EntityType::from(entity.job_id) {
                            EntityType::Npc => {
                                net.send(NetworkCommand::StartDialog(entity_id));
                            }
                            EntityType::Monster => {
                                if auto_attack {
                                    self.auto_attack = true;
                                    self.buffered_action = Some(BufferedAction::AttackEntity { entity_id });
                                    net.send(NetworkCommand::PlayerContinuousAttack(entity_id));
                                } else {
                                    net.send(NetworkCommand::PlayerAttack(entity_id));
                                }
                            }
                            EntityType::Warp => {
                                let pos = entity.tile_position;
                                self.buffered_action = None;
                                net.send(NetworkCommand::PlayerMove(ragnarok_packets::WorldPosition {
                                    x: pos.x,
                                    y: pos.y,
                                    direction: ragnarok_packets::Direction::North,
                                }));
                            }
                            _ => {}
                        }
                    }
                }
                SimThreadCommand::PlayerMoveRequest { destination } => {
                    self.buffered_action = None;
                    net.send(NetworkCommand::PlayerMove(ragnarok_packets::WorldPosition {
                        x: destination.x,
                        y: destination.y,
                        direction: ragnarok_packets::Direction::North,
                    }));
                }
                SimThreadCommand::PickUpItemRequest { entity_id } => {
                    let item_pos = self.ground_items.iter().find(|i| i.entity_id == entity_id).map(|i| i.position);
                    if let (Some(cd), Some(player), Some(item_pos)) = (
                        self.collision_data.as_ref(),
                        self.player.as_ref(),
                        item_pos,
                    ) {
                        let player_pos = player.tile_position;
                        let pickup_range = ragnarok_packets::AttackRange(1);

                        if player_pos.x.abs_diff(item_pos.x).max(player_pos.y.abs_diff(item_pos.y)) <= pickup_range.0 {
                            net.send(NetworkCommand::PickUpItem(entity_id));
                            self.buffered_action = None;
                        } else if let Some(path) = self.path_finder.find_walkable_path_in_range(
                            cd.as_ref(), player_pos, item_pos, pickup_range,
                        ) {
                            if let Some(nearest_tile) = path.last() {
                                net.send(NetworkCommand::PlayerMove(ragnarok_packets::WorldPosition {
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
                // Network-bound user action commands are handled by the
                // orchestrator before reaching here; ignore if any slip through.
                _ => {}
            }
        }
    }

    /// Process map network events. Returns (notifications, sim_events).
    /// Only called in Map mode -- login/character events never reach here.
    pub fn process_network_events(&mut self, events: Vec<NetworkEvent>, net: &mut impl crate::network_command::NetworkSender) -> (bool, Vec<SimEvent>) {
        let mut return_to_lobby = false;
        let mut sim_events = Vec::new();

        for event in events {
            // Timer sync is always processed.
            if let NetworkEvent::UpdateClientTick { client_tick, received_at } = &event {
                self.game_timer.set_client_tick(*client_tick, *received_at);
                self.frame_output.lock().unwrap().client_tick_sync = Some((*client_tick, *received_at));
                continue;
            }

            // Dispatch to map handler (entity simulation, inventory, etc.)
            self.process_map_event(event, &mut return_to_lobby, &mut sim_events, net);
        }

        (return_to_lobby, sim_events)
    }

    /// Run one simulation update: advance tick, update entities, check buffered actions.
    pub fn update(&mut self, net: &mut impl crate::network_command::NetworkSender) -> Vec<SimEntityState> {

        if self.game_timer.is_synced() {
            self.current_tick = self.game_timer.get_client_tick();
        }

        if let Some(ref cd) = self.collision_data {
            let get_pos = |pos: TilePosition| -> cgmath::Point3<f32> {
                cd.get_world_position(pos).unwrap_or(cgmath::Point3::new(0.0, 0.0, 0.0))
            };

            // Update player separately from other entities.
            let mut player_stopped = false;
            if let Some(player) = &mut self.player {
                if player.update(&get_pos, self.current_tick) {
                    player_stopped = true;
                }
            }

            for entity in self.entities.iter_mut() {
                entity.update(&get_pos, self.current_tick);
            }

            if player_stopped {
                if let Some(action) = self.buffered_action.take() {
                    match action {
                        BufferedAction::AttackEntity { entity_id } => {
                            if self.auto_attack {
                                net.send(NetworkCommand::PlayerContinuousAttack(entity_id));
                                self.buffered_action = Some(BufferedAction::AttackEntity { entity_id });
                            } else {
                                net.send(NetworkCommand::PlayerAttack(entity_id));
                            }
                        }
                        BufferedAction::PickUpItem { entity_id } => {
                            if self.ground_items.iter().any(|i| i.entity_id == entity_id) {
                                net.send(NetworkCommand::PickUpItem(entity_id));
                            }
                        }
                    }
                }
            }
        }

        let snapshot = |e: &SimEntityState| SimEntityState {
            entity_id: e.entity_id,
            position: e.position,
            tile_position: e.tile_position,
            direction: e.direction,
            idle: e.movement.is_none(),
            movement: None,
            movement_speed: e.movement_speed,
            job_id: e.job_id,
            head: e.head,
            sex: e.sex,
            details: e.details.clone(),
            health_points: e.health_points,
            maximum_health_points: e.maximum_health_points,
        };

        self.player.iter().chain(self.entities.iter()).map(snapshot).collect()
    }

    /// Convenience: run a full tick (commands + events + update).
    pub fn tick(
        &mut self,
        commands: Vec<crate::sim_thread::SimThreadCommand>,
        network_events: Vec<NetworkEvent>,
        net: &mut impl crate::network_command::NetworkSender,
    ) -> SimTickResult {
        self.process_commands(commands.into_iter(), net);
        let (return_to_lobby, sim_events) = self.process_network_events(network_events, net);
        let entity_states = self.update(net);

        let buffered_target = self.buffered_action.as_ref().map(|a| match a {
            BufferedAction::AttackEntity { entity_id } => *entity_id,
            BufferedAction::PickUpItem { entity_id } => *entity_id,
        });

        SimTickResult {
            entity_states,
            ready: self.ready,
            sim_events,
            return_to_lobby,
            buffered_target,
        }
    }
}

impl Default for SimulationState {
    fn default() -> Self {
        Self::new(
            crate::shared_state::new_shared_game_state(),
            crate::shared_state::new_sim_frame_output(),
        )
    }
}
