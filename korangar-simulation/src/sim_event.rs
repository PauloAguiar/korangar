use ragnarok_packets::Friend;
use ragnarok_packets::{EntityId, ItemId, QuestEffectPacket, ShopId, SkillId, TilePosition, UnitId};

use crate::entity_state::DisappearanceState;
use crate::shared_state::SkillTargetingRequest;

/// Transient visual events produced by the simulation thread.
///
/// Each variant carries only the data the main thread needs to spawn
/// particles, load assets, etc. Persistent state (inventory, dialog,
/// shop) lives in SharedGameState instead.
#[derive(Debug)]
pub enum SimEvent {
    // ── Entity lifecycle ─────────────────────────────────────
    EntityDisappearing {
        entity_id: EntityId,
        reason: DisappearanceState,
    },
    EntityPickingUpItem {
        entity_id: EntityId,
        item_position: TilePosition,
    },
    EntityJobChanged {
        entity_id: EntityId,
        job_id: ragnarok_packets::JobId,
    },
    EntityHairChanged {
        entity_id: EntityId,
        hair_id: u16,
    },

    // ── Damage / heal particles ──────────────────────────────
    DamageEffect {
        source_entity_id: EntityId,
        destination_entity_id: EntityId,
        damage_amount: Option<usize>,
        attack_duration: u32,
        is_critical: bool,
    },
    HealEffect {
        entity_id: EntityId,
        heal_amount: usize,
    },
    SkillVisualEffect {
        skill_id: SkillId,
        entity_id: EntityId,
        /// Value from the packet (heal amount / skill level / etc.)
        value: usize,
    },

    // ── Visual effects ───────────────────────────────────────
    VisualEffect {
        effect_path: &'static str,
        entity_id: EntityId,
    },
    AddQuestEffect {
        quest_effect: QuestEffectPacket,
    },
    RemoveQuestEffect {
        entity_id: EntityId,
    },
    AddSkillUnit {
        entity_id: EntityId,
        unit_id: UnitId,
        position: TilePosition,
    },
    RemoveSkillUnit {
        entity_id: EntityId,
    },

    // ── Misc ──────────────────────────────────────────────────
    ItemObtained {
        item_id: ItemId,
        quantity: u16,
        is_identified: bool,
    },

    // ── Domain events ────────────────────────────────────────

    /// Dialog state was updated (new text, next/close button, choices).
    DialogUpdated,
    /// Dialog was dismissed (typically before opening a shop).
    DialogDismissed,

    /// NPC offers buy or sell choice.
    ShopBuyOrSellOffered { shop_id: ShopId },
    /// Shop buying mode started (items available for purchase).
    ShopBuyingStarted,
    /// Shop selling mode started (player's items shown for sale).
    ShopSellingStarted,
    /// Buying transaction completed successfully.
    ShopBuyingCompleted,
    /// Selling transaction completed successfully.
    ShopSellingCompleted,

    /// An error occurred (failed transaction, server error, etc.).
    ErrorOccurred { message: String },

    /// Player was resurrected by the server.
    PlayerResurrected,
    /// Another player sent a friend request.
    FriendRequestReceived { friend: Friend },

    /// Sim thread requests the player to pick a skill target.
    SkillTargetingRequested { request: SkillTargetingRequest },
    /// Skill target was resolved (player clicked or skill was cast).
    SkillTargetingResolved,
}
