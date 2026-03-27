/// Tests for simulation snapshot types and collision data.
/// These prove that the simulation types work correctly without
/// requiring a GPU, window, or live server.
#[cfg(test)]
mod tests {
    use cgmath::Point3;
    use ragnarok_packets::{EntityId, TilePosition};

    use crate::collision::MapCollisionData;
    use crate::map_snapshot::*;

    #[test]
    fn test_collision_data_walkability() {
        let collision = MapCollisionData {
            width: 3,
            height: 3,
            walkable: vec![
                true, true, false, // row 0
                true, false, true, // row 1
                false, true, true, // row 2
            ],
            heights: vec![[0.0; 4]; 9],
        };

        assert!(collision.is_walkable(TilePosition { x: 0, y: 0 }));
        assert!(collision.is_walkable(TilePosition { x: 1, y: 0 }));
        assert!(!collision.is_walkable(TilePosition { x: 2, y: 0 }));
        assert!(!collision.is_walkable(TilePosition { x: 1, y: 1 }));
        assert!(collision.is_walkable(TilePosition { x: 2, y: 2 }));
        // Out of bounds
        assert!(!collision.is_walkable(TilePosition { x: 5, y: 5 }));
    }

    #[test]
    fn test_collision_tile_to_world_position() {
        let collision = MapCollisionData {
            width: 2,
            height: 2,
            walkable: vec![true; 4],
            heights: vec![
                [10.0, 10.0, 10.0, 10.0], // tile (0,0)
                [20.0, 20.0, 20.0, 20.0], // tile (1,0)
                [0.0; 4],                  // tile (0,1)
                [0.0; 4],                  // tile (1,1)
            ],
        };

        let pos = collision.get_world_position(TilePosition { x: 0, y: 0 }).unwrap();
        assert_eq!(pos.y, 10.0); // average of 4 corners

        let pos = collision.get_world_position(TilePosition { x: 1, y: 0 }).unwrap();
        assert_eq!(pos.y, 20.0);
    }

    #[test]
    fn test_entity_type_variants() {
        let types = [
            EntityType::Hidden,
            EntityType::Monster,
            EntityType::Npc,
            EntityType::Player,
            EntityType::Warp,
        ];

        // All variants are distinct
        for (i, a) in types.iter().enumerate() {
            for (j, b) in types.iter().enumerate() {
                assert_eq!(i == j, a == b);
            }
        }
    }

    #[test]
    fn test_fade_state_opaque() {
        let fade = FadeState::Opaque;
        assert!(matches!(fade, FadeState::Opaque));
    }

    #[test]
    fn test_fade_state_fading() {
        let fade = FadeState::Fading {
            direction: FadeDirection::In,
            start_tick: 100,
            duration_ms: 500,
        };

        if let FadeState::Fading {
            direction,
            start_tick,
            duration_ms,
        } = fade
        {
            assert_eq!(direction, FadeDirection::In);
            assert_eq!(start_tick, 100);
            assert_eq!(duration_ms, 500);
        } else {
            panic!("Expected FadeState::Fading");
        }
    }

    #[test]
    fn test_buffered_action() {
        let attack = BufferedAction::AttackEntity {
            entity_id: EntityId(42),
        };
        let pickup = BufferedAction::PickUpItem {
            entity_id: EntityId(99),
        };

        assert!(matches!(attack, BufferedAction::AttackEntity { entity_id } if entity_id == EntityId(42)));
        assert!(matches!(pickup, BufferedAction::PickUpItem { entity_id } if entity_id == EntityId(99)));
    }

    #[test]
    fn test_chat_message_snapshot() {
        let msg = ChatMessageSnapshot {
            text: "Hello world".to_string(),
            color: korangar_networking::MessageColor::Server,
        };
        assert_eq!(msg.text, "Hello world");
    }

