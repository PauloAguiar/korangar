# korangar-simulation test coverage

174 tests. Zero failures. Keep this document up to date when adding or removing tests.

## Lobby handler (orchestrator.rs + lobby_handler.rs)

### Happy path flow
| Test | Scenario |
|------|----------|
| `lifecycle_starts_disconnected` | Initial state is Disconnected |
| `lifecycle_login_connects` | LoginServerConnected transitions to LoginServer |
| `lifecycle_login_to_character_server` | CharacterServerConnected + CharacterList transitions to CharacterServer |
| `lifecycle_full_login_to_map` | Full login -> server -> character -> map transition |
| `lifecycle_full_round_trip` | Login -> map -> logout -> reconnect -> map again |
| `lifecycle_multiple_round_trips` | Three full login/logout cycles |

### Logout/disconnect from map
| Test | Scenario |
|------|----------|
| `lifecycle_logout_returns_to_lobby` | LoggedOut transitions to Lobby(Disconnected) |
| `lifecycle_logout_clears_shared_game_state` | LoggedOut clears entity_states and ready flag |
| `lifecycle_logout_during_map_load` | LoggedOut before collision data arrives transitions cleanly |
| `lifecycle_map_disconnect_returns_to_lobby` | Unexpected MapServerDisconnected transitions to Lobby |
| `lifecycle_map_disconnect_clears_shared_game_state` | MapServerDisconnected clears shared state |
| `lifecycle_map_disconnect_during_map_load` | Disconnect before collision data clears entities and shared state |
| `lifecycle_char_disconnect_during_map_stays_in_map` | CharacterServerDisconnected during map mode is ignored |

### Disconnect from lobby
| Test | Scenario |
|------|----------|
| `lifecycle_char_server_disconnect_returns_to_login` | Unexpected CharacterServerDisconnected transitions to Disconnected |
| `lifecycle_char_server_closed_by_client_emits_lobby_changed_and_disconnects_login` | Back button sends DisconnectFromLoginServer and emits LobbyStateChanged |
| `lifecycle_char_server_unexpected_disconnect_emits_lobby_changed` | Unexpected disconnect emits LobbyStateChanged |
| `lobby_login_server_disconnected_closed_by_client_ignored` | ClosedByClient LoginServerDisconnected is silent |

### Connection failures
| Test | Scenario |
|------|----------|
| `lifecycle_login_fails_stays_disconnected` | LoginServerConnectionFailed stays Disconnected |
| `lifecycle_char_server_connection_failed` | CharacterServerConnectionFailed transitions to Disconnected |
| `lifecycle_char_selection_failed` | CharacterSelectionFailed stays in CharacterServer |
| `lobby_login_connection_failed_emits_show_error` | Verifies ShowError notification text |
| `lobby_char_server_connection_failed_emits_show_error` | Verifies ShowError notification text |
| `lobby_char_selection_failed_emits_show_error` | Verifies ShowError notification text |
| `lobby_character_creation_failed_emits_show_error` | CharacterCreationFailed emits ShowError |
| `lobby_character_deletion_failed_emits_show_error` | CharacterDeletionFailed emits ShowError |

### Character management
| Test | Scenario |
|------|----------|
| `lifecycle_character_created_adds_to_lobby` | CharacterCreated adds to list and emits LobbyStateChanged |
| `lifecycle_character_deleted_emits_lobby_changed` | CharacterDeleted emits LobbyStateChanged |
| `lifecycle_character_slot_switched_emits_lobby_changed` | Slot switch emits LobbyStateChanged |
| `lobby_character_slot_switch_failed_emits_lobby_changed` | Failed switch emits LobbyStateChanged |
| `lobby_multiple_character_lists_replace_not_append` | Second CharacterList replaces (not appends) |

### Edge cases
| Test | Scenario |
|------|----------|
| `lifecycle_account_id_ignored` | AccountId event is silently ignored |
| `lobby_char_server_connected_without_saved_connection_is_ignored` | No saved_connection in Disconnected is ignored |
| `lobby_character_selected_not_in_char_server_is_ignored` | CharacterSelected in wrong state is ignored |
| `lobby_update_client_tick_is_ignored` | UpdateClientTick in lobby mode is ignored |
| `lobby_unexpected_event_is_ignored` | Unknown events silently dropped |
| `lobby_character_list_not_in_char_server_still_emits_notification` | CharacterList in wrong state still emits notification |
| `lobby_character_created_not_in_char_server_still_emits_notification` | CharacterCreated in wrong state still emits notification |
| `lifecycle_login_server_unexpected_disconnect` | Unexpected login server disconnect returns to Disconnected |

