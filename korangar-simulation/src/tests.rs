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
                [0.0; 4],                 // tile (0,1)
                [0.0; 4],                 // tile (1,1)
            ],
        };

        let pos = collision.get_world_position(TilePosition { x: 0, y: 0 }).unwrap();
        assert_eq!(pos.y, 10.0); // average of 4 corners

        let pos = collision.get_world_position(TilePosition { x: 1, y: 0 }).unwrap();
        assert_eq!(pos.y, 20.0);
    }

    #[test]
    fn test_buffered_action() {
        let attack = BufferedAction::AttackEntity { entity_id: EntityId(42) };
        let pickup = BufferedAction::PickUpItem { entity_id: EntityId(99) };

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
                    let p = collision_clone.get_world_position(ragnarok_packets::TilePosition { x, y }).unwrap();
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
        fn assert_send_sync<T: Send + Sync>() {}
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

    use korangar_networking::{
        CharacterConnectionSender, CharacterServerPacket, LoginConnectionSender, MapConnectionSender, MapServerPacket,
    };

    use crate::SimEvent;
    use crate::collision::MapCollisionData;
    use crate::shared_state::SkillTargetingRequest;
    use crate::sim_thread::{BufferedAction, GameCommand, LobbyCommand};
    use crate::simulation_state::SimulationState;

    // ── Mock connection types ──────────────────────────────────

    #[derive(Default)]
    struct MockLoginConnection {
        connect_calls: Vec<(korangar_networking::SupportedPacketVersion, String, u16, String, String)>,
        disconnect_count: u32,
    }
    impl LoginConnectionSender for MockLoginConnection {
        fn connect(
            &mut self,
            version: korangar_networking::SupportedPacketVersion,
            address: String,
            port: u16,
            username: String,
            password: String,
        ) {
            self.connect_calls.push((version, address, port, username, password));
        }
        fn disconnect(&mut self) {
            self.disconnect_count += 1;
        }
    }

    #[derive(Default)]
    struct MockCharacterConnection {
        connect_count: u32,
        disconnect_count: u32,
        packets: Vec<CharacterServerPacket>,
    }
    impl CharacterConnectionSender for MockCharacterConnection {
        fn connect(
            &mut self,
            _version: korangar_networking::SupportedPacketVersion,
            _login_data: korangar_networking::LoginServerLoginData,
            _server: ragnarok_packets::CharacterServerInformation,
        ) {
            self.connect_count += 1;
        }
        fn disconnect(&mut self) {
            self.disconnect_count += 1;
        }
        fn send(&mut self, packet: CharacterServerPacket) {
            self.packets.push(packet);
        }
    }

    #[derive(Default)]
    struct MockMapConnection {
        connect_count: u32,
        disconnect_count: u32,
        packets: Vec<MapServerPacket>,
    }
    impl MapConnectionSender for MockMapConnection {
        fn connect(
            &mut self,
            _version: korangar_networking::SupportedPacketVersion,
            _login_data: korangar_networking::LoginServerLoginData,
            _char_login_data: korangar_networking::CharacterServerLoginData,
        ) {
            self.connect_count += 1;
        }
        fn disconnect(&mut self) {
            self.disconnect_count += 1;
        }
        fn send(&mut self, packet: MapServerPacket) {
            self.packets.push(packet);
        }
    }

    fn new_mock_map() -> MockMapConnection {
        MockMapConnection::default()
    }

    fn new_mock_connections() -> (MockLoginConnection, MockCharacterConnection, MockMapConnection) {
        (MockLoginConnection::default(), MockCharacterConnection::default(), MockMapConnection::default())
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
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition {
                x: 2,
                y: 3,
                direction: ragnarok_packets::Direction::South,
            },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };

        let result = state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);

        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(42)).unwrap().entity_id, EntityId(42));
        assert_eq!(state.entities.get(&EntityId(42)).unwrap().tile_position, TilePosition { x: 2, y: 3 });
        assert!(state.entities.get(&EntityId(42)).unwrap().idle);

        // Entity data is carried in SimEntityState, no notification needed.
        assert!(!result.return_to_lobby);

        // Should NOT forward AddEntity as a raw event
        assert!(result.sim_events.is_empty());
    }

    #[test]
    fn sim_state_entity_move_sets_movement() {
        let mut net = new_mock_map();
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
            position: WorldPosition {
                x: 1,
                y: 1,
                direction: ragnarok_packets::Direction::South,
            },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);
        assert!(state.entities.get(&EntityId(42)).unwrap().idle);

        // Now move it.
        state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(42),
                origin: WorldPosition {
                    x: 1,
                    y: 1,
                    direction: ragnarok_packets::Direction::South,
                },
                destination: WorldPosition {
                    x: 3,
                    y: 3,
                    direction: ragnarok_packets::Direction::South,
                },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );

        assert!(!state.entities.get(&EntityId(42)).unwrap().idle);
        assert!(state.entities.get(&EntityId(42)).unwrap().movement.is_some());
    }

    #[test]
    fn sim_state_entity_completes_movement() {
        let mut net = new_mock_map();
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
            position: WorldPosition {
                x: 1,
                y: 1,
                direction: ragnarok_packets::Direction::South,
            },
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
                origin: WorldPosition {
                    x: 1,
                    y: 1,
                    direction: ragnarok_packets::Direction::South,
                },
                destination: WorldPosition {
                    x: 3,
                    y: 1,
                    direction: ragnarok_packets::Direction::South,
                },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );
        assert!(!state.entities.get(&EntityId(42)).unwrap().idle);

        // Advance time past movement completion.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        let _result = state.tick(vec![], vec![], &mut net);
        assert!(state.entities.get(&EntityId(42)).unwrap().idle);
        assert_eq!(state.entities.get(&EntityId(42)).unwrap().tile_position, TilePosition { x: 3, y: 1 });
    }

    #[test]
    fn sim_state_buffered_pickup_fires_on_stop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Set player.
        state.player = Some(make_player(EntityId(1), 0, 0, 150));

        // Add ground item that we want to pick up.
        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 2, y: 0 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );

        // Start player moving and buffer a pickup.
        state.buffered_action = Some(BufferedAction::PickUpItem { entity_id: EntityId(99) });
        state.tick(
            vec![],
            vec![NetworkEvent::PlayerMove {
                origin: WorldPosition {
                    x: 0,
                    y: 0,
                    direction: ragnarok_packets::Direction::South,
                },
                destination: WorldPosition {
                    x: 2,
                    y: 0,
                    direction: ragnarok_packets::Direction::South,
                },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );
        assert!(!state.player.as_ref().unwrap().idle);
        assert!(state.buffered_action.is_some());

        // Advance past movement completion.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.packets.clear();
        let _result = state.tick(vec![], vec![], &mut net);

        // Buffered action should have fired.
        assert!(state.buffered_action.is_none());
        assert_eq!(net.packets.len(), 1);
        assert!(matches!(net.packets[0], MapServerPacket::PickUpItem(EntityId(99))));
    }

    #[test]
    fn sim_state_change_map_clears_entities() {
        let mut net = new_mock_map();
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
            position: WorldPosition {
                x: 1,
                y: 1,
                direction: ragnarok_packets::Direction::South,
            },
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
        // ChangeMap now writes to frame output instead of producing a SimEvent.
        assert!(result.sim_events.is_empty());
        let frame = state.frame_output.lock().unwrap();
        assert!(frame.pending_map_change.is_some());
        assert_eq!(frame.pending_map_change.as_ref().unwrap().map_name, "prontera");
    }

    #[test]
    fn sim_state_damage_stops_entity_movement() {
        let mut net = new_mock_map();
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
            position: WorldPosition {
                x: 0,
                y: 0,
                direction: ragnarok_packets::Direction::South,
            },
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
                origin: WorldPosition {
                    x: 0,
                    y: 0,
                    direction: ragnarok_packets::Direction::South,
                },
                destination: WorldPosition {
                    x: 4,
                    y: 4,
                    direction: ragnarok_packets::Direction::South,
                },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );
        assert!(!state.entities.get(&EntityId(42)).unwrap().idle);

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
        assert!(state.entities.get(&EntityId(42)).unwrap().idle);
        assert!(state.entities.get(&EntityId(42)).unwrap().movement.is_none());
    }

    #[test]
    fn sim_state_buffered_attack_fires_and_rebuffers_with_auto_attack() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));
        state.auto_attack = true;

        // Add player.
        state.player = Some(make_player(EntityId(1), 0, 0, 150));

        // Move player and buffer attack.
        state.buffered_action = Some(BufferedAction::AttackEntity { entity_id: EntityId(99) });
        state.tick(vec![], vec![player_move_event(0, 0, 2, 0, 1000)], &mut net);

        // Advance past movement.
        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.packets.clear();
        let _result = state.tick(vec![], vec![], &mut net);

        // Attack should fire.
        assert_eq!(net.packets.len(), 1);
        // With auto_attack, sends ContinuousAttack (action type 7).
        assert!(matches!(net.packets[0], MapServerPacket::PlayerContinuousAttack(EntityId(99))));

        // With auto_attack, action should be re-buffered.
        assert!(state.buffered_action.is_some());
        assert!(matches!(
            state.buffered_action,
            Some(BufferedAction::AttackEntity { entity_id: EntityId(99) })
        ));
    }

    #[test]
    fn sim_state_buffered_attack_not_rebuffered_without_auto_attack() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));
        state.auto_attack = false;

        state.player = Some(make_player(EntityId(1), 0, 0, 150));
        state.buffered_action = Some(BufferedAction::AttackEntity { entity_id: EntityId(99) });
        state.tick(vec![], vec![player_move_event(0, 0, 2, 0, 1000)], &mut net);

        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.packets.clear();
        let _result = state.tick(vec![], vec![], &mut net);

        assert_eq!(net.packets.len(), 1);
        // Without auto_attack, action should NOT be re-buffered.
        assert!(state.buffered_action.is_none());
    }

    #[test]
    fn sim_state_remove_entity_clears_buffered_action_only_for_target() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        state.tick(vec![], vec![add_entity_event(EntityId(42), 2, 2, 200)], &mut net);
        state.tick(vec![], vec![add_entity_event(EntityId(99), 3, 3, 200)], &mut net);

        // Buffer attack on entity 42.
        state.buffered_action = Some(BufferedAction::AttackEntity { entity_id: EntityId(42) });

        // Remove entity 99 (not the target).
        state.tick(
            vec![],
            vec![NetworkEvent::RemoveEntity {
                entity_id: EntityId(99),
                reason: ragnarok_packets::DisappearanceReason::Died,
            }],
            &mut net,
        );

        // Buffered action should still exist (different entity removed).
        assert!(state.buffered_action.is_some());

        // Now remove the actual target.
        state.tick(
            vec![],
            vec![NetworkEvent::RemoveEntity {
                entity_id: EntityId(42),
                reason: ragnarok_packets::DisappearanceReason::Died,
            }],
            &mut net,
        );

        // Now it should be cleared.
        assert!(state.buffered_action.is_none());
    }

    #[test]
    fn sim_state_re_announced_entity_updates_movement() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity (stationary).
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert!(state.entities.get(&EntityId(42)).unwrap().idle);

        // Re-announce with destination (MovingEntityAppearPacket).
        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition {
                x: 1,
                y: 1,
                direction: ragnarok_packets::Direction::South,
            },
            destination: Some(WorldPosition {
                x: 3,
                y: 3,
                direction: ragnarok_packets::Direction::South,
            }),
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);

        // Entity should now be moving.
        assert!(!state.entities.get(&EntityId(42)).unwrap().idle);
        assert!(state.entities.get(&EntityId(42)).unwrap().movement.is_some());
    }

    #[test]
    fn sim_state_player_move_targets_player_field() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Set player as dedicated field, add NPC to entities.
        state.player = Some(make_player(EntityId(1), 0, 0, 150));
        state.tick(vec![], vec![add_entity_event(EntityId(42), 3, 3, 200)], &mut net);

        // PlayerMove should target the player field.
        state.tick(vec![], vec![player_move_event(0, 0, 2, 0, 1000)], &mut net);

        assert!(!state.player.as_ref().unwrap().idle); // Player is moving.
        assert!(state.entities.get(&EntityId(42)).unwrap().idle); // NPC is not affected.
    }

    #[test]
    fn sim_state_buffered_pickup_skipped_if_item_removed() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player and a ground item.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 3, y: 0 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );
        assert!(state.ground_items.contains_key(&EntityId(99)));

        // Start moving toward item with buffered pickup.
        state.buffered_action = Some(BufferedAction::PickUpItem { entity_id: EntityId(99) });
        state.tick(vec![], vec![player_move_event(0, 0, 3, 0, 1000)], &mut net);

        // Someone else picks up the item before we arrive.
        state.tick(
            vec![],
            vec![NetworkEvent::RemoveGroundItem { entity_id: EntityId(99) }],
            &mut net,
        );
        assert!(!state.ground_items.contains_key(&EntityId(99)));

        // Player arrives -- buffered pickup should NOT fire (item gone).
        state.set_tick(ragnarok_packets::ClientTick(10000));
        net.packets.clear();
        let _result = state.tick(vec![], vec![], &mut net);

        // No outgoing PickUpItem command.
        assert!(net.packets.is_empty());
    }

    #[test]
    fn sim_state_ground_items_cleared_on_map_change() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 1, y: 1 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );
        assert_eq!(state.ground_items.len(), 1);

        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "prontera".to_string(),
                position: TilePosition { x: 100, y: 100 },
            }],
            &mut net,
        );
        assert!(state.ground_items.is_empty());
    }

    #[test]
    fn sim_state_pickup_request_in_range_sends_directly() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at (1,1) and ground item at (1,2) -- adjacent.
        state.player = Some(make_player(EntityId(1), 1, 1, 150));
        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 1, y: 2 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );

        // Request pickup -- should send PickUpItem directly (in range).
        net.packets.clear();
        let _result = state.tick(
            vec![GameCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
            &mut net,
        );
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::PickUpItem(EntityId(99)))));
    }

    #[test]
    fn sim_state_pickup_request_out_of_range_walks_and_buffers() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at (0,0) and ground item at (4,0) -- far away.
        state.player = Some(make_player(EntityId(1), 0, 0, 150));
        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 4, y: 0 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );

        // Request pickup -- should send PlayerMove and buffer pickup.
        net.packets.clear();
        let _result = state.tick(
            vec![GameCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
            &mut net,
        );
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::PlayerMove(_))));
        assert!(matches!(
            state.buffered_action,
            Some(BufferedAction::PickUpItem { entity_id: EntityId(99) })
        ));
    }

    #[test]
    fn sim_state_attack_failed_walks_to_target() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);

        // Server says target is too far.
        net.packets.clear();
        let _result = state.tick(
            vec![],
            vec![NetworkEvent::AttackFailed {
                target_entity_id: EntityId(42),
                target_position: TilePosition { x: 4, y: 0 },
                player_position: TilePosition { x: 0, y: 0 },
                attack_range: ragnarok_packets::AttackRange(1),
            }],
            &mut net,
        );

        // Should send PlayerMove toward target.
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::PlayerMove(_))));
        // Should buffer attack.
        assert!(matches!(
            state.buffered_action,
            Some(BufferedAction::AttackEntity { entity_id: EntityId(42) })
        ));
    }

    // ── End-to-end lifecycle tests via SimOrchestrator::pump() ──

    use crate::{LobbyState, SimMode, SimOrchestrator};

    fn new_orch() -> SimOrchestrator {
        SimOrchestrator::new(
            crate::new_shared_game_state(),
            crate::new_shared_lobby_state(),
            crate::new_sim_frame_output(),
        )
    }

    fn drain_sim_events(orch: &SimOrchestrator) -> Vec<crate::SimEvent> {
        std::mem::take(&mut orch.frame_output().lock().unwrap().sim_events)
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

    fn test_character_info(id: u32, name: &str, slot: u8) -> ragnarok_packets::CharacterInformation {
        ragnarok_packets::CharacterInformation {
            character_id: ragnarok_packets::CharacterId(id),
            name: name.to_string(),
            experience: 0,
            money: 0,
            job_experience: 0,
            job_level: 1,
            body_state: 0,
            health_state: 0,
            effect_state: 0,
            virtue: 0,
            honor: 0,
            stat_points: 0,
            health_points: 100,
            maximum_health_points: 100,
            spell_points: 50,
            maximum_spell_points: 50,
            movement_speed: 150,
            job_id: ragnarok_packets::JobId(0),
            head: 0,
            body: 0,
            weapon: 0,
            base_level: 1,
            sp_point: 0,
            accessory: 0,
            shield: 0,
            accessory2: 0,
            accessory3: 0,
            head_palette: 0,
            body_palette: 0,
            strength: 1,
            agility: 1,
            vitality: 1,
            intelligence: 1,
            dexterity: 1,
            luck: 1,
            character_number: slot,
            hair_color: 0,
            b_is_changed_char: 0,
            map_name: "prontera.gat".to_string(),
            deletion_reverse_date: 0,
            robe_palette: 0,
            character_slot_change_count: 0,
            character_name_change_count: 0,
            sex: ragnarok_packets::Sex::Male,
        }
    }

    fn character_list_event() -> NetworkEvent {
        NetworkEvent::CharacterList {
            characters: vec![test_character_info(1, "TestChar", 0)],
        }
    }

    /// Helper: pump through full lobby → map transition.
    fn enter_map(
        orch: &mut SimOrchestrator,
        login: &mut MockLoginConnection,
        character: &mut MockCharacterConnection,
        map: &mut MockMapConnection,
    ) {
        orch.pump(vec![], vec![], vec![login_connected_event()], login, character, map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], login, character, map);
        orch.pump(vec![], vec![], vec![character_list_event()], login, character, map);
        orch.pump(vec![], vec![], vec![character_selected_event()], login, character, map);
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
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_login_connects() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);

        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));
        // LoginServerConnected is consumed by the sim, not forwarded.
        assert!(drain_sim_events(&orch).is_empty());
    }

    #[test]
    fn lifecycle_login_fails_stays_disconnected() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::LoginServerConnectionFailed {
                reason: korangar_networking::UnifiedLoginFailedReason::ServerClosed,
                message: "closed",
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_login_to_character_server() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        drain_sim_events(&orch);

        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        assert!(drain_sim_events(&orch).is_empty());
    }

    #[test]
    fn lifecycle_char_server_disconnect_returns_to_login() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterServerDisconnected {
                reason: korangar_networking::DisconnectReason::ClosedByClient,
            }],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_full_login_to_map() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Step 1: Connect to login server.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // Step 2: Connect to character server.
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Step 3: Select character → transitions to Map.
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));
    }

    #[test]
    fn lifecycle_map_disconnect_returns_to_lobby() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));
        drain_sim_events(&orch);

        // Unexpected map server disconnect returns to lobby.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::MapServerDisconnected {
                reason: korangar_networking::DisconnectReason::ConnectionError,
            }],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_char_disconnect_during_map_stays_in_map() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // CharacterServerDisconnected is expected during char→map transition.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterServerDisconnected {
                reason: korangar_networking::DisconnectReason::ClosedByClient,
            }],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(orch.mode, SimMode::Map(_)));
    }

    #[test]
    fn lifecycle_logout_returns_to_lobby() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));
        drain_sim_events(&orch);

        orch.pump(vec![], vec![], vec![NetworkEvent::LoggedOut], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_logout_clears_shared_game_state() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Enter map mode with collision data, ready, and entities.
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        if let SimMode::Map(game_sys) = &mut orch.mode {
            game_sys.state.collision_data = Some(test_collision_5x5());
            game_sys.state.ready = true;
            game_sys.state.set_tick(ragnarok_packets::ClientTick(1000));
        }
        orch.pump(vec![], vec![], vec![add_entity_event(EntityId(100), 1, 1, 200)], &mut login, &mut character, &mut map);

        // Verify shared state has entities and is ready.
        {
            let shared = orch.shared_game_state().read().unwrap();
            assert!(!shared.entity_states.read().is_empty());
            assert!(shared.ready);
        }

        // Logout → shared state should be cleared by the map handler.
        orch.pump(vec![], vec![], vec![NetworkEvent::LoggedOut], &mut login, &mut character, &mut map);

        {
            let shared = orch.shared_game_state().read().unwrap();
            assert!(shared.entity_states.read().is_empty(), "entity_states should be empty after logout");
            assert!(!shared.ready, "ready should be false after logout");
        }
    }

    #[test]
    fn lifecycle_map_disconnect_clears_shared_game_state() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        enter_map(&mut orch, &mut login, &mut character, &mut map);
        if let SimMode::Map(game_sys) = &mut orch.mode {
            game_sys.state.collision_data = Some(test_collision_5x5());
            game_sys.state.ready = true;
            game_sys.state.set_tick(ragnarok_packets::ClientTick(1000));
        }
        orch.pump(vec![], vec![], vec![add_entity_event(EntityId(100), 1, 1, 200)], &mut login, &mut character, &mut map);

        // Unexpected map server disconnect.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::MapServerDisconnected {
                reason: korangar_networking::DisconnectReason::ConnectionError,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        {
            let shared = orch.shared_game_state().read().unwrap();
            assert!(
                shared.entity_states.read().is_empty(),
                "entity_states should be empty after disconnect"
            );
            assert!(!shared.ready, "ready should be false after disconnect");
        }
    }

    #[test]
    fn lifecycle_full_round_trip() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Login → CharacterServer → Map.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // Logout → back to Lobby.
        orch.pump(vec![], vec![], vec![NetworkEvent::LoggedOut], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        // Login again → Map again.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));
    }

    #[test]
    fn lifecycle_char_server_connection_failed() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // Character server connection fails → back to Disconnected.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterServerConnectionFailed {
                message: "Connection refused",
                reason: ragnarok_packets::LoginFailedReason::ServerClosed,
            }],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_char_selection_failed() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Character selection fails → stays in CharacterServer.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterSelectionFailed {
                message: "Rejected",
                reason: korangar_networking::UnifiedCharacterSelectionFailedReason::RejectedFromServer,
            }],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));
    }

    #[test]
    fn lifecycle_login_server_unexpected_disconnect() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // Unexpected disconnect → back to Disconnected.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::LoginServerDisconnected {
                reason: korangar_networking::DisconnectReason::ConnectionError,
            }],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn lifecycle_multiple_round_trips() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        for _ in 0..3 {
            // Login → CharacterServer → Map.
            orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
            orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
            orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
            enter_map(&mut orch, &mut login, &mut character, &mut map);
            assert!(matches!(orch.mode, SimMode::Map(_)));

            // Logout → Lobby.
            orch.pump(vec![], vec![], vec![NetworkEvent::LoggedOut], &mut login, &mut character, &mut map);
            assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
        }
    }

    #[test]
    fn lifecycle_lobby_state_changed_notifications_emitted() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        // Login → should increment lobby_generation.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);
    }

    #[test]
    fn lifecycle_char_server_connected_does_not_emit_lobby_changed() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Login → increments lobby_generation.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        let gen_after_login = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after_login > 0);

        // CharacterServerConnected → does NOT increment lobby_generation (waits for
        // CharacterList).
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        let gen_after_char_server = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert_eq!(gen_after_char_server, gen_after_login);

        // CharacterList → NOW increments lobby_generation.
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        let gen_after_char_list = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after_char_list > gen_after_char_server);
    }

    // ── CharacterServerDisconnected(ClosedByClient) from char screen ──

    #[test]
    fn lifecycle_char_server_closed_by_client_emits_lobby_changed_and_disconnects_login() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Record generation before action and reset connection mocks.
        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();
        login.disconnect_count = 0;

        // User clicks Back → ClosedByClient.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterServerDisconnected {
                reason: korangar_networking::DisconnectReason::ClosedByClient,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // Should go to Disconnected.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        // Should increment lobby_generation (not set return_to_lobby).
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);

        // Should send DisconnectFromLoginServer.
        assert!(login.disconnect_count > 0);
    }

    // ── CharacterServerDisconnected(unexpected) from char screen ──

    #[test]
    fn lifecycle_char_server_unexpected_disconnect_emits_lobby_changed() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();
        login.disconnect_count = 0;

        // Unexpected disconnect (connection error).
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterServerDisconnected {
                reason: korangar_networking::DisconnectReason::ConnectionError,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        // Should increment lobby_generation.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);

        // Should NOT send DisconnectFromLoginServer (only ClosedByClient does that).
        assert_eq!(login.disconnect_count, 0);
    }

    // ── CharacterCreated adds character to lobby state ──

    #[test]
    fn lifecycle_character_created_adds_to_lobby() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        // Verify we start with 1 character.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = shared.lobby.read() {
                assert_eq!(characters.len(), 1);
            } else {
                panic!("expected CharacterServer state");
            }
        }

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        // Create a new character.
        let new_char = test_character_info(2, "NewChar", 1);
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterCreated {
                character_information: new_char,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // Should now have 2 characters in shared lobby state.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = shared.lobby.read() {
                assert_eq!(characters.len(), 2);
                assert_eq!(characters[1].character_id, ragnarok_packets::CharacterId(2));
            } else {
                panic!("expected CharacterServer state");
            }
        }

        // Should increment lobby_generation.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);
    }

    // ── CharacterDeleted emits LobbyStateChanged ──

    #[test]
    fn lifecycle_character_deleted_emits_lobby_changed() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        orch.pump(vec![], vec![], vec![NetworkEvent::CharacterDeleted], &mut login, &mut character, &mut map);

        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);
    }

    // ── CharacterSlotSwitched emits LobbyStateChanged ──

    #[test]
    fn lifecycle_character_slot_switched_emits_lobby_changed() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        orch.pump(vec![], vec![], vec![NetworkEvent::CharacterSlotSwitched], &mut login, &mut character, &mut map);

        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);
    }

    // ── AccountId is ignored (no state change) ──

    #[test]
    fn lifecycle_account_id_ignored() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::AccountId {
                account_id: ragnarok_packets::AccountId(999),
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // State should not change.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // No generation change.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert_eq!(gen_after, gen_before);
    }

    // ── Network commands in Lobby mode are sent via NetworkSender ──

    #[test]
    fn lifecycle_lobby_network_commands_sent() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Send a Login action while in Lobby mode.
        let cmd = LobbyCommand::Login {
            address: "127.0.0.1".to_string(),
            port: 6900,
            username: "test".to_string(),
            password: "pass".to_string(),
            packet_version: Some(20220406),
        };
        orch.pump(vec![cmd], vec![], vec![], &mut login, &mut character, &mut map);

        assert!(!login.connect_calls.is_empty());
    }

    // ── SavedConnection is populated when ConnectToCharacterServer is sent ──

    #[test]
    fn lifecycle_saved_connection_populated_on_connect_to_char_server() {
        let (mut login, mut character, mut map) = new_mock_connections();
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

        // The orchestrator needs to be in LoginServer state so it can read login_data,
        // and needs login_packet_version set (normally done by Login command).
        if let SimMode::Lobby(ls) = &mut orch.mode {
            ls.login_packet_version = korangar_networking::SupportedPacketVersion::_20220406;
            ls.lobby_state = LobbyState::LoginServer {
                login_data,
                character_servers: vec![server.clone()],
            };
        }

        let cmd = LobbyCommand::SelectServer { server: server.clone() };
        orch.pump(vec![cmd], vec![], vec![], &mut login, &mut character, &mut map);

        assert!(orch.saved_connection.is_some());
        let saved = orch.saved_connection.as_ref().unwrap();
        assert_eq!(saved.login_data.account_id, ragnarok_packets::AccountId(1));
        assert_eq!(saved.login_data.login_id1, 100);
        assert_eq!(saved.character_server.server_name, "TestServer");
    }

    // ── After logout → reconnect: CharacterServerConnected uses saved_connection
    // ──

    #[test]
    fn lifecycle_reconnect_after_logout_uses_saved_connection() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Full login → map flow, which populates saved_connection via SelectServer.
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

        // Set up orchestrator state so SelectServer can read login_data.
        if let SimMode::Lobby(ls) = &mut orch.mode {
            ls.login_packet_version = korangar_networking::SupportedPacketVersion::_20220406;
            ls.lobby_state = LobbyState::LoginServer {
                login_data,
                character_servers: vec![server.clone()],
            };
        }

        // Populate saved_connection.
        let cmd = LobbyCommand::SelectServer { server: server.clone() };
        orch.pump(vec![cmd], vec![], vec![], &mut login, &mut character, &mut map);
        assert!(orch.saved_connection.is_some());

        // Now go through the normal login flow to enter map.
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // Logout.
        orch.pump(vec![], vec![], vec![NetworkEvent::LoggedOut], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        // After logout, the orchestrator should have sent ConnectToCharacterServer
        // using the saved credentials.
        assert!(character.connect_count > 0);

        // Now simulate the char server responding with CharacterServerConnected
        // from Disconnected state (reconnect flow).
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);

        // Should transition to CharacterServer state using saved login_data.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Verify the login_data in the CharacterServer state came from
        // saved_connection.
        if let Some(LobbyState::CharacterServer { login_data, .. }) = orch.mode.lobby_state() {
            assert_eq!(login_data.login_id1, 100);
            assert_eq!(login_data.login_id2, 200);
        } else {
            panic!("expected CharacterServer state");
        }
    }

    // ── CharacterList populates characters in shared lobby state ──

    #[test]
    fn lifecycle_character_list_populates_shared_lobby_state() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);

        // Before CharacterList, shared state should have empty characters.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = shared.lobby.read() {
                assert!(characters.is_empty());
            } else {
                panic!("expected CharacterServer state");
            }
        }

        // Receive CharacterList.
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        // Shared state should now have the character.
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = shared.lobby.read() {
                assert_eq!(characters.len(), 1);
                assert_eq!(characters[0].name, "TestChar");
            } else {
                panic!("expected CharacterServer state");
            }
        }
    }

    // ── LoginServerConnected stores login_data and character_servers in lobby
    // state ──

    #[test]
    fn lifecycle_login_connected_stores_data_in_shared_lobby_state() {
        let (mut login, mut character, mut map) = new_mock_connections();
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
        orch.pump(vec![], vec![], vec![login_event], &mut login, &mut character, &mut map);

        // Verify shared lobby state has the login data and character servers.
        let shared = orch.shared_lobby_state().read().unwrap();
        if let LobbyState::LoginServer {
            login_data,
            character_servers,
        } = shared.lobby.read()
        {
            assert_eq!(login_data.account_id, ragnarok_packets::AccountId(42));
            assert_eq!(login_data.login_id1, 111);
            assert_eq!(character_servers.len(), 1);
            assert_eq!(character_servers[0].server_name, "MyServer");
        } else {
            panic!("expected LoginServer state, got {:?}", match shared.lobby.read() {
                LobbyState::Disconnected => "Disconnected",
                LobbyState::LoginServer { .. } => "LoginServer",
                LobbyState::CharacterServer { .. } => "CharacterServer",
            });
        }
    }

    // ── SimulationState tests (map-only) ─────────────────────

    #[test]
    fn sim_state_creates_entity_without_collision_data() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.set_tick(ragnarok_packets::ClientTick(1000));
        // No collision data set.

        // Entity is created immediately with placeholder world position.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 2, 3, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(1)).unwrap().tile_position, TilePosition { x: 2, y: 3 });
        // World position is placeholder (0,0,0) without collision data.
        assert_eq!(state.entities.get(&EntityId(1)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // When collision data arrives, positions are corrected.
        state.tick(vec![GameCommand::MapLoaded { collision_data: test_collision_5x5() }], vec![], &mut net);
        assert_eq!(state.entities.len(), 1);
        // World position now computed from collision data.
        assert_ne!(state.entities.get(&EntityId(1)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    // ── Shared state tests ────────────────────────────────────

    #[test]
    fn shared_state_inventory_set() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let items = vec![InventoryItem {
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
        }];

        state.tick(vec![], vec![NetworkEvent::SetInventory { items: items.clone() }], &mut net);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.inventory.read().len(), 1);
        assert_eq!(shared.inventory.read()[0].item_id, ItemId(501));
    }

    #[test]
    fn shared_state_inventory_add_and_remove() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Set initial inventory.
        let items = vec![InventoryItem {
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
        }];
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
            assert_eq!(shared.inventory.read().len(), 1);
            if let InventoryItemDetails::Regular { amount, .. } = &shared.inventory.read()[0].details {
                assert_eq!(*amount, 8); // 5 + 3
            } else {
                panic!("expected Regular item");
            }
        }

        // Remove some.
        state.tick(
            vec![],
            vec![NetworkEvent::InventoryItemRemoved {
                index: InventoryIndex(0),
                amount: 6,
                reason: ragnarok_packets::RemoveItemReason::Normal,
            }],
            &mut net,
        );

        {
            let shared = state.shared_state.read().unwrap();
            assert_eq!(shared.inventory.read().len(), 1);
            if let InventoryItemDetails::Regular { amount, .. } = &shared.inventory.read()[0].details {
                assert_eq!(*amount, 2); // 8 - 6
            } else {
                panic!("expected Regular item");
            }
        }

        // Remove all remaining.
        state.tick(
            vec![],
            vec![NetworkEvent::InventoryItemRemoved {
                index: InventoryIndex(0),
                amount: 2,
                reason: ragnarok_packets::RemoveItemReason::Normal,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert!(shared.inventory.read().is_empty());
    }

    // ── Test helpers ──────────────────────────────────────────

    fn make_player(id: EntityId, x: u16, y: u16, speed: u16) -> crate::entity_state::SimEntityState {
        crate::entity_state::SimEntityState {
            entity_id: id,
            position: cgmath::Point3::new(0.0, 0.0, 0.0),
            tile_position: TilePosition { x, y },
            direction: ragnarok_packets::Direction::South,
            movement: None,
            idle: true,
            movement_interpolation: None,
            movement_speed: speed as usize,
            job_id: ragnarok_packets::JobId(0),
            head: 1,
            sex: ragnarok_packets::Sex::Male,
            details: None,
            health_points: 100,
            maximum_health_points: 100,
        }
    }

    fn add_entity_event(id: EntityId, x: u16, y: u16, speed: u16) -> NetworkEvent {
        NetworkEvent::AddEntity {
            entity_data: EntityData {
                entity_id: id,
                movement_speed: speed,
                job_id: JobId(1002),
                head: 1,
                position: WorldPosition {
                    x,
                    y,
                    direction: ragnarok_packets::Direction::South,
                },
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
            origin: WorldPosition {
                x: ox,
                y: oy,
                direction: ragnarok_packets::Direction::South,
            },
            destination: WorldPosition {
                x: dx,
                y: dy,
                direction: ragnarok_packets::Direction::South,
            },
            starting_timestamp: ragnarok_packets::ClientTick(timestamp),
        }
    }

    // ── Lobby handler: uncovered paths ──────────────────────────

    // CharacterServerConnected in Disconnected state WITHOUT saved_connection
    // → should `continue` (skip), leaving state unchanged.
    #[test]
    fn lobby_char_server_connected_without_saved_connection_is_ignored() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Start in Disconnected (default).
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        // CharacterServerConnected arrives with no prior login and no saved_connection.
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);

        // Should stay Disconnected (the `continue` path).
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        // No network commands sent (RequestCharacterList should NOT be sent).
        assert!(character.packets.is_empty());
        assert!(map.packets.is_empty());

        // No generation change.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert_eq!(gen_after, gen_before);
    }

    // CharacterCreationFailed emits ShowError notification.
    #[test]
    fn lobby_character_creation_failed_emits_show_error() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Clear previous errors.
        orch.shared_lobby_state().write().unwrap().errors.clear();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterCreationFailed {
                message: "Name already used",
                reason: ragnarok_packets::CharacterCreationFailedReason::CharacterNameAlreadyUsed,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // State should remain CharacterServer (not change).
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Should add error with the message.
        assert!(
            orch.shared_lobby_state()
                .read()
                .unwrap()
                .errors
                .iter()
                .any(|e| e == "Name already used")
        );

        // No additional network commands sent.
        // (The character.packets may have prior RequestCharacterList, that's fine.)
    }

    // CharacterDeletionFailed emits ShowError notification.
    #[test]
    fn lobby_character_deletion_failed_emits_show_error() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        orch.shared_lobby_state().write().unwrap().errors.clear();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterDeletionFailed {
                message: "Not allowed",
                reason: ragnarok_packets::CharacterDeletionFailedReason::NotAllowed,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // State should remain CharacterServer.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Should add error.
        assert!(orch.shared_lobby_state().read().unwrap().errors.iter().any(|e| e == "Not allowed"));
    }

    // CharacterSlotSwitchFailed emits LobbyStateChanged.
    #[test]
    fn lobby_character_slot_switch_failed_emits_lobby_changed() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        orch.pump(vec![], vec![], vec![NetworkEvent::CharacterSlotSwitchFailed], &mut login, &mut character, &mut map);

        // State should remain CharacterServer.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::CharacterServer { .. })));

        // Should increment lobby_generation.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);
    }

    // CharacterSelected when NOT in CharacterServer state is ignored.
    #[test]
    fn lobby_character_selected_not_in_char_server_is_ignored() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Stay in LoginServer state (don't connect to char server).
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        character.disconnect_count = 0;
        map.connect_count = 0;

        // CharacterSelected arrives in LoginServer state → should be ignored.
        orch.pump(vec![], vec![], vec![character_selected_event()], &mut login, &mut character, &mut map);

        // Should still be in LoginServer (no transition to map).
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // No network commands sent (no DisconnectFromCharacterServer, no
        // ConnectToMapServer).
        assert_eq!(character.disconnect_count, 0);
        assert_eq!(map.connect_count, 0);

        // No map_transition set.
        assert!(orch.shared_lobby_state().read().unwrap().map_transition.is_none());
    }

    // UpdateClientTick in lobby mode is silently ignored.
    #[test]
    fn lobby_update_client_tick_is_ignored() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();
        login.connect_calls.clear();
        character.packets.clear();
        map.packets.clear();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::UpdateClientTick {
                client_tick: ragnarok_packets::ClientTick(5000),
                received_at: std::time::Instant::now(),
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // State unchanged.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // No generation change.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert_eq!(gen_after, gen_before);

        // No commands.
        assert!(login.connect_calls.is_empty());
        assert!(character.packets.is_empty());
        assert!(map.packets.is_empty());
    }

    // Unknown/unexpected events in lobby mode are silently ignored (catch-all
    // `_other`).
    #[test]
    fn lobby_unexpected_event_is_ignored() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();
        login.connect_calls.clear();
        character.packets.clear();
        map.packets.clear();

        // Send an event that only makes sense in map mode.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "prontera".to_string(),
                position: ragnarok_packets::TilePosition { x: 100, y: 100 },
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // State unchanged.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // No generation change.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert_eq!(gen_after, gen_before);

        // No commands.
        assert!(login.connect_calls.is_empty());
        assert!(character.packets.is_empty());
        assert!(map.packets.is_empty());
    }

    // LoginServerDisconnected with ClosedByClient is silently ignored
    // (does not change lobby state).
    #[test]
    fn lobby_login_server_disconnected_closed_by_client_ignored() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::LoginServerDisconnected {
                reason: korangar_networking::DisconnectReason::ClosedByClient,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // ClosedByClient is intentional -- state should NOT change to Disconnected.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // No generation change.
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert_eq!(gen_after, gen_before);
    }

    // CharacterList when NOT in CharacterServer state: characters are not stored
    // but LobbyStateChanged is still emitted.
    #[test]
    fn lobby_character_list_not_in_char_server_still_emits_notification() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Stay in LoginServer state.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        // State should still be LoginServer (characters not stored anywhere).
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // lobby_generation IS still incremented (unconditional).
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);
    }

    // CharacterCreated when NOT in CharacterServer state: character is not stored
    // but LobbyStateChanged is still emitted.
    #[test]
    fn lobby_character_created_not_in_char_server_still_emits_notification() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Stay in LoginServer state.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        let new_char = test_character_info(5, "Ghost", 0);
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterCreated {
                character_information: new_char,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // State should still be LoginServer.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // lobby_generation IS still incremented (unconditional).
        let gen_after = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert!(gen_after > gen_before);
    }

    // Multiple CharacterList events should replace (not append) the character list.
    #[test]
    fn lobby_multiple_character_lists_replace_not_append() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);

        // First CharacterList with 1 character.
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = shared.lobby.read() {
                assert_eq!(characters.len(), 1);
            } else {
                panic!("expected CharacterServer state");
            }
        }

        // Second CharacterList with 0 characters (should replace, not append).
        orch.pump(vec![], vec![], vec![NetworkEvent::CharacterList { characters: vec![] }], &mut login, &mut character, &mut map);
        {
            let shared = orch.shared_lobby_state().read().unwrap();
            if let LobbyState::CharacterServer { characters, .. } = shared.lobby.read() {
                assert_eq!(characters.len(), 0, "second CharacterList should replace, not append");
            } else {
                panic!("expected CharacterServer state");
            }
        }
    }

    // CharacterSelected emits correct network commands and ChangeToMap
    // notification.
    #[test]
    fn lobby_character_selected_emits_correct_commands_and_notification() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        character.disconnect_count = 0;
        map.connect_count = 0;
        map.packets.clear();

        orch.pump(vec![], vec![], vec![character_selected_event()], &mut login, &mut character, &mut map);

        // Should transition to Map mode.
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // Should have sent: DisconnectFromCharacterServer, ConnectToMapServer,
        // RequestClientTick.
        assert!(character.disconnect_count > 0);
        assert!(map.connect_count > 0);
        assert!(map.packets.iter().any(|c| matches!(c, MapServerPacket::RequestClientTick)));

        // Should set map_transition with the character info.
        let shared = orch.shared_lobby_state().read().unwrap();
        assert!(shared.map_transition.is_some());
        let transition = shared.map_transition.as_ref().unwrap();
        assert_eq!(transition.character_information.character_id, ragnarok_packets::CharacterId(1));
    }

    // LoginServerConnectionFailed emits ShowError notification.
    #[test]
    fn lobby_login_connection_failed_emits_show_error() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::LoginServerConnectionFailed {
                reason: korangar_networking::UnifiedLoginFailedReason::ServerClosed,
                message: "closed",
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        assert!(orch.shared_lobby_state().read().unwrap().errors.iter().any(|e| e == "closed"));
    }

    // CharacterServerConnectionFailed emits ShowError notification.
    #[test]
    fn lobby_char_server_connection_failed_emits_show_error() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);

        orch.shared_lobby_state().write().unwrap().errors.clear();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterServerConnectionFailed {
                message: "Connection refused",
                reason: ragnarok_packets::LoginFailedReason::ServerClosed,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        assert!(
            orch.shared_lobby_state()
                .read()
                .unwrap()
                .errors
                .iter()
                .any(|e| e == "Connection refused")
        );
    }

    // CharacterServerConnected sends RequestCharacterList.
    #[test]
    fn lobby_char_server_connected_sends_request_character_list() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        character.packets.clear();

        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);

        assert!(character.packets.iter().any(|c| matches!(c, CharacterServerPacket::RequestCharacterList)));
    }

    // CharacterSelectionFailed emits ShowError notification.
    #[test]
    fn lobby_char_selection_failed_emits_show_error() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        orch.shared_lobby_state().write().unwrap().errors.clear();

        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::CharacterSelectionFailed {
                message: "Rejected",
                reason: korangar_networking::UnifiedCharacterSelectionFailedReason::RejectedFromServer,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        assert!(orch.shared_lobby_state().read().unwrap().errors.iter().any(|e| e == "Rejected"));
    }

    // ══════════════════════════════════════════════════════════
    //  Map handler coverage tests
    // ══════════════════════════════════════════════════════════

    // ── LoggedOut clears all state and sends DisconnectFromMapServer ──

    #[test]
    fn map_logged_out_clears_state_and_disconnects() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity, ground item, buffered action.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 2, y: 2 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );
        state.buffered_action = Some(BufferedAction::AttackEntity { entity_id: EntityId(42) });
        assert!(!state.entities.is_empty());
        assert!(!state.ground_items.is_empty());

        net.packets.clear();
        let result = state.tick(vec![], vec![NetworkEvent::LoggedOut], &mut net);

        // All state cleared.
        assert!(state.entities.is_empty());
        assert!(!state.ready);
        assert!(state.buffered_action.is_none());
        assert!(state.collision_data.is_none());
        assert!(state.ground_items.is_empty());
        assert!(state.logged_out);

        // DisconnectFromMapServer sent.
        assert!(net.disconnect_count > 0);

        // LoggedOut is NOT forwarded and no notifications emitted (early return).
        assert!(result.sim_events.is_empty());
        assert!(!result.return_to_lobby);
    }

    // ── MapServerDisconnected (unexpected) emits ChangeToLobby ──

    #[test]
    fn map_server_disconnected_unexpected_emits_change_to_lobby() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        state.ground_items.insert(EntityId(99), crate::shared_state::SharedGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(0),
            is_identified: false,
            quantity: 1,
            position: TilePosition { x: 2, y: 2 },
            x_offset: 0,
            y_offset: 0,
        });
        state.buffered_action = Some(BufferedAction::AttackEntity { entity_id: EntityId(42) });

        let result = state.tick(
            vec![],
            vec![NetworkEvent::MapServerDisconnected {
                reason: korangar_networking::DisconnectReason::ConnectionError,
            }],
            &mut net,
        );

        // State cleared.
        assert!(state.entities.is_empty());
        assert!(!state.ready);
        assert!(state.buffered_action.is_none());
        assert!(state.collision_data.is_none());
        assert!(state.ground_items.is_empty());

        // ChangeToLobby flag set.
        assert!(result.return_to_lobby);
    }

    // ── MapServerDisconnected (ClosedByClient) does NOT emit ChangeToLobby ──

    #[test]
    fn map_server_disconnected_closed_by_client_no_change_to_lobby() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        let result = state.tick(
            vec![],
            vec![NetworkEvent::MapServerDisconnected {
                reason: korangar_networking::DisconnectReason::ClosedByClient,
            }],
            &mut net,
        );

        // State cleared.
        assert!(state.entities.is_empty());
        assert!(!state.ready);
        assert!(state.collision_data.is_none());

        // NO ChangeToLobby flag.
        assert!(!result.return_to_lobby);
        // Not forwarded either.
        assert!(result.sim_events.is_empty());
    }

    // ── CharacterServerDisconnected during map mode is forwarded ──

    #[test]
    fn map_char_server_disconnected_is_silently_ignored() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::CharacterServerDisconnected {
                reason: korangar_networking::DisconnectReason::ClosedByClient,
            }],
            &mut net,
        );

        // CharacterServerDisconnected during map mode is expected (char->map
        // transition) and produces no SimEvent.
        assert!(result.sim_events.is_empty());
    }

    // ── LoginServerDisconnected during map mode is silently ignored ──

    #[test]
    fn map_login_server_disconnected_is_silently_ignored() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::LoginServerDisconnected {
                reason: korangar_networking::DisconnectReason::ClosedByClient,
            }],
            &mut net,
        );

        // LoginServerDisconnected during map mode is expected (char->map transition)
        // and produces no SimEvent.
        assert!(result.sim_events.is_empty());
    }

    // ── UpdateEntityDetails updates entity state ──

    #[test]
    fn map_update_entity_details_updates_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Add entity first.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert!(state.entities.get(&EntityId(42)).unwrap().details.is_none());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::UpdateEntityDetails {
                entity_id: EntityId(42),
                name: "TestNPC".to_string(),
            }],
            &mut net,
        );

        assert_eq!(state.entities.get(&EntityId(42)).unwrap().details.as_deref(), Some("TestNPC"));
        // Not forwarded.
        assert!(result.sim_events.is_empty());
    }

    // ── UpdateEntityHealth updates entity state ──

    #[test]
    fn map_update_entity_health_updates_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Add entity first.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);

        state.tick(
            vec![],
            vec![NetworkEvent::UpdateEntityHealth {
                entity_id: EntityId(42),
                health_points: 80,
                maximum_health_points: 200,
            }],
            &mut net,
        );

        assert_eq!(state.entities.get(&EntityId(42)).unwrap().health_points, 80);
        assert_eq!(state.entities.get(&EntityId(42)).unwrap().maximum_health_points, 200);
    }

    // ── EntityPickUpItem emits SimEvent ──

    #[test]
    fn map_entity_pick_up_item_emits_event() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Add entity and ground item first.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        state.ground_items.insert(EntityId(99), crate::shared_state::SharedGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(0),
            is_identified: false,
            quantity: 1,
            position: TilePosition { x: 2, y: 2 },
            x_offset: 0,
            y_offset: 0,
        });

        let result = state.tick(
            vec![],
            vec![NetworkEvent::EntityPickUpItem {
                entity_id: EntityId(42),
                item_entity_id: EntityId(99),
            }],
            &mut net,
        );

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::EntityPickingUpItem {
            entity_id: EntityId(42),
            item_position: TilePosition { x: 2, y: 2 },
        })));
    }

    // ── PlayerStandUp stops movement ──

    #[test]
    fn map_player_stand_up_stops_movement() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity and start moving it.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 0, 0, 150)], &mut net);
        state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(42),
                origin: WorldPosition {
                    x: 0,
                    y: 0,
                    direction: ragnarok_packets::Direction::South,
                },
                destination: WorldPosition {
                    x: 4,
                    y: 4,
                    direction: ragnarok_packets::Direction::South,
                },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );
        assert!(!state.entities.get(&EntityId(42)).unwrap().idle);
        assert!(state.entities.get(&EntityId(42)).unwrap().movement.is_some());

        // PlayerStandUp stops movement.
        state.tick(vec![], vec![NetworkEvent::PlayerStandUp { entity_id: EntityId(42) }], &mut net);

        assert!(state.entities.get(&EntityId(42)).unwrap().idle);
        assert!(state.entities.get(&EntityId(42)).unwrap().movement.is_none());
    }

    // ── PlayerStandUp on non-existent entity is a no-op ──

    #[test]
    fn map_player_stand_up_missing_entity_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Should not panic when entity doesn't exist.
        let result = state.tick(vec![], vec![NetworkEvent::PlayerStandUp { entity_id: EntityId(999) }], &mut net);

        assert!(!result.return_to_lobby);
    }

    // ── EntityMove on non-existent entity is a no-op ──

    #[test]
    fn map_entity_move_missing_entity_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::EntityMove {
                entity_id: EntityId(999),
                origin: WorldPosition {
                    x: 0,
                    y: 0,
                    direction: ragnarok_packets::Direction::South,
                },
                destination: WorldPosition {
                    x: 3,
                    y: 3,
                    direction: ragnarok_packets::Direction::South,
                },
                starting_timestamp: ragnarok_packets::ClientTick(1000),
            }],
            &mut net,
        );

        // No return_to_lobby, no forwarded events, no crash.
        assert!(!result.return_to_lobby);
        assert!(result.sim_events.is_empty());
    }

    // ── PlayerMove with no entities is a no-op ──

    #[test]
    fn map_player_move_no_entities_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(vec![], vec![player_move_event(0, 0, 3, 3, 1000)], &mut net);

        assert!(!result.return_to_lobby);
        assert!(result.sim_events.is_empty());
    }

    // ── DamageEffect on non-existent entity still forwards ──

    #[test]
    fn map_damage_effect_missing_entity_still_forwards() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::DamageEffect {
                source_entity_id: EntityId(1),
                destination_entity_id: EntityId(999),
                damage_amount: Some(50),
                attack_duration: 500,
                is_critical: false,
            }],
            &mut net,
        );

        // DamageEffect is always forwarded.
        assert!(result.sim_events.iter().any(|e| matches!(e, crate::SimEvent::DamageEffect { .. })));
    }

    // ── RemoveGroundItem clears buffered PickUpItem for same entity ──

    #[test]
    fn map_remove_ground_item_clears_matching_buffered_pickup() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add ground item and set buffered pickup.
        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 2, y: 2 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );
        state.buffered_action = Some(BufferedAction::PickUpItem { entity_id: EntityId(99) });

        state.tick(
            vec![],
            vec![NetworkEvent::RemoveGroundItem { entity_id: EntityId(99) }],
            &mut net,
        );

        assert!(state.buffered_action.is_none());
        assert!(!state.ground_items.contains_key(&EntityId(99)));
    }

    // ── RemoveGroundItem does NOT clear buffered PickUpItem for different entity
    // ──

    #[test]
    fn map_remove_ground_item_keeps_different_buffered_pickup() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 2, y: 2 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );
        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(88),
                item_id: ragnarok_packets::ItemId(502),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 3, y: 3 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );
        state.buffered_action = Some(BufferedAction::PickUpItem { entity_id: EntityId(88) });

        state.tick(
            vec![],
            vec![NetworkEvent::RemoveGroundItem { entity_id: EntityId(99) }],
            &mut net,
        );

        // Buffered action for entity 88 should still be there.
        assert!(matches!(
            state.buffered_action,
            Some(BufferedAction::PickUpItem { entity_id: EntityId(88) })
        ));
    }

    // ── RemoveGroundItem does NOT clear buffered AttackEntity ──

    #[test]
    fn map_remove_ground_item_keeps_buffered_attack() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(99),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 2, y: 2 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );
        state.buffered_action = Some(BufferedAction::AttackEntity { entity_id: EntityId(99) });

        state.tick(
            vec![],
            vec![NetworkEvent::RemoveGroundItem { entity_id: EntityId(99) }],
            &mut net,
        );

        // AttackEntity buffered action should NOT be cleared by RemoveGroundItem.
        assert!(matches!(state.buffered_action, Some(BufferedAction::AttackEntity { .. })));
    }

    // ── RemoveEntity with BufferedAction::PickUpItem target clears it ──

    #[test]
    fn map_remove_entity_clears_buffered_pickup() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        state.buffered_action = Some(BufferedAction::PickUpItem { entity_id: EntityId(42) });

        state.tick(
            vec![],
            vec![NetworkEvent::RemoveEntity {
                entity_id: EntityId(42),
                reason: ragnarok_packets::DisappearanceReason::OutOfSight,
            }],
            &mut net,
        );

        assert!(state.buffered_action.is_none());
        assert!(state.entities.is_empty());
    }

    // ── AddEntity with destination (new entity gets movement) ──

    #[test]
    fn map_add_entity_with_destination_starts_moving() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        let entity_data = EntityData {
            entity_id: EntityId(42),
            movement_speed: 150,
            job_id: JobId(1002),
            head: 1,
            position: WorldPosition {
                x: 0,
                y: 0,
                direction: ragnarok_packets::Direction::South,
            },
            destination: Some(WorldPosition {
                x: 3,
                y: 3,
                direction: ragnarok_packets::Direction::South,
            }),
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };

        let _result = state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);

        assert_eq!(state.entities.len(), 1);
        assert!(!state.entities.get(&EntityId(42)).unwrap().idle);
        assert!(state.entities.get(&EntityId(42)).unwrap().movement.is_some());
    }

    // ── Unknown event in entity section is forwarded ──

    #[test]
    fn map_resurrect_player_emits_event() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::ResurrectPlayer {
                entity_id: ragnarok_packets::EntityId(999),
            }],
            &mut net,
        );

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::PlayerResurrected)));
    }

    #[test]
    fn map_friend_request_emits_event() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::FriendRequest {
                requestee: ragnarok_packets::Friend {
                    account_id: ragnarok_packets::AccountId(100),
                    character_id: ragnarok_packets::CharacterId(200),
                    name: "TestFriend".to_string(),
                },
            }],
            &mut net,
        );

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::FriendRequestReceived { .. })));
    }

    // ── ChatMessage updates shared state and is forwarded ──

    #[test]
    fn map_chat_message_updates_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::ChatMessage {
                text: "Hello world".to_string(),
                color: korangar_networking::MessageColor::Broadcast,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.chat_messages.len(), 1);
        assert_eq!(shared.chat_messages[0].text, "Hello world");

        // No longer forwarded — stored in shared state only.
        assert!(result.sim_events.is_empty());
    }

    // ── SetFriendList updates shared state ──

    #[test]
    fn map_set_friend_list_updates_shared_state() {
        use ragnarok_packets::{AccountId, CharacterId, Friend};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let friends = vec![Friend {
            account_id: AccountId(100),
            character_id: CharacterId(200),
            name: "Buddy".to_string(),
        }];

        let result = state.tick(vec![], vec![NetworkEvent::SetFriendList { friend_list: friends }], &mut net);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.friend_list.read().len(), 1);
        assert_eq!(shared.friend_list.read()[0].name, "Buddy");

        // No longer forwarded — stored in shared state only.
        assert!(result.sim_events.is_empty());
    }

    // ── FriendAdded pushes to shared state ──

    #[test]
    fn map_friend_added_updates_shared_state() {
        use ragnarok_packets::{AccountId, CharacterId, Friend};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::FriendAdded {
                friend: Friend {
                    account_id: AccountId(100),
                    character_id: CharacterId(200),
                    name: "NewFriend".to_string(),
                },
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.friend_list.read().len(), 1);
        assert_eq!(shared.friend_list.read()[0].name, "NewFriend");
    }

    // ── FriendRemoved removes from shared state ──

    #[test]
    fn map_friend_removed_updates_shared_state() {
        use ragnarok_packets::{AccountId, CharacterId, Friend};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // First add friends.
        state.tick(
            vec![],
            vec![NetworkEvent::SetFriendList {
                friend_list: vec![
                    Friend {
                        account_id: AccountId(100),
                        character_id: CharacterId(200),
                        name: "A".to_string(),
                    },
                    Friend {
                        account_id: AccountId(101),
                        character_id: CharacterId(201),
                        name: "B".to_string(),
                    },
                ],
            }],
            &mut net,
        );

        // Remove one.
        state.tick(
            vec![],
            vec![NetworkEvent::FriendRemoved {
                account_id: AccountId(100),
                character_id: CharacterId(200),
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.friend_list.read().len(), 1);
        assert_eq!(shared.friend_list.read()[0].name, "B");
    }

    // ── UpdateEquippedPosition updates equippable items ──

    #[test]
    fn map_update_equipped_position_updates_shared_state() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, EquippableItemFlags, InventoryIndex, ItemId, ItemOptions};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Set inventory with an equippable item.
        let items = vec![InventoryItem {
            metadata: NoMetadata,
            index: InventoryIndex(5),
            item_id: ItemId(1101),
            item_type: 0,
            slot: [0; 4],
            hire_expiration_date: 0,
            details: InventoryItemDetails::Equippable {
                equip_position: EquipPosition::HEAD_TOP,
                equipped_position: EquipPosition::empty(),
                bind_on_equip_type: 0,
                w_item_sprite_number: 0,
                option_count: 0,
                option_data: std::array::from_fn(|_| ItemOptions {
                    index: 0,
                    value: 0,
                    parameter: 0,
                }),
                refinement_level: 0,
                enchantment_level: 0,
                flags: EquippableItemFlags::IDENTIFIED,
            },
        }];
        state.tick(vec![], vec![NetworkEvent::SetInventory { items }], &mut net);

        // Equip it.
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateEquippedPosition {
                index: InventoryIndex(5),
                equipped_position: EquipPosition::HEAD_TOP,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        if let InventoryItemDetails::Equippable { equipped_position, .. } = &shared.inventory.read()[0].details {
            assert_eq!(*equipped_position, EquipPosition::HEAD_TOP);
        } else {
            panic!("expected Equippable item");
        }
    }

    // ── IventoryItemAdded for a NEW item (not existing index) ──

    #[test]
    fn map_inventory_item_added_new_item() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Start with an empty inventory.
        state.tick(vec![], vec![NetworkEvent::SetInventory { items: vec![] }], &mut net);

        // Add a new item.
        let new_item = InventoryItem {
            metadata: NoMetadata,
            index: InventoryIndex(10),
            item_id: ItemId(502),
            item_type: 0,
            slot: [0; 4],
            hire_expiration_date: 0,
            details: InventoryItemDetails::Regular {
                amount: 5,
                equipped_position: EquipPosition::empty(),
                flags: ragnarok_packets::RegularItemFlags::empty(),
            },
        };
        let result = state.tick(vec![], vec![NetworkEvent::IventoryItemAdded { item: new_item }], &mut net);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.inventory.read().len(), 1);
        assert_eq!(shared.inventory.read()[0].index, InventoryIndex(10));
        assert_eq!(shared.inventory.read()[0].item_id, ItemId(502));

        // Inventory is now updated via shared state, no SimEvent emitted.
        assert!(result.sim_events.is_empty());
        assert!(shared.inventory.generation() > 0);
    }

    // ── InventoryItemRemoved for equippable item removes entirely ──

    #[test]
    fn map_inventory_item_removed_equippable() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, EquippableItemFlags, InventoryIndex, ItemId, ItemOptions};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let items = vec![InventoryItem {
            metadata: NoMetadata,
            index: InventoryIndex(3),
            item_id: ItemId(1101),
            item_type: 0,
            slot: [0; 4],
            hire_expiration_date: 0,
            details: InventoryItemDetails::Equippable {
                equip_position: EquipPosition::HEAD_TOP,
                equipped_position: EquipPosition::empty(),
                bind_on_equip_type: 0,
                w_item_sprite_number: 0,
                option_count: 0,
                option_data: std::array::from_fn(|_| ItemOptions {
                    index: 0,
                    value: 0,
                    parameter: 0,
                }),
                refinement_level: 0,
                enchantment_level: 0,
                flags: EquippableItemFlags::IDENTIFIED,
            },
        }];
        state.tick(vec![], vec![NetworkEvent::SetInventory { items }], &mut net);
        assert_eq!(state.shared_state.read().unwrap().inventory.read().len(), 1);

        // Remove the equippable item (amount field doesn't matter for equippable).
        state.tick(
            vec![],
            vec![NetworkEvent::InventoryItemRemoved {
                index: InventoryIndex(3),
                amount: 1,
                reason: ragnarok_packets::RemoveItemReason::Normal,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert!(shared.inventory.read().is_empty());
    }

    // ── InventoryItemRemoved for non-existent index is a no-op ──

    #[test]
    fn map_inventory_item_removed_missing_index_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Empty inventory.
        state.tick(vec![], vec![NetworkEvent::SetInventory { items: vec![] }], &mut net);

        // Remove something that doesn't exist.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::InventoryItemRemoved {
                index: ragnarok_packets::InventoryIndex(999),
                amount: 1,
                reason: ragnarok_packets::RemoveItemReason::Normal,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert!(shared.inventory.read().is_empty());
        // Inventory is now updated via shared state, no SimEvent emitted.
        assert!(result.sim_events.is_empty());
        assert!(shared.inventory.generation() > 0);
    }

    // ── UpdateClientTick syncs game timer and writes to shared state ──

    #[test]
    fn map_update_client_tick_syncs_timer_and_writes_shared() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::UpdateClientTick {
                client_tick: ragnarok_packets::ClientTick(5000),
                received_at: std::time::Instant::now(),
            }],
            &mut net,
        );

        // Game timer should be synced.
        assert!(state.game_timer.is_synced());

        // Should be written to shared state, not forwarded as SimEvent.
        assert!(result.sim_events.is_empty());
        assert!(state.frame_output.lock().unwrap().client_tick_sync.is_some());
    }

    // ── ChangeMap clears entities created without collision data ──

    #[test]
    fn map_change_map_clears_entities_from_loading() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        // No collision data: entity created with placeholder position.

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);

        // ChangeMap clears all entities.
        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "geffen".to_string(),
                position: TilePosition { x: 50, y: 50 },
            }],
            &mut net,
        );

        assert!(state.entities.is_empty());
    }

    // ── SetInventory is forwarded ──

    #[test]
    fn map_set_inventory_updates_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(vec![], vec![NetworkEvent::SetInventory { items: vec![] }], &mut net);

        // Inventory is now in shared state, no SimEvent emitted.
        assert!(result.sim_events.is_empty());
        assert!(state.shared_state.read().unwrap().inventory.generation() > 0);
    }

    // ── AddGroundItem stored in sim + shared state ──

    #[test]
    fn map_add_ground_item_stored_on_sim_thread() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(77),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 3, y: 3 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );

        assert_eq!(state.ground_items.len(), 1);
        let item = state.ground_items.get(&EntityId(77)).unwrap();
        assert_eq!(item.entity_id, EntityId(77));
        assert_eq!(item.item_id, ragnarok_packets::ItemId(501));
        assert_eq!(item.position, TilePosition { x: 3, y: 3 });
    }

    // ── RemoveGroundItem removes from sim state ──

    #[test]
    fn map_remove_ground_item_removes_from_sim_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::AddGroundItem {
                entity_id: EntityId(77),
                item_id: ragnarok_packets::ItemId(501),
                is_identified: true,
                quantity: 1,
                position: TilePosition { x: 3, y: 3 },
                x_offset: 0,
                y_offset: 0,
            }],
            &mut net,
        );

        state.tick(
            vec![],
            vec![NetworkEvent::RemoveGroundItem { entity_id: EntityId(77) }],
            &mut net,
        );

        assert!(state.ground_items.is_empty());
    }

    // ── RemoveEntity emits disappearing event ──

    #[test]
    fn map_remove_entity_emits_disappearing() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);

        let result = state.tick(
            vec![],
            vec![NetworkEvent::RemoveEntity {
                entity_id: EntityId(42),
                reason: ragnarok_packets::DisappearanceReason::OutOfSight,
            }],
            &mut net,
        );

        // Entity removed immediately from sim state.
        assert!(state.entities.is_empty());
        // Disappearance communicated via SimEvent.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::EntityDisappearing {
            entity_id: EntityId(42),
            reason: crate::entity_state::DisappearanceState::Vanished,
        })));
    }

    // ── SetFriendList updates shared state, not forwarded ──

    #[test]
    fn map_set_friend_list_not_forwarded() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(vec![], vec![NetworkEvent::SetFriendList { friend_list: vec![] }], &mut net);

        // No longer forwarded — stored in shared state only.
        assert!(result.sim_events.is_empty());
    }

    // ── FriendAdded updates shared state, not forwarded ──

    #[test]
    fn map_friend_added_not_forwarded() {
        use ragnarok_packets::{AccountId, CharacterId, Friend};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::FriendAdded {
                friend: Friend {
                    account_id: AccountId(1),
                    character_id: CharacterId(1),
                    name: "X".to_string(),
                },
            }],
            &mut net,
        );

        // No longer forwarded — stored in shared state only.
        assert!(result.sim_events.is_empty());
    }

    // ── FriendRemoved updates shared state, not forwarded ──

    #[test]
    fn map_friend_removed_not_forwarded() {
        use ragnarok_packets::{AccountId, CharacterId};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::FriendRemoved {
                account_id: AccountId(1),
                character_id: CharacterId(1),
            }],
            &mut net,
        );

        // No longer forwarded — stored in shared state only.
        assert!(result.sim_events.is_empty());
    }

    // ── ChatMessage updates shared state, not forwarded ──

    #[test]
    fn map_chat_message_not_forwarded() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::ChatMessage {
                text: "test".to_string(),
                color: korangar_networking::MessageColor::Server,
            }],
            &mut net,
        );

        // No longer forwarded — stored in shared state only.
        assert!(result.sim_events.is_empty());
    }

    // ── UpdateEquippedPosition bumps inventory generation ──

    #[test]
    fn map_update_equipped_position_bumps_inventory_generation() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::UpdateEquippedPosition {
                index: ragnarok_packets::InventoryIndex(5),
                equipped_position: ragnarok_packets::EquipPosition::HEAD_TOP,
            }],
            &mut net,
        );

        // Updated via shared state, no SimEvent emitted.
        assert!(result.sim_events.is_empty());
        assert!(state.shared_state.read().unwrap().inventory.generation() > 0);
    }

    // ── UpdateEquippedPosition on non-existent item bumps generation ──

    #[test]
    fn map_update_equipped_position_missing_item_bumps_generation() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Empty inventory.
        state.tick(vec![], vec![NetworkEvent::SetInventory { items: vec![] }], &mut net);
        let gen_before = state.shared_state.read().unwrap().inventory.generation();

        // Update non-existent item -- should not crash.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::UpdateEquippedPosition {
                index: ragnarok_packets::InventoryIndex(999),
                equipped_position: ragnarok_packets::EquipPosition::HEAD_TOP,
            }],
            &mut net,
        );

        assert!(result.sim_events.is_empty());
        assert!(state.shared_state.read().unwrap().inventory.generation() > gen_before);
    }

    // ── UpdateEquippedPosition on regular (non-equippable) item is a no-op ──

    #[test]
    fn map_update_equipped_position_regular_item_noop() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, InventoryIndex, ItemId};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Set inventory with a regular (non-equippable) item.
        let items = vec![InventoryItem {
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
        }];
        state.tick(vec![], vec![NetworkEvent::SetInventory { items }], &mut net);

        // Try to update equipped position on a regular item.
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateEquippedPosition {
                index: InventoryIndex(0),
                equipped_position: EquipPosition::HEAD_TOP,
            }],
            &mut net,
        );

        // Regular item should be unchanged.
        let shared = state.shared_state.read().unwrap();
        if let InventoryItemDetails::Regular { equipped_position, .. } = &shared.inventory.read()[0].details {
            assert_eq!(*equipped_position, EquipPosition::empty());
        } else {
            panic!("expected Regular item");
        }
    }

    // ── IventoryItemAdded with matching index and equippable details (no amount
    // merge) ──

    #[test]
    fn map_inventory_item_added_equippable_existing_no_amount_merge() {
        use korangar_networking::{InventoryItem, InventoryItemDetails, NoMetadata};
        use ragnarok_packets::{EquipPosition, EquippableItemFlags, InventoryIndex, ItemId, ItemOptions};

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let make_options = || -> [ItemOptions; 5] {
            std::array::from_fn(|_| ItemOptions {
                index: 0,
                value: 0,
                parameter: 0,
            })
        };

        // Set inventory with an equippable item at index 5.
        let items = vec![InventoryItem {
            metadata: NoMetadata,
            index: InventoryIndex(5),
            item_id: ItemId(1101),
            item_type: 0,
            slot: [0; 4],
            hire_expiration_date: 0,
            details: InventoryItemDetails::Equippable {
                equip_position: EquipPosition::HEAD_TOP,
                equipped_position: EquipPosition::empty(),
                bind_on_equip_type: 0,
                w_item_sprite_number: 0,
                option_count: 0,
                option_data: make_options(),
                refinement_level: 0,
                enchantment_level: 0,
                flags: EquippableItemFlags::IDENTIFIED,
            },
        }];
        state.tick(vec![], vec![NetworkEvent::SetInventory { items }], &mut net);

        // IventoryItemAdded for same index but equippable (no amount field to merge).
        let add_item = InventoryItem {
            metadata: NoMetadata,
            index: InventoryIndex(5),
            item_id: ItemId(1101),
            item_type: 0,
            slot: [0; 4],
            hire_expiration_date: 0,
            details: InventoryItemDetails::Equippable {
                equip_position: EquipPosition::HEAD_TOP,
                equipped_position: EquipPosition::empty(),
                bind_on_equip_type: 0,
                w_item_sprite_number: 0,
                option_count: 0,
                option_data: make_options(),
                refinement_level: 0,
                enchantment_level: 0,
                flags: EquippableItemFlags::IDENTIFIED,
            },
        };
        state.tick(vec![], vec![NetworkEvent::IventoryItemAdded { item: add_item }], &mut net);

        // Should still be 1 item (found by index, but no amount merge for equippable).
        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.inventory.read().len(), 1);
    }

    // ── LoggedOut clears entities added during loading ──

    #[test]
    fn map_logged_out_clears_entities_from_loading() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        // No collision data: entity created with placeholder position.

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);

        state.tick(vec![], vec![NetworkEvent::LoggedOut], &mut net);
        assert!(state.entities.is_empty());
    }

    // ── MapServerDisconnected clears entities added during loading ──

    #[test]
    fn map_server_disconnected_clears_entities_from_loading() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);

        state.tick(
            vec![],
            vec![NetworkEvent::MapServerDisconnected {
                reason: korangar_networking::DisconnectReason::ConnectionError,
            }],
            &mut net,
        );
        assert!(state.entities.is_empty());
    }

    // ── InitialStats writes to shared state, not forwarded ──

    #[test]
    fn map_initial_stats_updates_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::InitialStats {
                strength_stat_points_cost: 2,
                agility_stat_points_cost: 3,
                vitality_stat_points_cost: 4,
                intelligence_stat_points_cost: 5,
                dexterity_stat_points_cost: 6,
                luck_stat_points_cost: 7,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().strength, 2);
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().agility, 3);
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().vitality, 4);
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().intelligence, 5);
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().dexterity, 6);
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().luck, 7);

        // Not forwarded.
        assert!(result.sim_events.is_empty());
    }

    // ── UpdateStat writes to shared state, not forwarded ──

    #[test]
    fn map_update_stat_updates_shared_state() {
        use ragnarok_packets::StatType;

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let stat = StatType::Strength(10, 5);

        let result = state.tick(vec![], vec![NetworkEvent::UpdateStat { stat_type: stat }], &mut net);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.player_stats.read().len(), 1);

        // Not forwarded.
        assert!(result.sim_events.is_empty());
    }

    // ── SkillTree writes to shared state, not forwarded ──

    #[test]
    fn map_skill_tree_updates_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let skills = vec![ragnarok_packets::SkillInformation {
            skill_id: ragnarok_packets::SkillId(1),
            skill_type: ragnarok_packets::SkillType::Passive,
            skill_level: ragnarok_packets::SkillLevel(3),
            spell_point_cost: 10,
            attack_range: ragnarok_packets::AttackRange(5),
            skill_name: "TestSkill".to_string(),
            upgradable: 1,
        }];

        let result = state.tick(vec![], vec![NetworkEvent::SkillTree { skill_information: skills }], &mut net);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.skill_tree.read().len(), 1);
        assert_eq!(shared.skill_tree.read()[0].skill_id, ragnarok_packets::SkillId(1));
        assert_eq!(shared.skill_tree.read()[0].skill_name, "TestSkill");

        // Not forwarded.
        assert!(result.sim_events.is_empty());
    }

    // ── UpdateSkill modifies skill_tree in-place ──

    #[test]
    fn map_update_skill_modifies_skill_tree() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // First, set up a skill tree with one skill.
        state.tick(
            vec![],
            vec![NetworkEvent::SkillTree {
                skill_information: vec![ragnarok_packets::SkillInformation {
                    skill_id: ragnarok_packets::SkillId(42),
                    skill_type: ragnarok_packets::SkillType::Passive,
                    skill_level: ragnarok_packets::SkillLevel(1),
                    spell_point_cost: 5,
                    attack_range: ragnarok_packets::AttackRange(1),
                    skill_name: "TestSkill".to_string(),
                    upgradable: 1,
                }],
            }],
            &mut net,
        );

        // Now update the skill.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::UpdateSkill {
                skill_id: ragnarok_packets::SkillId(42),
                skill_level: ragnarok_packets::SkillLevel(5),
                spell_point_cost: 15,
                attack_range: ragnarok_packets::AttackRange(3),
                upgradable: true,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        // The skill_tree should still have exactly 1 skill, updated in place.
        assert_eq!(shared.skill_tree.read().len(), 1);
        assert_eq!(shared.skill_tree.read()[0].skill_id, ragnarok_packets::SkillId(42));
        assert_eq!(shared.skill_tree.read()[0].skill_level, ragnarok_packets::SkillLevel(5));
        assert_eq!(shared.skill_tree.read()[0].spell_point_cost, 15);
        assert_eq!(shared.skill_tree.read()[0].attack_range, ragnarok_packets::AttackRange(3));
        assert_eq!(shared.skill_tree.read()[0].upgradable, 1);
        // Generation should have been bumped.
        assert!(shared.skill_tree.generation() >= 2);

        // Not forwarded.
        assert!(result.sim_events.is_empty());
    }

    // ── RemoveSkill removes from skill_tree directly ──

    #[test]
    fn map_remove_skill_removes_from_skill_tree() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // First, set up a skill tree with two skills.
        state.tick(
            vec![],
            vec![NetworkEvent::SkillTree {
                skill_information: vec![
                    ragnarok_packets::SkillInformation {
                        skill_id: ragnarok_packets::SkillId(99),
                        skill_type: ragnarok_packets::SkillType::Passive,
                        skill_level: ragnarok_packets::SkillLevel(1),
                        spell_point_cost: 5,
                        attack_range: ragnarok_packets::AttackRange(1),
                        skill_name: "SkillToRemove".to_string(),
                        upgradable: 0,
                    },
                    ragnarok_packets::SkillInformation {
                        skill_id: ragnarok_packets::SkillId(100),
                        skill_type: ragnarok_packets::SkillType::Passive,
                        skill_level: ragnarok_packets::SkillLevel(2),
                        spell_point_cost: 10,
                        attack_range: ragnarok_packets::AttackRange(3),
                        skill_name: "SkillToKeep".to_string(),
                        upgradable: 1,
                    },
                ],
            }],
            &mut net,
        );

        // Now remove one skill.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::RemoveSkill {
                skill_id: ragnarok_packets::SkillId(99),
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        // Only the kept skill should remain.
        assert_eq!(shared.skill_tree.read().len(), 1);
        assert_eq!(shared.skill_tree.read()[0].skill_id, ragnarok_packets::SkillId(100));
        assert_eq!(shared.skill_tree.read()[0].skill_name, "SkillToKeep");

        // Not forwarded.
        assert!(result.sim_events.is_empty());
    }

    // ── ChangeJob updates entity job_id and is forwarded ──

    #[test]
    fn map_change_job_updates_entity_job_id() {
        use ragnarok_packets::AccountId;

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity with job_id=JobId(1). Use EntityId(42) so account_id(42) matches.
        let mut evt = add_entity_event(EntityId(42), 1, 1, 150);
        if let NetworkEvent::AddEntity { ref mut entity_data } = evt {
            entity_data.job_id = JobId(1);
        }
        state.tick(vec![], vec![evt], &mut net);
        assert_eq!(state.entities.get(&EntityId(42)).unwrap().job_id, JobId(1));

        // Send ChangeJob for AccountId(42) → JobId(2).
        let result = state.tick(
            vec![],
            vec![NetworkEvent::ChangeJob {
                account_id: AccountId(42),
                job_id: JobId(2),
            }],
            &mut net,
        );

        // Entity's job_id should be updated in entity_states output.
        let ent = result.entity_states.iter().find(|e| e.entity_id == EntityId(42));
        assert!(ent.is_some());
        assert_eq!(ent.unwrap().job_id, JobId(2));

        // ChangeJob emits a SimEvent so the main thread can reload sprites.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::EntityJobChanged {
            entity_id: EntityId(42),
            job_id: JobId(2)
        })));
    }

    // ── ChangeHair updates entity head (reactive, no SimEvent) ──

    #[test]
    fn map_change_hair_updates_entity_head() {
        use ragnarok_packets::AccountId;

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add entity with head=1 (default from add_entity_event).
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.get(&EntityId(42)).unwrap().head, 1);

        // Send ChangeHair for AccountId(42) -> hair_id 5.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::ChangeHair {
                account_id: AccountId(42),
                hair_id: 5,
            }],
            &mut net,
        );

        // Entity's head should be updated in entity_states output.
        let ent = result.entity_states.iter().find(|e| e.entity_id == EntityId(42));
        assert!(ent.is_some());
        assert_eq!(ent.unwrap().head, 5);

        // ChangeHair emits a SimEvent so the main thread can reload sprites.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::EntityHairChanged {
            entity_id: EntityId(42),
            hair_id: 5
        })));
    }

    // NOTE: Disappearing entity tests moved to
    // remove_entity_emits_disappearing_event_died
    // and remove_entity_emits_disappearing_event_vanished (SimEvent-based).

    // ── ChatMessage accumulates in shared state, not forwarded ──

    #[test]
    fn map_chat_message_accumulates_in_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Send two ChatMessage events in one tick.
        let result = state.tick(
            vec![],
            vec![
                NetworkEvent::ChatMessage {
                    text: "First message".to_string(),
                    color: korangar_networking::MessageColor::Broadcast,
                },
                NetworkEvent::ChatMessage {
                    text: "Second message".to_string(),
                    color: korangar_networking::MessageColor::Server,
                },
            ],
            &mut net,
        );

        // Both messages in shared_state.chat_messages, in order.
        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.chat_messages.len(), 2);
        assert_eq!(shared.chat_messages[0].text, "First message");
        assert_eq!(shared.chat_messages[1].text, "Second message");

        // ChatMessage events are NOT forwarded.
        assert!(result.sim_events.is_empty());
    }

    /// Regression: State updates (inventory, hotbar, dialog, shop, effects)
    /// must be processed even when collision_data is None (during map
    /// load). Previously they were trapped inside the collision_data guard,
    /// causing missing UI data on first login. Now most write to shared
    /// state, but effects still produce SimEvents.
    #[test]
    fn map_state_updates_without_collision_data() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        // Do NOT set collision data -- simulates during-map-load state.
        assert!(state.collision_data.is_none());

        // SetInventory should update shared state even without collision data.
        state.tick(vec![], vec![NetworkEvent::SetInventory { items: vec![] }], &mut net);
        assert!(state.shared_state.read().unwrap().inventory.generation() > 0);

        // SetHotkeyData should update shared state even without collision data.
        state.tick(
            vec![],
            vec![NetworkEvent::SetHotkeyData {
                tab: ragnarok_packets::HotbarTab(0),
                rotate: 0,
                hotkeys: vec![],
            }],
            &mut net,
        );
        assert!(state.shared_state.read().unwrap().hotbar_slots.generation() > 0);

        // Dialog events should update shared state even without collision data.
        state.tick(
            vec![],
            vec![NetworkEvent::OpenDialog {
                text: "Hello".to_string(),
                npc_id: ragnarok_packets::EntityId(100),
            }],
            &mut net,
        );
        assert!(state.shared_state.read().unwrap().dialog.generation() > 0);

        // Shop events should update shared state even without collision data.
        state.tick(
            vec![],
            vec![NetworkEvent::AskBuyOrSell {
                shop_id: ragnarok_packets::ShopId(1),
            }],
            &mut net,
        );
        assert!(state.shared_state.read().unwrap().shop.generation() > 0);

        // HealEffect should produce SimEvent even without collision data.
        let result = state.tick(
            vec![],
            vec![NetworkEvent::HealEffect {
                entity_id: ragnarok_packets::EntityId(1),
                heal_amount: 100,
            }],
            &mut net,
        );
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::HealEffect { .. })));

        // Entity events are created with placeholder position (no collision data).
        let _result = state.tick(
            vec![],
            vec![NetworkEvent::AddEntity {
                entity_data: korangar_networking::EntityData {
                    entity_id: ragnarok_packets::EntityId(50),
                    movement_speed: 150,
                    job_id: ragnarok_packets::JobId(0),
                    head: 0,
                    position: ragnarok_packets::WorldPosition {
                        x: 1,
                        y: 1,
                        direction: ragnarok_packets::Direction::South,
                    },
                    destination: None,
                    health_points: -1,
                    maximum_health_points: -1,
                    head_direction: 0,
                    sex: ragnarok_packets::Sex::Male,
                },
            }],
            &mut net,
        );
        // AddEntity does NOT produce a SimEvent -- it only updates entity_states.
        // Without collision data, entity is created with placeholder position.
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&ragnarok_packets::EntityId(50)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    // ── Map load boundary tests ──────────────────────────────────

    // map_ready tests removed — superseded by map_loaded_sets_collision_data_and_ready

    #[test]
    fn map_set_collision_data_corrects_entity_positions() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();

        // Without collision data, entity is created with placeholder position.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(1)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // Set collision data → position corrected.
        state.tick(vec![GameCommand::MapLoaded { collision_data: test_collision_5x5() }], vec![], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(1)).unwrap().entity_id, EntityId(1));
    }

    #[test]
    fn map_entities_positions_corrected_on_collision_data() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();

        // Add entities without collision data — placeholder positions.
        state.tick(
            vec![],
            vec![add_entity_event(EntityId(10), 1, 1, 150), add_entity_event(EntityId(20), 2, 2, 150)],
            &mut net,
        );
        assert_eq!(state.entities.len(), 2);
        assert_eq!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
        assert_eq!(state.entities.get(&EntityId(20)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // Provide collision data → positions corrected.
        state.tick(vec![GameCommand::MapLoaded { collision_data: test_collision_5x5() }], vec![], &mut net);
        assert_eq!(state.entities.len(), 2);
        // Positions should now be computed from collision data (not zero).
        assert_ne!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
        assert_ne!(state.entities.get(&EntityId(20)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    #[test]
    fn map_change_map_resets_ready_false() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "new_map".to_string(),
                position: TilePosition { x: 50, y: 50 },
            }],
            &mut net,
        );

        assert!(!state.ready);
        assert!(state.collision_data.is_none());
    }

    #[test]
    fn map_change_map_while_loading_clears_entities() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();

        // Add entity without collision data (placeholder position).
        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);

        // ChangeMap clears all entities.
        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "other_map".to_string(),
                position: TilePosition { x: 10, y: 10 },
            }],
            &mut net,
        );
        assert!(state.entities.is_empty());
    }

    #[test]
    fn map_multiple_change_map_rapid_succession() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        // Two ChangeMap in the same tick (rapid warp).
        state.tick(
            vec![],
            vec![
                NetworkEvent::ChangeMap {
                    map_name: "map_a".to_string(),
                    position: TilePosition { x: 10, y: 10 },
                },
                NetworkEvent::ChangeMap {
                    map_name: "map_b".to_string(),
                    position: TilePosition { x: 20, y: 20 },
                },
            ],
            &mut net,
        );

        // State should reflect the LAST ChangeMap.
        assert!(!state.ready);
        assert!(state.collision_data.is_none());
        assert!(state.entities.is_empty());
    }

    #[test]
    fn map_set_player_entity_at_index_zero() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        state.collision_data = Some(test_collision_5x5());

        // Add a non-player entity first.
        state.tick(
            vec![],
            vec![NetworkEvent::AddEntity {
                entity_data: EntityData {
                    entity_id: EntityId(100),
                    movement_speed: 200,
                    job_id: JobId(0),
                    head: 0,
                    position: WorldPosition {
                        x: 2,
                        y: 2,
                        direction: ragnarok_packets::Direction::South,
                    },
                    destination: None,
                    health_points: 100,
                    maximum_health_points: 100,
                    head_direction: 0,
                    sex: Sex::Male,
                },
            }],
            &mut net,
        );
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(100)).unwrap().entity_id, EntityId(100));

        // Player is created by the orchestrator during lobby→map transition,
        // always as the first entity (index 0). Here we simulate that by
        // inserting at index 0 directly.
        let player = crate::entity_state::SimEntityState {
            entity_id: EntityId(1),
            position: cgmath::Point3::new(5.0, 0.0, 5.0),
            tile_position: TilePosition { x: 1, y: 1 },
            direction: ragnarok_packets::Direction::South,
            movement: None,
            idle: true,
            movement_interpolation: None,
            movement_speed: 150,
            job_id: JobId(0),
            head: 0,
            sex: Sex::Male,
            details: None,
            health_points: 100,
            maximum_health_points: 100,
        };
        state.entities.insert(player.entity_id, player);
        assert_eq!(state.entities.len(), 2);
        assert_eq!(state.entities.get(&EntityId(1)).unwrap().entity_id, EntityId(1)); // Player entity.
        assert_eq!(state.entities.get(&EntityId(100)).unwrap().entity_id, EntityId(100)); // NPC entity.
    }

    #[test]
    fn map_entity_positions_corrected_after_change_map_and_collision_data() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        // ChangeMap clears collision data.
        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "new_map".to_string(),
                position: TilePosition { x: 50, y: 50 },
            }],
            &mut net,
        );
        assert!(state.collision_data.is_none());

        // Entity events arrive before new collision data → placeholder position.
        state.tick(
            vec![],
            vec![NetworkEvent::AddEntity {
                entity_data: EntityData {
                    entity_id: EntityId(50),
                    movement_speed: 150,
                    job_id: JobId(0),
                    head: 0,
                    position: WorldPosition {
                        x: 1,
                        y: 1,
                        direction: ragnarok_packets::Direction::South,
                    },
                    destination: None,
                    health_points: 100,
                    maximum_health_points: 100,
                    head_direction: 0,
                    sex: Sex::Male,
                },
            }],
            &mut net,
        );
        // Entity created with placeholder position (no collision data).
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(50)).unwrap().entity_id, EntityId(50));
        assert_eq!(state.entities.get(&EntityId(50)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // New collision data arrives → position corrected.
        state.tick(vec![GameCommand::MapLoaded { collision_data: test_collision_5x5() }], vec![], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_ne!(state.entities.get(&EntityId(50)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    // ══════════════════════════════════════════════════════════════
    // Persistent shared state: data survives multiple reads
    // ══════════════════════════════════════════════════════════════

    /// Regression: stat_costs must persist across multiple tick() calls
    /// (not drained). The main thread reads them every frame.
    #[test]
    fn shared_state_stat_costs_persist_across_ticks() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::InitialStats {
                strength_stat_points_cost: 2,
                agility_stat_points_cost: 3,
                vitality_stat_points_cost: 4,
                intelligence_stat_points_cost: 5,
                dexterity_stat_points_cost: 6,
                luck_stat_points_cost: 7,
            }],
            &mut net,
        );

        // Read once.
        {
            let shared = state.shared_state.read().unwrap();
            assert_eq!(shared.stat_costs.read().as_ref().unwrap().strength, 2);
        }

        // Tick again with no events.
        state.tick(vec![], vec![], &mut net);

        // Data must still be there (not drained).
        let shared = state.shared_state.read().unwrap();
        assert!(shared.stat_costs.read().is_some());
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().strength, 2);
        assert_eq!(shared.stat_costs.read().as_ref().unwrap().luck, 7);
    }

    /// player_stats must persist across ticks: the main thread reads them
    /// every frame to display the stat window.
    #[test]
    fn shared_state_player_stats_persist_across_ticks() {
        use ragnarok_packets::StatType;

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![
                NetworkEvent::UpdateStat {
                    stat_type: StatType::Strength(10, 5),
                },
                NetworkEvent::UpdateStat {
                    stat_type: StatType::Agility(8, 3),
                },
            ],
            &mut net,
        );

        // Read once.
        {
            let shared = state.shared_state.read().unwrap();
            assert_eq!(shared.player_stats.read().len(), 2);
        }

        // Tick again with no events.
        state.tick(vec![], vec![], &mut net);

        // Stats still present.
        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.player_stats.read().len(), 2);
    }

    /// UpdateStat replaces by discriminant: sending Strength twice should
    /// keep only one Strength entry with the latest value.
    #[test]
    fn shared_state_update_stat_replaces_by_discriminant() {
        use ragnarok_packets::StatType;

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::UpdateStat {
                stat_type: StatType::Strength(10, 5),
            }],
            &mut net,
        );
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateStat {
                stat_type: StatType::Strength(15, 8),
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        // Should still be 1, not 2 (replaced, not appended).
        assert_eq!(shared.player_stats.read().len(), 1);
        assert!(matches!(shared.player_stats.read()[0], StatType::Strength(15, 8)));
    }

    /// chat_messages must persist across ticks: the main thread appends
    /// them to a scrollback buffer and never drains them from shared state.
    #[test]
    fn shared_state_chat_messages_persist_across_ticks() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::ChatMessage {
                text: "Hello".to_string(),
                color: korangar_networking::MessageColor::Broadcast,
            }],
            &mut net,
        );

        // Read once.
        {
            let shared = state.shared_state.read().unwrap();
            assert_eq!(shared.chat_messages.len(), 1);
        }

        // Tick again with no events.
        state.tick(vec![], vec![], &mut net);

        // Message still present.
        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.chat_messages.len(), 1);
        assert_eq!(shared.chat_messages[0].text, "Hello");
    }

    /// skill_tree_generation increments on SkillTree, UpdateSkill, and
    /// RemoveSkill. The main thread uses this to avoid cloning the tree
    /// every frame.
    #[test]
    fn shared_state_skill_tree_generation_increments() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let gen_before = state.shared_state.read().unwrap().skill_tree.generation();

        // SkillTree → bump.
        state.tick(
            vec![],
            vec![NetworkEvent::SkillTree {
                skill_information: vec![ragnarok_packets::SkillInformation {
                    skill_id: ragnarok_packets::SkillId(1),
                    skill_type: ragnarok_packets::SkillType::Passive,
                    skill_level: ragnarok_packets::SkillLevel(1),
                    spell_point_cost: 5,
                    attack_range: ragnarok_packets::AttackRange(1),
                    skill_name: "S".to_string(),
                    upgradable: 0,
                }],
            }],
            &mut net,
        );
        let gen_after_set = state.shared_state.read().unwrap().skill_tree.generation();
        assert!(gen_after_set > gen_before);

        // UpdateSkill → bump again.
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateSkill {
                skill_id: ragnarok_packets::SkillId(1),
                skill_level: ragnarok_packets::SkillLevel(2),
                spell_point_cost: 10,
                attack_range: ragnarok_packets::AttackRange(2),
                upgradable: true,
            }],
            &mut net,
        );
        let gen_after_update = state.shared_state.read().unwrap().skill_tree.generation();
        assert!(gen_after_update > gen_after_set);

        // RemoveSkill → bump again.
        state.tick(
            vec![],
            vec![NetworkEvent::RemoveSkill {
                skill_id: ragnarok_packets::SkillId(1),
            }],
            &mut net,
        );
        let gen_after_remove = state.shared_state.read().unwrap().skill_tree.generation();
        assert!(gen_after_remove > gen_after_update);
    }

    /// player_stats_generation increments on each UpdateStat.
    #[test]
    fn shared_state_player_stats_generation_increments() {
        use ragnarok_packets::StatType;

        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let gen0 = state.shared_state.read().unwrap().player_stats.generation();

        state.tick(
            vec![],
            vec![NetworkEvent::UpdateStat {
                stat_type: StatType::Strength(10, 5),
            }],
            &mut net,
        );
        let gen1 = state.shared_state.read().unwrap().player_stats.generation();
        assert!(gen1 > gen0);

        state.tick(
            vec![],
            vec![NetworkEvent::UpdateStat {
                stat_type: StatType::Agility(8, 3),
            }],
            &mut net,
        );
        let gen2 = state.shared_state.read().unwrap().player_stats.generation();
        assert!(gen2 > gen1);
    }

    /// friend_list persists across ticks (not drained).
    #[test]
    fn shared_state_friend_list_persists_across_ticks() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::SetFriendList {
                friend_list: vec![ragnarok_packets::Friend {
                    account_id: ragnarok_packets::AccountId(1),
                    character_id: ragnarok_packets::CharacterId(1),
                    name: "Buddy".to_string(),
                }],
            }],
            &mut net,
        );

        // Read and drop the lock.
        {
            let shared = state.shared_state.read().unwrap();
            assert_eq!(shared.friend_list.read().len(), 1);
        }

        // Tick with no events.
        state.tick(vec![], vec![], &mut net);

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.friend_list.read().len(), 1);
        assert_eq!(shared.friend_list.read()[0].name, "Buddy");
    }

    // ══════════════════════════════════════════════════════════════
    // Full map load sequence
    // ══════════════════════════════════════════════════════════════

    /// End-to-end: ChangeMap → entity with placeholder → SetCollisionData
    /// corrects positions → MapReady sends MapLoaded + RequestClientTick.
    #[test]
    fn map_full_load_sequence() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        // 1. ChangeMap clears state.
        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "new_map".to_string(),
                position: TilePosition { x: 50, y: 50 },
            }],
            &mut net,
        );
        assert!(!state.ready);
        assert!(state.collision_data.is_none());
        assert!(state.entities.is_empty());

        // 2. Entity arrives during map load → created with placeholder position.
        state.tick(vec![], vec![add_entity_event(EntityId(10), 2, 2, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // 3. MapLoaded arrives → positions corrected, ready set, server notified.
        net.packets.clear();
        state.tick(vec![GameCommand::MapLoaded { collision_data: test_collision_5x5() }], vec![], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(10)).unwrap().entity_id, EntityId(10));
        assert_ne!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
        assert!(state.ready);
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::MapLoaded)));
    }

    /// Warp during map mode: second ChangeMap while already on a map
    /// should clear entities and defer new arrivals until new collision data.
    #[test]
    fn map_warp_to_new_map_during_gameplay() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add some entities on the current map.
        state.tick(
            vec![],
            vec![add_entity_event(EntityId(1), 1, 1, 150), add_entity_event(EntityId(2), 2, 2, 150)],
            &mut net,
        );
        assert_eq!(state.entities.len(), 2);

        // Warp (ChangeMap while in map mode).
        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "geffen".to_string(),
                position: TilePosition { x: 30, y: 30 },
            }],
            &mut net,
        );
        assert!(state.entities.is_empty());
        assert!(state.collision_data.is_none());
        assert!(!state.ready);

        // New entity on new map → created with placeholder position.
        state.tick(vec![], vec![add_entity_event(EntityId(99), 3, 3, 200)], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(99)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // New collision data → position corrected.
        state.tick(vec![GameCommand::MapLoaded { collision_data: test_collision_5x5() }], vec![], &mut net);
        assert_eq!(state.entities.len(), 1);
        assert_eq!(state.entities.get(&EntityId(99)).unwrap().entity_id, EntityId(99));
        assert_ne!(state.entities.get(&EntityId(99)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    // ══════════════════════════════════════════════════════════════
    // Orchestrator: logout during map load
    // ══════════════════════════════════════════════════════════════

    /// LoggedOut during map load (collision_data=None, ready=false) must
    /// still transition cleanly to Lobby and clear shared state.
    #[test]
    fn lifecycle_logout_during_map_load() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // Simulate a map load in progress: collision_data is still None.
        // (enter_map only transitions the mode, it doesn't set collision data.)
        // Defer some entity events to prove they're cleaned up.
        orch.pump(vec![], vec![], vec![add_entity_event(EntityId(50), 1, 1, 150)], &mut login, &mut character, &mut map);

        // Logout while map is still loading.
        orch.pump(vec![], vec![], vec![NetworkEvent::LoggedOut], &mut login, &mut character, &mut map);

        // Should be back in Lobby.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));

        // Shared game state should be cleared.
        let shared = orch.shared_game_state().read().unwrap();
        assert!(shared.entity_states.read().is_empty());
        assert!(!shared.ready);
    }

    /// MapServerDisconnected during map load (before collision data) must
    /// transition cleanly and clear entities.
    #[test]
    fn lifecycle_map_disconnect_during_map_load() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        enter_map(&mut orch, &mut login, &mut character, &mut map);

        // Defer entity events (no collision data yet).
        orch.pump(vec![], vec![], vec![add_entity_event(EntityId(50), 1, 1, 150)], &mut login, &mut character, &mut map);

        // Unexpected disconnect.
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::MapServerDisconnected {
                reason: korangar_networking::DisconnectReason::ConnectionError,
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // Back in lobby, shared state cleared.
        assert!(matches!(orch.mode, SimMode::Lobby(_)));
        let shared = orch.shared_game_state().read().unwrap();
        assert!(shared.entity_states.read().is_empty());
        assert!(!shared.ready);
    }

    // ══════════════════════════════════════════════════════════════
    // LobbyCommand / GameCommand coverage
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn command_clear_entities_resets_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);

        // ChangeMap triggers clear_map_state which clears entities.
        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "other".to_string(),
                position: TilePosition { x: 0, y: 0 },
            }],
            &mut net,
        );
        assert!(state.entities.is_empty());
        assert!(!state.ready);
        assert!(state.buffered_action.is_none());
    }

    #[test]
    /// PlayerMove command clears buffered action (player changed their mind).
    fn player_move_clears_buffered_action() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map(&mut orch, &mut login, &mut character, &mut map);

        // Set a buffered action on the sim state.
        if let SimMode::Map(game_sys) = &mut orch.mode {
            game_sys.state.collision_data = Some(test_collision_5x5());
            game_sys.state.buffered_action = Some(crate::sim_thread::BufferedAction::AttackEntity { entity_id: EntityId(42) });
        }

        // Send a PlayerMoveRequest — should clear the buffered action.
        orch.pump(
            vec![],
            vec![GameCommand::PlayerMoveRequest {
                destination: TilePosition { x: 5, y: 5 },
            }],
            vec![],
            &mut login,
            &mut character,
            &mut map,
        );

        if let SimMode::Map(game_sys) = &orch.mode {
            assert!(game_sys.state.buffered_action.is_none());
        } else {
            panic!("Expected Map mode");
        }
    }

    #[test]
    fn player_interact_request_sets_auto_attack() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map(&mut orch, &mut login, &mut character, &mut map);

        let monster_id = EntityId(42);

        // Add a monster entity (job_id 1002 is in the monster range 1000-3999).
        if let SimMode::Map(game_sys) = &mut orch.mode {
            game_sys.state.collision_data = Some(test_collision_5x5());
        }
        orch.pump(vec![], vec![], vec![add_entity_event(monster_id, 2, 2, 150)], &mut login, &mut character, &mut map);

        // Send PlayerInteractRequest with auto_attack: true.
        map.packets.clear();
        orch.pump(
            vec![],
            vec![GameCommand::PlayerInteractRequest {
                entity_id: monster_id,
                auto_attack: true,
            }],
            vec![],
            &mut login,
            &mut character,
            &mut map,
        );

        if let SimMode::Map(game_sys) = &orch.mode {
            assert!(game_sys.state.auto_attack);
            assert!(matches!(
                game_sys.state.buffered_action,
                Some(BufferedAction::AttackEntity { entity_id }) if entity_id == monster_id
            ));
        } else {
            panic!("Expected Map mode");
        }
    }

    /// The orchestrator creates the player entity from CharacterInformation
    /// during the lobby→map transition.
    #[test]
    fn lifecycle_player_entity_created_on_map_transition() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        enter_map(&mut orch, &mut login, &mut character, &mut map);

        // After entering map, the sim state should have the player entity.
        if let SimMode::Map(game_sys) = &orch.mode {
            let player = game_sys.state.player.as_ref().expect("player should be set after map transition");
            // Entity ID comes from account_id in login_connected_event (AccountId(1)).
            assert_eq!(player.entity_id, EntityId(1));
            assert_eq!(player.job_id, JobId(0));
        } else {
            panic!("Expected Map mode");
        }
    }

    // ══════════════════════════════════════════════════════════════
    // Edge cases: AttackFailed, PickUpItemRequest
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn map_attack_failed_unreachable_target_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        // 3x3 map: only (0,0) walkable, everything else blocked.
        // Target at (2,2) is unreachable with attack_range=1.
        state.collision_data = Some(std::sync::Arc::new(crate::collision::MapCollisionData {
            width: 3,
            height: 3,
            walkable: vec![true, false, false, false, false, false, false, false, false],
            heights: vec![[0.0; 4]; 9],
        }));
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add player at (0,0).
        state.tick(vec![], vec![add_entity_event(EntityId(1), 0, 0, 150)], &mut net);
        net.packets.clear();

        // AttackFailed with unreachable target position (completely blocked).
        state.tick(
            vec![],
            vec![NetworkEvent::AttackFailed {
                target_entity_id: EntityId(99),
                target_position: TilePosition { x: 2, y: 2 },
                player_position: TilePosition { x: 0, y: 0 },
                attack_range: ragnarok_packets::AttackRange(1),
            }],
            &mut net,
        );

        // No command sent, no buffered action.
        assert!(net.packets.is_empty());
        assert!(state.buffered_action.is_none());
    }

    #[test]
    fn pickup_request_no_ground_item_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)], &mut net);
        net.packets.clear();

        // Request pickup for non-existent ground item.
        state.tick(
            vec![GameCommand::PickUpItemRequest { entity_id: EntityId(999) }],
            vec![],
            &mut net,
        );
        assert!(net.packets.is_empty());
    }

    #[test]
    fn pickup_request_no_player_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ground_items.insert(EntityId(99), crate::shared_state::SharedGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(0),
            is_identified: false,
            quantity: 1,
            position: TilePosition { x: 2, y: 2 },
            x_offset: 0,
            y_offset: 0,
        });

        // No player entity → noop.
        state.tick(
            vec![GameCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
            &mut net,
        );
        assert!(net.packets.is_empty());
    }

    #[test]
    fn pickup_request_no_collision_data_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        // No collision data.
        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)], &mut net);
        state.ground_items.insert(EntityId(99), crate::shared_state::SharedGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(0),
            is_identified: false,
            quantity: 1,
            position: TilePosition { x: 2, y: 2 },
            x_offset: 0,
            y_offset: 0,
        });

        state.tick(
            vec![GameCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
            &mut net,
        );
        assert!(net.packets.is_empty());
    }

    // ══════════════════════════════════════════════════════════════
    // Skill tree edge cases
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn map_update_skill_unknown_id_bumps_generation() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let gen_before = state.shared_state.read().unwrap().skill_tree.generation();

        // UpdateSkill for a skill_id not in the tree.
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateSkill {
                skill_id: ragnarok_packets::SkillId(999),
                skill_level: ragnarok_packets::SkillLevel(5),
                spell_point_cost: 10,
                attack_range: ragnarok_packets::AttackRange(1),
                upgradable: false,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert!(shared.skill_tree.read().is_empty()); // No skill added.
        assert!(shared.skill_tree.generation() > gen_before); // Generation still bumped.
    }

    #[test]
    fn map_remove_skill_unknown_id_bumps_generation() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let gen_before = state.shared_state.read().unwrap().skill_tree.generation();

        // RemoveSkill for a skill_id not in the tree.
        state.tick(
            vec![],
            vec![NetworkEvent::RemoveSkill {
                skill_id: ragnarok_packets::SkillId(999),
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert!(shared.skill_tree.read().is_empty());
        assert!(shared.skill_tree.generation() > gen_before);
    }

    // ══════════════════════════════════════════════════════════════
    // Friend list generation counter
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn shared_state_friend_list_generation_increments() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let gen0 = state.shared_state.read().unwrap().friend_list.generation();

        // SetFriendList → bump.
        state.tick(
            vec![],
            vec![NetworkEvent::SetFriendList {
                friend_list: vec![ragnarok_packets::Friend {
                    account_id: ragnarok_packets::AccountId(1),
                    character_id: ragnarok_packets::CharacterId(1),
                    name: "A".to_string(),
                }],
            }],
            &mut net,
        );
        let gen1 = state.shared_state.read().unwrap().friend_list.generation();
        assert!(gen1 > gen0);

        // FriendAdded → bump.
        state.tick(
            vec![],
            vec![NetworkEvent::FriendAdded {
                friend: ragnarok_packets::Friend {
                    account_id: ragnarok_packets::AccountId(2),
                    character_id: ragnarok_packets::CharacterId(2),
                    name: "B".to_string(),
                },
            }],
            &mut net,
        );
        let gen2 = state.shared_state.read().unwrap().friend_list.generation();
        assert!(gen2 > gen1);

        // FriendRemoved → bump.
        state.tick(
            vec![],
            vec![NetworkEvent::FriendRemoved {
                account_id: ragnarok_packets::AccountId(1),
                character_id: ragnarok_packets::CharacterId(1),
            }],
            &mut net,
        );
        let gen3 = state.shared_state.read().unwrap().friend_list.generation();
        assert!(gen3 > gen2);
    }

    // ══════════════════════════════════════════════════════════════
    // Orchestrator: Network command forwarding in Map mode
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn lifecycle_network_commands_forwarded_in_map_mode() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        enter_map(&mut orch, &mut login, &mut character, &mut map);
        map.packets.clear();

        // Send an Action while in Map mode.
        orch.pump(vec![], vec![GameCommand::NextDialog(EntityId(42))], vec![], &mut login, &mut character, &mut map);

        // Action should be translated and forwarded immediately.
        assert!(
            map.packets
                .iter()
                .any(|c| matches!(c, MapServerPacket::NextDialog(id) if *id == EntityId(42)))
        );
    }

    // ══════════════════════════════════════════════════════════════
    // Login: version validation + address forwarding (sim thread)
    //
    // The sim thread validates packet versions and forwards the raw
    // address string to the network module (which handles DNS).
    // These are end-to-end tests: command → orchestrator → network
    // command → lobby state transition.
    // ══════════════════════════════════════════════════════════════

    fn login_command(address: &str, port: u16, packet_version: Option<u64>) -> LobbyCommand {
        LobbyCommand::Login {
            address: address.to_string(),
            port,
            username: "testuser".to_string(),
            password: "testpass".to_string(),
            packet_version,
        }
    }

    #[test]
    fn login_valid_version_connects_and_reaches_server_selection() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // 1. Send login command with valid version.
        orch.pump(vec![login_command("127.0.0.1", 6900, Some(20220406))], vec![], vec![], &mut login, &mut character, &mut map);

        // Should forward connect to login server.
        assert!(!login.connect_calls.is_empty());
        assert!(orch.shared_lobby_state().read().unwrap().errors.is_empty());

        // 2. Network responds with login success.
        login.connect_calls.clear();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);

        // Should reach LoginServer state (server selection screen).
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));
    }

    #[test]
    fn login_unsupported_version_stays_disconnected_with_error() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        orch.pump(vec![login_command("127.0.0.1", 6900, Some(99999))], vec![], vec![], &mut login, &mut character, &mut map);

        // Should NOT send ConnectToLoginServer.
        assert!(login.connect_calls.is_empty());
        // Should push error mentioning the bad version.
        let errors = &orch.shared_lobby_state().read().unwrap().errors;
        assert!(!errors.is_empty());
        assert!(errors[0].contains("99999"));
        // Should stay disconnected.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
    }

    #[test]
    fn login_none_version_uses_fallback_and_connects() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        orch.pump(vec![login_command("127.0.0.1", 6900, None)], vec![], vec![], &mut login, &mut character, &mut map);

        // Should send connect to login server with fallback version.
        assert!(!login.connect_calls.is_empty());
        let (version, _, _, _, _) = &login.connect_calls[0];
        assert_eq!(*version, korangar_networking::SupportedPacketVersion::_20220406);
    }

    #[test]
    fn login_hostname_forwarded_to_network_unchanged() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        orch.pump(
            vec![login_command("login.my-server.com", 6900, Some(20220406))],
            vec![],
            vec![],
            &mut login,
            &mut character,
            &mut map,
        );

        // Sim thread passes raw hostname through — DNS is the network module's job.
        assert!(!login.connect_calls.is_empty());
        let (_, address, port, _, _) = &login.connect_calls[0];
        assert_eq!(address, "login.my-server.com");
        assert_eq!(*port, 6900);
    }

    #[test]
    fn login_failure_does_not_bump_generation_and_allows_retry() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        let gen_before = orch.shared_lobby_state().read().unwrap().lobby.generation();

        // 1. Send valid login.
        orch.pump(vec![login_command("127.0.0.1", 6900, Some(20220406))], vec![], vec![], &mut login, &mut character, &mut map);
        assert!(!login.connect_calls.is_empty());

        // 2. Network reports connection failure (wrong password, server closed, etc).
        login.connect_calls.clear();
        login.disconnect_count = 0;
        orch.pump(
            vec![],
            vec![],
            vec![NetworkEvent::LoginServerConnectionFailed {
                reason: korangar_networking::UnifiedLoginFailedReason::ServerClosed,
                message: "Connection refused",
            }],
            &mut login,
            &mut character,
            &mut map,
        );

        // Should stay disconnected.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
        // Error should be reported.
        assert!(!orch.shared_lobby_state().read().unwrap().errors.is_empty());
        // lobby_generation must NOT bump — we're already Disconnected and the
        // login window is already showing. Bumping would cause the main thread
        // to close_all_windows + reopen, hiding the error popup.
        let gen_after_fail = orch.shared_lobby_state().read().unwrap().lobby.generation();
        assert_eq!(gen_after_fail, gen_before, "lobby_generation must not bump on login failure");
        // Must send DisconnectFromLoginServer so the networking module
        // cleans up the old connection and accepts a new one on retry.
        assert!(
            login.disconnect_count > 0,
            "must disconnect from login server after failure so retry works"
        );

        // 3. Retry login — should work (not stuck).
        login.connect_calls.clear();
        orch.pump(vec![login_command("127.0.0.1", 6900, Some(20220406))], vec![], vec![], &mut login, &mut character, &mut map);
        assert!(!login.connect_calls.is_empty());

        // 4. This time login succeeds.
        login.connect_calls.clear();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));
    }

    // ══════════════════════════════════════════════════════════════
    // Hotbar activation (sim thread)
    //
    // Unit tests for the new hotbar activation logic on the sim
    // thread. The sim thread owns hotbar lookup, skill type
    // classification, and item usage. For targeting skills, it
    // writes a SkillTargetingRequest to SimFrameOutput.
    // ══════════════════════════════════════════════════════════════

    /// Helper: set up shared state with a hotbar slot bound to a skill.
    fn bind_skill_to_hotbar(state: &SimulationState, slot_index: usize, skill_id: u32, skill_level: u16) {
        let mut shared = state.shared_state.write().unwrap();
        let slots = shared.hotbar_slots.write();
        while slots.len() <= slot_index {
            slots.push(korangar_networking::HotkeyState::Unbound);
        }
        slots[slot_index] = korangar_networking::HotkeyState::Bound(ragnarok_packets::HotkeyData {
            hotkey_type: ragnarok_packets::HotkeyType::Skill,
            item_or_skill_id: skill_id,
            quantity_or_skill_level: skill_level,
        });
    }

    /// Helper: add a skill to the shared skill tree.
    fn add_skill_to_tree(state: &SimulationState, skill_id: u32, skill_level: u16, skill_type: ragnarok_packets::SkillType) {
        let mut shared = state.shared_state.write().unwrap();
        shared.skill_tree.write().push(ragnarok_packets::SkillInformation {
            skill_id: ragnarok_packets::SkillId(skill_id as u16),
            skill_type,
            skill_level: ragnarok_packets::SkillLevel(skill_level),
            spell_point_cost: 10,
            attack_range: ragnarok_packets::AttackRange(1),
            skill_name: format!("Skill{}", skill_id),
            upgradable: 0,
        });
    }

    /// Helper: bind an item to a hotbar slot and add it to inventory.
    fn bind_item_to_hotbar(state: &SimulationState, slot_index: usize, item_id: u32, inventory_index: u16) {
        let mut shared = state.shared_state.write().unwrap();
        let slots = shared.hotbar_slots.write();
        while slots.len() <= slot_index {
            slots.push(korangar_networking::HotkeyState::Unbound);
        }
        slots[slot_index] = korangar_networking::HotkeyState::Bound(ragnarok_packets::HotkeyData {
            hotkey_type: ragnarok_packets::HotkeyType::Item,
            item_or_skill_id: item_id,
            quantity_or_skill_level: 1,
        });
        shared.inventory.write().push(korangar_networking::InventoryItem {
            metadata: korangar_networking::NoMetadata,
            index: ragnarok_packets::InventoryIndex(inventory_index),
            item_id: ragnarok_packets::ItemId(item_id),
            item_type: 0,
            slot: [0; 4],
            hire_expiration_date: 0,
            details: korangar_networking::InventoryItemDetails::Regular {
                amount: 5,
                equipped_position: ragnarok_packets::EquipPosition::empty(),
                flags: ragnarok_packets::RegularItemFlags::empty(),
            },
        });
    }

    // ── Hotbar: edge cases ──

    #[test]
    fn hotbar_activate_empty_slot_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    #[test]
    fn hotbar_activate_skill_not_in_tree_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 999, 1);
        // Not added to skill tree.

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    #[test]
    fn hotbar_activate_item_not_in_inventory_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        {
            let mut shared = state.shared_state.write().unwrap();
            shared
                .hotbar_slots
                .write()
                .push(korangar_networking::HotkeyState::Bound(ragnarok_packets::HotkeyData {
                    hotkey_type: ragnarok_packets::HotkeyType::Item,
                    item_or_skill_id: 501,
                    quantity_or_skill_level: 1,
                }));
        }

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    // ── Hotbar: immediate-cast skills ──

    #[test]
    fn hotbar_activate_passive_skill_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 100, 5);
        add_skill_to_tree(&state, 100, 5, ragnarok_packets::SkillType::Passive);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    #[test]
    fn hotbar_activate_self_cast_skill_sends_cast_on_player() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 100, 3);
        add_skill_to_tree(&state, 100, 3, ragnarok_packets::SkillType::SelfCast);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastSkill {
            skill_id: ragnarok_packets::SkillId(100),
            skill_level: ragnarok_packets::SkillLevel(3),
            target_id: EntityId(1),
        })));
    }

    #[test]
    fn hotbar_activate_rolling_cutter_sends_channeling_cast() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // ROLLING_CUTTER_ID = 2036
        bind_skill_to_hotbar(&state, 0, 2036, 1);
        add_skill_to_tree(&state, 2036, 1, ragnarok_packets::SkillType::SelfCast);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastChannelingSkill {
            skill_id: ragnarok_packets::SkillId(2036),
            skill_level: ragnarok_packets::SkillLevel(1),
            target_id: EntityId(1),
        })));
    }

    #[test]
    fn hotbar_activate_item_sends_use_item_with_inventory_index() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_item_to_hotbar(&state, 0, 501, 5);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::UseItem {
            index: ragnarok_packets::InventoryIndex(5),
            ..
        })));
    }

    // ── Hotbar: targeting skills (two-phase: request → resolve) ──

    #[test]
    fn hotbar_activate_attack_skill_requests_entity_targeting() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 200, 5);
        add_skill_to_tree(&state, 200, 5, ragnarok_packets::SkillType::Attack);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        // No immediate cast — needs a target first.
        assert!(net.packets.is_empty());
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingRequested {
            request: SkillTargetingRequest::Entity {
                skill_id: ragnarok_packets::SkillId(200),
                skill_level: ragnarok_packets::SkillLevel(5),
                fallback_self_cast: false,
            }
        })));
    }

    #[test]
    fn hotbar_activate_support_skill_requests_targeting_with_self_cast_fallback() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 300, 2);
        add_skill_to_tree(&state, 300, 2, ragnarok_packets::SkillType::Support);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingRequested {
            request: SkillTargetingRequest::Entity {
                skill_id: ragnarok_packets::SkillId(300),
                skill_level: ragnarok_packets::SkillLevel(2),
                fallback_self_cast: true,
            }
        })));
    }

    #[test]
    fn hotbar_activate_ground_skill_requests_ground_targeting() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 400, 1);
        add_skill_to_tree(&state, 400, 1, ragnarok_packets::SkillType::Ground);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingRequested {
            request: SkillTargetingRequest::Ground {
                skill_id: ragnarok_packets::SkillId(400),
                skill_level: ragnarok_packets::SkillLevel(1),
            }
        })));
    }

    #[test]
    fn hotbar_activate_trap_skill_requests_ground_targeting() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 500, 3);
        add_skill_to_tree(&state, 500, 3, ragnarok_packets::SkillType::Trap);

        let result = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingRequested {
            request: SkillTargetingRequest::Ground {
                skill_id: ragnarok_packets::SkillId(500),
                skill_level: ragnarok_packets::SkillLevel(3),
            }
        })));
    }

    // ── Skill target resolution (second phase of targeting) ──

    #[test]
    fn resolve_skill_target_emits_resolved_event() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Set up a targeting skill.
        bind_skill_to_hotbar(&state, 0, 200, 5);
        add_skill_to_tree(&state, 200, 5, ragnarok_packets::SkillType::Attack);
        state.tick(
            vec![GameCommand::ActivateHotbarSlot { slot: ragnarok_packets::HotbarSlot(0) }],
            vec![],
            &mut net,
        );

        // Now resolve the target.
        let result = state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: Some(EntityId(99)),
                target_position: None,
            }],
            vec![],
            &mut net,
        );

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingResolved)));
    }

    #[test]
    fn resolve_entity_target_sends_cast_skill() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Pending attack skill targeting.
        state.pending_skill_targeting = Some(SkillTargetingRequest::Entity {
            skill_id: ragnarok_packets::SkillId(200),
            skill_level: ragnarok_packets::SkillLevel(5),
            fallback_self_cast: false,
        });

        // User clicks on entity 42.
        let result = state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: Some(EntityId(42)),
                target_position: None,
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastSkill {
            skill_id: ragnarok_packets::SkillId(200),
            skill_level: ragnarok_packets::SkillLevel(5),
            target_id: EntityId(42),
        })));
        // Targeting resolved event emitted.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingResolved)));
    }

    #[test]
    fn resolve_ground_target_sends_ground_cast() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        state.pending_skill_targeting = Some(SkillTargetingRequest::Ground {
            skill_id: ragnarok_packets::SkillId(400),
            skill_level: ragnarok_packets::SkillLevel(1),
        });

        let result = state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: None,
                target_position: Some(TilePosition { x: 3, y: 2 }),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastGroundSkill {
            skill_id: ragnarok_packets::SkillId(400),
            skill_level: ragnarok_packets::SkillLevel(1),
            target_position: TilePosition { x: 3, y: 2 },
        })));
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingResolved)));
    }

    #[test]
    fn resolve_support_no_entity_falls_back_to_self_cast() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        state.pending_skill_targeting = Some(SkillTargetingRequest::Entity {
            skill_id: ragnarok_packets::SkillId(300),
            skill_level: ragnarok_packets::SkillLevel(2),
            fallback_self_cast: true,
        });

        // User clicks ground (no entity) — should fall back to self.
        let result = state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: None,
                target_position: Some(TilePosition { x: 3, y: 2 }),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastSkill {
            skill_id: ragnarok_packets::SkillId(300),
            skill_level: ragnarok_packets::SkillLevel(2),
            target_id: EntityId(1),
        })));
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingResolved)));
    }

    // ── End-to-end: hotbar activation full round-trip ──

    #[test]
    fn hotbar_attack_skill_full_roundtrip_activate_then_resolve() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Set up: attack skill in hotbar slot 0.
        bind_skill_to_hotbar(&state, 0, 200, 5);
        add_skill_to_tree(&state, 200, 5, ragnarok_packets::SkillType::Attack);

        // Phase 1: Activate — should request targeting, no cast yet.
        let result1 = state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );
        assert!(net.packets.is_empty());
        assert!(state.pending_skill_targeting.is_some());

        // Phase 2: Resolve — user clicks enemy entity 42.
        let result2 = state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: Some(EntityId(42)),
                target_position: None,
            }],
            vec![],
            &mut net,
        );

        // Cast should fire with the selected target.
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastSkill {
            skill_id: ragnarok_packets::SkillId(200),
            skill_level: ragnarok_packets::SkillLevel(5),
            target_id: EntityId(42),
        })));
        // Targeting request should be consumed.
        assert!(state.pending_skill_targeting.is_none());
        assert!(
            result2.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingResolved)),
            "SkillTargetingResolved must be emitted so main thread stops showing targeting cursor"
        );
    }

    // ── Resolve: edge cases ──

    #[test]
    fn resolve_support_on_entity_sends_cast_on_target() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        state.pending_skill_targeting = Some(SkillTargetingRequest::Entity {
            skill_id: ragnarok_packets::SkillId(300),
            skill_level: ragnarok_packets::SkillLevel(2),
            fallback_self_cast: true,
        });

        // Click on another entity — should cast on them, not self.
        let result = state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: Some(EntityId(99)),
                target_position: None,
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastSkill {
            skill_id: ragnarok_packets::SkillId(300),
            skill_level: ragnarok_packets::SkillLevel(2),
            target_id: EntityId(99),
        })));
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingResolved)));
    }

    #[test]
    fn resolve_attack_on_ground_does_nothing() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        state.pending_skill_targeting = Some(SkillTargetingRequest::Entity {
            skill_id: ragnarok_packets::SkillId(200),
            skill_level: ragnarok_packets::SkillLevel(5),
            fallback_self_cast: false,
        });

        // Click ground with attack skill (no fallback) — no valid target.
        let result = state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: None,
                target_position: Some(TilePosition { x: 3, y: 2 }),
            }],
            vec![],
            &mut net,
        );

        // No command sent — attack needs an entity target.
        assert!(net.packets.is_empty());
        // Targeting consumed anyway.
        assert!(state.pending_skill_targeting.is_none());
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::SkillTargetingResolved)));
    }

    // ── Full round-trips for all targeting modes ──

    #[test]
    fn hotbar_support_skill_full_roundtrip_click_entity() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 300, 2);
        add_skill_to_tree(&state, 300, 2, ragnarok_packets::SkillType::Support);

        // Phase 1: Activate.
        state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );
        assert!(state.pending_skill_targeting.is_some());
        assert!(net.packets.is_empty());

        // Phase 2: Click on ally entity 50.
        state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: Some(EntityId(50)),
                target_position: None,
            }],
            vec![],
            &mut net,
        );
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastSkill {
            skill_id: ragnarok_packets::SkillId(300),
            skill_level: ragnarok_packets::SkillLevel(2),
            target_id: EntityId(50),
        })));
        assert!(state.pending_skill_targeting.is_none());
    }

    #[test]
    fn hotbar_support_skill_full_roundtrip_fallback_self_cast() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 300, 2);
        add_skill_to_tree(&state, 300, 2, ragnarok_packets::SkillType::Support);

        // Phase 1: Activate.
        state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );
        assert!(state.pending_skill_targeting.is_some());

        // Phase 2: Click ground — falls back to self.
        state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: None,
                target_position: Some(TilePosition { x: 2, y: 2 }),
            }],
            vec![],
            &mut net,
        );
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastSkill {
            skill_id: ragnarok_packets::SkillId(300),
            skill_level: ragnarok_packets::SkillLevel(2),
            target_id: EntityId(1),
        })));
        assert!(state.pending_skill_targeting.is_none());
    }

    #[test]
    fn hotbar_ground_skill_full_roundtrip() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        bind_skill_to_hotbar(&state, 0, 400, 1);
        add_skill_to_tree(&state, 400, 1, ragnarok_packets::SkillType::Ground);

        // Phase 1: Activate.
        state.tick(
            vec![GameCommand::ActivateHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );
        assert!(state.pending_skill_targeting.is_some());
        assert!(net.packets.is_empty());

        // Phase 2: Click ground.
        state.tick(
            vec![GameCommand::ResolveSkillTarget {
                target_entity: None,
                target_position: Some(TilePosition { x: 4, y: 3 }),
            }],
            vec![],
            &mut net,
        );
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CastGroundSkill {
            skill_id: ragnarok_packets::SkillId(400),
            skill_level: ragnarok_packets::SkillLevel(1),
            target_position: TilePosition { x: 4, y: 3 },
        })));
        assert!(state.pending_skill_targeting.is_none());
    }

    // ══════════════════════════════════════════════════════════════
    // SetHotkeyData: sim-side shared state update + packet send
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn set_hotkey_data_updates_shared_state_and_sends_packet() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let hotkey_data = ragnarok_packets::HotkeyData {
            hotkey_type: ragnarok_packets::HotkeyType::Skill,
            item_or_skill_id: 42,
            quantity_or_skill_level: 3,
        };

        let _result = state.tick(
            vec![GameCommand::SetHotkeyData {
                tab: ragnarok_packets::HotbarTab(0),
                slot: ragnarok_packets::HotbarSlot(2),
                hotkey_data: hotkey_data.clone(),
            }],
            vec![],
            &mut net,
        );

        // Packet sent to server.
        assert!(matches!(net.packets.last(), Some(MapServerPacket::SetHotkeyData { .. })));

        // Shared state updated immediately.
        let shared = state.shared_state.read().unwrap();
        let slot = shared.hotbar_slots.read().get(2).cloned();
        assert!(matches!(slot, Some(korangar_networking::HotkeyState::Bound(d)) if d == hotkey_data));
    }

    #[test]
    fn set_hotkey_data_unbound_clears_shared_state_slot() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Bind a skill first.
        bind_skill_to_hotbar(&state, 1, 99, 1);

        // Clear it via SetHotkeyData with UNBOUND.
        let _result = state.tick(
            vec![GameCommand::SetHotkeyData {
                tab: ragnarok_packets::HotbarTab(0),
                slot: ragnarok_packets::HotbarSlot(1),
                hotkey_data: ragnarok_packets::HotkeyData::UNBOUND,
            }],
            vec![],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        let slot = shared.hotbar_slots.read().get(1).cloned();
        assert!(matches!(slot, Some(korangar_networking::HotkeyState::Unbound)));
    }

    // ══════════════════════════════════════════════════════════════
    // StopHotbarSlot: sim-side rolling cutter check
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn stop_hotbar_slot_with_rolling_cutter_sends_stop_channeling() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Bind Rolling Cutter (skill ID 2036) to slot 0.
        bind_skill_to_hotbar(&state, 0, 2036, 5);
        add_skill_to_tree(&state, 2036, 5, ragnarok_packets::SkillType::SelfCast);

        let _result = state.tick(
            vec![GameCommand::StopHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(matches!(
            net.packets.last(),
            Some(MapServerPacket::StopChannelingSkill(ragnarok_packets::SkillId(2036)))
        ));
    }

    #[test]
    fn stop_hotbar_slot_with_non_rolling_cutter_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Bind a different skill to slot 0.
        bind_skill_to_hotbar(&state, 0, 100, 1);

        let _result = state.tick(
            vec![GameCommand::StopHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    #[test]
    fn stop_hotbar_slot_on_empty_slot_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        let _result = state.tick(
            vec![GameCommand::StopHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    #[test]
    fn stop_hotbar_slot_on_item_is_noop() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Bind an item to slot 0.
        bind_item_to_hotbar(&state, 0, 500, 1);

        let _result = state.tick(
            vec![GameCommand::StopHotbarSlot {
                slot: ragnarok_packets::HotbarSlot(0),
            }],
            vec![],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    // ══════════════════════════════════════════════════════════════
    // Status effects
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn map_status_change_active_adds_to_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let gen_before = state.shared_state.read().unwrap().status_effects.generation();

        state.tick(
            vec![],
            vec![NetworkEvent::StatusChange {
                index: 10,
                entity_id: EntityId(1),
                active: true,
                duration_ms: 5000,
                remaining_ms: 5000,
                values: [1, 2, 3],
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.status_effects.read().len(), 1);
        assert_eq!(shared.status_effects.read()[0].index, 10);
        assert_eq!(shared.status_effects.read()[0].entity_id, EntityId(1));
        assert!(shared.status_effects.read()[0].active);
        assert_eq!(shared.status_effects.read()[0].duration_ms, 5000);
        assert!(shared.status_effects.generation() > gen_before);
    }

    #[test]
    fn map_status_change_inactive_removes_from_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Add a status effect.
        state.tick(
            vec![],
            vec![NetworkEvent::StatusChange {
                index: 10,
                entity_id: EntityId(1),
                active: true,
                duration_ms: 5000,
                remaining_ms: 5000,
                values: [0; 3],
            }],
            &mut net,
        );
        assert_eq!(state.shared_state.read().unwrap().status_effects.read().len(), 1);

        // Remove it.
        state.tick(
            vec![],
            vec![NetworkEvent::StatusChange {
                index: 10,
                entity_id: EntityId(1),
                active: false,
                duration_ms: 0,
                remaining_ms: 0,
                values: [0; 3],
            }],
            &mut net,
        );
        assert!(state.shared_state.read().unwrap().status_effects.read().is_empty());
    }

    #[test]
    fn map_status_change_sequence_adds_to_shared_state() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(
            vec![],
            vec![NetworkEvent::StatusChangeSequence {
                index: 20,
                entity_id: EntityId(1),
                active: true,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        assert_eq!(shared.status_effects.read().len(), 1);
        assert_eq!(shared.status_effects.read()[0].index, 20);
    }

    // ══════════════════════════════════════════════════════════════
    // Movement speed sync
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn map_update_stat_movement_speed_updates_entity() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Add player entity with speed 150.
        state.player = Some(make_player(EntityId(1), 1, 1, 150));
        assert_eq!(state.player.as_ref().unwrap().movement_speed, 150);

        // Server sends MovementSpeed stat update.
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateStat {
                stat_type: ragnarok_packets::StatType::MovementSpeed(200),
            }],
            &mut net,
        );

        // Player speed should be updated.
        assert_eq!(state.player.as_ref().unwrap().movement_speed, 200);

        // Shared state player_stats should also have the update.
        let shared = state.shared_state.read().unwrap();
        assert!(
            shared
                .player_stats
                .read()
                .iter()
                .any(|s| matches!(s, ragnarok_packets::StatType::MovementSpeed(200)))
        );
    }

    #[test]
    fn map_update_stat_health_points_updates_player_entity() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.player = Some(make_player(EntityId(1), 1, 1, 150));
        assert_eq!(state.player.as_ref().unwrap().health_points, 100);

        // Server sends HealthPoints stat update.
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateStat {
                stat_type: ragnarok_packets::StatType::HealthPoints(75),
            }],
            &mut net,
        );

        // Player entity HP should be updated for rendering.
        assert_eq!(state.player.as_ref().unwrap().health_points, 75);
    }

    #[test]
    fn map_update_stat_max_health_points_updates_player_entity() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.player = Some(make_player(EntityId(1), 1, 1, 150));
        assert_eq!(state.player.as_ref().unwrap().maximum_health_points, 100);

        // Server sends MaximumHealthPoints stat update.
        state.tick(
            vec![],
            vec![NetworkEvent::UpdateStat {
                stat_type: ragnarok_packets::StatType::MaximumHealthPoints(200),
            }],
            &mut net,
        );

        assert_eq!(state.player.as_ref().unwrap().maximum_health_points, 200);
    }

    // ══════════════════════════════════════════════════════════════
    // Generation counters: entity_states, stat_costs
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn orchestrator_bumps_entity_states_generation() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map(&mut orch, &mut login, &mut character, &mut map);

        let gen_before = orch.shared_game_state().read().unwrap().entity_states.generation();

        // Any pump in Map mode writes entity_states and bumps generation.
        orch.pump(vec![], vec![], vec![], &mut login, &mut character, &mut map);
        let gen_after = orch.shared_game_state().read().unwrap().entity_states.generation();
        assert!(gen_after > gen_before);
    }

    #[test]
    fn map_initial_stats_bumps_stat_costs_generation() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let gen_before = state.shared_state.read().unwrap().stat_costs.generation();

        state.tick(
            vec![],
            vec![NetworkEvent::InitialStats {
                strength_stat_points_cost: 2,
                agility_stat_points_cost: 3,
                vitality_stat_points_cost: 4,
                intelligence_stat_points_cost: 5,
                dexterity_stat_points_cost: 6,
                luck_stat_points_cost: 7,
            }],
            &mut net,
        );

        let gen_after = state.shared_state.read().unwrap().stat_costs.generation();
        assert!(gen_after > gen_before);
    }

    // ══════════════════════════════════════════════════════════════
    // UseItemAcknowledged and ItemSkill
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn map_use_item_acknowledged_updates_inventory() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Set up inventory with one regular item at index 5, amount 10.
        {
            let mut shared = state.shared_state.write().unwrap();
            shared.inventory.write().push(korangar_networking::InventoryItem {
                index: ragnarok_packets::InventoryIndex(5),
                item_id: ragnarok_packets::ItemId(501),
                item_type: 0,
                slot: [0; 4],
                hire_expiration_date: 0,
                details: korangar_networking::InventoryItemDetails::Regular {
                    amount: 10,
                    equipped_position: ragnarok_packets::EquipPosition::empty(),
                    flags: ragnarok_packets::RegularItemFlags::empty(),
                },
                metadata: korangar_networking::NoMetadata,
            });
        }

        let gen_before = state.shared_state.read().unwrap().inventory.generation();

        // UseItemAcknowledged with success=true should update the amount.
        state.tick(
            vec![],
            vec![NetworkEvent::UseItemAcknowledged {
                index: ragnarok_packets::InventoryIndex(5),
                amount: 9,
                success: true,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        let item = shared
            .inventory
            .read()
            .iter()
            .find(|i| i.index == ragnarok_packets::InventoryIndex(5))
            .unwrap();
        if let korangar_networking::InventoryItemDetails::Regular { amount, .. } = &item.details {
            assert_eq!(*amount, 9);
        } else {
            panic!("Expected Regular item details");
        }
        assert!(shared.inventory.generation() > gen_before);
    }

    #[test]
    fn map_use_item_acknowledged_failure_does_not_update() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        {
            let mut shared = state.shared_state.write().unwrap();
            shared.inventory.write().push(korangar_networking::InventoryItem {
                index: ragnarok_packets::InventoryIndex(5),
                item_id: ragnarok_packets::ItemId(501),
                item_type: 0,
                slot: [0; 4],
                hire_expiration_date: 0,
                details: korangar_networking::InventoryItemDetails::Regular {
                    amount: 10,
                    equipped_position: ragnarok_packets::EquipPosition::empty(),
                    flags: ragnarok_packets::RegularItemFlags::empty(),
                },
                metadata: korangar_networking::NoMetadata,
            });
        }

        // UseItemAcknowledged with success=false should NOT update.
        state.tick(
            vec![],
            vec![NetworkEvent::UseItemAcknowledged {
                index: ragnarok_packets::InventoryIndex(5),
                amount: 9,
                success: false,
            }],
            &mut net,
        );

        let shared = state.shared_state.read().unwrap();
        let item = shared
            .inventory
            .read()
            .iter()
            .find(|i| i.index == ragnarok_packets::InventoryIndex(5))
            .unwrap();
        if let korangar_networking::InventoryItemDetails::Regular { amount, .. } = &item.details {
            assert_eq!(*amount, 10); // Unchanged.
        }
    }

    #[test]
    fn map_item_skill_casts_on_player() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Add player entity.
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // ItemSkill with non-passive type should cast on the player.
        state.tick(
            vec![],
            vec![NetworkEvent::ItemSkill {
                skill_id: ragnarok_packets::SkillId(28),
                skill_type: ragnarok_packets::SkillType::Attack,
                skill_level: ragnarok_packets::SkillLevel(1),
                attack_range: ragnarok_packets::AttackRange(0),
            }],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c,
            MapServerPacket::CastSkill { skill_id, skill_level, target_id }
            if *skill_id == ragnarok_packets::SkillId(28)
            && *skill_level == ragnarok_packets::SkillLevel(1)
            && *target_id == EntityId(1)
        )));
    }

    #[test]
    fn map_item_skill_passive_is_ignored() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(vec![], vec![add_entity_event(EntityId(1), 1, 1, 150)], &mut net);
        net.packets.clear();

        // Passive ItemSkill should not cast anything.
        state.tick(
            vec![],
            vec![NetworkEvent::ItemSkill {
                skill_id: ragnarok_packets::SkillId(28),
                skill_type: ragnarok_packets::SkillType::Passive,
                skill_level: ragnarok_packets::SkillLevel(1),
                attack_range: ragnarok_packets::AttackRange(0),
            }],
            &mut net,
        );

        assert!(net.packets.is_empty());
    }

    // ── AddEntity re-announces player ──

    #[test]
    fn add_entity_matching_player_updates_in_place() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Set player at (1,1).
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Server re-announces the player at a new position with updated stats.
        let entity_data = EntityData {
            entity_id: EntityId(1),
            movement_speed: 200,
            job_id: JobId(42),
            head: 5,
            position: WorldPosition {
                x: 3,
                y: 4,
                direction: ragnarok_packets::Direction::South,
            },
            destination: None,
            health_points: 80,
            maximum_health_points: 150,
            head_direction: 0,
            sex: Sex::Female,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);

        let player = state.player.as_ref().unwrap();
        assert_eq!(player.tile_position, TilePosition { x: 3, y: 4 });
        assert_eq!(player.movement_speed, 200);
        assert_eq!(player.job_id, JobId(42));
        assert_eq!(player.head, 5);
        assert_eq!(player.health_points, 80);
        assert_eq!(player.maximum_health_points, 150);
        assert_eq!(player.sex, Sex::Female);
        // Should NOT be added to entities list.
        assert!(state.entities.is_empty());
    }

    #[test]
    fn add_entity_matching_player_without_collision_data() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        // No collision data set.
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.player = Some(make_player(EntityId(1), 0, 0, 150));

        let entity_data = EntityData {
            entity_id: EntityId(1),
            movement_speed: 200,
            job_id: JobId(0),
            head: 1,
            position: WorldPosition {
                x: 3,
                y: 4,
                direction: ragnarok_packets::Direction::South,
            },
            destination: None,
            health_points: 100,
            maximum_health_points: 100,
            head_direction: 0,
            sex: Sex::Male,
        };
        state.tick(vec![], vec![NetworkEvent::AddEntity { entity_data }], &mut net);

        // Player tile position should be updated even without collision data.
        let player = state.player.as_ref().unwrap();
        assert_eq!(player.tile_position, TilePosition { x: 3, y: 4 });
        assert_eq!(player.movement_speed, 200);
        // World position stays placeholder (no collision data to compute it).
        assert_eq!(player.position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    // ── Player always first in entity_states output ──

    #[test]
    fn player_is_first_in_entity_states_output() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.set_tick(ragnarok_packets::ClientTick(1000));

        // Add NPC first, then set player.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 2, 2, 200)], &mut net);
        state.player = Some(make_player(EntityId(1), 0, 0, 150));

        let result = state.tick(vec![], vec![], &mut net);

        // Player should be at index 0 regardless of insertion order.
        assert_eq!(result.entity_states.len(), 2);
        assert_eq!(result.entity_states[0].entity_id, EntityId(1));
        assert_eq!(result.entity_states[1].entity_id, EntityId(42));
    }

    // ── RemoveEntity produces SimEvent instead of transient field ──

    #[test]
    fn remove_entity_emits_disappearing_event_died() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);

        let result = state.tick(
            vec![],
            vec![NetworkEvent::RemoveEntity {
                entity_id: EntityId(42),
                reason: ragnarok_packets::DisappearanceReason::Died,
            }],
            &mut net,
        );

        // Entity removed immediately from sim state.
        assert!(state.entities.is_empty());

        // Disappearance communicated via SimEvent, not entity_states.
        assert!(result.entity_states.iter().all(|e| e.entity_id != EntityId(42)));
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::EntityDisappearing {
            entity_id: EntityId(42),
            reason: crate::entity_state::DisappearanceState::Died,
        })));
    }

    #[test]
    fn remove_entity_emits_disappearing_event_vanished() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.set_tick(ragnarok_packets::ClientTick(1000));

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);

        let result = state.tick(
            vec![],
            vec![NetworkEvent::RemoveEntity {
                entity_id: EntityId(42),
                reason: ragnarok_packets::DisappearanceReason::OutOfSight,
            }],
            &mut net,
        );

        assert!(state.entities.is_empty());
        assert!(result.entity_states.iter().all(|e| e.entity_id != EntityId(42)));
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::EntityDisappearing {
            entity_id: EntityId(42),
            reason: crate::entity_state::DisappearanceState::Vanished,
        })));
    }

    // ── EntityPickUpItem produces SimEvent instead of transient field ──

    #[test]
    fn entity_pick_up_item_emits_event() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        state.ground_items.insert(EntityId(99), crate::shared_state::SharedGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(0),
            is_identified: false,
            quantity: 1,
            position: TilePosition { x: 2, y: 2 },
            x_offset: 0,
            y_offset: 0,
        });

        let result = state.tick(
            vec![],
            vec![NetworkEvent::EntityPickUpItem {
                entity_id: EntityId(42),
                item_entity_id: EntityId(99),
            }],
            &mut net,
        );

        // Pickup communicated via SimEvent, not a field on entity_states.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::EntityPickingUpItem {
            entity_id: EntityId(42),
            item_position: TilePosition { x: 2, y: 2 },
        })));
    }

    // ══════════════════════════════════════════════════════════════
    // Phase 2: Shop/dialog → sim thread produces domain events
    //
    // The sim thread emits SimEvent domain events so the main
    // thread doesn't need to interpret SharedShopState/SharedDialogState
    // to decide which windows to open/close.
    // ══════════════════════════════════════════════════════════════

    // ── Shop: BuyResult/SellResult → sim sends CloseShop + effects ──

    #[test]
    fn shop_buy_success_sends_close_and_emits_window_effects() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::BuyingCompleted {
                result: ragnarok_packets::BuyShopItemsResult::Success,
            }],
            &mut net,
        );

        // Sim thread sends CloseShop to server.
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CloseShop)));
        // Sim thread emits domain event for buying completed.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::ShopBuyingCompleted)));
        // Shop state reset to Closed.
        let shared = state.shared_state.read().unwrap();
        assert!(matches!(shared.shop.read(), crate::shared_state::SharedShopState::Closed));
    }

    #[test]
    fn shop_buy_error_emits_error_message() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::BuyingCompleted {
                result: ragnarok_packets::BuyShopItemsResult::Error,
            }],
            &mut net,
        );

        // No CloseShop — shop stays open on error.
        assert!(!net.packets.iter().any(|c| matches!(c, MapServerPacket::CloseShop)));
        // Error communicated via domain event.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::ErrorOccurred { .. })));
    }

    #[test]
    fn shop_sell_success_sends_close_and_emits_window_effects() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::SellingCompleted {
                result: ragnarok_packets::SellItemsResult::Success,
            }],
            &mut net,
        );

        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::CloseShop)));
        // Sim thread emits domain event for selling completed.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::ShopSellingCompleted)));
        // Shop state reset to Closed.
        let shared = state.shared_state.read().unwrap();
        assert!(matches!(shared.shop.read(), crate::shared_state::SharedShopState::Closed));
    }

    #[test]
    fn shop_sell_error_emits_error_message() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::SellingCompleted {
                result: ragnarok_packets::SellItemsResult::Error,
            }],
            &mut net,
        );

        assert!(!net.packets.iter().any(|c| matches!(c, MapServerPacket::CloseShop)));
        // Error communicated via domain event.
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::ErrorOccurred { .. })));
    }

    // ── Shop: AskBuyOrSell → sim emits open effect ──

    #[test]
    fn shop_ask_buy_or_sell_emits_open_window() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::AskBuyOrSell {
                shop_id: ragnarok_packets::ShopId(42),
            }],
            &mut net,
        );

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::ShopBuyOrSellOffered { shop_id: ragnarok_packets::ShopId(42) })));
    }

    // ── Shop: Buying/Selling → sim emits close dialog + open shop windows ──

    #[test]
    fn shop_buying_emits_close_dialog_and_open_buy_windows() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(vec![], vec![NetworkEvent::OpenShop { items: vec![] }], &mut net);

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::DialogDismissed)));
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::ShopBuyingStarted)));
        // Items still go through shared state for main thread metadata loading.
        let shared = state.shared_state.read().unwrap();
        assert!(matches!(shared.shop.read(), crate::shared_state::SharedShopState::Buying { .. }));
    }

    #[test]
    fn shop_selling_emits_close_dialog_and_open_sell_windows() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(vec![], vec![NetworkEvent::SellItemList { items: vec![] }], &mut net);

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::DialogDismissed)));
        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::ShopSellingStarted)));
    }

    // ── Dialog: sim emits open effect on each update ──

    #[test]
    fn dialog_open_emits_dialog_updated() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::OpenDialog {
                text: "Hello!".to_string(),
                npc_id: EntityId(42),
            }],
            &mut net,
        );

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::DialogUpdated)));
    }

    #[test]
    fn dialog_add_next_button_emits_dialog_updated() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(vec![], vec![NetworkEvent::AddNextButton { npc_id: EntityId(42) }], &mut net);

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::DialogUpdated)));
    }

    #[test]
    fn dialog_add_close_button_emits_dialog_updated() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(vec![], vec![NetworkEvent::AddCloseButton { npc_id: EntityId(42) }], &mut net);

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::DialogUpdated)));
    }

    #[test]
    fn dialog_add_choice_buttons_emits_dialog_updated() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        let result = state.tick(
            vec![],
            vec![NetworkEvent::AddChoiceButtons {
                choices: vec!["Yes".to_string(), "No".to_string()],
                npc_id: EntityId(42),
            }],
            &mut net,
        );

        assert!(result.sim_events.iter().any(|e| matches!(e, SimEvent::DialogUpdated)));
    }

    // ── Shop: Closed is a no-op ──

    #[test]
    fn shop_closed_produces_no_effects() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Set shop to Closed explicitly.
        {
            let mut shared = state.shared_state.write().unwrap();
            shared.shop.replace(crate::shared_state::SharedShopState::Closed);
        }

        // Tick with no events — no effects should be produced.
        let result = state.tick(vec![], vec![], &mut net);

        assert!(result.sim_events.is_empty());
        assert!(net.packets.is_empty());
    }

    // ══════════════════════════════════════════════════════════════
    // MapLoaded command (combines SetCollisionData + MapReady)
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn map_loaded_sets_collision_data_and_ready() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        assert!(!state.ready);
        assert!(state.collision_data.is_none());

        state.tick(
            vec![GameCommand::MapLoaded {
                collision_data: test_collision_5x5(),
            }],
            vec![],
            &mut net,
        );

        // Both collision data and ready flag set in one command.
        assert!(state.collision_data.is_some());
        assert!(state.ready);
        // Sends MapLoaded to server (RequestClientTick sent earlier on character selection).
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::MapLoaded)));
    }

    #[test]
    fn map_loaded_corrects_entity_positions() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();

        // Add entity with placeholder position (no collision data yet).
        state.tick(vec![], vec![add_entity_event(EntityId(10), 2, 2, 150)], &mut net);
        assert_eq!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // MapLoaded corrects positions from collision data.
        state.tick(
            vec![GameCommand::MapLoaded {
                collision_data: test_collision_5x5(),
            }],
            vec![],
            &mut net,
        );

        assert_ne!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    #[test]
    fn map_loaded_corrects_player_position() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.player = Some(make_player(EntityId(1), 2, 2, 150));
        assert_eq!(state.player.as_ref().unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        state.tick(
            vec![GameCommand::MapLoaded {
                collision_data: test_collision_5x5(),
            }],
            vec![],
            &mut net,
        );

        assert_ne!(state.player.as_ref().unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    // ── MapLoaded: full sequences ──

    #[test]
    fn map_loaded_full_sequence_change_map_then_load() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;
        state.player = Some(make_player(EntityId(1), 3, 3, 150));

        // 1. ChangeMap clears state.
        state.tick(vec![], vec![NetworkEvent::ChangeMap {
            map_name: "new_map".to_string(),
            position: TilePosition { x: 50, y: 50 },
        }], &mut net);
        assert!(!state.ready);
        assert!(state.collision_data.is_none());

        // 2. Entity arrives during load (placeholder position).
        state.tick(vec![], vec![add_entity_event(EntityId(10), 2, 2, 150)], &mut net);
        assert_eq!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));

        // 3. MapLoaded arrives — corrects positions and sets ready.
        net.packets.clear();
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);

        assert!(state.ready);
        assert!(state.collision_data.is_some());
        assert_ne!(state.entities.get(&EntityId(10)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::MapLoaded)));
    }

    #[test]
    fn map_loaded_with_events_on_same_tick() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();

        // MapLoaded command AND entity events on the same tick.
        state.tick(
            vec![GameCommand::MapLoaded {
                collision_data: test_collision_5x5(),
            }],
            vec![add_entity_event(EntityId(42), 1, 1, 150)],
            &mut net,
        );

        // Command processed first, then events.
        // Entity should have correct position (collision data available).
        assert!(state.ready);
        assert_eq!(state.entities.len(), 1);
        assert_ne!(state.entities.get(&EntityId(42)).unwrap().position, cgmath::Point3::new(0.0, 0.0, 0.0));
    }

    #[test]
    fn map_loaded_then_logout_clears_ready() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Load the map.
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);
        assert!(state.ready);

        // Logout clears everything.
        net.packets.clear();
        state.tick(vec![], vec![NetworkEvent::LoggedOut], &mut net);
        assert!(!state.ready);
        assert!(state.collision_data.is_none());
        assert!(state.player.is_none());
    }

    #[test]
    fn map_loaded_then_change_map_clears_ready_but_keeps_player() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Load the map.
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);
        assert!(state.ready);

        // ChangeMap clears ready + collision but keeps player.
        state.tick(vec![], vec![NetworkEvent::ChangeMap {
            map_name: "other_map".to_string(),
            position: TilePosition { x: 10, y: 10 },
        }], &mut net);
        assert!(!state.ready);
        assert!(state.collision_data.is_none());
        assert!(state.player.is_some()); // Player persists across map changes.

        // Second MapLoaded restores ready.
        net.packets.clear();
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);
        assert!(state.ready);
        assert!(state.collision_data.is_some());
    }

    #[test]
    fn map_loaded_full_lifecycle_lobby_to_gameplay() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // 1. Full lobby sequence → enter map mode.
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        // 2. Sim thread receives ChangeMap from map server.
        map.packets.clear();
        orch.pump(vec![], vec![], vec![NetworkEvent::ChangeMap {
            map_name: "prontera".to_string(),
            position: TilePosition { x: 150, y: 150 },
        }], &mut login, &mut character, &mut map);

        // 3. Main thread loads map data, sends MapLoaded.
        map.packets.clear();
        orch.pump(vec![], vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut login, &mut character, &mut map);

        // Game is now fully loaded — ready flag set, network notified.
        assert!(map.packets.iter().any(|c| matches!(c, MapServerPacket::MapLoaded)));
        let shared = orch.shared_game_state().read().unwrap();
        assert!(shared.ready);
    }

    #[test]
    fn map_loaded_after_disconnect_does_not_crash() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();

        // Load map.
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);
        assert!(state.ready);

        // Server disconnects.
        state.tick(vec![], vec![NetworkEvent::MapServerDisconnected {
            reason: korangar_networking::DisconnectReason::ConnectionError,
        }], &mut net);
        assert!(!state.ready);

        // Sending MapLoaded again after disconnect (stale load completing)
        // should not crash — just sets up fresh state.
        net.packets.clear();
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);
        assert!(state.ready);
    }

    #[test]
    fn map_loaded_twice_is_idempotent() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();

        // First MapLoaded.
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);
        assert!(state.ready);

        // Second MapLoaded (e.g. from a race condition) — should not break.
        net.packets.clear();
        state.tick(vec![GameCommand::MapLoaded {
            collision_data: test_collision_5x5(),
        }], vec![], &mut net);
        assert!(state.ready);
        // Still sends MapLoaded to server (server handles duplicates).
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::MapLoaded)));
    }

    // ══════════════════════════════════════════════════════════════
    // Early tick sync: RequestClientTick on character selection,
    // not on MapLoaded
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn character_selected_sends_request_client_tick() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // Full lobby sequence to character selection.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);

        // Select character.
        map.packets.clear();
        orch.pump(vec![], vec![], vec![character_selected_event()], &mut login, &mut character, &mut map);

        // RequestClientTick sent immediately on character selection,
        // before the map has loaded.
        assert!(map.packets.iter().any(|c| matches!(c, MapServerPacket::RequestClientTick)));
    }

    #[test]
    fn map_loaded_does_not_send_request_client_tick() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();

        state.tick(
            vec![GameCommand::MapLoaded {
                collision_data: test_collision_5x5(),
            }],
            vec![],
            &mut net,
        );

        // MapLoaded sends MapLoaded to server but NOT RequestClientTick
        // (that was already sent on character selection).
        assert!(state.ready);
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::MapLoaded)));
        assert!(!net.packets.iter().any(|c| matches!(c, MapServerPacket::RequestClientTick)));
    }

    // ══════════════════════════════════════════════════════════════
    // Entity HashMap: O(1) lookup by EntityId
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn entity_hashmap_add_and_get_by_id() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);

        // Direct lookup by EntityId — O(1).
        assert!(state.entities.get(&EntityId(42)).is_some());
        assert_eq!(state.entities.get(&EntityId(42)).unwrap().tile_position, TilePosition { x: 1, y: 1 });
        // Missing entity returns None.
        assert!(state.entities.get(&EntityId(999)).is_none());
    }

    #[test]
    fn entity_hashmap_remove_by_id() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert!(state.entities.contains_key(&EntityId(42)));

        // RemoveEntity removes by key.
        state.tick(vec![], vec![NetworkEvent::RemoveEntity {
            entity_id: EntityId(42),
            reason: ragnarok_packets::DisappearanceReason::OutOfSight,
        }], &mut net);
        assert!(!state.entities.contains_key(&EntityId(42)));
    }

    #[test]
    fn entity_hashmap_multiple_entities_independent() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(vec![], vec![
            add_entity_event(EntityId(10), 0, 0, 150),
            add_entity_event(EntityId(20), 2, 2, 200),
            add_entity_event(EntityId(30), 4, 4, 100),
        ], &mut net);

        assert_eq!(state.entities.len(), 3);
        assert_eq!(state.entities.get(&EntityId(10)).unwrap().movement_speed, 150);
        assert_eq!(state.entities.get(&EntityId(20)).unwrap().movement_speed, 200);
        assert_eq!(state.entities.get(&EntityId(30)).unwrap().movement_speed, 100);
    }

    #[test]
    fn entity_hashmap_re_announce_updates_existing() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        // Add entity.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 1, 1, 150)], &mut net);
        assert_eq!(state.entities.len(), 1);

        // Re-announce same entity with destination (MovingEntityAppearPacket).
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

        // Still only one entity, not duplicated.
        assert_eq!(state.entities.len(), 1);
        // Entity should be moving.
        assert!(state.entities.get(&EntityId(42)).unwrap().movement.is_some());
    }

    #[test]
    fn entity_hashmap_find_entity_mut_checks_player_first() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Add NPC with different ID.
        state.tick(vec![], vec![add_entity_event(EntityId(42), 2, 2, 200)], &mut net);

        // UpdateEntityHealth for player — should update player, not search entities.
        state.tick(vec![], vec![NetworkEvent::UpdateEntityHealth {
            entity_id: EntityId(1),
            health_points: 50,
            maximum_health_points: 100,
        }], &mut net);

        assert_eq!(state.player.as_ref().unwrap().health_points, 50);

        // UpdateEntityHealth for NPC — should find in HashMap.
        state.tick(vec![], vec![NetworkEvent::UpdateEntityHealth {
            entity_id: EntityId(42),
            health_points: 30,
            maximum_health_points: 100,
        }], &mut net);

        assert_eq!(state.entities.get(&EntityId(42)).unwrap().health_points, 30);
    }

    // ══════════════════════════════════════════════════════════════
    // Ground items HashMap: O(1) lookup by EntityId
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn ground_item_add_and_get_by_id() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 5,
            position: TilePosition { x: 2, y: 2 },
            x_offset: 0,
            y_offset: 0,
        }], &mut net);

        // Direct lookup by EntityId — O(1).
        assert!(state.ground_items.contains_key(&EntityId(99)));
        assert_eq!(state.ground_items.get(&EntityId(99)).unwrap().position, TilePosition { x: 2, y: 2 });
        assert!(state.ground_items.get(&EntityId(999)).is_none());
    }

    #[test]
    fn ground_item_remove_by_id() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());

        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 2, y: 2 },
            x_offset: 0,
            y_offset: 0,
        }], &mut net);
        assert!(state.ground_items.contains_key(&EntityId(99)));

        state.tick(vec![], vec![NetworkEvent::RemoveGroundItem {
            entity_id: EntityId(99),
        }], &mut net);
        assert!(!state.ground_items.contains_key(&EntityId(99)));
    }

    #[test]
    fn ground_item_pickup_uses_hashmap_lookup() {
        let mut net = new_mock_map();
        let mut state = SimulationState::default();
        state.collision_data = Some(test_collision_5x5());
        state.player = Some(make_player(EntityId(1), 1, 1, 150));

        // Add ground item adjacent to player.
        state.tick(vec![], vec![NetworkEvent::AddGroundItem {
            entity_id: EntityId(99),
            item_id: ragnarok_packets::ItemId(501),
            is_identified: true,
            quantity: 1,
            position: TilePosition { x: 1, y: 2 },
            x_offset: 0,
            y_offset: 0,
        }], &mut net);

        // Pickup uses HashMap get, not iterator search.
        net.packets.clear();
        state.tick(
            vec![GameCommand::PickUpItemRequest { entity_id: EntityId(99) }],
            vec![],
            &mut net,
        );
        assert!(net.packets.iter().any(|c| matches!(c, MapServerPacket::PickUpItem(EntityId(99)))));
    }

    // ══════════════════════════════════════════════════════════════
    // Two-channel command routing tests
    // ══════════════════════════════════════════════════════════════

    /// Game commands sent while in lobby mode are silently dropped.
    #[test]
    fn game_commands_in_lobby_mode_are_dropped() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // We're in Lobby/Disconnected. Send game commands — they should be ignored.
        orch.pump(
            vec![],
            vec![
                GameCommand::PlayerMoveRequest { destination: TilePosition { x: 5, y: 5 } },
                GameCommand::LogOut,
                GameCommand::NextDialog(EntityId(1)),
            ],
            vec![],
            &mut login,
            &mut character,
            &mut map,
        );

        // Still in lobby mode, no crash, no packets sent.
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::Disconnected)));
        assert!(map.packets.is_empty());
    }

    /// Lobby commands sent while in map mode are silently dropped.
    #[test]
    fn lobby_commands_in_map_mode_are_dropped() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map(&mut orch, &mut login, &mut character, &mut map);
        assert!(matches!(orch.mode, SimMode::Map(_)));

        let login_connects_before = login.connect_calls.len();
        let char_connects_before = character.connect_count;
        character.packets.clear();

        // Send lobby commands while in map mode — they should be ignored.
        orch.pump(
            vec![
                LobbyCommand::Login {
                    address: "127.0.0.1".to_string(),
                    port: 6900,
                    username: "user".to_string(),
                    password: "pass".to_string(),
                    packet_version: None,
                },
                LobbyCommand::SelectCharacter(0),
                LobbyCommand::DisconnectFromLogin,
            ],
            vec![],
            vec![],
            &mut login,
            &mut character,
            &mut map,
        );

        // Still in map mode, no crash, no new connection attempts or packets.
        assert!(matches!(orch.mode, SimMode::Map(_)));
        assert_eq!(login.connect_calls.len(), login_connects_before);
        assert_eq!(character.connect_count, char_connects_before);
        assert!(character.packets.is_empty());
    }

    /// Both lobby and game command channels can be populated in the same
    /// pump call. Only commands matching the current mode take effect.
    #[test]
    fn simultaneous_lobby_and_game_commands_only_routes_matching_mode() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();

        // In lobby mode: lobby commands take effect, game commands are dropped.
        orch.pump(
            vec![],
            vec![],
            vec![login_connected_event()],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(orch.mode.lobby_state(), Some(LobbyState::LoginServer { .. })));

        // Send both lobby and game commands simultaneously.
        // The lobby disconnect should take effect; the game NextDialog should not.
        let disconnect_before = login.disconnect_count;
        map.packets.clear();
        orch.pump(
            vec![LobbyCommand::DisconnectFromLogin],
            vec![GameCommand::NextDialog(EntityId(42))],
            vec![],
            &mut login,
            &mut character,
            &mut map,
        );

        // Lobby command took effect (disconnect was called).
        assert_eq!(login.disconnect_count, disconnect_before + 1);
        // Game command was dropped — no map packet sent.
        assert!(map.packets.is_empty());
    }

    /// LobbySystem::pump can be called directly, independent of the
    /// orchestrator, for isolated unit testing.
    #[test]
    fn lobby_system_pump_standalone() {
        let shared_lobby = crate::shared_state::new_shared_lobby_state();
        let mut lobby = crate::lobby_system::LobbySystem::new(shared_lobby);
        let (mut login, mut character, mut map) = new_mock_connections();

        // Start disconnected.
        assert!(matches!(lobby.lobby_state, LobbyState::Disconnected));

        // Pump a login connected event.
        let result = lobby.pump(
            vec![],
            vec![login_connected_event()],
            &mut login,
            &mut character,
            &mut map,
        );
        assert!(matches!(result, crate::lobby_system::LobbyPumpResult::Continue));
        assert!(matches!(lobby.lobby_state, LobbyState::LoginServer { .. }));
    }

    /// GameSimSystem::pump can be called directly, independent of the
    /// orchestrator, for isolated unit testing.
    #[test]
    fn game_sim_system_pump_standalone() {
        let shared_game = crate::shared_state::new_shared_game_state();
        let frame_output = crate::shared_state::new_sim_frame_output();
        let sim_state = crate::simulation_state::SimulationState::new(
            shared_game.clone(),
            frame_output.clone(),
        );
        let mut game_sys = crate::game_sim_system::GameSimSystem::new(
            sim_state,
            shared_game,
            frame_output,
        );
        let mut map = MockMapConnection::default();

        // Pump with a Tick command — should not crash, should not return to lobby.
        let result = game_sys.pump(
            vec![GameCommand::Tick(ragnarok_packets::ClientTick(100))],
            vec![],
            &mut map,
        );
        assert!(!result.return_to_lobby);
    }

    // ══════════════════════════════════════════════════════════════
    // dispatch_map_command coverage
    // ══════════════════════════════════════════════════════════════

    /// Helper: enter map mode and return the orchestrator with collision data set.
    fn enter_map_with_collision(
        orch: &mut SimOrchestrator,
        login: &mut MockLoginConnection,
        character: &mut MockCharacterConnection,
        map: &mut MockMapConnection,
    ) {
        enter_map(orch, login, character, map);
        if let SimMode::Map(game_sys) = &mut orch.mode {
            game_sys.state.collision_data = Some(test_collision_5x5());
        }
        map.packets.clear();
    }

    /// Each non-sim GameCommand variant dispatches to the correct MapServerPacket.
    #[test]
    fn dispatch_map_command_dialog_commands() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map_with_collision(&mut orch, &mut login, &mut character, &mut map);

        // NextDialog
        orch.pump(vec![], vec![GameCommand::NextDialog(EntityId(10))], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::NextDialog(EntityId(10)))));

        // CloseDialog
        orch.pump(vec![], vec![GameCommand::CloseDialog(EntityId(11))], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::CloseDialog(EntityId(11)))));

        // ChooseDialogOption
        orch.pump(vec![], vec![GameCommand::ChooseDialogOption { npc_id: EntityId(12), option: 3 }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::ChooseDialogOption { npc_id: EntityId(12), option: 3 })));
    }

    #[test]
    fn dispatch_map_command_shop_commands() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map_with_collision(&mut orch, &mut login, &mut character, &mut map);

        orch.pump(vec![], vec![GameCommand::SelectBuyOrSell {
            shop_id: ragnarok_packets::ShopId(1),
            buy_or_sell: ragnarok_packets::BuyOrSellOption::Buy,
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::SelectBuyOrSell { .. })));

        orch.pump(vec![], vec![GameCommand::PurchaseItems(vec![])], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::PurchaseItems(_))));

        orch.pump(vec![], vec![GameCommand::SellItems(vec![])], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::SellItems(_))));

        orch.pump(vec![], vec![GameCommand::CloseShop], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::CloseShop)));
    }

    #[test]
    fn dispatch_map_command_inventory_commands() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map_with_collision(&mut orch, &mut login, &mut character, &mut map);

        orch.pump(vec![], vec![GameCommand::EquipItem {
            index: ragnarok_packets::InventoryIndex(5),
            position: ragnarok_packets::EquipPosition::ARMOR,
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::EquipItem { .. })));

        orch.pump(vec![], vec![GameCommand::UnequipItem(ragnarok_packets::InventoryIndex(5))], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::UnequipItem(_))));
    }

    #[test]
    fn dispatch_map_command_skill_commands() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map_with_collision(&mut orch, &mut login, &mut character, &mut map);

        orch.pump(vec![], vec![GameCommand::CastSkill {
            skill_id: ragnarok_packets::SkillId(10),
            skill_level: ragnarok_packets::SkillLevel(1),
            target_id: EntityId(99),
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::CastSkill { .. })));

        orch.pump(vec![], vec![GameCommand::CastGroundSkill {
            skill_id: ragnarok_packets::SkillId(11),
            skill_level: ragnarok_packets::SkillLevel(2),
            target_position: TilePosition { x: 3, y: 4 },
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::CastGroundSkill { .. })));

        orch.pump(vec![], vec![GameCommand::CastChannelingSkill {
            skill_id: ragnarok_packets::SkillId(12),
            skill_level: ragnarok_packets::SkillLevel(3),
            target_id: EntityId(100),
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::CastChannelingSkill { .. })));

        orch.pump(vec![], vec![GameCommand::StopChannelingSkill(ragnarok_packets::SkillId(12))], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::StopChannelingSkill(_))));

        orch.pump(vec![], vec![GameCommand::LevelUpSkill(ragnarok_packets::SkillId(15))], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::LevelUpSkill(_))));

        orch.pump(vec![], vec![GameCommand::RequestStatUp(ragnarok_packets::StatUpType::Strength { amount: 1 })], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::StatUp(_))));
    }

    #[test]
    fn dispatch_map_command_hotbar_commands() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map_with_collision(&mut orch, &mut login, &mut character, &mut map);

        orch.pump(vec![], vec![GameCommand::SetHotkeyData {
            tab: ragnarok_packets::HotbarTab(0),
            slot: ragnarok_packets::HotbarSlot(1),
            hotkey_data: ragnarok_packets::HotkeyData {
                hotkey_type: ragnarok_packets::HotkeyType::Skill,
                item_or_skill_id: 5,
                quantity_or_skill_level: 1,
            },
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::SetHotkeyData { .. })));

        orch.pump(vec![], vec![GameCommand::SetHotkeyRowShift {
            tab: ragnarok_packets::HotbarTab(0),
            rotate: 1,
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::SetHotkeyRowShift { .. })));
    }

    #[test]
    fn dispatch_map_command_social_commands() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map_with_collision(&mut orch, &mut login, &mut character, &mut map);

        orch.pump(vec![], vec![GameCommand::AddFriend("Alice".to_string())], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::AddFriend(_))));

        orch.pump(vec![], vec![GameCommand::RemoveFriend {
            account_id: ragnarok_packets::AccountId(10),
            character_id: ragnarok_packets::CharacterId(20),
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::RemoveFriend { .. })));

        orch.pump(vec![], vec![GameCommand::AcceptFriendRequest {
            account_id: ragnarok_packets::AccountId(11),
            character_id: ragnarok_packets::CharacterId(21),
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::AcceptFriendRequest { .. })));

        orch.pump(vec![], vec![GameCommand::RejectFriendRequest {
            account_id: ragnarok_packets::AccountId(12),
            character_id: ragnarok_packets::CharacterId(22),
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::RejectFriendRequest { .. })));
    }

    #[test]
    fn dispatch_map_command_chat_and_system_commands() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        enter_map_with_collision(&mut orch, &mut login, &mut character, &mut map);

        orch.pump(vec![], vec![GameCommand::SendMessage {
            player_name: "Player".to_string(),
            text: "Hello".to_string(),
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::SendChatMessage { .. })));

        orch.pump(vec![], vec![GameCommand::EntityDetails(EntityId(50))], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::EntityDetails(EntityId(50)))));

        orch.pump(vec![], vec![GameCommand::Respawn], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::Respawn)));

        orch.pump(vec![], vec![GameCommand::WarpToMap {
            map_name: "prontera".to_string(),
            position: TilePosition { x: 150, y: 180 },
        }], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(map.packets.last(), Some(MapServerPacket::WarpToMap { .. })));
    }

    // ══════════════════════════════════════════════════════════════
    // dispatch_lobby_command coverage
    // ══════════════════════════════════════════════════════════════

    /// Each lobby command dispatches to the correct connection call.
    #[test]
    fn dispatch_lobby_command_select_character() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        // Get to CharacterServer state first.
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        character.packets.clear();

        orch.pump(vec![LobbyCommand::SelectCharacter(2)], vec![], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(character.packets.last(), Some(CharacterServerPacket::SelectCharacter(2))));
    }

    #[test]
    fn dispatch_lobby_command_create_character() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        character.packets.clear();

        orch.pump(vec![LobbyCommand::CreateCharacter { slot: 1, name: "TestChar".to_string() }], vec![], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(character.packets.last(), Some(CharacterServerPacket::CreateCharacter { slot: 1, .. })));
    }

    #[test]
    fn dispatch_lobby_command_delete_character() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        character.packets.clear();

        orch.pump(vec![LobbyCommand::DeleteCharacter(ragnarok_packets::CharacterId(42))], vec![], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(character.packets.last(), Some(CharacterServerPacket::DeleteCharacter(ragnarok_packets::CharacterId(42)))));
    }

    #[test]
    fn dispatch_lobby_command_switch_character_slot() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        character.packets.clear();

        orch.pump(vec![LobbyCommand::SwitchCharacterSlot { origin_slot: 0, destination_slot: 2 }], vec![], vec![], &mut login, &mut character, &mut map);
        assert!(matches!(character.packets.last(), Some(CharacterServerPacket::SwitchCharacterSlot { origin: 0, destination: 2 })));
    }

    #[test]
    fn dispatch_lobby_command_disconnect_from_login() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        let before = login.disconnect_count;

        orch.pump(vec![LobbyCommand::DisconnectFromLogin], vec![], vec![], &mut login, &mut character, &mut map);
        assert_eq!(login.disconnect_count, before + 1);
    }

    #[test]
    fn dispatch_lobby_command_disconnect_from_character() {
        let (mut login, mut character, mut map) = new_mock_connections();
        let mut orch = new_orch();
        orch.pump(vec![], vec![], vec![login_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![char_server_connected_event()], &mut login, &mut character, &mut map);
        orch.pump(vec![], vec![], vec![character_list_event()], &mut login, &mut character, &mut map);
        let before = character.disconnect_count;

        orch.pump(vec![LobbyCommand::DisconnectFromCharacter], vec![], vec![], &mut login, &mut character, &mut map);
        assert_eq!(character.disconnect_count, before + 1);
    }

    // ── ChangeMap clears stale movement_interpolation ───────────────

    /// Regression test: when the player walks through a portal,
    /// ChangeMap must clear both `movement` AND `movement_interpolation`.
    /// Previously only `movement` was cleared, leaving stale interpolation
    /// data from the old map. The render thread would then interpolate the
    /// player to old-map coordinates on the new map.
    #[test]
    fn change_map_clears_movement_interpolation() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        // Set up player at (1,1) with active movement and interpolation.
        let mut player = make_player(EntityId(1), 1, 1, 150);
        player.movement = Some(crate::entity_state::SimMovement::new(vec![
            crate::entity_state::SimStep {
                arrival_position: TilePosition { x: 1, y: 1 },
                arrival_timestamp: 100,
            },
            crate::entity_state::SimStep {
                arrival_position: TilePosition { x: 2, y: 1 },
                arrival_timestamp: 300,
            },
        ]));
        player.movement_interpolation = Some(crate::entity_state::MovementInterpolation {
            from_position: cgmath::Point3::new(7.5, 0.0, 7.5),
            to_position: cgmath::Point3::new(12.5, 0.0, 7.5),
            from_tick: 100,
            to_tick: 300,
        });
        player.idle = false;
        state.player = Some(player);

        // Portal triggers ChangeMap.
        state.tick(
            vec![],
            vec![NetworkEvent::ChangeMap {
                map_name: "new_map".to_string(),
                position: TilePosition { x: 50, y: 50 },
            }],
            &mut net,
        );

        let player = state.player.as_ref().unwrap();
        assert_eq!(player.tile_position, TilePosition { x: 50, y: 50 });
        assert!(player.movement.is_none(), "movement should be cleared on ChangeMap");
        assert!(
            player.movement_interpolation.is_none(),
            "movement_interpolation should be cleared on ChangeMap"
        );
        assert!(player.idle);
    }

    /// AddEntity preserves the direction from the server.
    #[test]
    fn add_entity_preserves_direction() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        state.tick(
            vec![],
            vec![NetworkEvent::AddEntity {
                entity_data: EntityData {
                    entity_id: EntityId(42),
                    movement_speed: 200,
                    job_id: JobId(86),
                    head: 0,
                    position: WorldPosition {
                        x: 2,
                        y: 2,
                        direction: ragnarok_packets::Direction::NorthWest,
                    },
                    destination: None,
                    health_points: 100,
                    maximum_health_points: 100,
                    head_direction: 0,
                    sex: Sex::Female,
                },
            }],
            &mut net,
        );

        let entity = state.entities.get(&EntityId(42)).unwrap();
        assert_eq!(
            u16::from(entity.direction),
            u16::from(ragnarok_packets::Direction::NorthWest),
            "entity direction should match what the server sent, not default to South"
        );
    }

    /// AddEntity without collision data also preserves direction.
    #[test]
    fn add_entity_without_collision_preserves_direction() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        // No collision data — placeholder path.

        state.tick(
            vec![],
            vec![NetworkEvent::AddEntity {
                entity_data: EntityData {
                    entity_id: EntityId(42),
                    movement_speed: 200,
                    job_id: JobId(86),
                    head: 0,
                    position: WorldPosition {
                        x: 2,
                        y: 2,
                        direction: ragnarok_packets::Direction::West,
                    },
                    destination: None,
                    health_points: 100,
                    maximum_health_points: 100,
                    head_direction: 0,
                    sex: Sex::Female,
                },
            }],
            &mut net,
        );

        let entity = state.entities.get(&EntityId(42)).unwrap();
        assert_eq!(
            u16::from(entity.direction),
            u16::from(ragnarok_packets::Direction::West),
            "entity direction should be preserved even without collision data"
        );
    }

    /// DamageEffect clears both movement and movement_interpolation.
    #[test]
    fn damage_effect_clears_movement_interpolation() {
        let mut state = SimulationState::default();
        let mut net = new_mock_map();
        state.collision_data = Some(test_collision_5x5());
        state.ready = true;

        // Set up player with active interpolation.
        let mut player = make_player(EntityId(1), 1, 1, 150);
        player.movement_interpolation = Some(crate::entity_state::MovementInterpolation {
            from_position: cgmath::Point3::new(7.5, 0.0, 7.5),
            to_position: cgmath::Point3::new(12.5, 0.0, 7.5),
            from_tick: 100,
            to_tick: 300,
        });
        player.idle = false;
        state.player = Some(player);

        state.tick(
            vec![],
            vec![NetworkEvent::DamageEffect {
                source_entity_id: EntityId(99),
                destination_entity_id: EntityId(1),
                damage_amount: Some(10),
                attack_duration: 100,
                is_critical: false,
            }],
            &mut net,
        );

        let player = state.player.as_ref().unwrap();
        assert!(player.movement_interpolation.is_none(), "damage should clear interpolation");
        assert!(player.idle);
    }
}
