use std::sync::Arc;

use cgmath::Point3;
use ragnarok_packets::{Direction, EntityId, Friend, ItemId, Sex, TilePosition};

/// Snapshot of the map simulation. Produced each tick while the player is on a
/// map. Contains everything the interface layer needs to render the game world
/// and populate UI windows.
///
/// Large collections use `Arc` to avoid cloning every tick. Only the `Arc`
/// pointer is cloned; the underlying data is shared. Collections that change
/// rarely (inventory, skills, friend list) only rebuild the `Arc` when
/// modified.
pub struct MapSnapshot {
    /// Server tick at snapshot creation.
    pub client_tick: u32,

    // -- Entities (need interpolation between ticks) --
    /// All living entities on the current map.
    pub entities: Vec<EntitySnapshot>,

    /// Dead entities still rendering (death animation / fade out).
    pub dead_entities: Vec<EntitySnapshot>,

    /// Items on the ground.
    pub ground_items: Vec<GroundItemSnapshot>,

    // -- Player --
    /// Player-specific data (stats, levels, etc.). `None` before character is
    /// fully loaded.
    pub player: Option<PlayerSnapshot>,

    /// Name of the active character.
    pub player_name: String,

    // -- Chat / Social --
    /// All chat messages. Append-only in practice.
    pub chat_messages: Arc<Vec<ChatMessageSnapshot>>,

    /// Friend list.
    pub friend_list: Arc<Vec<Friend>>,

    // -- Dialog --
    /// Active NPC dialog, if any.
    pub dialog: Option<DialogSnapshot>,

    // -- Map identity --
    /// Which map is currently loaded. The interface layer uses this to know
    /// when to switch its own map rendering resources.
    pub current_map_name: String,

    // -- Buffered action --
    /// Pending player action (e.g. attack target after moving into range).
    pub buffered_action: Option<BufferedAction>,

    // TODO: The following fields use types that currently live in the `korangar`
    // crate (InventoryItem<ResourceMetadata>, ShopItem<ResourceMetadata>, etc.)
    // and will be added as those types are migrated in later phases:
    // - inventory: Arc<Vec<InventoryItem<ResourceMetadata>>>
    // - skill_tree: Arc<SkillTreeSnapshot>
    // - hotbar: Arc<HotbarSnapshot>
    // - shop_items: Arc<Vec<ShopItem<ResourceMetadata>>>
    // - buy_cart: Arc<Vec<ShopItem<(ResourceMetadata, u32)>>>
    // - sell_items: Arc<Vec<SellItem<(ResourceMetadata, u16)>>>
    // - sell_cart: Arc<Vec<SellItem<(ResourceMetadata, u16)>>>
}

/// Snapshot of a single entity's state. Contains everything the interface layer
/// needs to render the entity and display its information (health bar, name,
/// etc.).
///
/// Animation frame computation (which depends on camera direction for billboard
/// sprites) is NOT done here -- the simulation just advances
/// `AnimationState` and the interface computes the actual frame during
/// rendering.
pub struct EntitySnapshot {
    pub entity_id: EntityId,
    pub entity_type: EntityType,
    pub job_id: u32,

    /// Interpolated 3D world position.
    pub position: Point3<f32>,

    /// Grid position on the map.
    pub tile_position: TilePosition,

    pub direction: Direction,

    pub health_points: usize,
    pub maximum_health_points: usize,

    pub sex: Sex,
    pub scale: f32,

    /// Entity name / details (loaded on hover via picker).
    pub details: Option<String>,

    /// Movement data, if the entity is currently moving. The interface layer
    /// can use this for additional inter-tick interpolation.
    pub active_movement: Option<MovementSnapshot>,

    /// Fade state for spawn/despawn animations.
    pub fade_state: FadeState,

    // TODO: The following fields reference types that need migration:
    // - animation_data: Option<Arc<AnimationData>>
    // - animation_state: AnimationState
}

/// Snapshot of an entity's active movement for inter-tick interpolation.
pub struct MovementSnapshot {
    /// Timestamp when this movement started.
    pub starting_timestamp: u32,

    /// The destination tile.
    pub destination: TilePosition,
}

/// Snapshot of a ground item.
pub struct GroundItemSnapshot {
    pub entity_id: EntityId,
    pub item_id: ItemId,
    pub position: Point3<f32>,
    pub tile_position: TilePosition,
    pub fade_state: FadeState,

    // TODO: animation_data, animation_state (same as EntitySnapshot)
}

/// Snapshot of the player character's stats and progression.
pub struct PlayerSnapshot {
    pub entity_id: EntityId,
    pub hair_id: usize,

    pub spell_points: usize,
    pub maximum_spell_points: usize,
    pub activity_points: usize,
    pub maximum_activity_points: usize,

    pub base_level: usize,
    pub job_level: usize,

    pub stat_points: u32,
    pub skill_points: u32,

    pub strength: i32,
    pub bonus_strength: i32,
    pub agility: i32,
    pub bonus_agility: i32,
    pub vitality: i32,
    pub bonus_vitality: i32,
    pub intelligence: i32,
    pub bonus_intelligence: i32,
    pub dexterity: i32,
    pub bonus_dexterity: i32,
    pub luck: i32,
    pub bonus_luck: i32,

    pub attack_speed: u32,
}

/// Snapshot of an active NPC dialog.
pub struct DialogSnapshot {
    pub npc_id: EntityId,
    pub text: String,
    pub has_next: bool,
    pub has_close: bool,
    pub choices: Option<Vec<String>>,
}

/// A chat message with its display color.
#[derive(Debug, Clone)]
pub struct ChatMessageSnapshot {
    pub text: String,
    pub color: korangar_networking::MessageColor,
}

/// Entity type classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityType {
    Hidden,
    Monster,
    Npc,
    Player,
    Warp,
}

/// Fade state for entity spawn/despawn animations.
#[derive(Debug, Clone, Copy)]
pub enum FadeState {
    /// Fully visible.
    Opaque,
    /// Fading in or out.
    Fading {
        direction: FadeDirection,
        start_tick: u32,
        duration_ms: u32,
    },
}

/// Direction of a fade animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FadeDirection {
    In,
    Out,
}

/// Buffered player action awaiting completion of movement.
#[derive(Debug, Clone, Copy)]
pub enum BufferedAction {
    AttackEntity { entity_id: EntityId },
    PickUpItem { entity_id: EntityId },
}
