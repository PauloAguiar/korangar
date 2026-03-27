/// Events sent from the simulation thread to the main thread.
///
/// These carry data that the main thread needs to create or update
/// rendering objects, or to perform UI actions. The sim thread processes
/// network events, updates its own state, and emits notifications for
/// things the main thread needs to react to.
///
/// Note: Entity lifecycle events (create, remove, details, health, etc.)
/// are no longer sent as notifications. All entity data is now carried in
/// SimEntityState, which the main thread reads each frame.
#[derive(Debug)]
pub enum SimulationNotification {
    // ── State transitions ────────────────────────────────────
    /// The lobby state changed. The main thread reads lobby_state() and
    /// shows the appropriate window (login, server selection, character
    /// selection). This fires identically whether coming from initial
    /// login or from game logout -- the states are the same.
    LobbyStateChanged,

    /// Transitioning from lobby to map. Main thread creates the player
    /// entity, loads animations, opens game UI.
    ChangeToMap {
        login_data: korangar_networking::CharacterServerLoginData,
        character_information: ragnarok_packets::CharacterInformation,
        login_server_login_data: korangar_networking::LoginServerLoginData,
    },

    /// Transitioning from map to lobby. Main thread clears rendering
    /// state (map, particles, effects, audio). The LobbyStateChanged
    /// notification that follows will open the appropriate lobby window.
    ChangeToLobby,

    // ── Generic ─────────────────────────────────────────────
    /// Show an error message to the user.
    ShowError { message: String },
}
