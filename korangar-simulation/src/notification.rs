use korangar_networking::EntityData;
use ragnarok_packets::{DisappearanceReason, EntityId};

/// Events sent from the simulation thread to the main thread.
///
/// These carry data that the main thread needs to create or update
/// rendering objects, or to perform UI actions. The sim thread processes
/// network events, updates its own state, and emits notifications for
/// things the main thread needs to react to.
#[derive(Debug)]
pub enum SimulationNotification {
    // ── Entity lifecycle ────────────────────────────────────
    /// A new entity appeared. Main thread creates rendering Entity.
    EntityCreated {
        entity_data: EntityData,
    },
    /// An entity was removed. Main thread handles fade/death animation.
    EntityRemoved {
        entity_id: EntityId,
        reason: DisappearanceReason,
    },
    /// Entity details (name) were set.
    EntityDetailsUpdated {
        entity_id: EntityId,
        name: String,
    },
    /// Entity stopped moving (server command).
    EntityStoodUp {
        entity_id: EntityId,
    },
    /// Entity health was updated.
    EntityHealthUpdated {
        entity_id: EntityId,
        health_points: usize,
        maximum_health_points: usize,
    },
    /// Entity picked up an item.
    EntityPickedUpItem {
        entity_id: EntityId,
        item_entity_id: EntityId,
    },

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
