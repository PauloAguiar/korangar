use cgmath::Point3;
use korangar_networking::NetworkEvent;
use ragnarok_packets::Direction;

use crate::entity_state::SimEntityState;
use crate::network_command::NetworkCommand;
use crate::notification::SimulationNotification;
use crate::simulation_state::SimulationState;
use crate::sim_thread::BufferedAction;
use crate::ui_effect::UIEffect;

impl SimulationState {
    /// Process a single map network event. Updates simulation state,
    /// pushes UIEffects for the main thread, emits notifications.
    ///
    /// The sim thread loop handles mode transitions (Map -> Lobby)
    /// based on forwarded disconnect/logout events.
    pub(crate) fn process_map_event(
        &mut self,
        event: NetworkEvent,
        notifications: &mut Vec<SimulationNotification>,
        ui_effects: &mut Vec<UIEffect>,
        net: &mut impl crate::network_command::NetworkSender,
    ) {
        // Session events: clean up state if needed.
        match event {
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

                if reason != korangar_networking::DisconnectReason::ClosedByClient {
                    // Unexpected disconnect: return to lobby.
                    notifications.push(crate::SimulationNotification::ChangeToLobby);
                }
                return;
            }
            // Expected during char->map transition. No UI effect needed.
            NetworkEvent::CharacterServerDisconnected { .. }
            | NetworkEvent::LoginServerDisconnected { .. } => {
                // These disconnections are expected during the character->map
                // server transition. No UI effect needed; the sim thread
                // already tracks connection state.
                return;
            }
            NetworkEvent::ChangeMap { map_name, position } => {
                self.entities.clear();
                self.ready = false;
                self.buffered_action = None;
                self.collision_data = None;
                self.ground_items.clear();
                self.deferred_events.clear();
                ui_effects.push(UIEffect::ChangeMap { map_name, position });
                return;
            }
            _ => {}
        }

        // Inventory events: don't need collision data, update shared state.
        match &event {
            NetworkEvent::SetInventory { items } => {
                ui_effects.push(UIEffect::SetInventory { items: items.clone() });
                let mut state = self.shared_state.write().unwrap();
                state.inventory = items.clone();
                return;
            }
            NetworkEvent::IventoryItemAdded { item } => {
                ui_effects.push(UIEffect::InventoryItemAdded { item: item.clone() });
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
                return;
            }
            NetworkEvent::InventoryItemRemoved { index, amount, .. } => {
                ui_effects.push(UIEffect::InventoryItemRemoved { index: *index, amount: *amount });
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
                return;
            }
            NetworkEvent::UpdateEquippedPosition { index, equipped_position } => {
                ui_effects.push(UIEffect::UpdateEquippedPosition { index: *index, equipped_position: *equipped_position });
                let mut state = self.shared_state.write().unwrap();
                if let Some(item) = state.inventory.iter_mut().find(|i| i.index == *index) {
                    if let korangar_networking::InventoryItemDetails::Equippable { equipped_position: pos, .. } = &mut item.details {
                        *pos = *equipped_position;
                    }
                }
                return;
            }
            NetworkEvent::SetFriendList { friend_list } => {
                self.shared_state.write().unwrap().friend_list = friend_list.clone();
                return;
            }
            NetworkEvent::FriendAdded { friend } => {
                self.shared_state.write().unwrap().friend_list.push(friend.clone());
                return;
            }
            NetworkEvent::FriendRemoved { account_id, character_id } => {
                self.shared_state.write().unwrap().friend_list.retain(|f| {
                    !(f.account_id == *account_id && f.character_id == *character_id)
                });
                return;
            }
            NetworkEvent::ChatMessage { text, color } => {
                self.shared_state.write().unwrap().chat_messages.push(
                    crate::shared_state::ChatMessage {
                        text: text.clone(),
                        color: *color,
                    }
                );
                return;
            }
            NetworkEvent::InitialStats {
                strength_stat_points_cost,
                agility_stat_points_cost,
                vitality_stat_points_cost,
                intelligence_stat_points_cost,
                dexterity_stat_points_cost,
                luck_stat_points_cost,
            } => {
                let mut state = self.shared_state.write().unwrap();
                state.stat_costs = Some(crate::shared_state::StatCosts {
                    strength: *strength_stat_points_cost,
                    agility: *agility_stat_points_cost,
                    vitality: *vitality_stat_points_cost,
                    intelligence: *intelligence_stat_points_cost,
                    dexterity: *dexterity_stat_points_cost,
                    luck: *luck_stat_points_cost,
                });
                return;
            }
            NetworkEvent::UpdateStat { stat_type } => {
                self.shared_state.write().unwrap().player_stats.push(stat_type.clone());
                return;
            }
            NetworkEvent::SkillTree { skill_information } => {
                self.shared_state.write().unwrap().skill_tree = skill_information.clone();
                return;
            }
            NetworkEvent::UpdateSkill {
                skill_id,
                skill_level,
                spell_point_cost,
                attack_range,
                upgradable,
            } => {
                self.shared_state.write().unwrap().skill_updates.push(
                    crate::shared_state::SkillUpdate {
                        skill_id: *skill_id,
                        skill_level: *skill_level,
                        spell_point_cost: *spell_point_cost,
                        attack_range: *attack_range,
                        upgradable: *upgradable,
                    }
                );
                return;
            }
            NetworkEvent::RemoveSkill { skill_id } => {
                self.shared_state.write().unwrap().removed_skills.push(*skill_id);
                return;
            }
            _ => {}
        }

