# korangar-simulation test coverage

This document lists all tested scenarios in the simulation crate.
Keep it up to date when adding or removing tests.

## Lobby handler (lobby_handler.rs) -- 100% line coverage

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
| `lifecycle_logout_returns_to_lobby` | LoggedOut transitions to Lobby(Disconnected) with reconnect commands |
| `lifecycle_map_disconnect_returns_to_lobby` | Unexpected MapServerDisconnected transitions to Lobby |
| `lifecycle_char_disconnect_during_map_stays_in_map` | CharacterServerDisconnected during map mode is ignored |
| `lifecycle_logout_clears_shared_game_state` | LoggedOut clears entity_states and ready flag |
| `lifecycle_map_disconnect_clears_shared_game_state` | MapServerDisconnected clears shared state |

### Disconnect from lobby
| Test | Scenario |
|------|----------|
| `lifecycle_char_server_disconnect_returns_to_login` | Unexpected CharacterServerDisconnected transitions to Disconnected |
| `lifecycle_char_server_closed_by_client_emits_lobby_changed_and_disconnects_login` | Back button sends DisconnectFromLoginServer and emits LobbyStateChanged |
| `lifecycle_char_server_unexpected_disconnect_emits_lobby_changed` | Unexpected disconnect emits LobbyStateChanged without DisconnectFromLoginServer |
| `lobby_login_server_disconnected_closed_by_client_ignored` | ClosedByClient LoginServerDisconnected is silent (no state change) |

### Connection failures
| Test | Scenario |
|------|----------|
| `lifecycle_login_fails_stays_disconnected` | LoginServerConnectionFailed stays Disconnected |
| `lifecycle_char_server_connection_failed` | CharacterServerConnectionFailed transitions to Disconnected with error |
| `lifecycle_char_selection_failed` | CharacterSelectionFailed stays in CharacterServer with error |
| `lobby_login_connection_failed_emits_show_error` | Verifies ShowError notification text |
| `lobby_char_server_connection_failed_emits_show_error` | Verifies ShowError notification text |
| `lobby_char_selection_failed_emits_show_error` | Verifies ShowError notification text |
| `lobby_character_creation_failed_emits_show_error` | CharacterCreationFailed emits ShowError |
| `lobby_character_deletion_failed_emits_show_error` | CharacterDeletionFailed emits ShowError |

### Character management
| Test | Scenario |
|------|----------|
| `lifecycle_character_created_adds_to_lobby` | CharacterCreated adds to characters list and emits LobbyStateChanged |
| `lifecycle_character_deleted_emits_lobby_changed` | CharacterDeleted emits LobbyStateChanged |
| `lifecycle_character_slot_switched_emits_lobby_changed` | Slot switch emits LobbyStateChanged |
| `lobby_character_slot_switch_failed_emits_lobby_changed` | Failed switch emits LobbyStateChanged |
| `lobby_multiple_character_lists_replace_not_append` | Second CharacterList replaces characters (not appends) |

### Edge cases
| Test | Scenario |
|------|----------|
| `lobby_char_server_connected_without_saved_connection_is_ignored` | No saved_connection in Disconnected state is ignored |
| `lobby_character_selected_not_in_char_server_is_ignored` | CharacterSelected in wrong state causes no transition |
| `lobby_update_client_tick_is_ignored` | UpdateClientTick in lobby mode causes no state change |
| `lobby_unexpected_event_is_ignored` | Unknown events are silently dropped |
| `lobby_character_list_not_in_char_server_still_emits_notification` | CharacterList in wrong state still emits notification |
| `lobby_character_created_not_in_char_server_still_emits_notification` | CharacterCreated in wrong state still emits notification |

### State verification
| Test | Scenario |
|------|----------|
| `lifecycle_char_server_connected_does_not_emit_lobby_changed` | No notification until CharacterList arrives (flicker fix) |
| `lifecycle_lobby_state_changed_notifications_emitted` | LoginServerConnected emits LobbyStateChanged |
| `lobby_character_list_populates_shared_lobby_state` | Characters visible in shared state after CharacterList |
| `lobby_login_connected_stores_data_in_shared_lobby_state` | Login data and server list visible in shared state |
| `lobby_character_selected_emits_correct_commands_and_notification` | Verifies DisconnectFromCharacterServer + ConnectToMapServer + RequestClientTick commands and ChangeToMap notification |

### Network command verification
| Test | Scenario |
|------|----------|
| `lifecycle_lobby_network_commands_sent` | Network commands in lobby mode dispatched through NetworkSender |
| `lifecycle_saved_connection_populated_on_connect_to_char_server` | ConnectToCharacterServer saves credentials for reconnect |
| `lifecycle_reconnect_after_logout_uses_saved_connection` | Reconnect after logout uses saved login_data |
| `lobby_char_server_connected_sends_request_character_list` | Verifies RequestCharacterList is NOT sent (server sends list automatically) |