    #[test]
    fn test_entity_snapshot_creation() {
        let snapshot = EntitySnapshot {
            entity_id: EntityId(1),
            entity_type: EntityType::Player,
            job_id: 0,
            position: Point3::new(100.0, 0.0, 200.0),
            tile_position: TilePosition { x: 20, y: 40 },
            direction: ragnarok_packets::Direction::South,
            health_points: 500,
            maximum_health_points: 1000,
            sex: ragnarok_packets::Sex::Male,
            scale: 1.0,
            details: Some("TestPlayer".to_string()),
            active_movement: None,
            fade_state: FadeState::Opaque,
        };

        assert_eq!(snapshot.entity_id, EntityId(1));
        assert_eq!(snapshot.health_points, 500);
        assert_eq!(snapshot.details.as_deref(), Some("TestPlayer"));
    }

    #[test]
    fn test_collision_out_of_bounds() {
        let collision = MapCollisionData {
            width: 2,
            height: 2,
            walkable: vec![true; 4],
            heights: vec![[0.0; 4]; 4],
        };

        assert!(!collision.is_walkable(TilePosition { x: 2, y: 0 }));
        assert!(!collision.is_walkable(TilePosition { x: 0, y: 2 }));
        assert!(!collision.is_walkable(TilePosition { x: 100, y: 100 }));
        assert!(!collision.is_walkable(TilePosition { x: u16::MAX, y: u16::MAX }));
    }

    #[test]
    fn test_collision_height_averaging() {
        let collision = MapCollisionData {
            width: 1,
            height: 1,
            walkable: vec![true],
            heights: vec![[0.0, 10.0, 20.0, 30.0]], // avg = 15.0
        };

        let pos = collision.get_world_position(TilePosition { x: 0, y: 0 }).unwrap();
        assert_eq!(pos.y, 15.0);
    }

    #[test]
    fn test_simulation_snapshot_connection_variant() {
        use std::sync::Arc;
        use crate::snapshot::SimulationSnapshot;
        use crate::connection_snapshot::{ConnectionSnapshot, ConnectionPhase};

        let snapshot = SimulationSnapshot::Connection(ConnectionSnapshot {
            phase: ConnectionPhase::CharacterSelection,
            character_servers: Arc::new(Vec::new()),
            character_slots: Arc::new(Vec::new()),
            currently_deleting: None,
            switch_request: None,
        });

        assert!(matches!(snapshot, SimulationSnapshot::Connection(_)));
    }

    #[test]
    fn test_simulation_snapshot_map_variant() {
        use std::sync::Arc;
        use crate::snapshot::SimulationSnapshot;

        let snapshot = SimulationSnapshot::Map(MapSnapshot {
            client_tick: 12345,
            entities: vec![],
            dead_entities: vec![],
            ground_items: vec![],
            player: None,
            player_name: "TestPlayer".to_string(),
            chat_messages: Arc::new(vec![]),
            friend_list: Arc::new(vec![]),
            dialog: None,
            current_map_name: "prontera".to_string(),
            buffered_action: None,
        });

        if let SimulationSnapshot::Map(map) = &snapshot {
            assert_eq!(map.client_tick, 12345);
            assert_eq!(map.player_name, "TestPlayer");
            assert_eq!(map.current_map_name, "prontera");
            assert!(map.entities.is_empty());
        } else {
            panic!("Expected Map variant");
        }
    }

    #[test]
    fn test_player_snapshot() {
        let player = PlayerSnapshot {
            entity_id: EntityId(100),
            hair_id: 3,
            spell_points: 50,
            maximum_spell_points: 100,
            activity_points: 0,
            maximum_activity_points: 0,
            base_level: 99,
            job_level: 70,
            stat_points: 10,
            skill_points: 5,
            strength: 80,
            bonus_strength: 20,
            agility: 50,
            bonus_agility: 10,
            vitality: 60,
            bonus_vitality: 0,
            intelligence: 30,
            bonus_intelligence: 5,
            dexterity: 40,
            bonus_dexterity: 15,
            luck: 20,
            bonus_luck: 0,
            attack_speed: 170,
        };

        assert_eq!(player.base_level, 99);
        assert_eq!(player.strength + player.bonus_strength, 100);
        assert_eq!(player.attack_speed, 170);
    }

