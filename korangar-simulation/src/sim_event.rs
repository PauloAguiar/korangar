use ragnarok_packets::{EntityId, ItemId, QuestEffectPacket, TilePosition, UnitId};

/// Transient visual events produced by the simulation thread.
///
/// Each variant carries only the data the main thread needs to spawn
/// particles, load assets, etc. Persistent state (inventory, dialog,
/// shop) lives in SharedGameState instead.
#[derive(Debug)]
pub enum SimEvent {
    // ── Ground items (rendering) ─────────────────────────────
    AddGroundItem {
        entity_id: EntityId,
        item_id: ItemId,
        is_identified: bool,
        quantity: u16,
        position: TilePosition,
        x_offset: u8,
        y_offset: u8,
    },
    RemoveGroundItem {
        entity_id: EntityId,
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
