#![cfg_attr(feature = "interface", feature(impl_trait_in_assoc_type))]
#![cfg_attr(feature = "interface", feature(negative_impls))]

mod character_connection;
mod entity;
mod event;
mod hotkey;
mod items;
mod login_connection;
mod map_connection;
mod message;
mod packet_versions;
pub mod packets;
mod server;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use event::NetworkEventList;
use ragnarok_bytes::encoding::UTF_8;
use ragnarok_bytes::{ByteReader, ByteWriter, FromBytes};
use ragnarok_packets::handler::{DuplicateHandlerError, HandlerResult, PacketCallback, PacketHandler};
use ragnarok_packets::*;
use server::ServerConnectCommand;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

pub use self::character_connection::{CharacterConnection, CharacterConnectionSender};
pub use self::entity::EntityData;
pub use self::event::{DisconnectReason, NetworkEvent};
pub use self::hotkey::HotkeyState;
pub use self::items::{InventoryItem, InventoryItemDetails, ItemQuantity, NoMetadata, SellItem, ShopItem};
pub use self::login_connection::{LoginConnection, LoginConnectionSender};
pub use self::map_connection::{MapConnection, MapConnectionSender};
pub use self::message::MessageColor;
pub use self::packet_versions::SupportedPacketVersion;
pub use self::packets::{CharacterServerPacket, MapServerPacket};
pub use self::server::{
    CharacterServerLoginData, LoginServerLoginData, NotConnectedError, UnifiedCharacterSelectionFailedReason, UnifiedLoginFailedReason,
};
use crate::server::NetworkTaskError;

/// Simple time synchronization using the Cristian's algorithm.
struct TimeSynchronization {
    request_send: Instant,
    request_received: Instant,
    client_tick: f64,
}

impl TimeSynchronization {
    pub fn new() -> Self {
        let now = Instant::now();
        Self {
            request_send: now,
            request_received: now,
            client_tick: 100.0,
        }
    }

    /// Returns the client tick that must be used when sending the time
    /// synchronization request immediately after calling this function.
    fn request_client_tick(&mut self) -> u32 {
        let request_send = Instant::now();
        let elapsed = request_send.duration_since(self.request_received).as_secs_f64();
        (self.client_tick + (elapsed * 1000.0)) as u32
    }

    /// Returns the estimated client tick using the Cristian's algorithm.
    fn estimated_client_tick(&mut self, server_tick: u32, request_received: Instant) -> u32 {
        self.request_received = request_received;
        let round_trip_time = self.request_received.duration_since(self.request_send).as_secs_f64();
        let tick_adjustment = (round_trip_time / 2.0) * 1000.0;
        self.client_tick = f64::from(server_tick) + tick_adjustment;
        self.client_tick as u32
    }
}

// ── Internal networking thread infrastructure ───────────────────────────

