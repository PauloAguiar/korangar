use korangar_networking::EntityData;
use ragnarok_packets::{DisappearanceReason, EntityId, TilePosition, UnitId};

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
#[derive(Debug)]
pub enum SimulationNotification {
    // ── Entity lifecycle (Batch 1) ──────────────────────────────

    /// A new entity appeared. The main thread should create the rendering
    /// Entity (model, textures, animation) from the provided data.
    EntityCreated {
        entity_data: EntityData,
    },

    /// An entity was removed. The main thread should handle fade/death
    /// animation and cleanup the rendering Entity.
    EntityRemoved {
        entity_id: EntityId,
        reason: DisappearanceReason,
    },

    // ── Entity state (Batch 2) ────────────────────────────────

    /// Entity details (name) were set. Main thread updates rendering entity.
    EntityDetailsUpdated {
        entity_id: EntityId,
        name: String,
    },

    /// Entity stopped moving (server command). Main thread sets idle animation.
    EntityStoodUp {
        entity_id: EntityId,
    },

    /// Entity health was updated. Main thread updates health bar rendering.
    EntityHealthUpdated {
        entity_id: EntityId,
        health_points: usize,
        maximum_health_points: usize,
    },

    /// Entity picked up an item. Main thread plays pickup animation.
    EntityPickedUpItem {
        entity_id: EntityId,
        item_entity_id: EntityId,
    },

    // ── Transient visual effects ────────────────────────────────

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
