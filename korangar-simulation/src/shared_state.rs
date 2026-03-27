use std::sync::{Arc, RwLock};

use korangar_networking::{InventoryItem, MessageColor, NetworkEvent, NoMetadata};
use ragnarok_packets::{EntityId, Friend};

use crate::notification::SimulationNotification;
use crate::sim_thread::SimEntityOutput;

/// A chat message with text and color.
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub text: String,
    pub color: MessageColor,
}

/// Shared gameplay state. The sim thread writes, the main/UI thread reads.
pub struct SharedGameState {
    // ── Simulation output ──────────────────────────────────
    pub entity_states: Vec<SimEntityOutput>,
    pub ready: bool,
    pub tick: u32,
    pub buffered_target: Option<EntityId>,

    // ── Queues (drained by main thread each frame) ─────────
    pub forwarded_events: Vec<NetworkEvent>,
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

/// Thread-safe handle to shared game state.
pub type SharedGameStateHandle = Arc<RwLock<SharedGameState>>;

pub fn new_shared_game_state() -> SharedGameStateHandle {
    Arc::new(RwLock::new(SharedGameState::default()))
}