## Map handler (map_handler.rs) -- 99.6% line coverage

### Entity lifecycle
| Test | Scenario |
|------|----------|
| `sim_state_add_entity_creates_entity` | AddEntity creates entity and emits EntityCreated notification |
| `map_add_entity_with_destination_starts_moving` | AddEntity with destination field starts entity movement |
| `sim_state_re_announced_entity_updates_movement` | Re-announced entity (same ID with destination) updates movement |
| `map_remove_entity_emits_notification_with_reason` | RemoveEntity emits EntityRemoved with correct reason |
| `sim_state_remove_entity_clears_buffered_action_only_for_target` | RemoveEntity only clears buffered action if entity matches target |
| `map_remove_entity_clears_buffered_pickup` | RemoveEntity clears matching buffered pickup |
| `map_entity_move_missing_entity_is_noop` | EntityMove for unknown entity is silently ignored |
| `map_player_move_no_entities_is_noop` | PlayerMove with no entities is silently ignored |

### Entity state changes
| Test | Scenario |
|------|----------|
| `map_update_entity_details_emits_notification` | UpdateEntityDetails emits EntityDetailsUpdated notification |
| `map_update_entity_health_emits_notification` | UpdateEntityHealth emits EntityHealthUpdated notification |
| `map_entity_pick_up_item_emits_notification` | EntityPickUpItem emits EntityPickedUpItem notification |
| `map_player_stand_up_stops_movement_and_notifies` | PlayerStandUp clears movement and emits EntityStoodUp |
| `map_player_stand_up_missing_entity_still_notifies` | PlayerStandUp emits notification even if entity not found |
| `map_damage_effect_missing_entity_still_forwards` | DamageEffect forwarded even when target entity not found |
| `sim_state_damage_stops_entity_movement` | DamageEffect clears entity movement |

### Movement and interpolation
| Test | Scenario |
|------|----------|
| `sim_state_entity_move_sets_movement` | EntityMove sets movement on entity via pathfinding |
| `sim_state_entity_completes_movement` | Entity reaches destination and becomes idle |
| `sim_state_player_move_targets_first_entity` | PlayerMove always targets entity at index 0 (player) |

### Buffered actions
| Test | Scenario |
|------|----------|
| `sim_state_buffered_pickup_fires_on_stop` | Buffered PickUpItem sends command when player stops |
| `sim_state_buffered_attack_fires_and_rebuffers_with_auto_attack` | Buffered attack fires and re-buffers when auto_attack is on |
| `sim_state_buffered_attack_not_rebuffered_without_auto_attack` | Buffered attack fires once without auto_attack |
| `sim_state_buffered_pickup_skipped_if_item_removed` | Pickup skipped if ground item was removed before arrival |
| `sim_state_attack_failed_walks_to_target` | AttackFailed pathfinds to target and buffers attack |
| `sim_state_pickup_request_in_range_sends_directly` | PickUpItemRequest within range sends PickUpItem immediately |
| `sim_state_pickup_request_out_of_range_walks_and_buffers` | PickUpItemRequest out of range walks and sets buffered action |

### Inventory
| Test | Scenario |
|------|----------|
| `map_inventory_item_added_new_item` | InventoryItemAdded for new item updates shared state |
| `map_inventory_item_added_equippable_existing_no_amount_merge` | Equippable item with existing index does not merge amount |
| `map_inventory_item_removed_equippable` | InventoryItemRemoved for equippable updates shared state |
| `map_inventory_item_removed_missing_index_is_noop` | InventoryItemRemoved for unknown index is silently ignored |
| `map_update_equipped_position_updates_shared_state` | UpdateEquippedPosition updates equip position in shared state |
| `map_update_equipped_position_missing_item_noop` | UpdateEquippedPosition for unknown item is ignored |
| `map_update_equipped_position_regular_item_noop` | UpdateEquippedPosition for non-equippable item is ignored |
| `map_set_inventory_is_forwarded` | SetInventory event forwarded to main thread |

### Social and chat
| Test | Scenario |
|------|----------|
| `map_chat_message_updates_shared_state` | ChatMessage updates shared state chat list |
| `map_chat_message_is_forwarded` | ChatMessage forwarded to main thread |
| `map_set_friend_list_updates_shared_state` | SetFriendList updates shared state |
| `map_set_friend_list_is_forwarded` | SetFriendList forwarded to main thread |
| `map_friend_added_updates_shared_state` | FriendAdded appends to shared state friend list |
| `map_friend_added_is_forwarded` | FriendAdded forwarded to main thread |
| `map_friend_removed_updates_shared_state` | FriendRemoved removes from shared state friend list |
| `map_friend_removed_is_forwarded` | FriendRemoved forwarded to main thread |

