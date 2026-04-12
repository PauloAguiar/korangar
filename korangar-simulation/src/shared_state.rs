use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use korangar_networking::{HotkeyState, InventoryItem, MessageColor, NoMetadata, ShopItem};
use ragnarok_packets::{
    BuyShopItemsResult, ClientTick, EntityId, Friend, SellItemInformation, SellItemsResult, ShopId, SkillInformation, StatType,
    TilePosition,
};

use crate::entity_state::SimEntityState;
use crate::orchestrator::LobbyState;
use crate::sim_event::SimEvent;
use crate::tracked::Generational;

/// A chat message with text and color.
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub text: String,
    pub color: MessageColor,
}

/// Data needed by the main thread when transitioning from lobby to map.
#[derive(Debug, Clone)]
pub struct MapTransitionData {
    pub login_data: korangar_networking::CharacterServerLoginData,
    pub character_information: ragnarok_packets::CharacterInformation,
    pub login_server_login_data: korangar_networking::LoginServerLoginData,
}

// ── Connection info (debug) ──────────────────────────────────

/// State of a network connection.
#[derive(Debug, Clone, Default)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connected,
}

/// Details about a single server connection.
#[derive(Debug, Clone, Default)]
pub struct ServerConnectionInfo {
    pub remote_address: String,
    pub local_port: Option<u16>,
    pub state: ConnectionState,
    pub packet_version: Option<u64>,
}

/// All active connection details, exposed to the main thread for debug UI.
#[derive(Debug, Clone, Default)]
pub struct ConnectionInfo {
    pub login_server: Option<ServerConnectionInfo>,
    pub character_server: Option<ServerConnectionInfo>,
    pub map_server: Option<ServerConnectionInfo>,
}

// ── Lobby shared state ─────────────────────────────────────

/// Shared lobby state. Written by the sim thread in Lobby mode,
/// read by the main thread to render login/character UI.
pub struct SharedLobbyState {
    /// Current lobby phase and its data (server list, character list).
    pub lobby: Generational<LobbyState>,
    /// Error messages for the user. Drained by the main thread each frame.
    pub errors: Vec<String>,
    /// Set when CharacterSelected transitions to map mode. The main thread
    /// takes this to create the player entity and open game UI.
    pub map_transition: Option<MapTransitionData>,
    /// Network connection details for the debug overlay.
    pub connection_info: ConnectionInfo,
}

impl Default for SharedLobbyState {
    fn default() -> Self {
        Self {
            lobby: Generational::new(LobbyState::Disconnected),
            errors: Vec::new(),
            map_transition: None,
            connection_info: ConnectionInfo::default(),
        }
    }
}

pub type SharedLobbyStateHandle = Arc<RwLock<SharedLobbyState>>;

pub fn new_shared_lobby_state() -> SharedLobbyStateHandle {
    Arc::new(RwLock::new(SharedLobbyState::default()))
}

// ── Stat costs ───────────────────────────────────────────

/// Stat point costs sent by the server (InitialStats event).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatCosts {
    pub strength: u8,
    pub agility: u8,
    pub vitality: u8,
    pub intelligence: u8,
    pub dexterity: u8,
    pub luck: u8,
}

// ── Dialog state ─────────────────────────────────────────

/// Shared dialog state. Built incrementally by the sim thread from
/// OpenDialog/AddNextButton/AddCloseButton/AddChoiceButtons events.
#[derive(Debug, Clone, Default)]
pub struct SharedDialogState {
    pub npc_id: Option<EntityId>,
    pub text: Vec<String>,
    pub has_next_button: bool,
    pub has_close_button: bool,
    pub choices: Vec<String>,
}

// ── Shop state ──────────────────────────────────────────

/// Shared shop state machine. Advanced by the sim thread from shop-related
/// network events.
#[derive(Debug, Clone)]
pub enum SharedShopState {
    Closed,
    AskBuyOrSell { shop_id: ShopId },
    Buying { items: Vec<ShopItem<NoMetadata>> },
    BuyResult(BuyShopItemsResult),
    Selling { items: Vec<SellItemInformation> },
    SellResult(SellItemsResult),
}

impl Default for SharedShopState {
    fn default() -> Self {
        Self::Closed
    }
}

// ── Status effects ──────────────────────────────────────

/// A status effect active on an entity.
#[derive(Debug, Clone)]
pub struct SharedStatusEffect {
    pub index: u16,
    pub entity_id: EntityId,
    pub active: bool,
    pub duration_ms: u32,
    pub remaining_ms: u32,
    pub values: [u32; 3],
    pub started: Instant,
}

// ── Skill targeting ─────────────────────────────────────

/// A pending skill targeting request from the sim thread.
/// The main thread shows a targeting cursor and sends
/// `ResolveSkillTarget` back when the user clicks.
#[derive(Debug, Clone)]
pub enum SkillTargetingRequest {
    Entity {
        skill_id: ragnarok_packets::SkillId,
        skill_level: ragnarok_packets::SkillLevel,
        fallback_self_cast: bool,
    },
    Ground {
        skill_id: ragnarok_packets::SkillId,
        skill_level: ragnarok_packets::SkillLevel,
    },
}

