use korangar_networking::{
    CharacterConnectionSender, CharacterServerPacket, LoginConnectionSender, MapConnectionSender, MapServerPacket, NetworkEvent,
};

use crate::sim_thread::SimThreadCommand;

/// Connection lifecycle states before entering the map.
/// Each state holds the data relevant to that phase.
#[derive(Clone)]
pub enum LobbyState {
    /// Nothing connected. Waiting for user to click login.
    Disconnected,
    /// Connected to the login server. Server list available.
    LoginServer {
        login_data: korangar_networking::LoginServerLoginData,
        character_servers: Vec<ragnarok_packets::CharacterServerInformation>,
    },
    /// Connected to the character server. Character list available.
    CharacterServer {
        login_data: korangar_networking::LoginServerLoginData,
        characters: Vec<ragnarok_packets::CharacterInformation>,
        normal_slot_count: usize,
    },
}

/// Top-level mode the sim thread operates in.
pub enum SimMode {
    /// Login/character selection. Purely reactive, no simulation ticks.
    /// The sub-state tracks which server we're connected to.
    Lobby(LobbyState),
    /// In-game on a map. Full simulation with entities, movement, collision.
    Map(crate::simulation_state::SimulationState),
}

/// Saved connection credentials for reconnecting to character server after
/// logout.
#[derive(Clone)]
pub struct SavedConnection {
    pub packet_version: korangar_networking::SupportedPacketVersion,
    pub login_data: korangar_networking::LoginServerLoginData,
    pub character_server: ragnarok_packets::CharacterServerInformation,
}

/// Orchestrates mode switching and event routing. Owns the current mode
/// and shared state. The real thread calls `pump()` each iteration;
/// tests call it directly for deterministic control.
pub struct SimOrchestrator {
    pub(crate) mode: SimMode,
    shared_game_state: crate::shared_state::SharedGameStateHandle,
    shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    frame_output: crate::shared_state::SimFrameOutputHandle,
    /// Packet version from the last Login command.
    pub(crate) login_packet_version: korangar_networking::SupportedPacketVersion,
    /// Saved from the last successful login, used to reconnect on logout.
    pub(crate) saved_connection: Option<SavedConnection>,
}

impl SimOrchestrator {
    pub fn new(
        shared_game_state: crate::shared_state::SharedGameStateHandle,
        shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
        frame_output: crate::shared_state::SimFrameOutputHandle,
    ) -> Self {
        Self {
            mode: SimMode::Lobby(LobbyState::Disconnected),
            shared_game_state,
            shared_lobby_state,
            frame_output,
            login_packet_version: korangar_networking::SupportedPacketVersion::_20220406,
            saved_connection: None,
        }
    }

    pub fn shared_game_state(&self) -> &crate::shared_state::SharedGameStateHandle {
        &self.shared_game_state
    }

    pub fn shared_lobby_state(&self) -> &crate::shared_state::SharedLobbyStateHandle {
        &self.shared_lobby_state
    }

    pub fn frame_output(&self) -> &crate::shared_state::SimFrameOutputHandle {
        &self.frame_output
    }