### Ground items
| Test | Scenario |
|------|----------|
| `map_add_ground_item_stored_and_forwarded` | AddGroundItem stored in simulation + forwarded |
| `map_remove_ground_item_is_forwarded` | RemoveGroundItem forwarded to main thread |
| `map_remove_ground_item_clears_matching_buffered_pickup` | RemoveGroundItem clears buffered pickup for that item |
| `map_remove_ground_item_keeps_different_buffered_pickup` | RemoveGroundItem keeps buffered pickup for different item |
| `map_remove_ground_item_keeps_buffered_attack` | RemoveGroundItem keeps buffered attack (not pickup) |
| `sim_state_ground_items_cleared_on_map_change` | Ground items cleared on ChangeMap |

### Session events
| Test | Scenario |
|------|----------|
| `map_logged_out_clears_state_and_disconnects` | LoggedOut clears entities/ground items, sends DisconnectFromMapServer |
| `map_logged_out_clears_deferred_events` | LoggedOut clears any deferred events |
| `map_server_disconnected_unexpected_emits_change_to_lobby` | Unexpected MapServerDisconnected emits ChangeToLobby |
| `map_server_disconnected_closed_by_client_no_change_to_lobby` | ClosedByClient MapServerDisconnected does not emit ChangeToLobby |
| `map_server_disconnected_clears_deferred_events` | MapServerDisconnected clears deferred events |
| `map_char_server_disconnected_is_forwarded` | CharacterServerDisconnected during map mode forwarded |
| `map_login_server_disconnected_is_forwarded` | LoginServerDisconnected during map mode forwarded |
| `map_change_map_clears_deferred_events` | ChangeMap clears deferred events |
| `sim_state_change_map_clears_entities` | ChangeMap clears all entities |

### Timer
| Test | Scenario |
|------|----------|
| `map_update_client_tick_syncs_timer_and_forwards` | UpdateClientTick syncs game timer and forwards to main thread |

### Deferred events
| Test | Scenario |
|------|----------|
| `sim_state_defers_map_events_without_collision_data` | Events without collision data are deferred until data arrives |

### Forwarding
| Test | Scenario |
|------|----------|
| `map_unknown_event_forwarded` | Unhandled events forwarded to main thread via catch-all |

## Entity state (entity_state.rs) -- 99% line coverage

| Test | Scenario |
|------|----------|
| `stationary_entity_stays_put` | Entity without movement stays at initial position |
| `entity_reaches_destination` | Entity arrives at final step and becomes idle |
| `entity_interpolates_during_movement` | Entity position interpolated between steps |
| `entity_advances_through_multi_step_path` | Entity progresses through multiple path steps |

## Pathfinding (pathing.rs) -- 97% line coverage

| Test | Scenario |
|------|----------|
| `test_straight_path` | Straight-line path on walkable tiles |
| `test_diagonal_path` | Diagonal path on walkable tiles |
| `test_path_with_obstacle` | Path routes around unwalkable tiles |
| `test_no_path_possible` | Returns None when no path exists |
| `test_shoot_path_straight` | Straight line-of-sight path |
| `test_shoot_path_diagonal` | Diagonal line-of-sight path |
| `test_shoot_path_blocked` | Line-of-sight blocked by obstacle |

## Collision data (collision.rs) -- 86% line coverage

| Test | Scenario |
|------|----------|
| `test_collision_data_walkability` | Walkable/unwalkable tile checks |
| `test_collision_tile_to_world_position` | Tile position to 3D world position conversion |
| `test_collision_out_of_bounds` | Out-of-bounds tile returns not walkable |
| `test_collision_height_averaging` | Height averaging for world position |
| `test_collision_data_is_send_sync` | MapCollisionData is Send + Sync |
| `test_collision_data_works_across_threads` | Collision data usable from another thread |

## Game timer (game_timer.rs) -- 90% line coverage

| Test | Scenario |
|------|----------|
| `update_increments_frame_counter` | Frame counter increments on update |
| `set_client_tick_seeds_timer` | set_client_tick seeds the base tick value |

## Not yet tested (known gaps)

### Map handler forwarded events (no simulation logic, just pass-through)
- ChangeJob / ChangeHair (entity appearance forwarding)
- VisualEffect / AddSkillUnit / RemoveSkillUnit
- AddQuestEffect / RemoveQuestEffect
- Dialog events (OpenDialog, AddNextButton, AddCloseButton, AddChoiceButtons)
- Shop events (OpenShop, AskBuyOrSell, BuyingCompleted, SellItemList, SellingCompleted)
- SkillTree / UpdateSkill / RemoveSkill
- SetHotkeyData
- ItemObtained / HealEffect

### Simulation edge cases
- Multiple entities completing movement on the same tick
- DamageEffect during active buffered action interaction
- ChangeMap event processing (entity clearing, collision data reset)
- AttackFailed when no collision data available
- PickUpItemRequest when no collision data available