        // UI-only events and entity events: handle in a consuming match.
        self.process_map_event_owned(event, notifications, ui_effects, net);
    }

    fn process_map_event_owned(
        &mut self,
        event: NetworkEvent,
        _notifications: &mut Vec<SimulationNotification>,
        ui_effects: &mut Vec<UIEffect>,
        net: &mut impl crate::network_command::NetworkSender,
    ) {
        // UI-only events: don't need collision data, process immediately.
        match event {
            NetworkEvent::OpenDialog { text, npc_id } => {
                ui_effects.push(UIEffect::OpenDialog { text, npc_id });
                return;
            }
            NetworkEvent::AddNextButton { npc_id } => {
                ui_effects.push(UIEffect::AddNextButton { npc_id });
                return;
            }
            NetworkEvent::AddCloseButton { npc_id } => {
                ui_effects.push(UIEffect::AddCloseButton { npc_id });
                return;
            }
            NetworkEvent::AddChoiceButtons { choices, npc_id } => {
                ui_effects.push(UIEffect::AddChoiceButtons { choices, npc_id });
                return;
            }
            NetworkEvent::OpenShop { items } => {
                ui_effects.push(UIEffect::OpenShop { items });
                return;
            }
            NetworkEvent::AskBuyOrSell { shop_id } => {
                ui_effects.push(UIEffect::AskBuyOrSell { shop_id });
                return;
            }
            NetworkEvent::BuyingCompleted { result } => {
                ui_effects.push(UIEffect::BuyingCompleted { result });
                return;
            }
            NetworkEvent::SellItemList { items } => {
                ui_effects.push(UIEffect::SellItemList { items });
                return;
            }
            NetworkEvent::SellingCompleted { result } => {
                ui_effects.push(UIEffect::SellingCompleted { result });
                return;
            }
            NetworkEvent::SetHotkeyData { tab, hotkeys } => {
                ui_effects.push(UIEffect::SetHotkeyData { tab, hotkeys });
                return;
            }
            NetworkEvent::FriendRequest { requestee } => {
                ui_effects.push(UIEffect::FriendRequest { requestee });
                return;
            }
            NetworkEvent::ItemObtained { item_id, quantity, is_identified } => {
                ui_effects.push(UIEffect::ItemObtained { item_id, quantity, is_identified });
                return;
            }
            NetworkEvent::HealEffect { entity_id, heal_amount } => {
                ui_effects.push(UIEffect::HealEffect { entity_id, heal_amount });
                return;
            }
            NetworkEvent::VisualEffect { effect_path, entity_id } => {
                ui_effects.push(UIEffect::VisualEffect { effect_path, entity_id });
                return;
            }
            NetworkEvent::AddQuestEffect { quest_effect } => {
                ui_effects.push(UIEffect::AddQuestEffect { quest_effect });
                return;
            }
            NetworkEvent::RemoveQuestEffect { entity_id } => {
                ui_effects.push(UIEffect::RemoveQuestEffect { entity_id });
                return;
            }
            NetworkEvent::AddSkillUnit { entity_id, unit_id, position } => {
                ui_effects.push(UIEffect::AddSkillUnit { entity_id, unit_id, position });
                return;
            }
            NetworkEvent::RemoveSkillUnit { entity_id } => {
                ui_effects.push(UIEffect::RemoveSkillUnit { entity_id });
                return;
            }
            _ => {}
        }

        // Entity events that don't need collision data: process immediately.
        match event {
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
                return;
            }
            NetworkEvent::PlayerStandUp { entity_id } => {
                if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                    entity.movement = None;
                    entity.idle = true;
                }
                return;
            }
            NetworkEvent::UpdateEntityDetails { entity_id, name } => {
                if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                    entity.details = Some(name);
                }
                return;
            }
            NetworkEvent::UpdateEntityHealth { entity_id, health_points, maximum_health_points } => {
                if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                    entity.health_points = health_points as i64;
                    entity.maximum_health_points = maximum_health_points as i64;
                }
                return;
            }
            NetworkEvent::EntityPickUpItem { entity_id, item_entity_id } => {
                // Store the item's tile position on the entity for pickup animation.
                if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == entity_id) {
                    if let Some(&item_pos) = self.ground_items.get(&item_entity_id) {
                        entity.picking_up_item = Some(item_pos);
                    }
                }
                return;
            }
            NetworkEvent::AddGroundItem { entity_id, item_id, is_identified, quantity, position, x_offset, y_offset } => {
                self.ground_items.insert(entity_id, position);
                ui_effects.push(UIEffect::AddGroundItem { entity_id, item_id, is_identified, quantity, position, x_offset, y_offset });
                return;
            }
            NetworkEvent::RemoveGroundItem { entity_id } => {
                self.ground_items.remove(&entity_id);
                if let Some(BufferedAction::PickUpItem { entity_id: id }) = &self.buffered_action {
                    if *id == entity_id {
                        self.buffered_action = None;
                    }
                }
                ui_effects.push(UIEffect::RemoveGroundItem { entity_id });
                return;
            }
            NetworkEvent::DamageEffect { source_entity_id, destination_entity_id, damage_amount, attack_duration, is_critical } => {
                if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id == destination_entity_id) {
                    entity.movement = None;
                    entity.idle = true;
                }
                ui_effects.push(UIEffect::DamageEffect { source_entity_id, destination_entity_id, damage_amount, attack_duration, is_critical });
                return;
            }
            NetworkEvent::ChangeJob { account_id, job_id } => {
                // Update sim entity's job_id. The main thread detects the
                // change reactively and reloads the model/skill tree layout.
                if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id.0 == account_id.0) {
                    entity.job_id = job_id;
                }
                // Push UIEffect for skill tree layout reload (needs async_loader).
                ui_effects.push(UIEffect::ChangeJob { account_id, job_id });
                return;
            }
            NetworkEvent::ChangeHair { account_id, hair_id } => {
                // Update sim entity's head. Main thread detects change and reloads model.
                if let Some(entity) = self.entities.iter_mut().find(|e| e.entity_id.0 == account_id.0) {
                    entity.head = hair_id as u16;
                }
                // Push UIEffect for animation data reload (needs async_loader).
                ui_effects.push(UIEffect::ChangeHair { account_id, hair_id });
                return;
            }
            NetworkEvent::ResurrectPlayer { entity_id } => {
                // Main thread needs this to close respawn window.
                ui_effects.push(UIEffect::ResurrectPlayer { entity_id });
                return;
            }
            _ => {}
        }

        // Entity events that need collision data for pathfinding/world position.
        // Defer if collision data is unavailable.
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
                // All other events are consumed by the sim thread or handled
                // in the early-return sections above.
                _ => {}
            }
        } else {
            // No collision data yet -- defer map events until next tick.
            self.deferred_events.push(event);
        }
    }
}
