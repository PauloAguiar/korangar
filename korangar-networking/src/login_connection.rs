use ragnarok_bytes::encoding::UTF_8;
use ragnarok_bytes::ByteWriter;
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::*;
use tokio::sync::mpsc::UnboundedSender;

use crate::event::{LoginServerDisconnectedEvent, NetworkEvent};
use crate::server::{ServerConnectCommand, ServerConnection};
use crate::SupportedPacketVersion;

/// Trait for login server connection operations.
/// The sim layer uses this trait; tests provide a mock implementation.
pub trait LoginConnectionSender {
    fn connect(
        &mut self,
        version: SupportedPacketVersion,
        address: String,
        port: u16,
        username: String,
        password: String,
    );
    fn disconnect(&mut self);
}

/// Real login server connection backed by the networking thread.
pub struct LoginConnection<C> {
    command_sender: UnboundedSender<ServerConnectCommand>,
    connection: ServerConnection,
    packet_callback: C,
}

impl<C> LoginConnection<C> {
    pub(crate) fn new(command_sender: UnboundedSender<ServerConnectCommand>, packet_callback: C) -> Self {
        Self {
            command_sender,
            connection: ServerConnection::Disconnected,
            packet_callback,
        }
    }

    pub fn get_events(&mut self, buffer: &mut Vec<NetworkEvent>) {
        self.connection.drain_events::<LoginServerDisconnectedEvent>(buffer);
    }
}

impl<C: PacketCallback> LoginConnectionSender for LoginConnection<C> {
    fn connect(
        &mut self,
        version: SupportedPacketVersion,
        address: String,
        port: u16,
        username: String,
        password: String,
    ) {
        if !matches!(self.connection, ServerConnection::Disconnected) {
            return;
        }

        let (action_sender, action_receiver) = tokio::sync::mpsc::unbounded_channel();
        let (event_sender, event_receiver) = tokio::sync::mpsc::unbounded_channel();

        let address_with_port = format!("{address}:{port}");
        self.command_sender
            .send(ServerConnectCommand::Login {
                address: address_with_port,
                action_receiver,
                event_sender,
                packet_version: version,
            })
            .expect("network thread dropped");

        let login_packet = LoginServerLoginPacket::new(username, password);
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
}
