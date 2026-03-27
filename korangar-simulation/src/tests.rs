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
    use crate::network_command::{MockNetworkSender, NetworkCommand, NetworkSender};
    use crate::sim_thread::{BufferedAction, SimThreadCommand};
    use crate::simulation_state::SimulationState;

    fn new_mock_net() -> MockNetworkSender {
        MockNetworkSender::default()
    }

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
        let mut net = new_mock_net();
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

        let result = state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);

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
        let mut net = new_mock_net();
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
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);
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
            &mut net,
        );

        assert!(!state.entities[0].idle);
        assert!(state.entities[0].movement.is_some());
    }

    #[test]
    fn sim_state_entity_completes_movement() {
        let mut net = new_mock_net();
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
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);
        state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(42),
                origin: WorldPosition { x: 1, y: 1, direction: ragnarok_packets::Direction::South },
                destination: WorldPosition { x: 3, y: 1, direction: ragnarok_packets::Direction::South },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );
        assert!(!state.entities[0].idle);

        // Advance time past movement completion.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        let _result = state.tick(vec![], vec![], &mut net);
        assert!(state.entities[0].idle);
        assert_eq!(state.entities[0].tile_position, TilePosition { x: 3, y: 1 });
    }

    #[test]
    fn sim_state_buffered_pickup_fires_on_stop() {
        let mut net = new_mock_net();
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
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data: player_data }], &mut net);

        // Add ground item that we want to pick up.
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 2, y: 0 },
            x_offset: 0,
            y_offset: 0,
        }], &mut net);

        // Start player moving and buffer a pickup.
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::PickUpItem { entity_id: EntityId(99) })],
            vec![NetworkEvent::PlayerMove {
                origin: WorldPosition { x: 0, y: 0, direction: ragnarok_packets::Direction::South },
                destination: WorldPosition { x: 2, y: 0, direction: ragnarok_packets::Direction::South },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );
        assert!(!state.entities[0].idle);
        assert!(state.buffered_action.is_some());

        // Advance past movement completion.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.drain();
        let _result = state.tick(vec![], vec![], &mut net);

        // Buffered action should have fired.
        assert!(state.buffered_action.is_none());
        assert_eq!(net.commands.len(), 1);
        assert!(matches!(net.commands[0], NetworkCommand::PickUpItem(EntityId(99))));
    }

    #[test]
    fn sim_state_change_map_clears_entities() {
        let mut net = new_mock_net();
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
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);
        assert_eq!(state.entities.len(), 1);

        // ChangeMap clears everything.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "prontera".to_string(),
                position: TilePosition { x: 100, y: 100 },
            }],
            &mut net,
        );

        assert!(state.entities.is_empty());
        assert!(!state.ready);
        assert!(state.collision_data.is_none());
        // ChangeMap should be forwarded (main thread needs it for map loading).
        assert_eq!(result.forwarded_events.len(), 1);
    }

    #[test]
    fn sim_state_damage_stops_entity_movement() {
        let mut net = new_mock_net();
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
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);
        state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(42),
                origin: WorldPosition { x: 0, y: 0, direction: ragnarok_packets::Direction::South },
                destination: WorldPosition { x: 4, y: 4, direction: ragnarok_packets::Direction::South },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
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
            &mut net,
        );
        assert!(state.entities[0].idle);
        assert!(state.entities[0].movement.is_none());
    }

    #[test]
    fn sim_state_buffered_attack_fires_and_rebuffers_with_auto_attack() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));
        state.auto_attack = true;

        // Add player.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);

        // Move player and buffer attack.
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::AttackEntity { entity_id: EntityId(99) })],
            vec![player_move_event(0, 0, 2, 0, 1000)],
            &mut net,
        );

        // Advance past movement.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.drain();
        let _result = state.tick(vec![], vec![], &mut net);

        // Attack should fire.
        assert_eq!(net.commands.len(), 1);
        // With auto_attack, sends ContinuousAttack (action type 7).
        assert!(matches!(net.commands[0], NetworkCommand::PlayerContinuousAttack(EntityId(99))));

        // With auto_attack, action should be re-buffered.
        assert!(state.buffered_action.is_some());
        assert!(matches!(state.buffered_action, Some(BufferedAction::AttackEntity { entity_id: EntityId(99) })));
    }

    #[test]
    fn sim_state_buffered_attack_not_rebuffered_without_auto_attack() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));
        state.auto_attack = false;

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::AttackEntity { entity_id: EntityId(99) })],
            vec![player_move_event(0, 0, 2, 0, 1000)],
            &mut net,
        );

        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.drain();
        let _result = state.tick(vec![], vec![], &mut net);

        assert_eq!(net.commands.len(), 1);
        // Without auto_attack, action should NOT be re-buffered.
        assert!(state.buffered_action.is_none());
    }

    #[test]
    fn sim_state_remove_entity_clears_buffered_action_only_for_target() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        state.tick(vec![], vec![add_entity_event(EntityId(42), 2, 2, 200)], &mut net);
        state.tick(vec![], vec![add_entity_event(EntityId(99), 3, 3, 200)], &mut net);

        // Buffer attack on entity 42.
        state.process_commands(vec![
            SimThreadCommand::SetBufferedAction(BufferedAction::AttackEntity { entity_id: EntityId(42) }),
        ].into_iter(), &mut net);

        // Remove entity 99 (not the target).
        state.tick(vec![], vec![NetworkEvent::RemoveEntity {
            entity_id: EntityId(99),
            reason: ragnarok_packets::DisappearanceReason::Died,
        }], &mut net);

        // Buffered action should still exist (different entity removed).
        assert!(state.buffered_action.is_some());

        // Now remove the actual target.
        state.tick(vec![], vec![NetworkEvent::RemoveEntity {
            entity_id: EntityId(42),
            reason: ragnarok_packets::DisappearanceReason::Died,
        }], &mut net);

        // Now it should be cleared.
        assert!(state.buffered_action.is_none());
    }

    #[test]
    fn sim_state_re_announced_entity_updates_movement() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity (stationary).
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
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
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);

        // Entity should now be moving.
        assert!(!state.entities[0].idle);
        assert!(state.entities[0].movement.is_some());
    }

    #[test]
    fn sim_state_player_move_targets_first_entity() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player (index 0) and NPC (index 1).
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        state.tick(vec![], vec![add_entity_event(EntityId(42), 3, 3, 200)], &mut net);

        // PlayerMove should target first entity (player).
        state.tick(vec![], vec![player_move_event(0, 0, 2, 0, 1000)], &mut net);

        assert!(!state.entities[0].idle); // Player is moving.
        assert!(state.entities[1].idle);  // NPC is not affected.
    }

    #[test]
    fn sim_state_buffered_pickup_skipped_if_item_removed() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player and a ground item.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 3, y: 0 },
            x_offset: 0,
            y_offset: 0,
        }], &mut net);
        assert!(state.ground_items.contains_key(&EntityId(99)));

        // Start moving toward item with buffered pickup.
        state.tick(
            vec![SimThreadCommand::SetBufferedAction(BufferedAction::PickUpItem { entity_id: EntityId(99) })],
            vec![player_move_event(0, 0, 3, 0, 1000)],
            &mut net,
        );

        // Someone else picks up the item before we arrive.
        state.tick(vec![], vec![NetworkEvent::RemoveGroundItem { entity_id: EntityId(99) }], &mut net);
        assert!(!state.ground_items.contains_key(&EntityId(99)));

        // Player arrives -- buffered pickup should NOT fire (item gone).
        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.drain();
        let _result = state.tick(vec![], vec![], &mut net);

        // No outgoing PickUpItem command.
        assert!(net.commands.is_empty());
    }

    #[test]
    fn sim_state_ground_items_cleared_on_map_change() {
        let mut net = new_mock_net();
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
        }], &mut net);
        assert_eq!(state.ground_items.len(), 1);

        state.tick(vec![], vec![NetworkEvent::ChangeMap {
            map_name: "prontera".to_string(),
            position: TilePosition { x: 100, y: 100 },
        }], &mut net);
        assert!(state.ground_items.is_empty());
    }

    #[test]
    fn sim_state_pickup_request_in_range_sends_directly() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at (1,1) and ground item at (1,2) -- adjacent.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)], &mut net);
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 1, y: 2 },
            x_offset: 0,
            y_offset: 0,
        }], &mut net);

        // Request pickup -- should send PickUpItem directly (in range).
        net.drain();
        let _result = state.tick(
            vec![SimThreadCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
            &mut net,
        );
        assert!(net.commands.iter().any(|c| matches!(c, NetworkCommand::PickUpItem(EntityId(99)))));
    }

    #[test]
    fn sim_state_pickup_request_out_of_range_walks_and_buffers() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at (0,0) and ground item at (4,0) -- far away.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 4, y: 0 },
            x_offset: 0,
            y_offset: 0,
        }], &mut net);

        // Request pickup -- should send PlayerMove and buffer pickup.
        net.drain();
        let _result = state.tick(
            vec![SimThreadCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
            &mut net,
        );
        assert!(net.commands.iter().any(|c| matches!(c, NetworkCommand::PlayerMove(_))));
        assert!(matches!(state.buffered_action, Some(BufferedAction::PickUpItem { entity_id: EntityId(99) })));
    }

    #[test]
    fn sim_state_attack_failed_walks_to_target() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);

        // Server says target is too far.
        net.drain();
        let _result = state.tick(vec![], vec![NetworkEvent::AttackFailed {
            target_entity_id: EntityId(42),
            target_position: TilePosition { x: 4, y: 0 },
            player_position: TilePosition { x: 0, y: 0 },
            attack_range: ragnarok_packets::AttackRange(1),
        }], &mut net);

        // Should send PlayerMove toward target.
        assert!(net.commands.iter().any(|c| matches!(c, NetworkCommand::PlayerMove(_))));
        // Should buffer attack.
        assert!(matches!(state.buffered_action, Some(BufferedAction::AttackEntity { entity_id: EntityId(42) })));
    }

    // ── End-to-end lifecycle tests via SimOrchestrator::pump() ──

    use crate::{LobbyState, SimMode, SimOrchestrator};

    fn new_orch() -> SimOrchestrator {
        SimOrchestrator::new(crate::new_shared_game_state(), crate::new_shared_lobby_state())
    }

    fn drain_forwarded(orch: &SimOrchestrator) -> Vec<NetworkEvent> {
        std::mem::take(&mut orch.shared_game_state().write().unwrap().forwarded_events)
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

    fn character_list_event() -> NetworkEvent {
        NetworkEvent::CharacterList {
            characters: vec![ragnarok_packets::CharacterInformation {
                character_id: ragnarok_packets::CharacterId(1),
                name: "TestChar".to_string(),
                experience: 0, money: 0, job_experience: 0, job_level: 1,
                body_state: 0, health_state: 0, effect_state: 0, virtue: 0, honor: 0,
                stat_points: 0, health_points: 100, maximum_health_points: 100,
                spell_points: 50, maximum_spell_points: 50, movement_speed: 150,
                job_id: ragnarok_packets::JobId(0), head: 0, body: 0, weapon: 0,
                base_level: 1, sp_point: 0, accessory: 0, shield: 0,
                accessory2: 0, accessory3: 0, head_palette: 0, body_palette: 0,
                strength: 1, agility: 1, vitality: 1, intelligence: 1,
                dexterity: 1, luck: 1, character_number: 0, hair_color: 0,
                b_is_changed_char: 0, map_name: "prontera.gat".to_string(),
                deletion_reverse_date: 0, robe_palette: 0,
                character_slot_change_count: 0, character_name_change_count: 0,
                sex: ragnarok_packets::Sex::Male,
            }],
        }
    }

    /// Helper: pump through full lobby → map transition.
    fn enter_map(orch: &mut SimOrchestrator, net: &mut impl NetworkSender) {
        orch.pump(vec![], vec![login_connected_event()], net);
        orch.pump(vec![], vec![char_server_connected_event()], net);
        orch.pump(vec![], vec![character_list_event()], net);
        orch.pump(vec![], vec![character_selected_event()], net);
        assert!(matches!(orch.mode, SimMode::Map(_)));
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
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);

        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));
        // LoginServerConnected is consumed by the sim, not forwarded.
        assert!(drain_forwarded(&orch).is_empty());
    }

    #[test]
    fn lifecycle_login_fails_stays_disconnected() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![NetworkEvent::LoginServerConnectionFailed {
            reason: korangar_networking::UnifiedLoginFailedReason::ServerClosed,
            message: "closed",
        }], &mut net);

        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_login_to_character_server() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        drain_forwarded(&orch);

        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        assert!(drain_forwarded(&orch).is_empty());


    }

    #[test]
    fn lifecycle_char_server_disconnect_returns_to_login() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        orch.pump(vec![], vec![NetworkEvent::CharacterServerDisconnected {
            reason: korangar_networking::DisconnectReason::ClosedByClient,
        }], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_full_login_to_map() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        // Step 1: Connect to login server.
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));

        // Step 2: Connect to character server.
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        // Step 3: Select character → transitions to Map.
        enter_map(&mut orch, &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));

    }

    #[test]
    fn lifecycle_map_disconnect_returns_to_lobby() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        enter_map(&mut orch, &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));
        drain_forwarded(&orch);

        // Unexpected map server disconnect returns to lobby.
        orch.pump(vec![], vec![NetworkEvent::MapServerDisconnected {
            reason: korangar_networking::DisconnectReason::ConnectionError,
        }], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_char_disconnect_during_map_stays_in_map() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        enter_map(&mut orch, &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // CharacterServerDisconnected is expected during char→map transition.
        orch.pump(vec![], vec![NetworkEvent::CharacterServerDisconnected {
            reason: korangar_networking::DisconnectReason::ClosedByClient,
        }], &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));
    }

    #[test]
    fn lifecycle_logout_returns_to_lobby() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        enter_map(&mut orch, &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));
        drain_forwarded(&orch);

        orch.pump(vec![], vec![NetworkEvent::LoggedOut], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_logout_clears_shared_game_state() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        // Enter map mode with collision data, ready, and entities.
        enter_map(&mut orch, &mut net);
        if let SimMode::Map(state) = &mut orch.mode {
            state.collision_data = Some(test_collision_5x5());
            state.ready = true;
            state.set_tick(ragnarok_packets::ClientTick(1000));
        }
        orch.pump(vec![], vec![add_entity_event(EntityId(100), 1, 1, 200)], &mut net);

        // Verify shared state has entities and is ready.
        {
            let shared = orch.shared_game_state().read().unwrap();
            assert!(!shared.entity_states.is_empty());
            assert!(shared.ready);
        }

        // Logout → shared state should be cleared by the map handler.
        orch.pump(vec![], vec![NetworkEvent::LoggedOut], &mut net);

        {
            let shared = orch.shared_game_state().read().unwrap();
            assert!(shared.entity_states.is_empty(), "entity_states should be empty after logout");
            assert!(!shared.ready, "ready should be false after logout");
        }
    }

    #[test]
    fn lifecycle_map_disconnect_clears_shared_game_state() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        enter_map(&mut orch, &mut net);
        if let SimMode::Map(state) = &mut orch.mode {
            state.collision_data = Some(test_collision_5x5());
            state.ready = true;
            state.set_tick(ragnarok_packets::ClientTick(1000));
        }
        orch.pump(vec![], vec![add_entity_event(EntityId(100), 1, 1, 200)], &mut net);

        // Unexpected map server disconnect.
        orch.pump(vec![], vec![NetworkEvent::MapServerDisconnected {
            reason: korangar_networking::DisconnectReason::ConnectionError,
        }], &mut net);

        {
            let shared = orch.shared_game_state().read().unwrap();
            assert!(shared.entity_states.is_empty(), "entity_states should be empty after disconnect");
            assert!(!shared.ready, "ready should be false after disconnect");
        }
    }

    #[test]
    fn lifecycle_full_round_trip() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        // Login → CharacterServer → Map.
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        enter_map(&mut orch, &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // Logout → back to Lobby.
        orch.pump(vec![], vec![NetworkEvent::LoggedOut], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));

        // Login again → Map again.
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        enter_map(&mut orch, &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));
    }

    #[test]
    fn lifecycle_char_server_connection_failed() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));

        // Character server connection fails → back to Disconnected.
        orch.pump(vec![], vec![NetworkEvent::CharacterServerConnectionFailed {
            message: "Connection refused",
            reason: ragnarok_packets::LoginFailedReason::ServerClosed,
        }], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_char_selection_failed() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        // Character selection fails → stays in CharacterServer.
        orch.pump(vec![], vec![NetworkEvent::CharacterSelectionFailed {
            message: "Rejected",
            reason: korangar_networking::UnifiedCharacterSelectionFailedReason::RejectedFromServer,
        }], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));
    }

    #[test]
    fn lifecycle_login_server_unexpected_disconnect() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));

        // Unexpected disconnect → back to Disconnected.
        orch.pump(vec![], vec![NetworkEvent::LoginServerDisconnected {
            reason: korangar_networking::DisconnectReason::ConnectionError,
        }], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_multiple_round_trips() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        for _ in 0..3 {
            // Login → CharacterServer → Map.
            orch.pump(vec![], vec![login_connected_event()], &mut net);
            orch.pump(vec![], vec![char_server_connected_event()], &mut net);
            orch.pump(vec![], vec![character_list_event()], &mut net);
            enter_map(&mut orch, &mut net);
            assert!(matches!(orch.mode, SimMode::Map(_)));

            // Logout → Lobby.
            orch.pump(vec![], vec![NetworkEvent::LoggedOut], &mut net);
            assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));
        }
    }

    #[test]
    fn lifecycle_lobby_state_changed_notifications_emitted() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        // Login → should emit LobbyStateChanged.
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        let lobby_shared = orch.shared_lobby_state().read().unwrap();
        assert!(lobby_shared.notifications.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));
    }

    #[test]
    fn lifecycle_char_server_connected_does_not_emit_lobby_changed() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        // Login → emits LobbyStateChanged.
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        let notifs: Vec<_> = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));

        // CharacterServerConnected → does NOT emit LobbyStateChanged (waits for CharacterList).
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        let notifs: Vec<_> = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(!notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));

        // CharacterList → NOW emits LobbyStateChanged.
        orch.pump(vec![], vec![character_list_event()], &mut net);
        let notifs: Vec<_> = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));
    }

    // ── CharacterServerDisconnected(ClosedByClient) from char screen ──

    #[test]
    fn lifecycle_char_server_closed_by_client_emits_lobby_changed_and_disconnects_login() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        // Clear previous notifications and net commands.
        std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        net.drain();

        // User clicks Back → ClosedByClient.
        orch.pump(vec![], vec![NetworkEvent::CharacterServerDisconnected {
            reason: korangar_networking::DisconnectReason::ClosedByClient,
        }], &mut net);

        // Should go to Disconnected.
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));

        // Should emit LobbyStateChanged (not ChangeToLobby).
        let notifs = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));
        assert!(!notifs.iter().any(|n| matches!(n, crate::SimulationNotification::ChangeToLobby)));

        // Should send DisconnectFromLoginServer.
        assert!(net.commands.iter().any(|c| matches!(c, NetworkCommand::DisconnectFromLoginServer)));
    }

    // ── CharacterServerDisconnected(unexpected) from char screen ──

    #[test]
    fn lifecycle_char_server_unexpected_disconnect_emits_lobby_changed() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        net.drain();

        // Unexpected disconnect (connection error).
        orch.pump(vec![], vec![NetworkEvent::CharacterServerDisconnected {
            reason: korangar_networking::DisconnectReason::ConnectionError,
        }], &mut net);

        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));

        // Should emit LobbyStateChanged (not ChangeToLobby).
        let notifs = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));
        assert!(!notifs.iter().any(|n| matches!(n, crate::SimulationNotification::ChangeToLobby)));

        // Should NOT send DisconnectFromLoginServer (only ClosedByClient does that).
        assert!(!net.commands.iter().any(|c| matches!(c, NetworkCommand::DisconnectFromLoginServer)));
    }

    // ── CharacterCreated adds character to lobby state ──

    #[test]
    fn lifecycle_character_created_adds_to_lobby() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);

        // Verify we start with 1 character.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = &shared.lobby {
                assert_eq!(characters.len(), 1);
            } else {
                panic!("expected CharacterServer state");
            }
        }

        std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);

        // Create a new character.
        let new_char = ragnarok_packets::CharacterInformation {
            character_id: ragnarok_packets::CharacterId(2),
            name: "NewChar".to_string(),
            experience: 0, money: 0, job_experience: 0, job_level: 1,
            body_state: 0, health_state: 0, effect_state: 0, virtue: 0, honor: 0,
            stat_points: 0, health_points: 100, maximum_health_points: 100,
            spell_points: 50, maximum_spell_points: 50, movement_speed: 150,
            job_id: ragnarok_packets::JobId(0), head: 0, body: 0, weapon: 0,
            base_level: 1, sp_point: 0, accessory: 0, shield: 0,
            accessory2: 0, accessory3: 0, head_palette: 0, body_palette: 0,
            strength: 1, agility: 1, vitality: 1, intelligence: 1,
            dexterity: 1, luck: 1, character_number: 1, hair_color: 0,
            b_is_changed_char: 0, map_name: "prontera.gat".to_string(),
            deletion_reverse_date: 0, robe_palette: 0,
            character_slot_change_count: 0, character_name_change_count: 0,
            sex: ragnarok_packets::Sex::Male,
        };
        orch.pump(vec![], vec![NetworkEvent::CharacterCreated {
            character_information: new_char,
        }], &mut net);

        // Should now have 2 characters in shared lobby state.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = &shared.lobby {
                assert_eq!(characters.len(), 2);
                assert_eq!(characters[1].character_id, ragnarok_packets::CharacterId(2));
            } else {
                panic!("expected CharacterServer state");
            }
        }

        // Should emit LobbyStateChanged.
        let notifs = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));
    }

    // ── CharacterDeleted emits LobbyStateChanged ──

    #[test]
    fn lifecycle_character_deleted_emits_lobby_changed() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);

        std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);

        orch.pump(vec![], vec![NetworkEvent::CharacterDeleted], &mut net);

        let notifs = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));
    }

    // ── CharacterSlotSwitched emits LobbyStateChanged ──

    #[test]
    fn lifecycle_character_slot_switched_emits_lobby_changed() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);
        orch.pump(vec![], vec![character_list_event()], &mut net);

        std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);

        orch.pump(vec![], vec![NetworkEvent::CharacterSlotSwitched], &mut net);

        let notifs = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.iter().any(|n| matches!(n, crate::SimulationNotification::LobbyStateChanged)));
    }

    // ── AccountId is ignored (no state change) ──

    #[test]
    fn lifecycle_account_id_ignored() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));

        std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);

        orch.pump(vec![], vec![NetworkEvent::AccountId {
            account_id: ragnarok_packets::AccountId(999),
        }], &mut net);

        // State should not change.
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::LoginServer { .. })));

        // No notifications emitted.
        let notifs = std::mem::take(&mut orch.shared_lobby_state().write().unwrap().notifications);
        assert!(notifs.is_empty());
    }

    // ── Network commands in Lobby mode are sent via NetworkSender ──

    #[test]
    fn lifecycle_lobby_network_commands_sent() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        // Send a ConnectToLoginServer command while in Lobby mode.
        let cmd = SimThreadCommand::Network(NetworkCommand::ConnectToLoginServer {
            address: "127.0.0.1:6900".parse().unwrap(),
            username: "test".to_string(),
            password: "pass".to_string(),
            version: korangar_networking::SupportedPacketVersion::_20220406,
        });
        orch.pump(vec![cmd], vec![], &mut net);

        assert_eq!(net.commands.len(), 1);
        assert!(matches!(net.commands[0], NetworkCommand::ConnectToLoginServer { .. }));
    }

    // ── SavedConnection is populated when ConnectToCharacterServer is sent ──

    #[test]
    fn lifecycle_saved_connection_populated_on_connect_to_char_server() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        assert!(orch.saved_connection.is_none());

        let login_data = korangar_networking::LoginServerLoginData {
            account_id: ragnarok_packets::AccountId(1),
            login_id1: 100,
            login_id2: 200,
            sex: ragnarok_packets::Sex::Male,
        };
        let server = ragnarok_packets::CharacterServerInformation {
            server_ip: ragnarok_packets::ServerAddress([127u8, 0, 0, 1]),
            server_port: 6121,
            server_name: "TestServer".to_string(),
            user_count: 100,
            server_type: 0,
            display_new: 0,
            unknown: [0; 128],
        };

        let cmd = SimThreadCommand::Network(NetworkCommand::ConnectToCharacterServer {
            packet_version: korangar_networking::SupportedPacketVersion::_20220406,
            login_data,
            server: server.clone(),
        });
        orch.pump(vec![cmd], vec![], &mut net);

        assert!(orch.saved_connection.is_some());
        let saved = orch.saved_connection.as_ref().unwrap();
        assert_eq!(saved.login_data.account_id, ragnarok_packets::AccountId(1));
        assert_eq!(saved.login_data.login_id1, 100);
        assert_eq!(saved.character_server.server_name, "TestServer");
    }

    // ── After logout → reconnect: CharacterServerConnected uses saved_connection ──

    #[test]
    fn lifecycle_reconnect_after_logout_uses_saved_connection() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        // Full login → map flow, which populates saved_connection via enter_map helper.
        // We need to manually send ConnectToCharacterServer first to populate saved_connection.
        let login_data = korangar_networking::LoginServerLoginData {
            account_id: ragnarok_packets::AccountId(1),
            login_id1: 100,
            login_id2: 200,
            sex: ragnarok_packets::Sex::Male,
        };
        let server = ragnarok_packets::CharacterServerInformation {
            server_ip: ragnarok_packets::ServerAddress([127u8, 0, 0, 1]),
            server_port: 6121,
            server_name: "TestServer".to_string(),
            user_count: 100,
            server_type: 0,
            display_new: 0,
            unknown: [0; 128],
        };

        // Populate saved_connection.
        let cmd = SimThreadCommand::Network(NetworkCommand::ConnectToCharacterServer {
            packet_version: korangar_networking::SupportedPacketVersion::_20220406,
            login_data,
            server,
        });
        orch.pump(vec![cmd], vec![], &mut net);
        assert!(orch.saved_connection.is_some());

        // Now go through the normal login flow to enter map.
        enter_map(&mut orch, &mut net);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // Logout.
        orch.pump(vec![], vec![NetworkEvent::LoggedOut], &mut net);
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::Disconnected)));

        // After logout, the orchestrator should have sent ConnectToCharacterServer
        // using the saved credentials.
        assert!(net.commands.iter().any(|c| matches!(c, NetworkCommand::ConnectToCharacterServer { .. })));

        // Now simulate the char server responding with CharacterServerConnected
        // from Disconnected state (reconnect flow).
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);

        // Should transition to CharacterServer state using saved login_data.
        assert!(matches!(orch.mode, SimMode::Lobby(LobbyState::CharacterServer { .. })));

        // Verify the login_data in the CharacterServer state came from saved_connection.
        if let SimMode::Lobby(LobbyState::CharacterServer { login_data, .. }) = &orch.mode {
            assert_eq!(login_data.login_id1, 100);
            assert_eq!(login_data.login_id2, 200);
        } else {
            panic!("expected CharacterServer state");
        }
    }

    // ── CharacterList populates characters in shared lobby state ──

    #[test]
    fn lifecycle_character_list_populates_shared_lobby_state() {
        let mut net = new_mock_net();
        let mut orch = new_orch();
        orch.pump(vec![], vec![login_connected_event()], &mut net);
        orch.pump(vec![], vec![char_server_connected_event()], &mut net);

        // Before CharacterList, shared state should have empty characters.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = &shared.lobby {
                assert!(characters.is_empty());
            } else {
                panic!("expected CharacterServer state");
            }
        }

        // Receive CharacterList.
        orch.pump(vec![], vec![character_list_event()], &mut net);

        // Shared state should now have the character.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = &shared.lobby {
                assert_eq!(characters.len(), 1);
                assert_eq!(characters[0].name, "TestChar");
            } else {
                panic!("expected CharacterServer state");
            }
        }
    }

    // ── LoginServerConnected stores login_data and character_servers in lobby state ──

    #[test]
    fn lifecycle_login_connected_stores_data_in_shared_lobby_state() {
        let mut net = new_mock_net();
        let mut orch = new_orch();

        let login_event = NetworkEvent::LoginServerConnected {
            login_data: korangar_networking::LoginServerLoginData {
                account_id: ragnarok_packets::AccountId(42),
                login_id1: 111,
                login_id2: 222,
                sex: ragnarok_packets::Sex::Female,
            },
            character_servers: vec![ragnarok_packets::CharacterServerInformation {
                server_ip: ragnarok_packets::ServerAddress([127u8, 0, 0, 1]),
                server_port: 6121,
                server_name: "MyServer".to_string(),
                user_count: 50,
                server_type: 0,
                display_new: 0,
                unknown: [0; 128],
            }],
        };
        orch.pump(vec![], vec![login_event], &mut net);

        // Verify shared lobby state has the login data and character servers.
        let shared = orch.shared_lobby_state().read().unwrap();
        if let LobbyState::LoginServer { login_data, character_servers } = &shared.lobby {
            assert_eq!(login_data.account_id, ragnarok_packets::AccountId(42));
            assert_eq!(login_data.login_id1, 111);
            assert_eq!(character_servers.len(), 1);
            assert_eq!(character_servers[0].server_name, "MyServer");
        } else {
            panic!("expected LoginServer state, got {:?}", match &shared.lobby {
                LobbyState::Disconnected => "Disconnected",
                LobbyState::LoginServer { .. } => "LoginServer",
                LobbyState::CharacterServer { .. } => "CharacterServer",
            });
        }
    }

    // ── SimulationState tests (map-only) ─────────────────────

    #[test]
    fn sim_state_defers_map_events_without_collision_data() {
        let mut net = new_mock_net();
        let mut state = SimulationState::default();
        state.set_tick(ragnarok_packets::ClientTick(1000));
        // No collision data set.

        // Entity event should be deferred, not forwarded.
        let result = state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        assert!(result.forwarded_events.is_empty());
        assert!(result.notifications.is_empty());
        assert!(!state.deferred_events.is_empty());

        // Once collision data arrives, deferred events are processed.
        state.collision_data = Some(test_collision_5x5());
        let result = state.tick(vec![], vec![], &mut net);
        assert!(result.notifications.iter().any(|n| matches!(n, crate::SimulationNotification::EntityCreated { .. })));
        assert!(state.deferred_events.is_empty());
    }

    // ── Shared state tests ────────────────────────────────────

    #[test]
    fn shared_state_inventory_set() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut net = new_mock_net();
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

        state.tick(vec![], vec![NetworkEvent::SetInventory { items: items.clone() }], &mut net);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.inventory.len(), 1);
        assert_eq!(shared.inventory[0].item_id, ItemId(501));
    }

    #[test]
    fn shared_state_inventory_add_and_remove() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut net = new_mock_net();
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
        state.tick(vec![], vec![NetworkEvent::SetInventory { items }], &mut net);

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
        state.tick(vec![], vec![NetworkEvent::IventoryItemAdded { item: add_item }], &mut net);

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
        }], &mut net);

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
        }], &mut net);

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