### State verification
| Test | Scenario |
|------|----------|
| `lifecycle_char_server_connected_does_not_emit_lobby_changed` | No notification until CharacterList (flicker fix) |
| `lifecycle_lobby_state_changed_notifications_emitted` | LoginServerConnected emits LobbyStateChanged |
| `lifecycle_character_list_populates_shared_lobby_state` | Characters visible in shared state |
| `lifecycle_login_connected_stores_data_in_shared_lobby_state` | Login data and server list visible |
| `lobby_character_selected_emits_correct_commands_and_notification` | Verifies commands and ChangeToMap notification |

### Network command verification
| Test | Scenario |
|------|----------|
| `lifecycle_lobby_network_commands_sent` | Network commands dispatched through NetworkSender |
| `lifecycle_saved_connection_populated_on_connect_to_char_server` | ConnectToCharacterServer saves credentials |
| `lifecycle_reconnect_after_logout_uses_saved_connection` | Reconnect uses saved login_data |
| `lobby_char_server_connected_sends_request_character_list` | Verifies RequestCharacterList is NOT sent (server sends automatically) |

## Map handler (map_handler.rs + simulation_state.rs)

### Entity lifecycle
| Test | Scenario |
|------|----------|
| `sim_state_add_entity_creates_entity` | AddEntity creates entity with correct position |
| `map_add_entity_with_destination_starts_moving` | AddEntity with destination starts movement |
| `sim_state_re_announced_entity_updates_movement` | Re-announced entity updates movement |
| `map_remove_entity_marks_disappearing` | RemoveEntity sets disappearing state |
| `map_remove_entity_clears_buffered_pickup` | RemoveEntity clears matching buffered pickup |
| `sim_state_remove_entity_clears_buffered_action_only_for_target` | RemoveEntity only clears action if entity matches |
| `map_disappearing_entity_in_output_then_removed` | Died entity visible for one tick, then removed |
| `map_disappearing_vanished_entity` | OutOfSight entity visible for one tick, then removed |
| `map_set_player_entity_at_index_zero` | SetPlayerEntity inserts at index 0 |

### Entity state changes
| Test | Scenario |
|------|----------|
| `map_update_entity_details_updates_state` | UpdateEntityDetails updates entity details |
| `map_update_entity_health_updates_state` | UpdateEntityHealth updates health values |
| `map_entity_pick_up_item_sets_state` | EntityPickUpItem sets picking_up_item for one frame |
| `map_change_job_updates_entity_job_id` | ChangeJob updates entity job_id |
| `map_change_hair_updates_entity_head` | ChangeHair updates entity head |
| `map_player_stand_up_stops_movement` | PlayerStandUp clears movement |
| `map_player_stand_up_missing_entity_is_noop` | PlayerStandUp for unknown entity is ignored |
| `sim_state_damage_stops_entity_movement` | DamageEffect clears entity movement |
| `map_damage_effect_missing_entity_still_forwards` | DamageEffect forwarded even when entity not found |
| `map_entity_move_missing_entity_is_noop` | EntityMove for unknown entity is ignored |
| `map_player_move_no_entities_is_noop` | PlayerMove with no entities is ignored |

### Movement and interpolation
| Test | Scenario |
|------|----------|
| `sim_state_entity_move_sets_movement` | EntityMove sets movement via pathfinding |
| `sim_state_entity_completes_movement` | Entity reaches destination and becomes idle |
| `sim_state_player_move_targets_first_entity` | PlayerMove targets entity at index 0 |

### Buffered actions
| Test | Scenario |
|------|----------|
| `sim_state_buffered_pickup_fires_on_stop` | Buffered PickUpItem sends command when player stops |
| `sim_state_buffered_pickup_skipped_if_item_removed` | Pickup skipped if ground item removed before arrival |
| `sim_state_buffered_attack_fires_and_rebuffers_with_auto_attack` | Attack fires and re-buffers with auto_attack on |
| `sim_state_buffered_attack_not_rebuffered_without_auto_attack` | Attack fires once without auto_attack |
| `sim_state_attack_failed_walks_to_target` | AttackFailed pathfinds to target and buffers attack |
| `sim_state_pickup_request_in_range_sends_directly` | PickUpItemRequest within range sends immediately |
| `sim_state_pickup_request_out_of_range_walks_and_buffers` | PickUpItemRequest out of range walks and buffers |
| `map_attack_failed_unreachable_target_is_noop` | AttackFailed with unreachable target: no command, no buffered action |
| `pickup_request_no_ground_item_is_noop` | PickUpItemRequest for non-existent item: no command |
| `pickup_request_no_player_is_noop` | PickUpItemRequest with no player entity: no command |
| `pickup_request_no_collision_data_is_noop` | PickUpItemRequest without collision data: no command |