    /// Execute one iteration: process events, update state, write to shared
    /// state.
    pub fn pump(
        &mut self,
        commands: Vec<SimThreadCommand>,
        network_events: Vec<NetworkEvent>,
        login: &mut impl LoginConnectionSender,
        character: &mut impl CharacterConnectionSender,
        map: &mut impl MapConnectionSender,
    ) {
        match &mut self.mode {
            SimMode::Lobby(lobby_state) => {
                let mut lobby_shared = self.shared_lobby_state.write().unwrap();

                // Process commands -- User actions must be executed in all modes.
                for cmd in commands {
                    match cmd {
                        SimThreadCommand::Login {
                            address,
                            port,
                            username,
                            password,
                            packet_version,
                        } => {
                            // Validate packet version on the sim thread.
                            let version = match packet_version {
                                None => korangar_networking::SupportedPacketVersion::_20220406,
                                Some(20220406) => korangar_networking::SupportedPacketVersion::_20220406,
                                Some(unsupported) => {
                                    lobby_shared
                                        .errors
                                        .push(format!("Selected server has an unsupported packet version: {unsupported}"));
                                    continue;
                                }
                            };
                            self.login_packet_version = version;
                            login.connect(version, address, port, username, password);
                        }
                        SimThreadCommand::SelectServer { server } => {
                            // Build the full connect from orchestrator state.
                            if let LobbyState::LoginServer { login_data, .. } = lobby_state {
                                self.saved_connection = Some(SavedConnection {
                                    packet_version: self.login_packet_version,
                                    login_data: *login_data,
                                    character_server: server.clone(),
                                });
                                character.connect(self.login_packet_version, *login_data, server);
                            }
                        }
                        other if !other.is_sim_command() => {
                            dispatch_lobby_command(login, character, other);
                        }
                        _ => {}
                    }
                }

                let result = crate::lobby_handler::process_lobby_events(
                    lobby_state,
                    network_events,
                    login,
                    character,
                    map,
                    &mut lobby_shared,
                    &self.saved_connection,
                );

                // Always sync the lobby value so shared state is readable
                // even before a generation-bumping event. The generation
                // is only bumped inside lobby_handler at meaningful points.
                lobby_shared.lobby.sync(lobby_state.clone());

                // Extract player entity data before dropping the lock.
                let player_entity = if matches!(result, crate::lobby_handler::LobbyResult::TransitionToMap) {
                    lobby_shared.map_transition.as_ref().map(|transition| {
                        let char_info = &transition.character_information;
                        crate::entity_state::SimEntityState {
                            entity_id: ragnarok_packets::EntityId(transition.login_server_login_data.account_id.0),
                            position: cgmath::Point3::new(0.0, 0.0, 0.0),
                            tile_position: ragnarok_packets::TilePosition { x: 0, y: 0 },
                            direction: ragnarok_packets::Direction::South,
                            movement: None,
                            idle: true,
                            movement_interpolation: None,
                            movement_speed: char_info.movement_speed as usize,
                            job_id: char_info.job_id,
                            head: char_info.head as u16,
                            sex: char_info.sex,
                            details: Some(char_info.name.clone()),
                            health_points: char_info.health_points as i64,
                            maximum_health_points: char_info.maximum_health_points as i64,
                        }
                    })
                } else {
                    None
                };

                drop(lobby_shared);

                if matches!(result, crate::lobby_handler::LobbyResult::TransitionToMap) {
                    let mut sim_state =
                        crate::simulation_state::SimulationState::new(self.shared_game_state.clone(), self.frame_output.clone());
                    sim_state.player = player_entity;
                    self.mode = SimMode::Map(sim_state);
                }
            }
            SimMode::Map(state) => {
                // Route commands: sim commands go to SimulationState, the
                // rest are network-bound user actions dispatched to map server.
                let mut sim_commands = Vec::new();
                for cmd in commands {
                    if cmd.is_sim_command() {
                        sim_commands.push(cmd);
                    } else {
                        dispatch_map_command(map, cmd);
                    }
                }

                let result = state.tick(sim_commands, network_events, map);

                let return_to_lobby = state.logged_out || result.return_to_lobby;
                // Write persistent state to shared game state (read-only from main).
                {
                    let mut shared = self.shared_game_state.write().unwrap();
                    shared.entity_states.replace(result.entity_states);
                    shared.ground_items.replace(state.ground_items.values().cloned().collect());
                    shared.ready = result.ready;
                    shared.tick = state.current_tick.0;
                    shared.buffered_target = result.buffered_target;
                }
                // Write one-shot fields to frame output (drained by main each frame).
                {
                    let mut frame = self.frame_output.lock().unwrap();
                    frame.sim_events.extend(result.sim_events);
                    if return_to_lobby {
                        frame.return_to_lobby = true;
                    }
                }

                if return_to_lobby {
                    // Reconnect to character server if we have saved credentials.
                    if let Some(conn) = &self.saved_connection {
                        let conn = conn.clone();
                        map.disconnect();
                        character.connect(conn.packet_version, conn.login_data, conn.character_server);
                    }
                    self.mode = SimMode::Lobby(LobbyState::Disconnected);
                    *self.shared_lobby_state.write().unwrap() = crate::shared_state::SharedLobbyState::default();
                }
            }
        }
    }
}

/// Dispatch a non-sim command to the appropriate lobby connection.
/// Called in Lobby mode for commands that are not Login or SelectServer.
fn dispatch_lobby_command(
    login: &mut impl LoginConnectionSender,
    character: &mut impl CharacterConnectionSender,
    cmd: SimThreadCommand,
) {
    match cmd {
        // Character management → character server
        SimThreadCommand::SelectCharacter(slot) => {
            character.send(CharacterServerPacket::SelectCharacter(slot as u8));
        }
        SimThreadCommand::CreateCharacter { slot, name } => {
            character.send(CharacterServerPacket::CreateCharacter { slot: slot as u8, name });
        }
        SimThreadCommand::DeleteCharacter(id) => {
            character.send(CharacterServerPacket::DeleteCharacter(id));
        }
        SimThreadCommand::SwitchCharacterSlot {
            origin_slot,
            destination_slot,
        } => {
            character.send(CharacterServerPacket::SwitchCharacterSlot {
                origin: origin_slot as u16,
                destination: destination_slot as u16,
            });
        }
        // Connection lifecycle
        SimThreadCommand::DisconnectFromLogin => login.disconnect(),
        SimThreadCommand::DisconnectFromCharacter => character.disconnect(),
        // These shouldn't reach lobby dispatch, but handle gracefully.
        _ => {}
    }
}

