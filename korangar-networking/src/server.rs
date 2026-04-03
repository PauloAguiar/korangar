use std::net::{IpAddr, SocketAddr};

use ragnarok_packets::{AccountId, CharacterId, Sex};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::SupportedPacketVersion;
use crate::event::{DisconnectReason, DisconnectedEvent, NetworkEvent};

#[derive(Debug, Clone, Copy)]
pub struct LoginServerLoginData {
    pub account_id: AccountId,
    pub login_id1: u32,
    pub login_id2: u32,
    pub sex: Sex,
}

#[derive(Debug, Clone, Copy)]
pub enum UnifiedLoginFailedReason {
    ServerClosed,
    AlreadyLoggedIn,
    AlreadyOnline,
    UnregisteredId,
    IncorrectPassword,
    IdExpired,
    RejectedFromServer,
    BlockedByGMTeam,
    GameOutdated,
    LoginProhibitedUntil,
    ServerFull,
    CompanyAccountLimitReached,
}

#[derive(Debug, Clone, Copy)]
pub enum UnifiedCharacterSelectionFailedReason {
    RejectedFromServer,
    MapServerUnavailable,
}

#[derive(Debug, Clone, Copy)]
pub struct CharacterServerLoginData {
    pub server_ip: IpAddr,
    pub server_port: u16,
    pub character_id: CharacterId,
}

pub(crate) enum ServerConnectCommand {
    Login {
        address: String,
        action_receiver: UnboundedReceiver<Vec<u8>>,
        event_sender: UnboundedSender<NetworkEvent>,
        packet_version: SupportedPacketVersion,
    },
    Character {
        address: SocketAddr,
        action_receiver: UnboundedReceiver<Vec<u8>>,
        event_sender: UnboundedSender<NetworkEvent>,
        packet_version: SupportedPacketVersion,
    },
    Map {
        address: SocketAddr,
        action_receiver: UnboundedReceiver<Vec<u8>>,
        event_sender: UnboundedSender<NetworkEvent>,
        packet_version: SupportedPacketVersion,
    },
}

#[derive(Debug)]
pub(crate) enum NetworkTaskError {
    FailedToConnect,
    ConnectionClosed,
}

#[derive(Debug)]
pub struct NotConnectedError;

pub(crate) enum ServerConnection {
    Connected {
        action_sender: UnboundedSender<Vec<u8>>,
        event_receiver: UnboundedReceiver<NetworkEvent>,
        packet_version: SupportedPacketVersion,
    },
    ClosingManually,
    Disconnected,
}

impl ServerConnection {
    pub fn take(&mut self) -> Self {
        std::mem::replace(self, ServerConnection::Disconnected)
    }

    /// Drain pending events from this connection into `buffer`.
    /// Handles disconnect transitions (ClosingManually → Disconnected).
    pub(crate) fn drain_events<E: DisconnectedEvent>(&mut self, buffer: &mut Vec<NetworkEvent>) {
        match self.take() {
            ServerConnection::Connected {
                action_sender,
                mut event_receiver,
                packet_version,
            } => loop {
                match event_receiver.try_recv() {
                    Ok(event) => buffer.push(event),
                    Err(TryRecvError::Empty) => {
                        *self = ServerConnection::Connected {
                            action_sender,
                            event_receiver,
                            packet_version,
                        };
                        break;
                    }
                    Err(..) => {
                        buffer.push(E::create_event(DisconnectReason::ConnectionError));
                        *self = ServerConnection::Disconnected;
                        break;
                    }
                }
            },
            ServerConnection::ClosingManually => {
                buffer.push(E::create_event(DisconnectReason::ClosedByClient));
                *self = ServerConnection::Disconnected;
            }
            _ => (),
        }
    }
}
