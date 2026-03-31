use ragnarok_packets::{EntityId, ItemId, QuestEffectPacket, TilePosition, UnitId};

use crate::entity_state::DisappearanceState;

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
}
