use korangar_networking::NetworkEvent;

use crate::network_command::NetworkSender;
use crate::notification::SimulationNotification;
use crate::orchestrator::{LobbyState, SavedConnection};
use crate::shared_state::SharedLobbyState;

/// Process lobby network events. Updates lobby_state and lobby_shared in place.
/// Returns `true` if the orchestrator should transition to map mode.
pub(crate) fn process_lobby_events(
    lobby_state: &mut LobbyState,
    network_events: Vec<NetworkEvent>,
    net: &mut impl NetworkSender,
    lobby_shared: &mut SharedLobbyState,
    saved_connection: &Option<SavedConnection>,
) -> bool {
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
                lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
            }
            NetworkEvent::LoginServerConnectionFailed { message, .. } => {
                *lobby_state = LobbyState::Disconnected;
                lobby_shared.notifications.push(SimulationNotification::ShowError {
                    message: message.to_owned(),
                });
            }
            NetworkEvent::LoginServerDisconnected { reason } => {
                if reason != korangar_networking::DisconnectReason::ClosedByClient {
                    *lobby_state = LobbyState::Disconnected;
                    lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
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
                // The sim thread requests the character list itself.
                // Don't emit LobbyStateChanged yet -- wait for CharacterList
                // to arrive so the UI opens with characters already populated
                // (avoids a visible flicker of an empty selection screen).
                net.send(crate::network_command::NetworkCommand::RequestCharacterList);
            }
            NetworkEvent::CharacterServerConnectionFailed { message, .. } => {
                *lobby_state = LobbyState::Disconnected;
                lobby_shared.notifications.push(SimulationNotification::ShowError {
                    message: message.to_owned(),
                });
            }
            NetworkEvent::CharacterServerDisconnected { reason } => {
                *lobby_state = LobbyState::Disconnected;
                if reason == korangar_networking::DisconnectReason::ClosedByClient {
                    // Intentional disconnect (user clicked Back on char screen).
                    // Disconnect from login server too and show login screen.
                    net.send(crate::network_command::NetworkCommand::DisconnectFromLoginServer);
                    lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
                } else {
                    lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
                }
            }
            NetworkEvent::AccountId { .. } => {
                // Ignored.
            }
            NetworkEvent::CharacterList { characters } => {
                if let LobbyState::CharacterServer { characters: chars, .. } = lobby_state {
                    *chars = characters;
                }
                lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
            }
            NetworkEvent::CharacterCreated { character_information } => {
                if let LobbyState::CharacterServer { characters, .. } = lobby_state {
                    characters.push(character_information);
                }
                lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
            }
            NetworkEvent::CharacterCreationFailed { message, .. } => {
                lobby_shared.notifications.push(SimulationNotification::ShowError {
                    message: message.to_owned(),
                });
            }
            NetworkEvent::CharacterSelectionFailed { message, .. } => {
                lobby_shared.notifications.push(SimulationNotification::ShowError {
                    message: message.to_owned(),
                });
            }
            NetworkEvent::CharacterDeleted => {
                // TODO: Track which character is being deleted in LobbyState
                // and remove it here. For now just notify the UI.
                lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
            }
            NetworkEvent::CharacterDeletionFailed { message, .. } => {
                lobby_shared.notifications.push(SimulationNotification::ShowError {
                    message: message.to_owned(),
                });
            }
            NetworkEvent::CharacterSlotSwitched => {
                lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
            }
            NetworkEvent::CharacterSlotSwitchFailed => {
                lobby_shared.notifications.push(SimulationNotification::LobbyStateChanged);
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
                    net.send(crate::network_command::NetworkCommand::DisconnectFromCharacterServer);
                    net.send(crate::network_command::NetworkCommand::ConnectToMapServer {
                        packet_version: korangar_networking::SupportedPacketVersion::_20220406,
                        login_server_login_data: login_server_data,
                        character_server_login_data: char_login_data,
                    });
                    net.send(crate::network_command::NetworkCommand::RequestClientTick);

                    if let Some(char_info) = characters.iter().find(|c| c.character_id == char_login_data.character_id).cloned() {
                        lobby_shared.notifications.push(SimulationNotification::ChangeToMap {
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

    transition_to_map
}
