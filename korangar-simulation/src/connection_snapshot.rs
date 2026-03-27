use std::sync::Arc;

use ragnarok_packets::{CharacterId, CharacterInformation, CharacterServerInformation};

/// The phase of the connection state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionPhase {
    /// No active connection.
    Disconnected,
    /// Connecting to the login server.
    ConnectingLogin,
    /// Login succeeded, selecting a server.
    SelectingServer,
    /// Connecting to the character server.
    ConnectingCharacter,
    /// Connected to character server, selecting/managing characters.
    CharacterSelection,
    /// Character selected, connecting to the map server.
    EnteringMap,
}

/// Snapshot of the connection state machine. Produced during the login,
/// server selection, and character selection phases.
///
/// This is intentionally simple -- no entities, no interpolation, no
/// fixed-tick updates. Just phase + data needed by UI windows.
pub struct ConnectionSnapshot {
    /// Current phase of the connection flow.
    pub phase: ConnectionPhase,

    /// Available character servers (populated after login).
    pub character_servers: Arc<Vec<CharacterServerInformation>>,

    /// Character slots on the selected server (populated after connecting to
    /// character server).
    pub character_slots: Arc<Vec<Option<CharacterInformation>>>,

    /// Character currently being deleted (server doesn't echo this back).
    pub currently_deleting: Option<CharacterId>,

    /// Slot of the character currently being moved.
    pub switch_request: Option<usize>,
}
