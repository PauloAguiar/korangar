/// Tests for simulation snapshot types and collision data.
/// These prove that the simulation types work correctly without
/// requiring a GPU, window, or live server.
#[cfg(test)]
mod tests {
    use ragnarok_packets::{EntityId, TilePosition};

    use crate::collision::MapCollisionData;
    use crate::sim_thread::BufferedAction;
    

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
    fn test_notification_variants() {
        use crate::notification::SimulationNotification;
        use ragnarok_packets::DisappearanceReason;

        let notif = SimulationNotification::EntityStoodUp { entity_id: EntityId(42) };
        assert!(matches!(notif, SimulationNotification::EntityStoodUp { .. }));

        let notif = SimulationNotification::EntityRemoved {
            entity_id: EntityId(42),
            reason: DisappearanceReason::Died,
        };
        assert!(matches!(notif, SimulationNotification::EntityRemoved { .. }));

        let notif = SimulationNotification::EntityHealthUpdated {
            entity_id: EntityId(42),
            health_points: 100,
            maximum_health_points: 500,
        };
        assert!(matches!(notif, SimulationNotification::EntityHealthUpdated { .. }));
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
        use crate::notification::SimulationNotification;

        fn assert_send<T: Send>() {}
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send::<SimulationNotification>();
        assert_send_sync::<crate::entity_state::SimEntityState>();
        assert_send_sync::<crate::entity_state::SimMovement>();
    }

}

/// Deterministic tests for SimulationState.
/// These test the sim loop logic without threading, networking, or timing.
#[cfg(test)]
mod sim_state_tests {
    use korangar_networking::{EntityData, NetworkEvent};
    use ragnarok_packets::{EntityId, JobId, Sex, TilePosition, WorldPosition};

    use crate::collision::MapCollisionData;
    use crate::network_command::NetworkCommand;
    use crate::sim_thread::{BufferedAction, SimThreadCommand};
    use crate::simulation_state::SimulationState;

    fn test_collision_5x5() -> std::sync::Arc<MapCollisionData> {
        std::sync::Arc::new(MapCollisionData {
            width: 5,
            height: 5,
            walkable: vec![true; 25],
            heights: vec![[0.0; 4]; 25],
        })
    }

    #[test]
    fn sim_state_add_entity_creates_entity() {

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition { x: 2, y: 3, direction: ragnarok_packets::Direction::South },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };

