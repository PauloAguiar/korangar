use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use ragnarok_bytes::encoding::UTF_8;
use ragnarok_bytes::ByteWriter;
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::*;
use tokio::sync::mpsc::UnboundedSender;

use crate::event::{MapServerDisconnectedEvent, NetworkEvent};
use crate::packets::MapServerPacket;
use crate::server::{ServerConnectCommand, ServerConnection};
use crate::{CharacterServerLoginData, LoginServerLoginData, SupportedPacketVersion, TimeSynchronization};

/// Trait for map server connection operations.
/// The sim layer uses this trait; tests provide a mock implementation.
pub trait MapConnectionSender {
    fn connect(
        &mut self,
        version: SupportedPacketVersion,
        login_data: LoginServerLoginData,
        char_login_data: CharacterServerLoginData,
    );
    fn disconnect(&mut self);
    fn send(&mut self, packet: MapServerPacket);
}

/// Real map server connection backed by the networking thread.
pub struct MapConnection<C> {
    command_sender: UnboundedSender<ServerConnectCommand>,
    connection: ServerConnection,
    packet_callback: C,
    #[allow(dead_code)]
    time_synchronization: Arc<Mutex<TimeSynchronization>>,
}

impl<C> MapConnection<C> {
    pub(crate) fn new(
        command_sender: UnboundedSender<ServerConnectCommand>,
        packet_callback: C,
        time_synchronization: Arc<Mutex<TimeSynchronization>>,
    ) -> Self {
        Self {
            command_sender,
            connection: ServerConnection::Disconnected,
            packet_callback,
            time_synchronization,
        }
    }

    pub fn get_events(&mut self, buffer: &mut Vec<NetworkEvent>) {
        self.connection
            .drain_events::<MapServerDisconnectedEvent>(buffer);
    }
}

impl<C: PacketCallback> MapConnectionSender for MapConnection<C> {
    fn connect(
        &mut self,
        version: SupportedPacketVersion,
        login_data: LoginServerLoginData,
        char_login_data: CharacterServerLoginData,
    ) {
        if !matches!(self.connection, ServerConnection::Disconnected) {
            return;
        }

        let (action_sender, action_receiver) = tokio::sync::mpsc::unbounded_channel();
        let (event_sender, event_receiver) = tokio::sync::mpsc::unbounded_channel();

        let address = SocketAddr::new(char_login_data.server_ip, char_login_data.server_port);

        self.command_sender
            .send(ServerConnectCommand::Map {
                address,
                action_receiver,
                event_sender,
                packet_version: version,
            })
            .expect("network thread dropped");

        let login_packet = MapServerLoginPacket::new(
            login_data.account_id,
            char_login_data.character_id,
            login_data.login_id1,
            ClientTick(100),
            login_data.sex,
        );
        self.packet_callback.outgoing_packet(&login_packet);

        let mut byte_writer = ByteWriter::with_encoding(UTF_8);
        login_packet.packet_to_bytes(&mut byte_writer).unwrap();
        action_sender
            .send(byte_writer.into_inner())
            .expect("action receiver instantly dropped");

        self.connection = ServerConnection::Connected {
            action_sender,
            event_receiver,
            packet_version: version,
        };
    }

    fn disconnect(&mut self) {
        self.connection = ServerConnection::ClosingManually;
    }

    fn send(&mut self, packet: MapServerPacket) {
        if let ServerConnection::Connected { action_sender, .. } = &self.connection {
            let bytes = packet.serialize(&self.packet_callback);
            let _ = action_sender.send(bytes);
        }
    }
}
