use cgmath::Point3;
use korangar_networking::NetworkEvent;
use ragnarok_packets::Direction;

use crate::entity_state::SimEntityState;
use crate::network_command::NetworkCommand;
use crate::notification::SimulationNotification;
use crate::simulation_state::SimulationState;
use crate::sim_thread::BufferedAction;

impl SimulationState {
    /// Process a single map network event. Updates simulation state,
    /// emits notifications, forwards unhandled events to the main thread.
    ///
    /// The sim thread loop handles mode transitions (Map → Lobby)
    /// based on forwarded disconnect/logout events.
    pub(crate) fn process_map_event(
        &mut self,
        event: NetworkEvent,
        notifications: &mut Vec<SimulationNotification>,
        forwarded: &mut Vec<NetworkEvent>,
        net: &mut impl crate::network_command::NetworkSender,
    ) {
        // Session events: forward to main thread, clean up state if needed.
        match &event {
            NetworkEvent::LoggedOut => {
                // Intentional logout: clean up map state, disconnect map server.
                // The orchestrator will reconnect to the character server.
                // Don't emit ChangeToLobby here -- wait until CharacterListReceived
                // so the UI goes directly to character selection without flashing login.
                self.entities.clear();
                self.ready = false;
                self.buffered_action = None;
                self.collision_data = None;
                self.ground_items.clear();
                self.deferred_events.clear();
                net.send(crate::NetworkCommand::DisconnectFromMapServer);
                // Signal the orchestrator to transition to Lobby.
                self.logged_out = true;
                return;
            }
            NetworkEvent::MapServerDisconnected { reason } => {
                // Clean up simulation state.
                self.entities.clear();
                self.ready = false;
                self.buffered_action = None;
                self.collision_data = None;
                self.ground_items.clear();
                self.deferred_events.clear();

                if *reason != korangar_networking::DisconnectReason::ClosedByClient {
                    // Unexpected disconnect: return to lobby.
                    notifications.push(crate::SimulationNotification::ChangeToLobby);
                }
                return;
            }
            // Expected during char→map transition. Just forward.
            NetworkEvent::CharacterServerDisconnected { .. }
            | NetworkEvent::LoginServerDisconnected { .. } => {
                forwarded.push(event);
                return;
            }
            NetworkEvent::ChangeMap { .. } => {
                self.entities.clear();
                self.ready = false;
                self.buffered_action = None;
                self.collision_data = None;
                self.ground_items.clear();
                self.deferred_events.clear();
                forwarded.push(event);
                return;
            }
            _ => {}
        }

        // Inventory events: don't need collision data, update shared state.
        match &event {
            NetworkEvent::SetInventory { items } => {
                let mut state = self.shared_state.write().unwrap();
                state.inventory = items.clone();
                forwarded.push(event);
                return;
            }
            NetworkEvent::IventoryItemAdded { item } => {
                let mut state = self.shared_state.write().unwrap();
                if let Some(existing) = state.inventory.iter_mut().find(|i| i.index == item.index) {
                    if let (
                        korangar_networking::InventoryItemDetails::Regular { amount, .. },
                        korangar_networking::InventoryItemDetails::Regular { amount: added, .. },
                    ) = (&mut existing.details, &item.details)
                    {
                        *amount += added;
                    }
                } else {
                    state.inventory.push(item.clone());
                }
                forwarded.push(event);
                return;
            }
            NetworkEvent::InventoryItemRemoved { index, amount, .. } => {
                let mut state = self.shared_state.write().unwrap();
                if let Some(pos) = state.inventory.iter().position(|i| i.index == *index) {
                    if let korangar_networking::InventoryItemDetails::Regular { amount: current, .. } = &mut state.inventory[pos].details {
                        if *current > *amount {
                            *current -= amount;
                        } else {
                            state.inventory.remove(pos);
                        }
                    } else {
                        state.inventory.remove(pos);
                    }
                }
                forwarded.push(event);
                return;
            }
            NetworkEvent::UpdateEquippedPosition { index, equipped_position } => {
                let mut state = self.shared_state.write().unwrap();
                if let Some(item) = state.inventory.iter_mut().find(|i| i.index == *index) {
                    if let korangar_networking::InventoryItemDetails::Equippable { equipped_position: pos, .. } = &mut item.details {
                        *pos = *equipped_position;
                    }
                }
                forwarded.push(event);
                return;
            }
            NetworkEvent::SetFriendList { friend_list } => {
                self.shared_state.write().unwrap().friend_list = friend_list.clone();
                forwarded.push(event);
                return;
            }
            NetworkEvent::FriendAdded { friend } => {
                self.shared_state.write().unwrap().friend_list.push(friend.clone());
                forwarded.push(event);
                return;
            }
            NetworkEvent::FriendRemoved { account_id, character_id } => {
                self.shared_state.write().unwrap().friend_list.retain(|f| {
                    !(f.account_id == *account_id && f.character_id == *character_id)
                });
                forwarded.push(event);
                return;
            }
            NetworkEvent::ChatMessage { text, color } => {
                self.shared_state.write().unwrap().chat_messages.push(
                    crate::shared_state::ChatMessage {
                        text: text.clone(),
                        color: *color,
                    }
                );
                forwarded.push(event);
                return;
            }
            _ => {}
        }

        // Entity events: need collision data. Defer if unavailable.
        if let Some(ref cd) = self.collision_data {
            match event {
                NetworkEvent::AddEntity { entity_data } => {
                    let tile_pos = entity_data.position.tile_position();

                    if let Some(existing) = self.entities.iter_mut().find(|e| e.entity_id == entity_data.entity_id) {
                        if let Some(dest) = &entity_data.destination {
                            existing.move_from_to(
                                cd.as_ref(),
                                &mut self.path_finder,
                                tile_pos,
                                dest.tile_position(),
                                self.current_tick,
                            );
                        }
                    } else {
                        let world_pos = cd.get_world_position(tile_pos)
                            .unwrap_or(Point3::new(0.0, 0.0, 0.0));
                        let mut new_entity = SimEntityState {
                            entity_id: entity_data.entity_id,
                            position: world_pos,
                            tile_position: tile_pos,
                            direction: Direction::South,
                            movement: None,
                            idle: true,
                            movement_speed: entity_data.movement_speed as usize,
                            job_id: entity_data.job_id,
                            head: entity_data.head,
                            sex: entity_data.sex,
                            details: None,
                            health_points: entity_data.health_points as i64,
                            maximum_health_points: entity_data.maximum_health_points as i64,
                            disappearing: None,
                            picking_up_item: None,
                        };
                        if let Some(dest) = &entity_data.destination {
                            new_entity.move_from_to(
                                cd.as_ref(),
                                &mut self.path_finder,
                                tile_pos,
                                dest.tile_position(),
                                self.current_tick,
                            );
                        }
                        self.entities.push(new_entity);
                    }
                }
                NetworkEvent::RemoveEntity { entity_id, reason } => {
                    // Mark as disappearing instead of removing -- the main thread
                    // needs to see the entity for one more frame to trigger death/fade.
                    if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                        entity.disappearing = Some(if reason == ragnarok_packets::DisappearanceReason::Died {
                            crate::entity_state::DisappearanceState::Died
                        } else {
                            crate::entity_state::DisappearanceState::Vanished
                        });
                    }
                    let targets_removed = self.buffered_action.as_ref().is_some_and(|a| match a {
                        BufferedAction::AttackEntity { entity_id: id } => *id == entity_id,
                        BufferedAction::PickUpItem { entity_id: id } => *id == entity_id,
                    });
                    if targets_removed {
                        self.buffered_action = None;
                    }
                }
                NetworkEvent::EntityMove { entity_id, origin, destination, starting_timestamp } => {
                    if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                        entity.move_from_to(
                            cd.as_ref(),
                            &mut self.path_finder,
                            origin.tile_position(),
                            destination.tile_position(),
                            starting_timestamp,
                        );
                    }
                }
                NetworkEvent::PlayerMove { origin, destination, starting_timestamp } => {
                    if let Some(player) = self.entities.first_mut() {
                        player.move_from_to(
                            cd.as_ref(),
                            &mut self.path_finder,
                            origin.tile_position(),
                            destination.tile_position(),
                            starting_timestamp,
                        );
                    }
                }
                NetworkEvent::PlayerStandUp { entity_id } => {
                    if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                        entity.movement = None;
                        entity.idle = true;
                    }
                }
                NetworkEvent::UpdateEntityDetails { entity_id, name } => {
                    if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                        entity.details = Some(name);
                    }
                }
                NetworkEvent::UpdateEntityHealth { entity_id, health_points, maximum_health_points } => {
                    if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                        entity.health_points = health_points as i64;
                        entity.maximum_health_points = maximum_health_points as i64;
                    }
                }
                NetworkEvent::EntityPickUpItem { entity_id, item_entity_id } => {
                    // Store the item's tile position on the entity for pickup animation.
                    if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                        if let Some(&item_pos) = self.ground_items.get(&item_entity_id) {
                            entity.picking_up_item = Some(item_pos);
                        }
                    }
                }
                NetworkEvent::AddGroundItem { entity_id, position, .. } => {
                    self.ground_items.insert(entity_id, position);
                    forwarded.push(event);
                }
                NetworkEvent::RemoveGroundItem { entity_id } => {
                    self.ground_items.remove(&entity_id);
                    if let Some(BufferedAction::PickUpItem { entity_id: id }) = &self.buffered_action {
                        if *id == entity_id {
                            self.buffered_action = None;
                        }
                    }
                    forwarded.push(event);
                }
                NetworkEvent::AttackFailed { target_entity_id, target_position, player_position, attack_range } => {
                    if let Some(path) = self.path_finder.find_walkable_path_in_range(
                        cd.as_ref(), player_position, target_position, attack_range,
                    ) {
                        if let Some(nearest_tile) = path.last() {
                            net.send(NetworkCommand::PlayerMove(ragnarok_packets::WorldPosition {
                                x: nearest_tile.x,
                                y: nearest_tile.y,
                                direction: ragnarok_packets::Direction::North,
                            }));
                            self.buffered_action = Some(BufferedAction::AttackEntity { entity_id: target_entity_id });
                        }
                    }
                }
                NetworkEvent::DamageEffect { destination_entity_id, .. } => {
                    if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == destination_entity_id) {
                        entity.movement = None;
                        entity.idle = true;
                    }
                    forwarded.push(event);
                }
                _ => {
                    forwarded.push(event);
                }
            }
        } else {
            // No collision data yet -- defer map events until next tick.
            self.deferred_events.push(event);
        }
    }
}