        let result = state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }]);

        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities[0].entity_id, EntityId(42));
        assert_eq!(state.entities[0].tile_position, TilePosition { x: 2, y: 3 });
        assert!(state.entities[0].idle);

        // Should emit EntityCreated notification
        assert_eq!(result.notifications.len(), 1);
        assert!(matches!(result.notifications[0], crate::notification::SimulationNotification::EntityCreated { .. }));

        // Should NOT forward AddEntity as a raw event
        assert!(result.forwarded_events.is_empty());
    }

    #[test]
    fn sim_state_entity_move_sets_movement() {

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity first.
        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition { x: 1, y: 1, direction: ragnarok_packets::Direction::South },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }]);
        assert!(state.entities[0].idle);

        // Now move it.
        state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(42),
                origin: WorldPosition { x: 1, y: 1, direction: ragnarok_packets::Direction::South },
                destination: WorldPosition { x: 3, y: 3, direction: ragnarok_packets::Direction::South },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
        );

        assert!(!state.entities[0].idle);
        assert!(state.entities[0].movement.is_some());
    }

    #[test]
    fn sim_state_entity_completes_movement() {

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add and move entity.
        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition { x: 1, y: 1, direction: ragnarok_packets::Direction::South },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }]);
        state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(42),
                origin: WorldPosition { x: 1, y: 1, direction: ragnarok_packets::Direction::South },
                destination: WorldPosition { x: 3, y: 1, direction: ragnarok_packets::Direction::South },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
        );
        assert!(!state.entities[0].idle);

        // Advance time past movement completion.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        let _result = state.tick(vec![], vec![]);
        assert!(state.entities[0].idle);
        assert_eq!(state.entities[0].tile_position, TilePosition { x: 3, y: 1 });
    }

    #[test]
    fn sim_state_buffered_pickup_fires_on_stop() {

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at index 0.
        let player_data = EntityData {
            entity_id: EntityId(1),
            movement_speed: 150,
            job_id: JobId(0),
            head: 1,
            position: WorldPosition { x: 0, y: 0, direction: ragnarok_packets::Direction::South },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data: player_data }]);

        // Add ground item that we want to pick up.
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 2, y: 0 },
            x_offset: 0,
            y_offset: 0,
        }]);

        // Start player moving and buffer a pickup.
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::PickUpItem { entity_id: EntityId(99) })],
            vec![NetworkEvent::PlayerMove {
                origin: WorldPosition { x: 0, y: 0, direction: ragnarok_packets::Direction::South },
                destination: WorldPosition { x: 2, y: 0, direction: ragnarok_packets::Direction::South },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
        );
        assert!(!state.entities[0].idle);
        assert!(state.buffered_action.is_some());

        // Advance past movement completion.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        let result = state.tick(vec![], vec![]);

        // Buffered action should have fired.
        assert!(state.buffered_action.is_none());
        assert_eq!(result.outgoing_commands.len(), 1);
        assert!(matches!(result.outgoing_commands[0], NetworkCommand::PickUpItem(EntityId(99))));
    }

    #[test]
    fn sim_state_change_map_clears_entities() {

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity.
        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition { x: 1, y: 1, direction: ragnarok_packets::Direction::South },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }]);
        assert_eq!(state.entities.len(), 1);

        // ChangeMap clears everything.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "prontera".to_string(),
                position: TilePosition { x: 100, y: 100 },
            }],
        );

        assert!(state.entities.is_empty());
        assert!(!state.ready);
        assert!(state.collision_data.is_none());
        // ChangeMap should be forwarded (main thread needs it for map loading).
        assert_eq!(result.forwarded_events.len(), 1);
    }

    #[test]
    fn sim_state_damage_stops_entity_movement() {

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add and move entity.
        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition { x: 0, y: 0, direction: ragnarok_packets::Direction::South },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }]);
        state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(42),
                origin: WorldPosition { x: 0, y: 0, direction: ragnarok_packets::Direction::South },
                destination: WorldPosition { x: 4, y: 4, direction: ragnarok_packets::Direction::South },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
        );
        assert!(!state.entities[0].idle);

        // Damage stops movement.
        state.tick(
            vec![],
            vec![NetworkEvent::DamageEffect {
                source_entity_id: EntityId(1),
                destination_entity_id: EntityId(42),
                damage_amount: Some(50),
                attack_duration: 500,
                is_critical: false,
            }],
        );
        assert!(state.entities[0].idle);
        assert!(state.entities[0].movement.is_none());
    }

    #[test]
    fn sim_state_buffered_attack_fires_and_rebuffers_with_auto_attack() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));
        state.auto_attack = true;

        // Add player.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);

        // Move player and buffer attack.
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::AttackEntity { entity_id: EntityId(99) })],
            vec![player_move_event(0, 0, 2, 0, 1000)],
        );

        // Advance past movement.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        let result = state.tick(vec![], vec![]);

        // Attack should fire.
        assert_eq!(result.outgoing_commands.len(), 1);
        // With auto_attack, sends ContinuousAttack (action type 7).
        assert!(matches!(result.outgoing_commands[0], NetworkCommand::PlayerContinuousAttack(EntityId(99))));

        // With auto_attack, action should be re-buffered.
        assert!(state.buffered_action.is_some());
        assert!(matches!(state.buffered_action, Some(BufferedAction::AttackEntity { entity_id: EntityId(99) })));
    }

    #[test]
    fn sim_state_buffered_attack_not_rebuffered_without_auto_attack() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));
        state.auto_attack = false;

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::AttackEntity { entity_id: EntityId(99) })],
            vec![player_move_event(0, 0, 2, 0, 1000)],
        );

        state.set_tick(ragnarok_packets::ClientTick(10000));
        let result = state.tick(vec![], vec![]);

        assert_eq!(result.outgoing_commands.len(), 1);
        // Without auto_attack, action should NOT be re-buffered.
        assert!(state.buffered_action.is_none());
    }

    #[test]
    fn sim_state_remove_entity_clears_buffered_action_only_for_target() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);
        state.tick(vec![], vec![add_entity_event(EntityId(42), 2, 2, 200)]);
        state.tick(vec![], vec![add_entity_event(EntityId(99), 3, 3, 200)]);

        // Buffer attack on entity 42.
        state.process_commands(vec![
            SimThreadCommand::SetBufferedAction(BufferedAction::AttackEntity { entity_id: EntityId(42) }),
        ].into_iter());

        // Remove entity 99 (not the target).
        state.tick(vec![], vec![NetworkEvent::RemoveEntity {
            entity_id: EntityId(99),
            reason: ragnarok_packets::DisappearanceReason::Died,
        }]);

        // Buffered action should still exist (different entity removed).
        assert!(state.buffered_action.is_some());

        // Now remove the actual target.
        state.tick(vec![], vec![NetworkEvent::RemoveEntity {
            entity_id: EntityId(42),
            reason: ragnarok_packets::DisappearanceReason::Died,
        }]);

        // Now it should be cleared.
        assert!(state.buffered_action.is_none());
    }

    #[test]
    fn sim_state_re_announced_entity_updates_movement() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity (stationary).
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)]);
        assert!(state.entities[0].idle);

        // Re-announce with destination (MovingEntityAppearPacket).
        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition { x: 1, y: 1, direction: ragnarok_packets::Direction::South },
            destination: Some(WorldPosition { x: 3, y: 3, direction: ragnarok_packets::Direction::South }),
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }]);

        // Entity should now be moving.
        assert!(!state.entities[0].idle);
        assert!(state.entities[0].movement.is_some());
    }

    #[test]
    fn sim_state_player_move_targets_first_entity() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player (index 0) and NPC (index 1).
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);
        state.tick(vec![], vec![add_entity_event(EntityId(42), 3, 3, 200)]);

        // PlayerMove should target first entity (player).
        state.tick(vec![], vec![player_move_event(0, 0, 2, 0, 1000)]);

        assert!(!state.entities[0].idle); // Player is moving.
        assert!(state.entities[1].idle);  // NPC is not affected.
    }

    #[test]
    fn sim_state_buffered_pickup_skipped_if_item_removed() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player and a ground item.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 3, y: 0 },
            x_offset: 0,
            y_offset: 0,
        }]);
        assert!(state.ground_items.contains_key(&EntityId(99)));

        // Start moving toward item with buffered pickup.
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::PickUpItem { entity_id: EntityId(99) })],
            vec![player_move_event(0, 0, 3, 0, 1000)],
        );

        // Someone else picks up the item before we arrive.
        state.tick(vec![], vec![NetworkEvent::RemoveGroundItem { entity_id: EntityId(99) }]);
        assert!(!state.ground_items.contains_key(&EntityId(99)));

        // Player arrives -- buffered pickup should NOT fire (item gone).
        state.set_tick(ragnarok_packets::ClientTick(10000));
        let result = state.tick(vec![], vec![]);

        // No outgoing PickUpItem command.
        assert!(result.outgoing_commands.is_empty());
    }

    #[test]
    fn sim_state_ground_items_cleared_on_map_change() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 1, y: 1 },
            x_offset: 0,
            y_offset: 0,
        }]);
        assert_eq!(state.ground_items.len(), 1);

        state.tick(vec![], vec![NetworkEvent::ChangeMap {
            map_name: "prontera".to_string(),
            position: TilePosition { x: 100, y: 100 },
        }]);
        assert!(state.ground_items.is_empty());
    }

    #[test]
    fn sim_state_pickup_request_in_range_sends_directly() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at (1,1) and ground item at (1,2) -- adjacent.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)]);
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 1, y: 2 },
            x_offset: 0,
            y_offset: 0,
        }]);

        // Request pickup -- should send PickUpItem directly (in range).
        let result = state.tick(
            vec![SimThreadCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
        );
        assert!(result.outgoing_commands.iter().any(|c| matches!(c, NetworkCommand::PickUpItem(EntityId(99)))));
    }

    #[test]
    fn sim_state_pickup_request_out_of_range_walks_and_buffers() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at (0,0) and ground item at (4,0) -- far away.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 4, y: 0 },
            x_offset: 0,
            y_offset: 0,
        }]);

        // Request pickup -- should send PlayerMove and buffer pickup.
        let result = state.tick(
            vec![SimThreadCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
        );
        assert!(result.outgoing_commands.iter().any(|c| matches!(c, NetworkCommand::PlayerMove(_))));
        assert!(matches!(state.buffered_action, Some(BufferedAction::PickUpItem { entity_id: EntityId(99) })));
    }

    #[test]
    fn sim_state_attack_failed_walks_to_target() {
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);

        // Server says target is too far.
        let result = state.tick(vec![], vec![NetworkEvent::AttackFailed {
            target_entity_id: EntityId(42),
            target_position: TilePosition { x: 4, y: 0 },
            player_position: TilePosition { x: 0, y: 0 },
            attack_range: ragnarok_packets::AttackRange(1),
        }]);

        // Should send PlayerMove toward target.
        assert!(result.outgoing_commands.iter().any(|c| matches!(c, NetworkCommand::PlayerMove(_))));
        // Should buffer attack.
        assert!(matches!(state.buffered_action, Some(BufferedAction::AttackEntity { entity_id: EntityId(42) })));
    }

    // ── End-to-end lifecycle tests via SimOrchestrator::pump() ──

    use crate::{LobbyState, SimMode, SimOrchestrator};

    fn new_orch() -> SimOrchestrator {
        SimOrchestrator::new(crate::new_shared_game_state())
    }

    fn drain_forwarded(orch: &SimOrchestrator) -> Vec<NetworkEvent> {
        std::mem::take(&mut orch.shared_state().write().unwrap().forwarded_events)
    }

    fn login_connected_event() -> NetworkEvent {
        NetworkEvent::LoginServerConnected {
            login_data: korangar_networking::LoginServerLoginData {
                account_id: ragnarok_packets::AccountId(1),
                login_id1: 0,
                login_id2: 0,
                sex: ragnarok_packets::Sex::Male,
            },
            character_servers: Vec::new(),
        }
    }

    fn char_server_connected_event() -> NetworkEvent {
        NetworkEvent::CharacterServerConnected { normal_slot_count: 3 }
    }

    fn character_selected_event() -> NetworkEvent {
        NetworkEvent::CharacterSelected {
            login_data: korangar_networking::CharacterServerLoginData {
                server_ip: std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                server_port: 6121,
                character_id: ragnarok_packets::CharacterId(1),
            },
        }
    }

    #[test]
    fn lifecycle_starts_disconnected() {
        let orch = new_orch();
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_login_connects() {
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()]);

        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));
        // LoginServerConnected is consumed by the sim, not forwarded.
        assert!(drain_forwarded(&orch).is_empty());
    }

    #[test]
    fn lifecycle_login_fails_stays_disconnected() {
        let mut orch = new_orch();
        orch.pump(vec![], vec![NetworkEvent::LoginServerConnectionFailed {
            reason: korangar_networking::UnifiedLoginFailedReason::ServerClosed,
            message: "closed",
        }]);

        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_login_to_character_server() {
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()]);
        drain_forwarded(&orch);

        orch.pump(vec![], vec![char_server_connected_event()]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        assert!(drain_forwarded(&orch).is_empty());


    }

    #[test]
    fn lifecycle_char_server_disconnect_returns_to_login() {
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()]);
        orch.pump(vec![], vec![char_server_connected_event()]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        orch.pump(vec![], vec![NetworkEvent::CharacterServerDisconnected {
            reason: korangar_networking::DisconnectReason::ClosedByClient,
        }]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_full_login_to_map() {
        let mut orch = new_orch();

        // Step 1: Connect to login server.
        orch.pump(vec![], vec![login_connected_event()]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));

        // Step 2: Connect to character server.
        orch.pump(vec![], vec![char_server_connected_event()]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        // Step 3: Select character → transitions to Map.
        orch.pump(vec![], vec![character_selected_event()]);
        assert!(matches!(orch.mode, SimMode::Map(_)));

    }

    #[test]
    fn lifecycle_map_disconnect_returns_to_lobby() {
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()]);
        orch.pump(vec![], vec![char_server_connected_event()]);
        orch.pump(vec![], vec![character_selected_event()]);
        assert!(matches!(orch.mode, SimMode::Map(_)));
        drain_forwarded(&orch);

        // Map server disconnects.
        orch.pump(vec![], vec![NetworkEvent::MapServerDisconnected {
            reason: korangar_networking::DisconnectReason::ClosedByClient,
        }]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_char_disconnect_during_map_stays_in_map() {
        let mut orch = new_orch();
        orch.pump(vec![], vec![character_selected_event()]);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // CharacterServerDisconnected is expected during char→map transition.
        orch.pump(vec![], vec![NetworkEvent::CharacterServerDisconnected {
            reason: korangar_networking::DisconnectReason::ClosedByClient,
        }]);
        assert!(matches!(orch.mode, SimMode::Map(_)));
    }

    #[test]
    fn lifecycle_logout_returns_to_lobby() {
        let mut orch = new_orch();
        orch.pump(vec![], vec![character_selected_event()]);
        assert!(matches!(orch.mode, SimMode::Map(_)));
        drain_forwarded(&orch);

        orch.pump(vec![], vec![NetworkEvent::LoggedOut]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_full_round_trip() {
        let mut orch = new_orch();

        // Login → CharacterServer → Map.
        orch.pump(vec![], vec![login_connected_event()]);
        orch.pump(vec![], vec![char_server_connected_event()]);
        orch.pump(vec![], vec![character_selected_event()]);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // Disconnect → back to Lobby.
        orch.pump(vec![], vec![NetworkEvent::MapServerDisconnected {
            reason: korangar_networking::DisconnectReason::ClosedByClient,
        }]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));

        // Login again → Map again.
        orch.pump(vec![], vec![login_connected_event()]);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));
        orch.pump(vec![], vec![char_server_connected_event()]);
        orch.pump(vec![], vec![character_selected_event()]);
        assert!(matches!(orch.mode, SimMode::Map(_)));
    }

    // ── SimulationState tests (map-only) ─────────────────────

    #[test]
    fn sim_state_defers_map_events_without_collision_data() {
        let mut state = SimulationState::default();
        state.set_tick(ragnarok_packets::ClientTick(1000));
        // No collision data set.

        // Entity event should be deferred, not forwarded.
        let result = state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)]);
        assert!(result.forwarded_events.is_empty());
        assert!(result.notifications.is_empty());
        assert!(!state.deferred_events.is_empty());

        // Once collision data arrives, deferred events are processed.
        state.collision_data = Some(test_collision_5x5());
        let result = state.tick(vec![], vec![]);
        assert!(result.notifications.iter().any(|n| matches!(n, crate::SimulationNotification::EntityCreated { .. })));
        assert!(state.deferred_events.is_empty());
    }

    // ── Shared state tests ────────────────────────────────────

    #[test]
    fn shared_state_inventory_set() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let items = vec![
            InventoryItem {
                metadata: NoMetadata,
                index: InventoryIndex(0),
                item_id: ItemId(501),
                item_type: 0,
                slot: [0; 4],
                hire_expiration_date: 0,
                details: InventoryItemDetails::Regular {
                    amount: 10,
                    equipped_position: EquipPosition::empty(),
                    flags: ragnarok_packets::RegularItemFlags::empty(),
                },
            },
        ];

        state.tick(vec![], vec![NetworkEvent::SetInventory { items: items.clone() }]);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.inventory.len(), 1);
        assert_eq!(shared.inventory[0].item_id, ItemId(501));
    }

    #[test]
    fn shared_state_inventory_add_and_remove() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Set initial inventory.
        let items = vec![
            InventoryItem {
                metadata: NoMetadata,
                index: InventoryIndex(0),
                item_id: ItemId(501),
                item_type: 0,
                slot: [0; 4],
                hire_expiration_date: 0,
                details: InventoryItemDetails::Regular {
                    amount: 5,
                    equipped_position: EquipPosition::empty(),
                    flags: ragnarok_packets::RegularItemFlags::empty(),
                },
            },
        ];
        state.tick(vec![], vec![NetworkEvent::SetInventory { items }]);

        // Add more of the same item.
        let add_item = InventoryItem {
            metadata: NoMetadata,
            index: InventoryIndex(0),
            item_id: ItemId(501),
            item_type: 0,
            slot: [0; 4],
            hire_expiration_date: 0,
            details: InventoryItemDetails::Regular {
                amount: 3,
                equipped_position: EquipPosition::empty(),
                flags: ragnarok_packets::RegularItemFlags::empty(),
            },
        };
        state.tick(vec![], vec![NetworkEvent::IventoryItemAdded { item: add_item }]);

        {
            let shared = state.shared_state.read().unwrap();
            assert_eq!(shared.inventory.len(), 1);
            if let InventoryItemDetails::Regular { amount, .. } = &shared.inventory[0].details {
                assert_eq!(*amount, 8); // 5 + 3
            } else {
                panic!("expected Regular item");
            }
        }

        // Remove some.
        state.tick(vec![], vec![NetworkEvent::InventoryItemRemoved {
            index: InventoryIndex(0),
            amount: 6,
            reason: ragnarok_packets::RemoveItemReason::Normal,
        }]);

        {
            let shared = state.shared_state.read().unwrap();
            assert_eq!(shared.inventory.len(), 1);
            if let InventoryItemDetails::Regular { amount, .. } = &shared.inventory[0].details {
                assert_eq!(*amount, 2); // 8 - 6
            } else {
                panic!("expected Regular item");
            }
        }

        // Remove all remaining.
        state.tick(vec![], vec![NetworkEvent::InventoryItemRemoved {
            index: InventoryIndex(0),
            amount: 2,
            reason: ragnarok_packets::RemoveItemReason::Normal,
        }]);

        let shared = state.shared_state.read().unwrap();
        assert!(shared.inventory.is_empty());
    }

    // ── Test helpers ──────────────────────────────────────────

    fn add_entity_event(id: EntityId, x: u16, y: u16, speed: u16) -> NetworkEvent {
        NetworkEvent::AddEntity {
            entity_data: EntityData {
                entity_id: id,
                movement_speed: speed,
                job_id: JobId(1002),
                head: 1,
                position: WorldPosition { x, y, direction: ragnarok_packets::Direction::South },
                destination: None,
                health_points: 100,
                maximum_health_points: 100,
                head_direction: 0,
                sex: Sex::Male,
            },
        }
    }

    fn player_move_event(ox: u16, oy: u16, dx: u16, dy: u16, timestamp: u32) -> NetworkEvent {
        NetworkEvent::PlayerMove {
            origin: WorldPosition { x: ox, y: oy, direction: ragnarok_packets::Direction::South },
            destination: WorldPosition { x: dx, y: dy, direction: ragnarok_packets::Direction::South },
            starting_timestamp: ragnarok_packets::ClientTick(timestamp),
        }
    }
}
