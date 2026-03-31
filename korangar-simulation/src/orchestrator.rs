use korangar_networking::NetworkEvent;

use crate::network_command::NetworkSender;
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
    /// state. Returns only outgoing network commands (packets to send to
    /// the server). Everything else is written to SharedGameState for the
    /// main thread to read.
    pub fn pump(
        &mut self,
        commands: Vec<SimThreadCommand>,
        network_events: Vec<NetworkEvent>,
        net: &mut impl NetworkSender,
    ) {
        match &mut self.mode {
            SimMode::Lobby(lobby_state) => {
                let mut lobby_shared = self.shared_lobby_state.write().unwrap();

                // Process commands -- User actions must be executed in all modes.
                for cmd in commands {
                    match cmd {
                        SimThreadCommand::Login { address, port, username, password, packet_version } => {
                            // Validate packet version on the sim thread.
                            let version = match packet_version {
                                None => korangar_networking::SupportedPacketVersion::_20220406,
                                Some(20220406) => korangar_networking::SupportedPacketVersion::_20220406,
                                Some(unsupported) => {
                                    lobby_shared.errors.push(format!(
                                        "Selected server has an unsupported packet version: {unsupported}"
                                    ));
                                    continue;
                                }
                            };
                            self.login_packet_version = version;
                            net.send(crate::network_command::NetworkCommand::ConnectToLoginServer {
                                address,
                                port,
                                username,
                                password,
                                version,
                            });
                        }
                        SimThreadCommand::SelectServer { server } => {
                            // Build the full network command from orchestrator state.
                            if let LobbyState::LoginServer { login_data, .. } = lobby_state {
                                self.saved_connection = Some(SavedConnection {
                                    packet_version: self.login_packet_version,
                                    login_data: *login_data,
                                    character_server: server.clone(),
                                });
                                net.send(crate::network_command::NetworkCommand::ConnectToCharacterServer {
                                    packet_version: self.login_packet_version,
                                    login_data: *login_data,
                                    server,
                                });
                            }
                        }
                        other if !other.is_sim_command() => {
                            crate::sim_thread::dispatch_to_network(net, other);
                        }
                        _ => {}
                    }
                }

                let result = crate::lobby_handler::process_lobby_events(
                    lobby_state,
                    network_events,
                    net,
                    &mut lobby_shared,
                    &self.saved_connection,
                );

                lobby_shared.lobby = lobby_state.clone();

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
                    let mut sim_state = crate::simulation_state::SimulationState::new(self.shared_game_state.clone(), self.frame_output.clone());
                    sim_state.player = player_entity;
                    self.mode = SimMode::Map(sim_state);
                }
            }
            SimMode::Map(state) => {
                // Route commands: sim commands go to SimulationState, the
                // rest are network-bound user actions dispatched immediately.
                // Some commands need orchestrator state and are handled here.
                let mut sim_commands = Vec::new();
                for cmd in commands {
                    if cmd.is_sim_command() {
                        sim_commands.push(cmd);
                    } else if let SimThreadCommand::UseItem(index) = cmd {
                        if let Some(conn) = &self.saved_connection {
                            net.send(crate::network_command::NetworkCommand::UseItem {
                                index,
                                account_id: conn.login_data.account_id,
                            });
                        }
                    } else {
                        crate::sim_thread::dispatch_to_network(net, cmd);
                    }
                }

                let result = state.tick(sim_commands, network_events, net);

                let return_to_lobby = state.logged_out || result.return_to_lobby;
                // Write persistent state to shared game state (read-only from main).
                {
                    let mut shared = self.shared_game_state.write().unwrap();
                    shared.entity_states = result.entity_states;
                    shared.entity_states_generation += 1;
                    shared.ground_items = state.ground_items.clone();
                    shared.ground_items_generation += 1;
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
                        net.send(crate::network_command::NetworkCommand::DisconnectFromMapServer);
                        net.send(crate::network_command::NetworkCommand::ConnectToCharacterServer {
                            packet_version: conn.packet_version,
                            login_data: conn.login_data,
                            server: conn.character_server,
                        });
                    }
                    self.mode = SimMode::Lobby(LobbyState::Disconnected);
                    *self.shared_lobby_state.write().unwrap() = crate::shared_state::SharedLobbyState::default();
                }
            }
        }
    }
}
