use ragnarok_packets::{EntityId, TilePosition, UnitId};

/// One-shot events sent from the simulation to the interface layer via an
/// `mpsc` channel.
///
/// This channel carries ONLY data that can't be derived from snapshot diffs.
/// The interface derives window management, map loading, and phase transitions
/// from comparing previous and current snapshots.
///
/// Why this exists: when the server sends a damage packet, the simulation
/// updates entity health (state -> snapshot), but the floating "150 CRITICAL"
/// number needs the damage amount and critical flag. These aren't persistent
/// state -- they're event-specific data the interface needs to create the
/// correct visual.
pub enum SimulationNotification {
    /// Error message to display (transient text, not persistent state).
    ShowError {
        message: String,
    },

    /// Damage dealt to an entity. The interface uses this to spawn floating
    /// damage numbers with the correct amount and style.
    DamageEffect {
        entity_id: EntityId,
        /// `None` means a miss.
        damage_amount: Option<usize>,
        is_critical: bool,
    },

    /// Healing received by an entity. The interface uses this to spawn
    /// floating heal numbers.
    HealEffect {
        entity_id: EntityId,
        heal_amount: usize,
    },

    /// Spawn a visual effect attached to an entity.
    AddVisualEffect {
        entity_id: EntityId,
    },

    /// Add a quest marker effect to an entity.
    AddQuestEffect {
        entity_id: EntityId,
        position: TilePosition,
        // TODO: QuestEffect and QuestColor when packet types are available
    },

    /// Remove a quest marker effect from an entity.
    RemoveQuestEffect {
        entity_id: EntityId,
    },

    /// Add a skill unit (ground effect) at a position.
    AddSkillUnit {
        entity_id: EntityId,
        unit_id: UnitId,
        position: TilePosition,
    },

    /// Remove a skill unit.
    RemoveSkillUnit {
        entity_id: EntityId,
    },
}
