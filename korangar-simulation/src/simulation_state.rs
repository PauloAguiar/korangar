use std::collections::HashMap;
use std::sync::Arc;

use korangar_networking::{MapConnectionSender, MapServerPacket, NetworkEvent};
use ragnarok_packets::{ClientTick, EntityId, TilePosition};

use crate::collision::MapCollisionData;
use crate::entity_state::SimEntityState;
use crate::game_timer::GameTimer;
use crate::pathing::PathFinder;
use crate::shared_state::{SharedGameStateHandle, SimFrameOutputHandle};
use crate::sim_event::SimEvent;
use crate::sim_thread::BufferedAction;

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
    pub(crate) entities: HashMap<EntityId, SimEntityState>,
    pub(crate) collision_data: Option<Arc<MapCollisionData>>,
    pub(crate) current_tick: ClientTick,
    pub(crate) ready: bool,
    pub(crate) buffered_action: Option<BufferedAction>,
    pub(crate) auto_attack: bool,
    pub(crate) path_finder: PathFinder,
    pub(crate) ground_items: HashMap<EntityId, crate::shared_state::SharedGroundItem>,
    pub(crate) game_timer: GameTimer,
    /// Pending skill targeting request. Kept on the sim thread so
    /// ResolveSkillTarget can read it (frame_output is drained by main thread).
    pub(crate) pending_skill_targeting: Option<crate::shared_state::SkillTargetingRequest>,
    /// Set when LoggedOut is received. The orchestrator uses this to
    /// transition to Lobby and reconnect to character server.
    pub(crate) logged_out: bool,
    /// Shared state readable by the main/UI thread via RwLock.
    pub(crate) shared_state: SharedGameStateHandle,
    /// One-shot frame output, drained by the main thread each frame.
    pub(crate) frame_output: SimFrameOutputHandle,
}

impl SimulationState {
    /// ROLLING_CUTTER_ID is a special self-cast skill that uses channeling.
    const ROLLING_CUTTER_ID: ragnarok_packets::SkillId = ragnarok_packets::SkillId(2036);

    pub fn new(shared_state: SharedGameStateHandle, frame_output: SimFrameOutputHandle) -> Self {
        Self {
            player: None,
            entities: HashMap::new(),
            collision_data: None,
            current_tick: ClientTick(0),
            ready: false,
            buffered_action: None,
            auto_attack: false,
            path_finder: PathFinder::default(),
            ground_items: HashMap::new(),
            game_timer: GameTimer::new(),
            pending_skill_targeting: None,
            logged_out: false,
            shared_state,
            frame_output,
        }
    }

    /// Set the current tick directly (for tests).
    pub fn set_tick(&mut self, tick: ClientTick) {
        self.current_tick = tick;
    }

