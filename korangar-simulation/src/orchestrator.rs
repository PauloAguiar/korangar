use korangar_networking::{CharacterConnectionSender, LoginConnectionSender, MapConnectionSender, NetworkEvent};

use crate::game_sim_system::GameSimSystem;
use crate::lobby_system::{LobbyPumpResult, LobbySystem};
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
    Lobby(LobbySystem),
    /// In-game on a map. Full simulation with entities, movement, collision.
    Map(GameSimSystem),
}

impl SimMode {
    /// Get the lobby state for assertions. Returns None in Map mode.
    pub(crate) fn lobby_state(&self) -> Option<&LobbyState> {
        match self {
            SimMode::Lobby(ls) => Some(&ls.lobby_state),
            SimMode::Map(_) => None,
        }
    }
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
    /// Saved connection credentials, persisted across mode transitions.
    /// Set by LobbySystem during SelectServer, used by orchestrator
    /// to reconnect on Map→Lobby transition.
    pub(crate) saved_connection: Option<SavedConnection>,
}

impl SimOrchestrator {
    pub fn new(
        shared_game_state: crate::shared_state::SharedGameStateHandle,
        shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
        frame_output: crate::shared_state::SimFrameOutputHandle,
    ) -> Self {
        Self {
            mode: SimMode::Lobby(LobbySystem::new(shared_lobby_state.clone())),
            shared_game_state,
            shared_lobby_state,
            frame_output,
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
            SimMode::Lobby(lobby_system) => {
                // Extract lobby commands, ignoring game commands in lobby mode.
                let lobby_commands = commands
                    .into_iter()
                    .filter_map(|cmd| match cmd {
                        SimThreadCommand::Lobby(lobby_cmd) => Some(lobby_cmd),
                        SimThreadCommand::Game(_) => None,
                    })
                    .collect();

                let result = lobby_system.pump(lobby_commands, network_events, login, character, map);

                // Sync saved_connection from lobby system to orchestrator
                // so it persists across mode transitions.
                if lobby_system.saved_connection.is_some() {
                    self.saved_connection = lobby_system.saved_connection.clone();
                }

                if let LobbyPumpResult::TransitionToMap { player } = result {
                    let mut sim_state =
                        crate::simulation_state::SimulationState::new(self.shared_game_state.clone(), self.frame_output.clone());
                    sim_state.player = Some(player);
                    let game_system =
                        GameSimSystem::new(sim_state, self.shared_game_state.clone(), self.frame_output.clone());
                    self.mode = SimMode::Map(game_system);
                }
            }
            SimMode::Map(game_system) => {
                // Extract game commands, ignoring lobby commands in map mode.
                let game_commands = commands
                    .into_iter()
                    .filter_map(|cmd| match cmd {
                        SimThreadCommand::Game(game_cmd) => Some(game_cmd),
                        SimThreadCommand::Lobby(_) => None,
                    })
                    .collect();

                let result = game_system.pump(game_commands, network_events, map);

                if result.return_to_lobby {
                    // Reconnect to character server if we have saved credentials.
                    if let Some(conn) = &self.saved_connection {
                        let conn = conn.clone();
                        map.disconnect();
                        character.connect(conn.packet_version, conn.login_data, conn.character_server);
                    }
                    let mut lobby_system = LobbySystem::new(self.shared_lobby_state.clone());
                    // Restore saved_connection so the lobby handler can use it
                    // for the reconnect flow (CharacterServerConnected).
                    lobby_system.saved_connection = self.saved_connection.clone();
                    self.mode = SimMode::Lobby(lobby_system);
                    *self.shared_lobby_state.write().unwrap() = crate::shared_state::SharedLobbyState::default();
                }
            }
        }
    }
}
