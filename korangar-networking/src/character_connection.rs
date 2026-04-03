use std::net::{IpAddr, SocketAddr};

use ragnarok_bytes::encoding::UTF_8;
use ragnarok_bytes::ByteWriter;
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::*;
use tokio::sync::mpsc::UnboundedSender;

use crate::event::{CharacterServerDisconnectedEvent, NetworkEvent};
use crate::packets::CharacterServerPacket;
use crate::server::{ServerConnectCommand, ServerConnection};
use crate::{LoginServerLoginData, SupportedPacketVersion};

/// Trait for character server connection operations.
/// The sim layer uses this trait; tests provide a mock implementation.
pub trait CharacterConnectionSender {
    fn connect(
        &mut self,
        version: SupportedPacketVersion,
        login_data: LoginServerLoginData,
        server: CharacterServerInformation,
    );
    fn disconnect(&mut self);
    fn send(&mut self, packet: CharacterServerPacket);
}

/// Real character server connection backed by the networking thread.
pub struct CharacterConnection<C> {
    command_sender: UnboundedSender<ServerConnectCommand>,
    connection: ServerConnection,
    packet_callback: C,
}

impl<C> CharacterConnection<C> {
    pub(crate) fn new(command_sender: UnboundedSender<ServerConnectCommand>, packet_callback: C) -> Self {
        Self {
            command_sender,
            connection: ServerConnection::Disconnected,
            packet_callback,
        }
    }

    pub fn get_events(&mut self, buffer: &mut Vec<NetworkEvent>) {
        self.connection
            .drain_events::<CharacterServerDisconnectedEvent>(buffer);
    }
}

impl<C: PacketCallback> CharacterConnectionSender for CharacterConnection<C> {
    fn connect(
        &mut self,
        version: SupportedPacketVersion,
        login_data: LoginServerLoginData,
        server: CharacterServerInformation,
    ) {
        if !matches!(self.connection, ServerConnection::Disconnected) {
            return;
        }

        let (action_sender, action_receiver) = tokio::sync::mpsc::unbounded_channel();
        let (event_sender, event_receiver) = tokio::sync::mpsc::unbounded_channel();

        let address = SocketAddr::new(IpAddr::V4(server.server_ip.into()), server.server_port);

        self.command_sender
            .send(ServerConnectCommand::Character {
                address,
                action_receiver,
                event_sender,
                packet_version: version,
            })
            .expect("network thread dropped");

        let login_packet = CharacterServerLoginPacket::new(
            login_data.account_id,
            login_data.login_id1,
            login_data.login_id2,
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

    fn send(&mut self, packet: CharacterServerPacket) {
        if let ServerConnection::Connected { action_sender, .. } = &self.connection {
            let bytes = packet.serialize(&self.packet_callback);
            let _ = action_sender.send(bytes);
        }
    }
}