    /// Process commands (from the main thread). Returns outgoing network
    /// commands.
    pub fn process_commands(
        &mut self,
        commands: impl Iterator<Item = crate::sim_thread::GameCommand>,
        net: &mut impl MapConnectionSender,
        sim_events: &mut Vec<SimEvent>,
    ) {
        use crate::sim_thread::GameCommand;

        for command in commands {
            match command {
                GameCommand::MapLoaded { collision_data } => {
                    // Correct world positions for any entities that were added
                    // before collision data was available (they have placeholder
                    // positions).
                    if let Some(player) = &mut self.player {
                        if let Some(pos) = collision_data.get_world_position(player.tile_position) {
                            player.position = pos;
                        }
                    }
                    for entity in self.entities.values_mut() {
                        if let Some(pos) = collision_data.get_world_position(entity.tile_position) {
                            entity.position = pos;
                        }
                    }
                    self.collision_data = Some(collision_data);
                    self.ready = true;
                    // Tell the server we're ready for map data.
                    // RequestClientTick is sent earlier (on CharacterSelected)
                    // so clock sync starts before the map finishes loading.
                    net.send(MapServerPacket::MapLoaded);
                }
                GameCommand::Tick(tick) => {
                    self.current_tick = tick;
                }
                GameCommand::PlayerInteractRequest { entity_id, auto_attack } => {
                    // Find the entity and determine action from its type.
                    if let Some(entity) = self.entities.get(&entity_id) {
                        use crate::entity_state::EntityType;
                        match EntityType::from(entity.job_id) {
                            EntityType::Npc => {
                                net.send(MapServerPacket::StartDialog(entity_id));
                            }
                            EntityType::Monster => {
                                if auto_attack {
                                    self.auto_attack = true;
                                    self.buffered_action = Some(BufferedAction::AttackEntity { entity_id });
                                    net.send(MapServerPacket::PlayerContinuousAttack(entity_id));
                                } else {
                                    net.send(MapServerPacket::PlayerAttack(entity_id));
                                }
                            }
                            EntityType::Warp => {
                                let pos = entity.tile_position;
                                self.buffered_action = None;
                                net.send(MapServerPacket::PlayerMove(ragnarok_packets::WorldPosition {
                                    x: pos.x,
                                    y: pos.y,
                                    direction: ragnarok_packets::Direction::North,
                                }));
                            }
                            _ => {}
                        }
                    }
                }
                GameCommand::PlayerMoveRequest { destination } => {
                    self.buffered_action = None;
                    net.send(MapServerPacket::PlayerMove(ragnarok_packets::WorldPosition {
                        x: destination.x,
                        y: destination.y,
                        direction: ragnarok_packets::Direction::North,
                    }));
                }
                GameCommand::PickUpItemRequest { entity_id } => {
                    let item_pos = self.ground_items.get(&entity_id).map(|i| i.position);
                    if let (Some(cd), Some(player), Some(item_pos)) = (self.collision_data.as_ref(), self.player.as_ref(), item_pos) {
                        let player_pos = player.tile_position;
                        let pickup_range = ragnarok_packets::AttackRange(1);

                        if player_pos.x.abs_diff(item_pos.x).max(player_pos.y.abs_diff(item_pos.y)) <= pickup_range.0 {
                            net.send(MapServerPacket::PickUpItem(entity_id));
                            self.buffered_action = None;
                        } else if let Some(path) =
                            self.path_finder
                                .find_walkable_path_in_range(cd.as_ref(), player_pos, item_pos, pickup_range)
                        {
                            if let Some(nearest_tile) = path.last() {
                                net.send(MapServerPacket::PlayerMove(ragnarok_packets::WorldPosition {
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
                GameCommand::ActivateHotbarSlot { slot } => {
                    self.process_hotbar_activation(slot, net, sim_events);
                }
                GameCommand::RequestSkillTargeting { skill_id, skill_level } => {
                    self.process_direct_skill_targeting(skill_id, skill_level, net, sim_events);
                }
                GameCommand::ResolveSkillTarget {
                    target_entity,
                    target_position,
                } => {
                    self.process_skill_target_resolution(target_entity, target_position, net, sim_events);
                }
                GameCommand::SetHotkeyData { tab, slot, hotkey_data } => {
                    // Update shared state immediately so the main thread sees
                    // the change on the next poll, then notify the server.
                    {
                        let mut shared = self.shared_state.write().unwrap();
                        let slots = shared.hotbar_slots.write();
                        let index = slot.0 as usize;
                        while slots.len() <= index {
                            slots.push(korangar_networking::HotkeyState::Unbound);
                        }
                        if hotkey_data == ragnarok_packets::HotkeyData::UNBOUND {
                            slots[index] = korangar_networking::HotkeyState::Unbound;
                        } else {
                            slots[index] = korangar_networking::HotkeyState::Bound(hotkey_data.clone());
                        }
                    }
                    net.send(MapServerPacket::SetHotkeyData { tab, slot, hotkey_data });
                }
                GameCommand::StopHotbarSlot { slot } => {
                    let shared = self.shared_state.read().unwrap();
                    if let Some(korangar_networking::HotkeyState::Bound(hotkey_data)) =
                        shared.hotbar_slots.read().get(slot.0 as usize)
                    {
                        if hotkey_data.hotkey_type == ragnarok_packets::HotkeyType::Skill {
                            let skill_id = ragnarok_packets::SkillId(hotkey_data.item_or_skill_id as u16);
                            if skill_id == Self::ROLLING_CUTTER_ID {
                                drop(shared);
                                net.send(MapServerPacket::StopChannelingSkill(skill_id));
                            }
                        }
                    }
                }
                GameCommand::UseItem(index) => {
                    let account_id = ragnarok_packets::AccountId(self.player.as_ref().map(|p| p.entity_id.0).unwrap_or(0));
                    net.send(MapServerPacket::UseItem { index, account_id });
                }
                GameCommand::Shutdown => {}
                // Network-bound user action commands are handled by the
                // orchestrator before reaching here; ignore if any slip through.
                _ => {}
            }
        }
    }

    /// Process hotbar slot activation. Looks up the slot content from shared
    /// state, determines the action (cast skill, request targeting, or use
    /// item), and either sends a network command or writes a targeting
    /// request.
    fn process_hotbar_activation(&mut self, slot: ragnarok_packets::HotbarSlot, net: &mut impl MapConnectionSender, sim_events: &mut Vec<SimEvent>) {
        let shared = self.shared_state.read().unwrap();
        let hotkey = shared.hotbar_slots.read().get(slot.0 as usize);

        let Some(korangar_networking::HotkeyState::Bound(hotkey_data)) = hotkey else {
            return;
        };

        match hotkey_data.hotkey_type {
            ragnarok_packets::HotkeyType::Skill => {
                let skill_id = ragnarok_packets::SkillId(hotkey_data.item_or_skill_id as u16);
                let skill_level = ragnarok_packets::SkillLevel(hotkey_data.quantity_or_skill_level);

                // Look up the skill in the skill tree to get its type.
                let Some(skill_info) = shared.skill_tree.read().iter().find(|s| s.skill_id == skill_id) else {
                    return; // Skill not learned.
                };

                let player_entity_id = self.player.as_ref().map(|p| p.entity_id).unwrap_or(EntityId(0));

                match skill_info.skill_type {
                    ragnarok_packets::SkillType::Passive => {
                        // Passive skills can't be activated.
                    }
                    ragnarok_packets::SkillType::SelfCast => {
                        drop(shared);
                        if skill_id == Self::ROLLING_CUTTER_ID {
                            net.send(MapServerPacket::CastChannelingSkill {
                                skill_id,
                                skill_level,
                                target_id: player_entity_id,
                            });
                        } else {
                            net.send(MapServerPacket::CastSkill {
                                skill_id,
                                skill_level,
                                target_id: player_entity_id,
                            });
                        }
                    }
                    ragnarok_packets::SkillType::Attack => {
                        drop(shared);
                        let request = crate::shared_state::SkillTargetingRequest::Entity {
                            skill_id,
                            skill_level,
                            fallback_self_cast: false,
                        };
                        self.pending_skill_targeting = Some(request.clone());
                        sim_events.push(SimEvent::SkillTargetingRequested { request });
                    }
                    ragnarok_packets::SkillType::Support => {
                        drop(shared);
                        let request = crate::shared_state::SkillTargetingRequest::Entity {
                            skill_id,
                            skill_level,
                            fallback_self_cast: true,
                        };
                        self.pending_skill_targeting = Some(request.clone());
                        sim_events.push(SimEvent::SkillTargetingRequested { request });
                    }
                    ragnarok_packets::SkillType::Ground | ragnarok_packets::SkillType::Trap => {
                        drop(shared);
                        let request = crate::shared_state::SkillTargetingRequest::Ground { skill_id, skill_level };
                        self.pending_skill_targeting = Some(request.clone());
                        sim_events.push(SimEvent::SkillTargetingRequested { request });
                    }
                }
            }
            ragnarok_packets::HotkeyType::Item => {
                let item_id = ragnarok_packets::ItemId(hotkey_data.item_or_skill_id);
                // Look up the item in inventory to get its index.
                let Some(item) = shared.inventory.read().iter().find(|i| i.item_id == item_id) else {
                    return; // Item not in inventory.
                };
                let index = item.index;
                let account_id = ragnarok_packets::AccountId(self.player.as_ref().map(|p| p.entity_id.0).unwrap_or(0));
                drop(shared);
                net.send(MapServerPacket::UseItem { index, account_id });
            }
        }
    }

    /// Enter skill targeting mode for a skill directly (not from hotbar).
    /// Looks up the skill type from the skill tree and either casts
    /// immediately (SelfCast) or enters targeting mode (Attack/Support/Ground/Trap).
    fn process_direct_skill_targeting(
        &mut self,
        skill_id: ragnarok_packets::SkillId,
        skill_level: ragnarok_packets::SkillLevel,
        net: &mut impl MapConnectionSender,
        sim_events: &mut Vec<SimEvent>,
    ) {
        let shared = self.shared_state.read().unwrap();

        let Some(skill_info) = shared.skill_tree.read().iter().find(|s| s.skill_id == skill_id) else {
            return; // Skill not learned.
        };
        let skill_type = skill_info.skill_type;
        let player_entity_id = self.player.as_ref().map(|p| p.entity_id).unwrap_or(EntityId(0));
        drop(shared);

        match skill_type {
            ragnarok_packets::SkillType::Passive => {}
            ragnarok_packets::SkillType::SelfCast => {
                if skill_id == Self::ROLLING_CUTTER_ID {
                    net.send(MapServerPacket::CastChannelingSkill {
                        skill_id,
                        skill_level,
                        target_id: player_entity_id,
                    });
                } else {
                    net.send(MapServerPacket::CastSkill {
                        skill_id,
                        skill_level,
                        target_id: player_entity_id,
                    });
                }
            }
            ragnarok_packets::SkillType::Attack => {
                let request = crate::shared_state::SkillTargetingRequest::Entity {
                    skill_id,
                    skill_level,
                    fallback_self_cast: false,
                };
                self.pending_skill_targeting = Some(request.clone());
                sim_events.push(SimEvent::SkillTargetingRequested { request });
            }
            ragnarok_packets::SkillType::Support => {
                let request = crate::shared_state::SkillTargetingRequest::Entity {
                    skill_id,
                    skill_level,
                    fallback_self_cast: true,
                };
                self.pending_skill_targeting = Some(request.clone());
                sim_events.push(SimEvent::SkillTargetingRequested { request });
            }
            ragnarok_packets::SkillType::Ground | ragnarok_packets::SkillType::Trap => {
                let request = crate::shared_state::SkillTargetingRequest::Ground { skill_id, skill_level };
                self.pending_skill_targeting = Some(request.clone());
                sim_events.push(SimEvent::SkillTargetingRequested { request });
            }
        }
    }

    /// Resolve a pending skill target. Called when the user clicks during
    /// skill targeting mode.
    fn process_skill_target_resolution(
        &mut self,
        target_entity: Option<EntityId>,
        target_position: Option<TilePosition>,
        net: &mut impl MapConnectionSender,
        sim_events: &mut Vec<SimEvent>,
    ) {
        let Some(request) = self.pending_skill_targeting.take() else {
            return;
        };
        sim_events.push(SimEvent::SkillTargetingResolved);

        match request {
            crate::shared_state::SkillTargetingRequest::Entity {
                skill_id,
                skill_level,
                fallback_self_cast,
            } => {
                if let Some(entity_id) = target_entity {
                    net.send(MapServerPacket::CastSkill {
                        skill_id,
                        skill_level,
                        target_id: entity_id,
                    });
                } else if fallback_self_cast {
                    let player_id = self.player.as_ref().map(|p| p.entity_id).unwrap_or(EntityId(0));
                    net.send(MapServerPacket::CastSkill {
                        skill_id,
                        skill_level,
                        target_id: player_id,
                    });
                }
            }
            crate::shared_state::SkillTargetingRequest::Ground { skill_id, skill_level } => {
                if let Some(position) = target_position {
                    net.send(MapServerPacket::CastGroundSkill {
                        skill_id,
                        skill_level,
                        target_position: position,
                    });
                }
            }
        }
    }

    /// Process map network events. Returns (notifications, sim_events).
    /// Only called in Map mode -- login/character events never reach here.
    pub fn process_network_events(
        &mut self,
        events: Vec<NetworkEvent>,
        net: &mut impl MapConnectionSender,
    ) -> (bool, Vec<SimEvent>) {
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

    /// Run one simulation update: advance tick, update entities, check buffered
    /// actions.
    pub fn update(&mut self, net: &mut impl MapConnectionSender) -> Vec<SimEntityState> {
        if self.game_timer.is_synced() {
            self.current_tick = self.game_timer.get_client_tick();
        }

        if let Some(ref cd) = self.collision_data {
            let get_pos =
                |pos: TilePosition| -> cgmath::Point3<f32> { cd.get_world_position(pos).unwrap_or(cgmath::Point3::new(0.0, 0.0, 0.0)) };

            // Update player separately from other entities.
            let mut player_stopped = false;
            if let Some(player) = &mut self.player {
                if player.update(&get_pos, self.current_tick) {
                    player_stopped = true;
                }
            }

            for entity in self.entities.values_mut() {
                entity.update(&get_pos, self.current_tick);
            }

            if player_stopped {
                if let Some(action) = self.buffered_action.take() {
                    match action {
                        BufferedAction::AttackEntity { entity_id } => {
                            if self.auto_attack {
                                net.send(MapServerPacket::PlayerContinuousAttack(entity_id));
                                self.buffered_action = Some(BufferedAction::AttackEntity { entity_id });
                            } else {
                                net.send(MapServerPacket::PlayerAttack(entity_id));
                            }
                        }
                        BufferedAction::PickUpItem { entity_id } => {
                            if self.ground_items.contains_key(&entity_id) {
                                net.send(MapServerPacket::PickUpItem(entity_id));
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
            movement_interpolation: e.movement_interpolation.clone(),
            movement_speed: e.movement_speed,
            job_id: e.job_id,
            head: e.head,
            sex: e.sex,
            details: e.details.clone(),
            health_points: e.health_points,
            maximum_health_points: e.maximum_health_points,
        };

        self.player.iter().chain(self.entities.values()).map(snapshot).collect()
    }

    /// Convenience: run a full tick (commands + events + update).
    pub fn tick(
        &mut self,
        commands: Vec<crate::sim_thread::GameCommand>,
        network_events: Vec<NetworkEvent>,
        net: &mut impl MapConnectionSender,
    ) -> SimTickResult {
        let mut sim_events = Vec::new();
        self.process_commands(commands.into_iter(), net, &mut sim_events);
        let (return_to_lobby, network_sim_events) = self.process_network_events(network_events, net);
        sim_events.extend(network_sim_events);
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
