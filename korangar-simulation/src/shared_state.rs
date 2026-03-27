use std::sync::{Arc, RwLock};

use korangar_networking::{InventoryItem, MessageColor, NetworkEvent, NoMetadata};
use ragnarok_packets::{EntityId, Friend};

use crate::entity_state::SimEntityState;
use crate::notification::SimulationNotification;
use crate::orchestrator::LobbyState;

/// A chat message with text and color.
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub text: String,
    pub color: MessageColor,
}

// ── Lobby shared state ─────────────────────────────────────

/// Shared lobby state. Written by the sim thread in Lobby mode,
/// read by the main thread to render login/character UI.
pub struct SharedLobbyState {
    /// Current lobby phase and its data (server list, character list).
    pub lobby: LobbyState,
    /// Notifications for UI actions (open windows, show errors).
    /// Drained by the main thread each frame.
    pub notifications: Vec<SimulationNotification>,
}

impl Default for SharedLobbyState {
    fn default() -> Self {
        Self {
            lobby: LobbyState::Disconnected,
            notifications: Vec::new(),
        }
    }
}

pub type SharedLobbyStateHandle = Arc<RwLock<SharedLobbyState>>;

pub fn new_shared_lobby_state() -> SharedLobbyStateHandle {
    Arc::new(RwLock::new(SharedLobbyState::default()))
}

// ── Game (map) shared state ────────────────────────────────

/// Shared game state. Written by the sim thread in Map mode,
/// read by the main thread to render the game world and UI.
pub struct SharedGameState {
    // ── Simulation output ──────────────────────────────────
    pub entity_states: Vec<SimEntityState>,
    pub ready: bool,
    pub tick: u32,
    pub buffered_target: Option<EntityId>,

    // ── Queues (drained by main thread each frame) ─────────
    /// Network events not consumed by the sim (UI state events).
    pub forwarded_events: Vec<NetworkEvent>,
    /// Notifications for entity lifecycle and UI actions.
    pub notifications: Vec<SimulationNotification>,

    // ── Connection state ────────────────────────────────────
    pub is_map_server_connected: bool,

    // ── Player state ───────────────────────────────────────
    pub inventory: Vec<InventoryItem<NoMetadata>>,
    pub friend_list: Vec<Friend>,
    pub chat_messages: Vec<ChatMessage>,
}

impl Default for SharedGameState {
    fn default() -> Self {
        Self {
            entity_states: Vec::new(),
            ready: false,
            tick: 0,
            buffered_target: None,
            forwarded_events: Vec::new(),
            notifications: Vec::new(),
            is_map_server_connected: false,
            inventory: Vec::new(),
            friend_list: Vec::new(),
            chat_messages: Vec::new(),
        }
    }
}

pub type SharedGameStateHandle = Arc<RwLock<SharedGameState>>;

pub fn new_shared_game_state() -> SharedGameStateHandle {
    Arc::new(RwLock::new(SharedGameState::default()))
}
