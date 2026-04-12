use korangar_networking::{
    CharacterConnectionSender, CharacterServerPacket, LoginConnectionSender, MapConnectionSender, MapServerPacket, NetworkEvent,
};

use crate::orchestrator::{LobbyState, SavedConnection};
use crate::shared_state::{MapTransitionData, SharedLobbyState};

/// Result of processing lobby events.
pub(crate) enum LobbyResult {
    Continue,
    TransitionToMap,
}

/// Process lobby network events. Updates lobby_state and lobby_shared in place.
pub(crate) fn process_lobby_events(
    lobby_state: &mut LobbyState,
    network_events: Vec<NetworkEvent>,
    login: &mut impl LoginConnectionSender,
    character: &mut impl CharacterConnectionSender,
    map: &mut impl MapConnectionSender,
    lobby_shared: &mut SharedLobbyState,
    saved_connection: &Option<SavedConnection>,
) -> LobbyResult {
    let mut transition_to_map = false;

    for event in network_events {
        match event {
            NetworkEvent::LoginServerConnected {
                login_data,
                character_servers,
            } => {
                *lobby_state = LobbyState::LoginServer {
                    login_data,
                    character_servers,
                };
                lobby_shared.lobby.replace(lobby_state.clone());
            }
            NetworkEvent::LoginServerConnectionFailed { message, .. } => {
                *lobby_state = LobbyState::Disconnected;
                lobby_shared.errors.push(message.to_owned());
                lobby_shared.connection_info.login_server = None;
                login.disconnect();
            }
            NetworkEvent::LoginServerDisconnected { reason } => {
                lobby_shared.connection_info.login_server = None;
                if reason != korangar_networking::DisconnectReason::ClosedByClient {
                    *lobby_state = LobbyState::Disconnected;
                    lobby_shared.lobby.replace(lobby_state.clone());
                }
            }
            NetworkEvent::CharacterServerConnected { normal_slot_count } => {
                // Get login_data from either LoginServer state (normal flow)
                // or saved_connection (reconnect after game logout).
                let login_data = match std::mem::replace(lobby_state, LobbyState::Disconnected) {
                    LobbyState::LoginServer { login_data, .. } => login_data,
                    other => {
                        *lobby_state = other;
                        // Reconnect after logout: use saved credentials.
                        if let Some(conn) = saved_connection {
                            conn.login_data
                        } else {
                            continue;
                        }
                    }
                };
                *lobby_state = LobbyState::CharacterServer {
                    login_data,
                    characters: Vec::new(),
                    normal_slot_count: normal_slot_count as usize,
                };
                // Don't bump generation yet -- wait for CharacterList to arrive
                // so the UI opens with characters already populated (avoids flicker).
                character.send(CharacterServerPacket::RequestCharacterList);
            }
            NetworkEvent::CharacterServerConnectionFailed { message, .. } => {
                *lobby_state = LobbyState::Disconnected;
                lobby_shared.errors.push(message.to_owned());
                lobby_shared.connection_info.character_server = None;
            }
            NetworkEvent::CharacterServerDisconnected { reason } => {
                *lobby_state = LobbyState::Disconnected;
                lobby_shared.connection_info.character_server = None;
                if reason == korangar_networking::DisconnectReason::ClosedByClient {
                    login.disconnect();
                }
                lobby_shared.lobby.replace(lobby_state.clone());
            }
            NetworkEvent::AccountId { .. } => {
                // Ignored.
            }
            NetworkEvent::CharacterList { characters } => {
                if let LobbyState::CharacterServer { characters: chars, .. } = lobby_state {
                    *chars = characters;
                }
                lobby_shared.lobby.replace(lobby_state.clone());
            }
            NetworkEvent::CharacterCreated { character_information } => {
                if let LobbyState::CharacterServer { characters, .. } = lobby_state {
                    characters.push(character_information);
                }
                lobby_shared.lobby.replace(lobby_state.clone());
            }
            NetworkEvent::CharacterCreationFailed { message, .. } => {
                lobby_shared.errors.push(message.to_owned());
            }
            NetworkEvent::CharacterSelectionFailed { message, .. } => {
                lobby_shared.errors.push(message.to_owned());
            }
            NetworkEvent::CharacterDeleted => {
                // TODO: Track which character is being deleted in LobbyState
                // and remove it here. For now just signal the UI.
                lobby_shared.lobby.replace(lobby_state.clone());
            }
            NetworkEvent::CharacterDeletionFailed { message, .. } => {
                lobby_shared.errors.push(message.to_owned());
            }
            NetworkEvent::CharacterSlotSwitched => {
                lobby_shared.lobby.replace(lobby_state.clone());
            }
            NetworkEvent::CharacterSlotSwitchFailed => {
                lobby_shared.lobby.replace(lobby_state.clone());
            }
            NetworkEvent::CharacterSelected {
                login_data: char_login_data,
            } => {
                if let LobbyState::CharacterServer {
                    login_data: login_server_data,
                    characters,
                    ..
                } = lobby_state
                {
                    let login_server_data = *login_server_data;
                    character.disconnect();
                    lobby_shared.connection_info.character_server = None;
                    lobby_shared.connection_info.map_server = Some(crate::shared_state::ServerConnectionInfo {
                        remote_address: format!("{}:{}", char_login_data.server_ip, char_login_data.server_port),
                        local_port: None,
                        state: crate::shared_state::ConnectionState::Connected,
                        packet_version: None,
                    });
                    map.connect(
                        korangar_networking::SupportedPacketVersion::_20220406,
                        login_server_data,
                        char_login_data,
                    );
                    map.send(MapServerPacket::RequestClientTick);

                    if let Some(char_info) = characters.iter().find(|c| c.character_id == char_login_data.character_id).cloned() {
                        lobby_shared.map_transition = Some(MapTransitionData {
                            login_data: char_login_data,
                            character_information: char_info,
                            login_server_login_data: login_server_data,
                        });
                    }

                    transition_to_map = true;
                }
            }
            // Timer sync.
            NetworkEvent::UpdateClientTick { .. } => {}
            // Anything else in lobby is unexpected -- ignore.
            _other => {}
        }
    }

    if transition_to_map {
        LobbyResult::TransitionToMap
    } else {
        LobbyResult::Continue
    }
}
