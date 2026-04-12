use korangar_networking::{
    CharacterConnectionSender, CharacterServerPacket, LoginConnectionSender, MapConnectionSender, NetworkEvent,
};

use crate::entity_state::SimEntityState;
use crate::orchestrator::{LobbyState, SavedConnection};
use crate::shared_state::SharedLobbyStateHandle;
use crate::sim_thread::LobbyCommand;

/// Result of a single lobby pump iteration.
pub enum LobbyPumpResult {
    /// Nothing changed; stay in lobby mode.
    Continue,
    /// Character selected; transition to map mode.
    TransitionToMap {
        /// The initial player entity state, constructed from character info.
        player: SimEntityState,
    },
}

/// Self-contained lobby system handling login and character selection.
///
/// Owns the lobby state machine, shared lobby state, and connection
/// credentials. The orchestrator delegates to this in lobby mode.
pub struct LobbySystem {
    pub(crate) lobby_state: LobbyState,
    pub(crate) shared_lobby_state: SharedLobbyStateHandle,
    /// Packet version from the last Login command.
    pub(crate) login_packet_version: korangar_networking::SupportedPacketVersion,
    /// Saved from the last successful login, used to reconnect on logout.
    pub(crate) saved_connection: Option<SavedConnection>,
}

impl LobbySystem {
    pub fn new(shared_lobby_state: SharedLobbyStateHandle) -> Self {
        Self {
            lobby_state: LobbyState::Disconnected,
            shared_lobby_state,
            login_packet_version: korangar_networking::SupportedPacketVersion::_20220406,
            saved_connection: None,
        }
    }

    /// Process one iteration of lobby commands and network events.
    pub fn pump(
        &mut self,
        commands: Vec<LobbyCommand>,
        network_events: Vec<NetworkEvent>,
        login: &mut impl LoginConnectionSender,
        character: &mut impl CharacterConnectionSender,
        map: &mut impl MapConnectionSender,
    ) -> LobbyPumpResult {
        let mut lobby_shared = self.shared_lobby_state.write().unwrap();

        // Process commands.
        for cmd in commands {
            match cmd {
                LobbyCommand::Login {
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
                    lobby_shared.connection_info.login_server = Some(crate::shared_state::ServerConnectionInfo {
                        remote_address: format!("{}:{}", address, port),
                        local_port: None,
                        state: crate::shared_state::ConnectionState::Connected,
                        packet_version: packet_version,
                    });
                    login.connect(version, address, port, username, password);
                }
                LobbyCommand::SelectServer { server } => {
                    // Build the full connect from lobby system state.
                    if let LobbyState::LoginServer { login_data, .. } = &self.lobby_state {
                        self.saved_connection = Some(SavedConnection {
                            packet_version: self.login_packet_version,
                            login_data: *login_data,
                            character_server: server.clone(),
                        });
                        lobby_shared.connection_info.character_server = Some(crate::shared_state::ServerConnectionInfo {
                            remote_address: format!("{:?}:{}", server.server_ip, server.server_port),
                            local_port: None,
                            state: crate::shared_state::ConnectionState::Connected,
                            packet_version: None,
                        });
                        character.connect(self.login_packet_version, *login_data, server);
                    }
                }
                other => {
                    dispatch_lobby_command(login, character, other);
                }
            }
        }

        let result = crate::lobby_handler::process_lobby_events(
            &mut self.lobby_state,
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
        lobby_shared.lobby.sync(self.lobby_state.clone());

        // Check for transition to map.
        if matches!(result, crate::lobby_handler::LobbyResult::TransitionToMap) {
            if let Some(player) = lobby_shared.map_transition.as_ref().map(|transition| {
                let char_info = &transition.character_information;
                SimEntityState {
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
            }) {
                drop(lobby_shared);
                return LobbyPumpResult::TransitionToMap { player };
            }
        }

        drop(lobby_shared);
        LobbyPumpResult::Continue
    }
}

/// Dispatch a lobby command to the appropriate connection.
/// Called for commands that are not Login or SelectServer
/// (those are handled inline by the lobby system).
fn dispatch_lobby_command(
    login: &mut impl LoginConnectionSender,
    character: &mut impl CharacterConnectionSender,
    cmd: LobbyCommand,
) {
    match cmd {
        // Character management → character server
        LobbyCommand::SelectCharacter(slot) => {
            character.send(CharacterServerPacket::SelectCharacter(slot as u8));
        }
        LobbyCommand::CreateCharacter { slot, name } => {
            character.send(CharacterServerPacket::CreateCharacter { slot: slot as u8, name });
        }
        LobbyCommand::DeleteCharacter(id) => {
            character.send(CharacterServerPacket::DeleteCharacter(id));
        }
        LobbyCommand::SwitchCharacterSlot {
            origin_slot,
            destination_slot,
        } => {
            character.send(CharacterServerPacket::SwitchCharacterSlot {
                origin: origin_slot as u16,
                destination: destination_slot as u16,
            });
        }
        // Connection lifecycle
        LobbyCommand::DisconnectFromLogin => login.disconnect(),
        LobbyCommand::DisconnectFromCharacter => character.disconnect(),
        // Login and SelectServer are handled inline by the lobby system.
        LobbyCommand::Login { .. } | LobbyCommand::SelectServer { .. } => {}
    }
}