fn spawn_networking_thread<Callback>(
    packet_callback: Callback,
) -> (UnboundedSender<ServerConnectCommand>, Arc<Mutex<TimeSynchronization>>)
where
    Callback: PacketCallback + Send + 'static,
{
    let (command_sender, mut command_receiver) = tokio::sync::mpsc::unbounded_channel::<ServerConnectCommand>();
    let time_synchronization = Arc::new(Mutex::new(TimeSynchronization::new()));
    let thread_time_synchronization = Arc::clone(&time_synchronization);

    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

        let _guard = runtime.enter();
        let local_set = tokio::task::LocalSet::new();

        let mut login_server_task_handle: Option<JoinHandle<Result<(), NetworkTaskError>>> = None;
        let mut character_server_task_handle: Option<JoinHandle<Result<(), NetworkTaskError>>> = None;
        let mut map_server_task_handle: Option<JoinHandle<Result<(), NetworkTaskError>>> = None;

        local_set.block_on(&runtime, async {
            while let Some(command) = command_receiver.recv().await {
                match command {
                    ServerConnectCommand::Login {
                        address,
                        action_receiver,
                        event_sender,
                        packet_version,
                    } => {
                        if let Some(handle) = login_server_task_handle.take() {
                            let _ = handle.await.unwrap();
                        }

                        let packet_handler = create_login_server_packet_handler(packet_callback.clone(), packet_version).unwrap();
                        let handle = local_set.spawn_local(handle_server_connection(
                            address,
                            action_receiver,
                            event_sender,
                            packet_handler,
                            |_| LoginServerKeepalivePacket::new(),
                            Duration::from_secs(58),
                            false,
                            thread_time_synchronization.clone(),
                        ));

                        login_server_task_handle = Some(handle);
                    }
                    ServerConnectCommand::Character {
                        address,
                        action_receiver,
                        event_sender,
                        packet_version,
                    } => {
                        if let Some(handle) = character_server_task_handle.take() {
                            let _ = handle.await.unwrap();
                        }

                        let packet_handler =
                            create_character_server_packet_handler(packet_callback.clone(), packet_version).unwrap();
                        let handle = local_set.spawn_local(handle_server_connection(
                            address,
                            action_receiver,
                            event_sender,
                            packet_handler,
                            |_| CharacterServerKeepalivePacket::new(),
                            Duration::from_secs(10),
                            true,
                            thread_time_synchronization.clone(),
                        ));

                        character_server_task_handle = Some(handle);
                    }
                    ServerConnectCommand::Map {
                        address,
                        action_receiver,
                        event_sender,
                        packet_version,
                    } => {
                        if let Some(handle) = map_server_task_handle.take() {
                            let _ = handle.await.unwrap();
                        }

                        let packet_handler = create_map_server_packet_handler(packet_callback.clone(), packet_version).unwrap();
                        let handle = local_set.spawn_local(handle_server_connection(
                            address,
                            action_receiver,
                            event_sender,
                            packet_handler,
                            |time_synchronization| match time_synchronization.lock() {
                                Ok(mut time_synchronization) => {
                                    let client_tick = time_synchronization.request_client_tick();
                                    RequestServerTickPacket::new(ClientTick(client_tick))
                                }
                                Err(_) => RequestServerTickPacket::new(ClientTick(100)),
                            },
                            Duration::from_secs(10),
                            false,
                            thread_time_synchronization.clone(),
                        ));

                        map_server_task_handle = Some(handle);
                    }
                }
            }
        });
    });

    (command_sender, time_synchronization)
}

#[allow(clippy::too_many_arguments)]
async fn handle_server_connection<Callback, PingPacket>(
    address: impl tokio::net::ToSocketAddrs,
    mut action_receiver: UnboundedReceiver<Vec<u8>>,
    event_sender: UnboundedSender<NetworkEvent>,
    mut packet_handler: PacketHandler<NetworkEventList, Callback>,
    ping_factory: impl Fn(&Mutex<TimeSynchronization>) -> PingPacket,
    ping_frequency: Duration,
    // After logging in to the character server, it sends the account id without any packet.
    // Since our packet handler has no way of working with this, we need to add some special
    // logic.
    mut read_account_id: bool,
    time_synchronization: Arc<Mutex<TimeSynchronization>>,
) -> Result<(), NetworkTaskError>
where
    PingPacket: Packet + ClientPacket,
    Callback: PacketCallback,
{
    let mut stream = TcpStream::connect(address).await.map_err(|_| NetworkTaskError::FailedToConnect)?;
    let mut interval = tokio::time::interval(ping_frequency);
    let mut buffer = [0u8; 8192];
    let mut cut_off_buffer_base = 0;
    let mut events = Vec::new();
    let mut byte_writer = ByteWriter::with_encoding(UTF_8);

    loop {
        tokio::select! {
            // Send a packet to the server.
            action = action_receiver.recv() => {
                let Some(action) = action else {
                    // Channel was closed by the main thread.
                    break Ok(());
                };

                stream.write_all(&action).await.map_err(|_| NetworkTaskError::ConnectionClosed)?;
            }
            // Receive some packets from the server.
            received_bytes = stream.read(&mut buffer[cut_off_buffer_base..]) => {
                let Ok(received_bytes) = received_bytes else {
                    // Channel was closed by the main thread.
                    break Err(NetworkTaskError::ConnectionClosed);
                };

                if received_bytes == 0 {
                    // Receiving Ok(0) means the stream was closed by the server, most
                    // likely because the client sent an incorrect packet.
                    break Err(NetworkTaskError::ConnectionClosed);
                }

                let data = &buffer[..cut_off_buffer_base + received_bytes];
                let mut byte_reader = ByteReader::without_metadata(data);
                byte_reader.set_encoding(UTF_8);

                if read_account_id {
                    let account_id = AccountId::from_bytes(&mut byte_reader).unwrap();
                    events.push(NetworkEvent::AccountId { account_id });
                    read_account_id = false;
                }

                let mut all_consumed = true;

                while !byte_reader.is_empty() {
                    match packet_handler.process_one(&mut byte_reader) {
                        HandlerResult::Ok(packet_events) => events.extend(packet_events.0.into_iter()),
                        HandlerResult::PacketCutOff => {
                            let packet_start = byte_reader.get_offset();
                            let packet_end = cut_off_buffer_base + received_bytes;

                            if packet_start == 0 {
                                cut_off_buffer_base = 0;
                            } else {
                                buffer.copy_within(packet_start..packet_end, 0);
                                cut_off_buffer_base = packet_end - packet_start;
                            }

                            all_consumed = false;
                            break;
                        },
                        HandlerResult::UnhandledPacket => {
                            cut_off_buffer_base = 0;
                            all_consumed = false;
                            break
                        },
                        HandlerResult::InternalError(..) => {
                            cut_off_buffer_base = 0;
                            all_consumed = false;
                            break
                        },
                    }
                }

                if all_consumed {
                    cut_off_buffer_base = 0;
                }

                for event in events.drain(..) {
                    if let NetworkEvent::UpdateClientTick {client_tick,received_at} = &event && let Ok(mut time_synchronization) = time_synchronization.lock() {
                        time_synchronization.estimated_client_tick(client_tick.0, *received_at);
                    }

                    event_sender.send(event).map_err(|_| NetworkTaskError::ConnectionClosed)?;
                }
            }
            // Send a keep-alive packet to the server.
            _ = interval.tick() => {
                ping_factory(&time_synchronization).packet_to_bytes(&mut byte_writer).unwrap();
                stream.write_all(byte_writer.as_slice()).await.map_err(|_| NetworkTaskError::ConnectionClosed)?;
                byte_writer.clear();
            }
        }
    }
}

