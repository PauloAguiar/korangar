use std::sync::Arc;

use korangar_simulation::{
    BufferedAction as SnapshotBufferedAction, ChatMessageSnapshot, ConnectionPhase, ConnectionSnapshot, EntitySnapshot,
    EntityType as SnapshotEntityType, FadeDirection as SnapshotFadeDirection, FadeState as SnapshotFadeState, GroundItemSnapshot,
    MapSnapshot, PlayerSnapshot, SimulationSnapshot,
};

use crate::state::GameplayState;
use crate::world::{Entity, EntityType, FadeDirection, FadeState};

impl GameplayState {
    /// Create a snapshot of the current gameplay state for the interface layer.
    ///
    /// This will eventually be called on the simulation thread each tick.
    /// For now it runs on the main thread to validate the snapshot design.
    pub fn create_snapshot(&self, client_tick: u32) -> SimulationSnapshot {
        // If we have entities, we're on a map (playing).
        // This is a heuristic -- will be replaced with explicit phase tracking.
        if !self.entities.is_empty() || !self.player_name.is_empty() {
            SimulationSnapshot::Map(self.create_map_snapshot(client_tick))
        } else {
            SimulationSnapshot::Connection(self.create_connection_snapshot())
        }
    }

    fn create_connection_snapshot(&self) -> ConnectionSnapshot {
        let phase = if self.character_slots.get_slot_count() > 0 {
            ConnectionPhase::CharacterSelection
        } else if !self.character_servers.is_empty() {
            ConnectionPhase::SelectingServer
        } else {
            ConnectionPhase::Disconnected
        };

        ConnectionSnapshot {
            phase,
            character_servers: Arc::new(self.character_servers.clone()),
            character_slots: Arc::new(Vec::new()), // TODO: Expose slots from CharacterSlots
            currently_deleting: self.currently_deleting,
            switch_request: self.switch_request,
        }
    }

    fn create_map_snapshot(&self, client_tick: u32) -> MapSnapshot {
        let entities = self.entities.iter().map(|e| entity_to_snapshot(e)).collect();
        let dead_entities = self.dead_entities.iter().map(|e| entity_to_snapshot(e)).collect();
        let ground_items = self
            .ground_items
            .iter()
            .map(|g| GroundItemSnapshot {
                entity_id: g.entity_id,
                item_id: g.item_id,
                position: g.world_position,
                tile_position: g.tile_position,
                fade_state: SnapshotFadeState::Opaque, // TODO: Add public getter for fade_state
            })
            .collect();

        let player = self.entities.first().and_then(|e| match e {
            Entity::Player(player) => Some(PlayerSnapshot {
                entity_id: player.get_common().entity_id,
                hair_id: player.hair_id,
                spell_points: player.spell_points,
                maximum_spell_points: player.maximum_spell_points,
                activity_points: player.activity_points,
                maximum_activity_points: player.maximum_activity_points,
                base_level: player.base_level,
                job_level: player.job_level,
                stat_points: player.stat_points,
                skill_points: player.skill_points,
                strength: player.strength,
                bonus_strength: player.bonus_strength,
                agility: player.agility,
                bonus_agility: player.bonus_agility,
                vitality: player.vitality,
                bonus_vitality: player.bonus_vitality,
                intelligence: player.intelligence,
                bonus_intelligence: player.bonus_intelligence,
                dexterity: player.dexterity,
                bonus_dexterity: player.bonus_dexterity,
                luck: player.luck,
                bonus_luck: player.bonus_luck,
                attack_speed: player.attack_speed,
            }),
            _ => None,
        });

        let chat_messages = Arc::new(
            self.chat_messages
                .iter()
                .map(|m| ChatMessageSnapshot {
                    text: m.text.clone(),
                    color: m.color,
                })
                .collect(),
        );

        let buffered_action = self.buffered_action.as_ref().map(|action| match action {
            super::BufferedAction::AttackEntity { entity_id } => SnapshotBufferedAction::AttackEntity { entity_id: *entity_id },
            super::BufferedAction::PickUpItem { entity_id } => SnapshotBufferedAction::PickUpItem { entity_id: *entity_id },
        });

        MapSnapshot {
            client_tick,
            entities,
            dead_entities,
            ground_items,
            player,
            player_name: self.player_name.clone(),
            chat_messages,
            friend_list: Arc::new(self.friend_list.clone()),
            dialog: None, // TODO: Extract dialog state
            current_map_name: String::new(), // TODO: Track current map name
            buffered_action,
        }
    }
}

fn entity_to_snapshot(entity: &Entity) -> EntitySnapshot {
    let common = entity.get_common();

    EntitySnapshot {
        entity_id: common.entity_id,
        entity_type: convert_entity_type(common.entity_type),
        job_id: common.job_id.0 as u32,
        position: common.world_position,
        tile_position: common.tile_position,
        direction: common.direction,
        health_points: common.health_points,
        maximum_health_points: common.maximum_health_points,
        sex: common.sex,
        scale: common.scale,
        details: entity.get_details().cloned(),
        active_movement: None, // TODO: Add public getter for movement snapshot data
        fade_state: convert_fade_state(&common.get_fade_state()),
    }
}

fn convert_entity_type(et: EntityType) -> SnapshotEntityType {
    match et {
        EntityType::Hidden => SnapshotEntityType::Hidden,
        EntityType::Monster => SnapshotEntityType::Monster,
        EntityType::Npc => SnapshotEntityType::Npc,
        EntityType::Player => SnapshotEntityType::Player,
        EntityType::Warp => SnapshotEntityType::Warp,
    }
}

fn convert_fade_state(fs: &FadeState) -> SnapshotFadeState {
    match fs {
        FadeState::Opaque => SnapshotFadeState::Opaque,
        FadeState::Fading {
            direction,
            start_time,
            duration_ms,
        } => SnapshotFadeState::Fading {
            direction: match direction {
                FadeDirection::In => SnapshotFadeDirection::In,
                FadeDirection::Out => SnapshotFadeDirection::Out,
            },
            start_tick: start_time.0,
            duration_ms: *duration_ms,
        },
    }
}