### Inventory
| Test | Scenario |
|------|----------|
| `shared_state_inventory_set` | SetInventory replaces entire inventory |
| `shared_state_inventory_add_and_remove` | Add/remove items updates shared state |
| `map_inventory_item_added_new_item` | New item added to shared state |
| `map_inventory_item_added_equippable_existing_no_amount_merge` | Equippable items don't merge amounts |
| `map_inventory_item_removed_equippable` | Equippable item removed from shared state |
| `map_inventory_item_removed_missing_index_is_noop` | Unknown index is ignored |
| `map_set_inventory_updates_shared_state` | SetInventory updates shared state and bumps generation |
| `map_update_equipped_position_updates_shared_state` | UpdateEquippedPosition updates shared state |
| `map_update_equipped_position_bumps_inventory_generation` | UpdateEquippedPosition bumps inventory generation |
| `map_update_equipped_position_missing_item_bumps_generation` | Unknown item still bumps generation |
| `map_update_equipped_position_regular_item_noop` | Non-equippable item is ignored |

### Stats and skills (persistent shared state)
| Test | Scenario |
|------|----------|
| `map_initial_stats_updates_shared_state` | InitialStats writes stat_costs to shared state |
| `map_update_stat_updates_shared_state` | UpdateStat writes to player_stats |
| `map_skill_tree_updates_shared_state` | SkillTree replaces skill tree in shared state |
| `map_update_skill_modifies_skill_tree` | UpdateSkill modifies skill in place, bumps generation |
| `map_remove_skill_removes_from_skill_tree` | RemoveSkill removes by skill_id, bumps generation |
| `shared_state_stat_costs_persist_across_ticks` | stat_costs survive multiple tick/read cycles |
| `shared_state_player_stats_persist_across_ticks` | player_stats not drained between frames |
| `shared_state_update_stat_replaces_by_discriminant` | Second Strength overwrites first (not appends) |
| `shared_state_skill_tree_generation_increments` | Generation bumps on set/update/remove |
| `shared_state_player_stats_generation_increments` | Generation bumps on each UpdateStat |

### Social and chat
| Test | Scenario |
|------|----------|
| `map_chat_message_updates_shared_state` | ChatMessage writes to shared state |
| `map_chat_message_accumulates_in_shared_state` | Multiple messages accumulate in order |
| `map_chat_message_not_forwarded` | ChatMessage not forwarded as UIEffect |
| `shared_state_chat_messages_persist_across_ticks` | Messages survive multiple tick/read cycles |
| `map_set_friend_list_updates_shared_state` | SetFriendList updates shared state |
| `map_set_friend_list_not_forwarded` | SetFriendList not forwarded as UIEffect |
| `map_friend_added_updates_shared_state` | FriendAdded appends to friend list |
| `map_friend_added_not_forwarded` | FriendAdded not forwarded as UIEffect |
| `map_friend_removed_updates_shared_state` | FriendRemoved removes from friend list |
| `map_friend_removed_not_forwarded` | FriendRemoved not forwarded as UIEffect |
| `shared_state_friend_list_persists_across_ticks` | Friend list survives multiple tick/read cycles |

### Ground items
| Test | Scenario |
|------|----------|
| `map_add_ground_item_stored_and_forwarded` | AddGroundItem stored and forwarded |
| `map_remove_ground_item_is_forwarded` | RemoveGroundItem forwarded |
| `map_remove_ground_item_clears_matching_buffered_pickup` | Clears buffered pickup for that item |
| `map_remove_ground_item_keeps_different_buffered_pickup` | Keeps buffered pickup for different item |
| `map_remove_ground_item_keeps_buffered_attack` | Keeps buffered attack (not pickup) |
| `sim_state_ground_items_cleared_on_map_change` | Ground items cleared on ChangeMap |

### Session events
| Test | Scenario |
|------|----------|
| `map_logged_out_clears_state_and_disconnects` | LoggedOut clears entities, sends DisconnectFromMapServer |
| `map_logged_out_clears_entities_from_loading` | LoggedOut clears entities added during map load |
| `map_server_disconnected_unexpected_emits_change_to_lobby` | Unexpected disconnect emits ChangeToLobby |
| `map_server_disconnected_closed_by_client_no_change_to_lobby` | ClosedByClient does not emit ChangeToLobby |
| `map_server_disconnected_clears_entities_from_loading` | Disconnect clears entities added during load |
| `map_char_server_disconnected_is_silently_ignored` | CharacterServerDisconnected during map is ignored |
| `map_login_server_disconnected_is_silently_ignored` | LoginServerDisconnected during map is ignored |

