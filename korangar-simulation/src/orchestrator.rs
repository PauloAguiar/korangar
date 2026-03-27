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
    pub mode: SimMode,
    shared_game_state: crate::shared_state::SharedGameStateHandle,
    shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    /// Saved from the last successful login, used to reconnect on logout.
    pub saved_connection: Option<SavedConnection>,
}

impl SimOrchestrator {
    pub fn new(
        shared_game_state: crate::shared_state::SharedGameStateHandle,
        shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    ) -> Self {
        Self {
            mode: SimMode::Lobby(LobbyState::Disconnected),
            shared_game_state,
            shared_lobby_state,
            saved_connection: None,
        }
    }

    pub fn shared_game_state(&self) -> &crate::shared_state::SharedGameStateHandle {
        &self.shared_game_state
    }

    pub fn shared_lobby_state(&self) -> &crate::shared_state::SharedLobbyStateHandle {
        &self.shared_lobby_state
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

                // Process commands -- Network commands must be executed in all modes.
                for cmd in commands {
                    if let SimThreadCommand::Network(net_cmd) = cmd {
                        // Save connection data for reconnecting after logout.
                        if let crate::NetworkCommand::ConnectToCharacterServer {
                            packet_version,
                            login_data,
                            server,
                        } = &net_cmd
                        {
                            self.saved_connection = Some(SavedConnection {
                                packet_version: *packet_version,
                                login_data: *login_data,
                                character_server: server.clone(),
                            });
                        }
                        net.send(net_cmd);
                    }
                }

                let transition_to_map = crate::lobby_handler::process_lobby_events(
                    lobby_state,
                    network_events,
                    net,
                    &mut lobby_shared,
                    &self.saved_connection,
                );

                lobby_shared.lobby = lobby_state.clone();
                drop(lobby_shared);

                if transition_to_map {
                    self.mode = SimMode::Map(crate::simulation_state::SimulationState::new(self.shared_game_state.clone()));
                }
            }
            SimMode::Map(state) => {
                // Send Network commands immediately (no queuing).
                let mut sim_commands = Vec::new();
                for cmd in commands {
                    match cmd {
                        SimThreadCommand::Network(net_cmd) => {
                            net.send(net_cmd);
                        }
                        other => sim_commands.push(other),
                    }
                }

                let result = state.tick(sim_commands, network_events, net);

                let return_to_lobby = state.logged_out
                    || result
                        .notifications
                        .iter()
                        .any(|n| matches!(n, crate::SimulationNotification::ChangeToLobby));
                // Write all output to shared game state.
                {
                    let mut shared = self.shared_game_state.write().unwrap();
                    shared.entity_states = result.entity_states;
                    shared.ready = result.ready;
                    shared.tick = state.current_tick.0;
                    shared.buffered_target = result.buffered_target;
                    shared.forwarded_events.extend(result.forwarded_events);
                    shared.notifications.extend(result.notifications);
                }

                if return_to_lobby {
                    {
                        let mut shared = self.shared_game_state.write().unwrap();
                        shared.notifications.push(crate::SimulationNotification::ChangeToLobby);
                    }

                    // Reconnect to character server if we have saved credentials.
                    if let Some(conn) = &self.saved_connection {
                        let conn = conn.clone();
                        net.send(crate::NetworkCommand::DisconnectFromMapServer);
                        net.send(crate::NetworkCommand::ConnectToCharacterServer {
                            packet_version: conn.packet_version,
                            login_data: conn.login_data,
                            server: conn.character_server,
                        });
                    }
                    self.mode = SimMode::Lobby(LobbyState::Disconnected);
                    *self.shared_lobby_state.write().unwrap() = crate::shared_state::SharedLobbyState {
                        lobby: LobbyState::Disconnected,
                        notifications: Vec::new(),
                    };
                }
            }
        }
    }
}
