use korangar_networking::EntityData;
use ragnarok_packets::{DisappearanceReason, EntityId};

/// Events sent from the simulation thread to the main thread.
///
/// These carry data that the main thread needs to create or update
/// rendering objects. The sim thread processes network events and
/// emits notifications instead of forwarding raw events.
#[derive(Debug)]
pub enum SimulationNotification {
    /// A new entity appeared. The main thread creates the rendering
    /// Entity (model, textures, animation) from the provided data.
    EntityCreated {
        entity_data: EntityData,
    },

    /// An entity was removed. The main thread handles fade/death
    /// animation and cleanup.
    EntityRemoved {
        entity_id: EntityId,
        reason: DisappearanceReason,
    },

    /// Entity details (name) were set.
    EntityDetailsUpdated {
        entity_id: EntityId,
        name: String,
    },

    /// Entity stopped moving (server command).
    EntityStoodUp {
        entity_id: EntityId,
    },

    /// Entity health was updated.
    EntityHealthUpdated {
        entity_id: EntityId,
        health_points: usize,
        maximum_health_points: usize,
    },

    /// Entity picked up an item.
    EntityPickedUpItem {
        entity_id: EntityId,
        item_entity_id: EntityId,
    },
}