### Map load boundary
| Test | Scenario |
|------|----------|
| `map_ready_sends_map_loaded_and_request_client_tick` | MapReady sends MapLoaded + RequestClientTick |
| `map_ready_sets_ready_true` | MapReady sets ready flag |
| `map_set_collision_data_corrects_entity_positions` | SetCollisionData corrects placeholder entity positions |
| `map_entities_positions_corrected_on_collision_data` | Multiple entities get positions corrected |
| `sim_state_creates_entity_without_collision_data` | Entity created with placeholder position, corrected later |
| `map_change_map_resets_ready_false` | ChangeMap clears ready and collision data |
| `map_change_map_clears_entities_from_loading` | ChangeMap clears entities added during load |
| `map_change_map_while_loading_clears_entities` | ChangeMap during loading clears entities |
| `map_multiple_change_map_rapid_succession` | Two ChangeMap in one tick: last one wins |
| `map_entity_positions_corrected_after_change_map_and_collision_data` | Entities after warp get positions corrected |
| `map_state_updates_without_collision_data` | State updates (inventory, hotbar, dialog, shop) processed without collision data |
| `map_full_load_sequence` | End-to-end: ChangeMap -> placeholder entity -> CollisionData corrects -> MapReady |
| `map_warp_to_new_map_during_gameplay` | ChangeMap during gameplay clears old, new entities get placeholder positions |

### Timer
| Test | Scenario |
|------|----------|
| `map_update_client_tick_syncs_timer_and_writes_shared` | UpdateClientTick syncs game timer and writes to shared state |

### Misc shared state flags
| Test | Scenario |
|------|----------|
| `map_resurrect_player_sets_shared_flag` | ResurrectPlayer sets player_resurrected flag |

### SimThreadCommand coverage
| Test | Scenario |
|------|----------|
| `command_clear_entities_resets_state` | ClearEntities clears entities, ready, buffered action |
| `command_clear_buffered_action` | ClearBufferedAction clears buffered action |
| `command_set_auto_attack` | SetAutoAttack toggles auto_attack flag |
| `command_set_player_entity_updates_existing` | SetPlayerEntity with same ID updates position in place |
| `sim_state_change_map_clears_entities` | ChangeMap clears all entities |
| `lifecycle_network_commands_forwarded_in_map_mode` | Network commands forwarded directly in Map mode |

### Skill/stat edge cases
| Test | Scenario |
|------|----------|
| `map_update_skill_unknown_id_bumps_generation` | UpdateSkill for non-existent skill: generation still bumps |
| `map_remove_skill_unknown_id_bumps_generation` | RemoveSkill for non-existent skill: generation still bumps |
| `shared_state_friend_list_generation_increments` | Friend list generation bumps on set/add/remove |

## Entity state (entity_state.rs)

| Test | Scenario |
|------|----------|
| `stationary_entity_stays_put` | Entity without movement stays at initial position |
| `entity_reaches_destination` | Entity arrives at final step and becomes idle |
| `entity_interpolates_during_movement` | Position interpolated between path steps |
| `entity_advances_through_multi_step_path` | Entity progresses through multiple steps |

## Pathfinding (pathing.rs)

| Test | Scenario |
|------|----------|
| `test_straight_path` | Straight-line path on walkable tiles |
| `test_diagonal_path` | Diagonal path on walkable tiles |
| `test_path_with_obstacle` | Path routes around unwalkable tiles |
| `test_no_path_possible` | Returns None when no path exists |
| `test_shoot_path_straight` | Straight line-of-sight path |
| `test_shoot_path_diagonal` | Diagonal line-of-sight path |
| `test_shoot_path_blocked` | Line-of-sight blocked by obstacle |

## Collision data (collision.rs)

| Test | Scenario |
|------|----------|
| `test_collision_data_walkability` | Walkable/unwalkable tile checks |
| `test_collision_tile_to_world_position` | Tile to 3D world position conversion |
| `test_collision_out_of_bounds` | Out-of-bounds returns not walkable |
| `test_collision_height_averaging` | Height averaging for world position |
| `test_collision_data_is_send_sync` | MapCollisionData is Send + Sync |
| `test_collision_data_works_across_threads` | Collision data usable from another thread |

## Game timer (game_timer.rs)

| Test | Scenario |
|------|----------|
| `update_increments_frame_counter` | Frame counter increments on update |
| `update_increments_timers` | Delta and elapsed timers increment |
| `set_client_tick_seeds_timer` | set_client_tick seeds the base tick value |
| `client_tick_advances_with_time` | Client tick advances as time passes |

## Sim thread (sim_thread.rs)

| Test | Scenario |
|------|----------|
| `sim_thread_starts_and_shuts_down` | Thread starts and shuts down cleanly |

## Type tests (tests.rs)

| Test | Scenario |
|------|----------|
| `test_buffered_action` | BufferedAction enum variants construct correctly |

| `test_snapshot_types_are_send` | SimEntityState and SimMovement are Send + Sync |