    #[test]
    fn test_dialog_snapshot() {
        let dialog = DialogSnapshot {
            npc_id: EntityId(500),
            text: "Hello adventurer!".to_string(),
            has_next: true,
            has_close: false,
            choices: None,
        };

        assert_eq!(dialog.npc_id, EntityId(500));
        assert!(dialog.has_next);
        assert!(!dialog.has_close);
        assert!(dialog.choices.is_none());

        let dialog_with_choices = DialogSnapshot {
            npc_id: EntityId(500),
            text: "Choose wisely".to_string(),
            has_next: false,
            has_close: true,
            choices: Some(vec!["Option A".to_string(), "Option B".to_string()]),
        };

        assert_eq!(dialog_with_choices.choices.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn test_command_variants() {
        use crate::command::SimulationCommand;

        let cmd = SimulationCommand::PlayerMove {
            destination: TilePosition { x: 50, y: 60 },
        };
        assert!(matches!(cmd, SimulationCommand::PlayerMove { .. }));

        let cmd = SimulationCommand::SendMessage {
            text: "Hello".to_string(),
        };
        assert!(matches!(cmd, SimulationCommand::SendMessage { .. }));

        let cmd = SimulationCommand::CastSkill {
            slot: ragnarok_packets::HotbarSlot(0),
        };
        assert!(matches!(cmd, SimulationCommand::CastSkill { .. }));
    }

    #[test]
    fn test_notification_variants() {
        use crate::notification::SimulationNotification;

        let notif = SimulationNotification::ShowError {
            message: "Connection lost".to_string(),
        };
        assert!(matches!(notif, SimulationNotification::ShowError { .. }));

        let notif = SimulationNotification::DamageEffect {
            entity_id: EntityId(42),
            damage_amount: Some(150),
            is_critical: true,
        };
        assert!(matches!(notif, SimulationNotification::DamageEffect { .. }));

        let notif = SimulationNotification::HealEffect {
            entity_id: EntityId(42),
            heal_amount: 500,
        };
        assert!(matches!(notif, SimulationNotification::HealEffect { .. }));
    }
}

#[cfg(test)]
mod thread_tests {
    use std::sync::Arc;
    use std::thread;

    use crate::collision::MapCollisionData;

    #[test]
    fn test_collision_data_is_send_sync() {
        // MapCollisionData must be Send+Sync to share with a simulation thread.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<MapCollisionData>();
        assert_send_sync::<Arc<MapCollisionData>>();
    }

    #[test]
    fn test_collision_data_works_across_threads() {
        let collision = Arc::new(MapCollisionData {
            width: 10,
            height: 10,
            walkable: vec![true; 100],
            heights: vec![[5.0; 4]; 100],
        });

        let collision_clone = collision.clone();

        // Simulate a "simulation thread" that does position lookups.
        let handle = thread::spawn(move || {
            let pos = collision_clone
                .get_world_position(ragnarok_packets::TilePosition { x: 5, y: 5 })
                .unwrap();

            // Verify the position is calculated correctly.
            assert!(pos.x > 0.0);
            assert_eq!(pos.y, 5.0); // all heights are 5.0
            assert!(pos.z > 0.0);

            // Do 1000 position lookups to simulate a tick.
            for x in 0..10u16 {
                for y in 0..10u16 {
                    let p = collision_clone
                        .get_world_position(ragnarok_packets::TilePosition { x, y })
                        .unwrap();
                    assert_eq!(p.y, 5.0);
                }
            }

            true
        });

        let result = handle.join().unwrap();
        assert!(result);
    }

    #[test]
    fn test_snapshot_types_are_send() {
        use crate::map_snapshot::*;
        use crate::snapshot::SimulationSnapshot;
        use crate::connection_snapshot::*;
        use crate::command::SimulationCommand;
        use crate::notification::SimulationNotification;

        fn assert_send<T: Send>() {}
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send::<SimulationSnapshot>();
        assert_send::<MapSnapshot>();
        assert_send::<ConnectionSnapshot>();
        assert_send::<EntitySnapshot>();
        assert_send::<SimulationCommand>();
        assert_send::<SimulationNotification>();
        assert_send_sync::<crate::entity_state::SimEntityState>();
        assert_send_sync::<crate::entity_state::SimMovement>();
    }
}