fn create_login_server_packet_handler<Callback: PacketCallback>(
    packet_callback: Callback,
    packet_version: SupportedPacketVersion,
) -> Result<PacketHandler<NetworkEventList, Callback>, DuplicateHandlerError> {
    let mut packet_handler = PacketHandler::<NetworkEventList, Callback>::with_callback(packet_callback);

    match packet_version {
        SupportedPacketVersion::_20220406 => packet_versions::version_20220406::register_login_server_packets(&mut packet_handler)?,
    }

    Ok(packet_handler)
}

fn create_character_server_packet_handler<Callback: PacketCallback>(
    packet_callback: Callback,
    packet_version: SupportedPacketVersion,
) -> Result<PacketHandler<NetworkEventList, Callback>, DuplicateHandlerError> {
    let mut packet_handler = PacketHandler::<NetworkEventList, Callback>::with_callback(packet_callback);

    match packet_version {
        SupportedPacketVersion::_20220406 => packet_versions::version_20220406::register_character_server_packets(&mut packet_handler)?,
    }

    Ok(packet_handler)
}

fn create_map_server_packet_handler<Callback: PacketCallback>(
    packet_callback: Callback,
    packet_version: SupportedPacketVersion,
) -> Result<PacketHandler<NetworkEventList, Callback>, DuplicateHandlerError> {
    let mut packet_handler = PacketHandler::<NetworkEventList, Callback>::with_callback(packet_callback);

    match packet_version {
        SupportedPacketVersion::_20220406 => packet_versions::version_20220406::register_map_server_packets(&mut packet_handler)?,
    }

    Ok(packet_handler)
}

// ── Public API ──────────────────────────────────────────────────────────

/// Create three typed connection wrappers backed by a shared networking thread.
/// Each connection manages its own server lifecycle (connect/disconnect/send).
pub fn spawn_connections<Callback>(
    packet_callback: Callback,
) -> (
    LoginConnection<Callback>,
    CharacterConnection<Callback>,
    MapConnection<Callback>,
)
where
    Callback: PacketCallback + Send + Clone + 'static,
{
    let (command_sender, time_synchronization) = spawn_networking_thread(packet_callback.clone());

    let login = LoginConnection::new(command_sender.clone(), packet_callback.clone());
    let character = CharacterConnection::new(command_sender.clone(), packet_callback.clone());
    let map = MapConnection::new(command_sender, packet_callback, time_synchronization);

    (login, character, map)
}

#[cfg(test)]
mod packet_handlers {
    use ragnarok_packets::handler::NoPacketCallback;

    use crate::SupportedPacketVersion;

    #[test]
    fn login_server() {
        let result = super::create_login_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20220406);
        assert!(result.is_ok());
    }

    #[test]
    fn character_server() {
        let result = super::create_character_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20220406);
        assert!(result.is_ok());
    }

    #[test]
    fn map_server() {
        let result = super::create_map_server_packet_handler(NoPacketCallback, SupportedPacketVersion::_20220406);
        assert!(result.is_ok());
    }
}