// ── Sim interface effects ───────────────────────────────

// ── Ground items ────────────────────────────────────────

/// A ground item visible on the map.
#[derive(Debug, Clone)]
pub struct SharedGroundItem {
    pub entity_id: EntityId,
    pub item_id: ragnarok_packets::ItemId,
    pub is_identified: bool,
    pub quantity: u16,
    pub position: TilePosition,
    pub x_offset: u8,
    pub y_offset: u8,
}

// ── Map change data ──────────────────────────────────────

/// Pending map change from the sim thread (replaces ChangeMap SimEvent).
#[derive(Debug, Clone)]
pub struct PendingMapChange {
    pub map_name: String,
    pub position: TilePosition,
}

// ── Game (map) shared state ────────────────────────────────

/// Shared game state. Written by the sim thread in Map mode,
/// read by the main thread to render the game world and UI.
pub struct SharedGameState {
    // ── Simulation output ──────────────────────────────────
    pub entity_states: Generational<Vec<SimEntityState>>,
    pub ground_items: Generational<Vec<SharedGroundItem>>,
    pub ready: bool,
    pub tick: u32,
    pub buffered_target: Option<EntityId>,

    // ── Connection state ────────────────────────────────────
    pub is_map_server_connected: bool,

    // ── Player state ───────────────────────────────────────
    pub inventory: Generational<Vec<InventoryItem<NoMetadata>>>,
    pub friend_list: Generational<Vec<Friend>>,
    pub chat_messages: Vec<ChatMessage>,

    // ── Stats & skills (persistent, written by sim, read by main) ────
    pub stat_costs: Generational<Option<StatCosts>>,
    /// Current player stats. The sim thread replaces entries by discriminant
    /// (each StatType variant overwrites the previous value for that stat).
    pub player_stats: Generational<Vec<StatType>>,
    /// Current skill tree. The sim thread applies UpdateSkill/RemoveSkill
    /// directly so this always reflects the latest state.
    pub skill_tree: Generational<Vec<SkillInformation>>,

    // ── Hotbar ────────────────────────────────────────────────
    /// Tab 0 hotbar slots (up to 38 per tab).
    pub hotbar_slots: Generational<Vec<HotkeyState>>,
    /// Tab 1 hotbar slots.
    pub hotbar_slots_tab1: Generational<Vec<HotkeyState>>,

    // ── Dialog ────────────────────────────────────────────────
    pub dialog: Generational<SharedDialogState>,

    // ── Shop ──────────────────────────────────────────────────
    pub shop: Generational<SharedShopState>,

    // ── Status effects ─────────────────────────────────────────
    pub status_effects: Generational<Vec<SharedStatusEffect>>,

    // ── Debug overlay performance metrics ────────────────────
    pub sim_performance: SimPerformanceMetrics,
}

impl Default for SharedGameState {
    fn default() -> Self {
        Self {
            entity_states: Generational::default(),
            ground_items: Generational::default(),
            ready: false,
            tick: 0,
            buffered_target: None,
            is_map_server_connected: false,
            inventory: Generational::default(),
            friend_list: Generational::default(),
            chat_messages: Vec::new(),
            stat_costs: Generational::default(),
            player_stats: Generational::default(),
            skill_tree: Generational::default(),
            hotbar_slots: Generational::default(),
            hotbar_slots_tab1: Generational::default(),
            dialog: Generational::default(),
            shop: Generational::default(),
            status_effects: Generational::default(),
            sim_performance: SimPerformanceMetrics::default(),
        }
    }
}

pub type SharedGameStateHandle = Arc<RwLock<SharedGameState>>;

pub fn new_shared_game_state() -> SharedGameStateHandle {
    Arc::new(RwLock::new(SharedGameState::default()))
}

// ── Performance metrics ──────────────────────────────────

/// Sim thread performance metrics for the debug overlay.
#[derive(Default, Clone, Debug)]
pub struct SimPerformanceMetrics {
    pub tick_duration_us: u32,
    pub target_tick_duration_us: u32,
    pub entity_count: u16,
    pub commands_processed: u16,
    pub network_events_processed: u16,
    pub packets_sent: u64,
    pub packets_received: u64,
    pub bytes_sent: u64,
    pub bytes_received: u64,
}

// ── One-shot frame output (Mutex, drained by main thread) ──

/// One-shot output from the sim thread, drained by the main thread each frame.
/// Behind a separate Mutex so the main thread only needs a read lock on
/// SharedGameState for persistent state.
#[derive(Default)]
pub struct SimFrameOutput {
    /// UI effects produced by the sim thread for the main thread.
    pub sim_events: Vec<SimEvent>,
    /// Set by sim thread when returning to lobby (logout or disconnect).
    pub return_to_lobby: bool,
    /// Pending map change from the sim thread.
    pub pending_map_change: Option<PendingMapChange>,
    /// Timer sync data from the server.
    pub client_tick_sync: Option<(ClientTick, Instant)>,
}

pub type SimFrameOutputHandle = Arc<Mutex<SimFrameOutput>>;

pub fn new_sim_frame_output() -> SimFrameOutputHandle {
    Arc::new(Mutex::new(SimFrameOutput::default()))
}
