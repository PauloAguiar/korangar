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

// ── Lobby shared state ─────────────────────────────────────

/// Shared lobby state. Written by the sim thread in Lobby mode,
/// read by the main thread to render login/character UI.
pub struct SharedLobbyState {
    /// Current lobby phase and its data (server list, character list).
    pub lobby: LobbyState,
    /// Generation counter. Bumped on any lobby state change so the main
    /// thread can detect transitions without notifications.
    pub lobby_generation: u64,
    /// Error messages for the user. Drained by the main thread each frame.
    pub errors: Vec<String>,
    /// Set when CharacterSelected transitions to map mode. The main thread
    /// takes this to create the player entity and open game UI.
    pub map_transition: Option<MapTransitionData>,
}

impl Default for SharedLobbyState {
    fn default() -> Self {
        Self {
            lobby: LobbyState::Disconnected,
            lobby_generation: 0,
            errors: Vec::new(),
            map_transition: None,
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

/// Interface effects produced by the sim thread for the main thread.
/// The main thread converts these into its own InterfaceEffect enum
/// (which has GPU-dependent types the sim thread can't reference).
#[derive(Debug, Clone)]
pub enum SimInterfaceEffect {
    OpenDialogWindow,
    OpenBuyOrSellWindow(ragnarok_packets::ShopId),
    OpenBuyWindow,
    OpenBuyCartWindow,
    OpenSellWindow,
    OpenSellCartWindow,
    CloseWindowClass(SimWindowClass),
    ShowError(String),
}

/// Subset of window classes the sim thread can reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimWindowClass {
    Buy,
    BuyCart,
    Dialog,
    Sell,
    SellCart,
}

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
    pub entity_states: Vec<SimEntityState>,
    pub entity_states_generation: u64,
    pub ground_items: Vec<SharedGroundItem>,
    pub ground_items_generation: u64,
    pub ready: bool,
    pub tick: u32,
    pub buffered_target: Option<EntityId>,

    // ── Connection state ────────────────────────────────────
    pub is_map_server_connected: bool,

    // ── Player state ───────────────────────────────────────
    pub inventory: Vec<InventoryItem<NoMetadata>>,
    pub friend_list: Vec<Friend>,
    pub chat_messages: Vec<ChatMessage>,

    // ── Stats & skills (persistent, written by sim, read by main) ────
    pub stat_costs: Option<StatCosts>,
    pub stat_costs_generation: u64,
    /// Current player stats. The sim thread replaces entries by discriminant
    /// (each StatType variant overwrites the previous value for that stat).
    pub player_stats: Vec<StatType>,
    /// Current skill tree. The sim thread applies UpdateSkill/RemoveSkill
    /// directly so this always reflects the latest state.
    pub skill_tree: Vec<SkillInformation>,
    /// Generation counter for skill_tree. Bumped on any mutation so the
    /// main thread can detect changes without deep comparison.
    pub skill_tree_generation: u64,
    /// Generation counter for player_stats. Bumped on any mutation.
    pub player_stats_generation: u64,
    /// Generation counter for friend_list. Bumped on any mutation.
    pub friend_list_generation: u64,

    // ── Inventory generation (inventory data already in `inventory` field) ──
    /// Bumped on SetInventory, IventoryItemAdded, InventoryItemRemoved,
    /// UpdateEquippedPosition.
    pub inventory_generation: u64,

    // ── Hotbar ────────────────────────────────────────────────
    pub hotbar_slots: Vec<HotkeyState>,
    pub hotbar_generation: u64,

    // ── Dialog ────────────────────────────────────────────────
    pub dialog: SharedDialogState,
    pub dialog_generation: u64,

    // ── Shop ──────────────────────────────────────────────────
    pub shop: SharedShopState,
    pub shop_generation: u64,

    // ── Status effects ─────────────────────────────────────────
    pub status_effects: Vec<SharedStatusEffect>,
    pub status_effects_generation: u64,
}

impl Default for SharedGameState {
    fn default() -> Self {
        Self {
            entity_states: Vec::new(),
            entity_states_generation: 0,
            ground_items: Vec::new(),
            ground_items_generation: 0,
            ready: false,
            tick: 0,
            buffered_target: None,
            is_map_server_connected: false,
            inventory: Vec::new(),
            friend_list: Vec::new(),
            chat_messages: Vec::new(),
            stat_costs: None,
            stat_costs_generation: 0,
            player_stats: Vec::new(),
            skill_tree: Vec::new(),
            skill_tree_generation: 0,
            player_stats_generation: 0,
            friend_list_generation: 0,
            inventory_generation: 0,
            hotbar_slots: Vec::new(),
            hotbar_generation: 0,
            dialog: SharedDialogState::default(),
            dialog_generation: 0,
            shop: SharedShopState::default(),
            shop_generation: 0,
            status_effects: Vec::new(),
            status_effects_generation: 0,
        }
    }
}

pub type SharedGameStateHandle = Arc<RwLock<SharedGameState>>;

pub fn new_shared_game_state() -> SharedGameStateHandle {
    Arc::new(RwLock::new(SharedGameState::default()))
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
    /// Set when the player is resurrected.
    pub player_resurrected: bool,
    /// Incoming friend request.
    pub pending_friend_request: Option<Friend>,
    /// Timer sync data from the server.
    pub client_tick_sync: Option<(ClientTick, Instant)>,
    /// Interface effects for the main thread (window open/close, errors).
    pub interface_effects: Vec<SimInterfaceEffect>,
    /// Pending skill targeting request. Set when the player activates
    /// a targeting skill; consumed by the main thread to show cursor.
    pub pending_skill_targeting: Option<SkillTargetingRequest>,
}

pub type SimFrameOutputHandle = Arc<Mutex<SimFrameOutput>>;

pub fn new_sim_frame_output() -> SimFrameOutputHandle {
    Arc::new(Mutex::new(SimFrameOutput::default()))
}