/// Dispatch a non-sim command to the map server.
/// Called in Map mode for all commands that aren't handled by SimulationState.
fn dispatch_map_command(map: &mut impl MapConnectionSender, cmd: SimThreadCommand) {
    let packet = match cmd {
        // Dialog
        SimThreadCommand::NextDialog(npc_id) => MapServerPacket::NextDialog(npc_id),
        SimThreadCommand::CloseDialog(npc_id) => MapServerPacket::CloseDialog(npc_id),
        SimThreadCommand::ChooseDialogOption { npc_id, option } => MapServerPacket::ChooseDialogOption { npc_id, option },

        // Shop
        SimThreadCommand::SelectBuyOrSell { shop_id, buy_or_sell } => MapServerPacket::SelectBuyOrSell { shop_id, buy_or_sell },
        SimThreadCommand::PurchaseItems(items) => MapServerPacket::PurchaseItems(items),
        SimThreadCommand::SellItems(items) => MapServerPacket::SellItems(items),
        SimThreadCommand::CloseShop => MapServerPacket::CloseShop,

        // Inventory
        SimThreadCommand::EquipItem { index, position } => MapServerPacket::EquipItem {
            item_index: index,
            equip_position: position,
        },
        SimThreadCommand::UnequipItem(index) => MapServerPacket::UnequipItem(index),

        // Skills
        SimThreadCommand::CastSkill {
            skill_id,
            skill_level,
            target_id,
        } => MapServerPacket::CastSkill {
            skill_id,
            skill_level,
            target_id,
        },
        SimThreadCommand::CastGroundSkill {
            skill_id,
            skill_level,
            target_position,
        } => MapServerPacket::CastGroundSkill {
            skill_id,
            skill_level,
            target_position,
        },
        SimThreadCommand::CastChannelingSkill {
            skill_id,
            skill_level,
            target_id,
        } => MapServerPacket::CastChannelingSkill {
            skill_id,
            skill_level,
            target_id,
        },
        SimThreadCommand::StopChannelingSkill(skill_id) => MapServerPacket::StopChannelingSkill(skill_id),
        SimThreadCommand::LevelUpSkill(skill_id) => MapServerPacket::LevelUpSkill(skill_id),
        SimThreadCommand::RequestStatUp(stat_type) => MapServerPacket::StatUp(stat_type),

        // Hotbar
        SimThreadCommand::SetHotkeyData { tab, slot, hotkey_data } => MapServerPacket::SetHotkeyData { tab, slot, hotkey_data },
        SimThreadCommand::SetHotkeyRowShift { tab, rotate } => MapServerPacket::SetHotkeyRowShift { tab, rotate },

        // Social
        SimThreadCommand::AddFriend(name) => MapServerPacket::AddFriend(name),
        SimThreadCommand::RemoveFriend { account_id, character_id } => MapServerPacket::RemoveFriend { account_id, character_id },
        SimThreadCommand::AcceptFriendRequest { account_id, character_id } => {
            MapServerPacket::AcceptFriendRequest { account_id, character_id }
        }
        SimThreadCommand::RejectFriendRequest { account_id, character_id } => {
            MapServerPacket::RejectFriendRequest { account_id, character_id }
        }

        // Chat
        SimThreadCommand::SendMessage { player_name, text } => MapServerPacket::SendChatMessage { player_name, text },

        // Query
        SimThreadCommand::EntityDetails(entity_id) => MapServerPacket::EntityDetails(entity_id),

        // System
        SimThreadCommand::LogOut => MapServerPacket::LogOut,
        SimThreadCommand::Respawn => MapServerPacket::Respawn,

        // Debug
        SimThreadCommand::WarpToMap { map_name, position } => MapServerPacket::WarpToMap { map_name, position },
        #[cfg(feature = "debug")]
        SimThreadCommand::SendRawToMapServer(bytes) => MapServerPacket::RawBytes(bytes),

        // Sim commands and connection commands should never reach here.
        _ => return,
    };
    map.send(packet);
}
