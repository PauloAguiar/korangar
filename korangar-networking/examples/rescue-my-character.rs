use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

use clap::Parser;
use korangar_debug::logging::Colorize;
use korangar_networking::{
    CharacterConnectionSender, CharacterServerPacket, DisconnectReason, LoginConnectionSender, MapConnectionSender, MapServerPacket,
    NetworkEvent, SupportedPacketVersion,
};
use ragnarok_packets::TilePosition;

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Arguments {
    /// Username of the account with the character to rescue.
    #[arg(short, long)]
    username: String,

    /// Password of the account with the character to rescue.
    #[arg(short, long)]
    password: String,

    /// Name of the character to rescue.
    #[arg(short, long)]
    character: String,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    const PACKET_VERSION: SupportedPacketVersion = SupportedPacketVersion::_20220406;
    const SERVER_ADDR: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(49, 12, 109, 207)), 6900);
    const SAFE_MAP: &str = "geffen";
    const SAFE_POSITION: TilePosition = TilePosition { x: 119, y: 59 };

    let arguments = Arguments::parse();

    // Create the three typed connections.
    let (mut login, mut character, mut map) =
        korangar_networking::spawn_connections(ragnarok_packets::handler::NoPacketCallback);

    // Persistent data.
    let mut saved_login_data = None;

    // Kick off the login flow by connecting to the login server.
    login.connect(
        PACKET_VERSION,
        SERVER_ADDR.ip().to_string(),
        SERVER_ADDR.port(),
        arguments.username,
        arguments.password,
    );

    loop {
        let mut events = Vec::new();
        login.get_events(&mut events);
        character.get_events(&mut events);
        map.get_events(&mut events);

        for event in events {
            match event {
                NetworkEvent::LoginServerConnected {
                    character_servers,
                    login_data,
                } => {
                    println!("[{}] Successfully connected to login server", "Setup".green());

                    login.disconnect();
                    character.connect(PACKET_VERSION, login_data, character_servers[0].clone());

                    saved_login_data = Some(login_data);
                }
                NetworkEvent::LoginServerConnectionFailed { message, .. } => {
                    println!("[{}] Failed to connect to login server: {}", "Error".red(), message);
                    return ExitCode::FAILURE;
                }
                NetworkEvent::LoginServerDisconnected {
                    reason: DisconnectReason::ConnectionError,
                } => {
                    println!("[{}] Login server connection error", "Error".red());
                    return ExitCode::FAILURE;
                }
                NetworkEvent::CharacterServerConnected { .. } => {
                    println!("[{}] Successfully connected to character server", "Setup".green());

                    character.send(CharacterServerPacket::RequestCharacterList);
                }
                NetworkEvent::CharacterServerConnectionFailed { message, .. } => {
                    println!("[{}] Failed to connect to character server: {}", "Error".red(), message);
                    return ExitCode::FAILURE;
                }
                NetworkEvent::CharacterServerDisconnected {
                    reason: DisconnectReason::ConnectionError,
                } => {
                    println!("[{}] Character server connection error", "Error".red());
                    return ExitCode::FAILURE;
                }
                NetworkEvent::CharacterSelectionFailed { message, .. } => {
                    println!("[{}] Failed to select character: {}", "Error".red(), message);
                    return ExitCode::FAILURE;
                }
                NetworkEvent::MapServerDisconnected {
                    reason: DisconnectReason::ConnectionError,
                } => {
                    println!("[{}] Map server connection error", "Error".red());
                    return ExitCode::FAILURE;
                }
                NetworkEvent::CharacterList { characters } => {
                    let Some(character_info) = characters.iter().find(|c| c.name == arguments.character) else {
                        println!(
                            "[{}] Character with name \"{}\" not found for this user",
                            "Error".red(),
                            arguments.character.magenta()
                        );
                        return ExitCode::FAILURE;
                    };

                    println!(
                        "[{}] Using character in slot: {}",
                        "Setup".green(),
                        character_info.character_number.green()
                    );

                    character.send(CharacterServerPacket::SelectCharacter(character_info.character_number as u8));
                }
                NetworkEvent::CharacterSelected { login_data, .. } => {
                    let login_login_data = saved_login_data.as_ref().unwrap();

                    character.disconnect();
                    map.connect(PACKET_VERSION, *login_login_data, login_data);

                    map.send(MapServerPacket::MapLoaded);
                    map.send(MapServerPacket::WarpToMap {
                        map_name: SAFE_MAP.to_owned(),
                        position: SAFE_POSITION,
                    });
                }
                NetworkEvent::ChangeMap { .. } => {
                    println!("[{}] Successfully rescued character", "Success".green());
                    return ExitCode::SUCCESS;
                }
                _ => {}
            }
        }

        // After processing events, sleep for a bit.
        sleep(Duration::from_millis(200));
    }
}
