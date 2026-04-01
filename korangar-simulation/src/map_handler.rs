use cgmath::Point3;
use korangar_networking::NetworkEvent;
use ragnarok_packets::{Direction, EntityId};

use crate::entity_state::SimEntityState;
use crate::network_command::NetworkCommand;
use crate::sim_event::SimEvent;
use crate::sim_thread::BufferedAction;
use crate::simulation_state::SimulationState;

impl SimulationState {
    /// Find a mutable reference to any entity by ID, checking both the
    /// player field and the NPC/monster list.
    fn find_entity_mut(&mut self, id: EntityId) -> Option<&mut SimEntityState> {
        if let Some(player) = self.player.as_mut() {
            if player.entity_id == id {
                return Some(player);
            }
        }
        self.entities.iter_mut().find(|e| e.entity_id == id)
    }

    /// Reset all map-specific state. Called on logout, disconnect, and map
    /// change. The player entity is preserved across map changes
    /// (ChangeMap) since the server re-announces it via AddEntity; it is
    /// only cleared on full logout/disconnect when the session ends.
    fn clear_map_state(&mut self, clear_player: bool) {
        if clear_player {
            self.player = None;
        }
        self.entities.clear();
        self.ready = false;
        self.buffered_action = None;
        self.collision_data = None;
        self.ground_items.clear();
    }

    /// Process a single map network event. Updates simulation state,
    /// pushes SimEvents for the main thread.
    pub(crate) fn process_map_event(
        &mut self,
        event: NetworkEvent,
        return_to_lobby: &mut bool,
        sim_events: &mut Vec<SimEvent>,
        net: &mut impl crate::network_command::NetworkSender,
    ) {
        // Session events: clean up state if needed.
        match event {
            NetworkEvent::LoggedOut => {
                // Intentional logout: clean up map state, disconnect map server.
                // The orchestrator will reconnect to the character server.
                self.clear_map_state(true);
                net.send(crate::network_command::NetworkCommand::DisconnectFromMapServer);
                // Signal the orchestrator to transition to Lobby.
                self.logged_out = true;
                return;
            }
            NetworkEvent::MapServerDisconnected { reason } => {
                self.clear_map_state(true);
                if reason != korangar_networking::DisconnectReason::ClosedByClient {
                    *return_to_lobby = true;
                }
                return;
            }
            // Expected during char->map transition. No UI effect needed.
            NetworkEvent::CharacterServerDisconnected { .. } | NetworkEvent::LoginServerDisconnected { .. } => {
                return;
            }
            NetworkEvent::ChangeMap { map_name, position } => {
                // Update player tile position from the server's authoritative
                // position. World position will be set once collision data loads.
                if let Some(player) = self.player.as_mut() {
                    player.tile_position = position;
                    player.position = Point3::new(0.0, 0.0, 0.0);
                    player.movement = None;
                    player.idle = true;
                }
                self.clear_map_state(false);
                self.frame_output.lock().unwrap().pending_map_change = Some(crate::shared_state::PendingMapChange { map_name, position });
                return;
            }
            _ => {}
        }

        // Inventory events: don't need collision data, update shared state.
        match &event {
            NetworkEvent::SetInventory { items } => {
                let mut state = self.shared_state.write().unwrap();
                state.inventory = items.clone();
                state.inventory_generation += 1;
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
                state.inventory_generation += 1;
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
                state.inventory_generation += 1;
                return;
            }
            NetworkEvent::UpdateEquippedPosition { index, equipped_position } => {
                let mut state = self.shared_state.write().unwrap();
                if let Some(item) = state.inventory.iter_mut().find(|i| i.index == *index) {
                    if let korangar_networking::InventoryItemDetails::Equippable {
                        equipped_position: pos, ..
                    } = &mut item.details
                    {
                        *pos = *equipped_position;
                    }
                }
                state.inventory_generation += 1;
                return;
            }
            NetworkEvent::UseItemAcknowledged { index, amount, success } => {
                if *success {
                    let mut state = self.shared_state.write().unwrap();
                    if let Some(item) = state.inventory.iter_mut().find(|i| i.index == *index) {
                        if let korangar_networking::InventoryItemDetails::Regular { amount: current, .. } = &mut item.details {
                            *current = *amount;
                        }
                    }
                    state.inventory_generation += 1;
                }
                return;
            }
            NetworkEvent::ItemSkill {
                skill_id,
                skill_type,
                skill_level,
                ..
            } => {
                if *skill_type != ragnarok_packets::SkillType::Passive {
                    // Item-triggered skill: cast immediately on self.
                    if let Some(player) = self.player.as_ref() {
                        net.send(NetworkCommand::CastSkill {
                            skill_id: *skill_id,
                            skill_level: *skill_level,
                            target_id: player.entity_id,
                        });
                    }
                }
                return;
            }
            NetworkEvent::SetFriendList { friend_list } => {
                let mut state = self.shared_state.write().unwrap();
                state.friend_list = friend_list.clone();
                state.friend_list_generation += 1;
                return;
            }
            NetworkEvent::FriendAdded { friend } => {
                let mut state = self.shared_state.write().unwrap();
                state.friend_list.push(friend.clone());
                state.friend_list_generation += 1;
                return;
            }
            NetworkEvent::FriendRemoved { account_id, character_id } => {
                let mut state = self.shared_state.write().unwrap();
                state
                    .friend_list
                    .retain(|f| !(f.account_id == *account_id && f.character_id == *character_id));
                state.friend_list_generation += 1;
                return;
            }
            NetworkEvent::ChatMessage { text, color } => {
                self.shared_state
                    .write()
                    .unwrap()
                    .chat_messages
                    .push(crate::shared_state::ChatMessage {
                        text: text.clone(),
                        color: *color,
                    });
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
                state.stat_costs_generation += 1;
                return;
            }
            NetworkEvent::UpdateStat { stat_type } => {
                // Sync stat updates to the player entity so the snapshot
                // reflects current values for rendering (HP bar, speed, etc.).
                if let Some(player) = self.player.as_mut() {
                    match stat_type {
                        ragnarok_packets::StatType::MovementSpeed(speed) => {
                            player.movement_speed = *speed as usize;
                        }
                        ragnarok_packets::StatType::HealthPoints(hp) => {
                            player.health_points = *hp as i64;
                        }
                        ragnarok_packets::StatType::MaximumHealthPoints(max_hp) => {
                            player.maximum_health_points = *max_hp as i64;
                        }
                        _ => {}
                    }
                }
                let mut state = self.shared_state.write().unwrap();
                // Replace existing entry with the same discriminant, or add if new.
                let discriminant = std::mem::discriminant(stat_type);
                if let Some(existing) = state.player_stats.iter_mut().find(|s| std::mem::discriminant(*s) == discriminant) {
                    *existing = stat_type.clone();
                } else {
                    state.player_stats.push(stat_type.clone());
                }
                state.player_stats_generation += 1;
                return;
            }
            NetworkEvent::SkillTree { skill_information } => {
                let mut state = self.shared_state.write().unwrap();
                state.skill_tree = skill_information.clone();
                state.skill_tree_generation += 1;
                return;
            }
            NetworkEvent::UpdateSkill {
                skill_id,
                skill_level,
                spell_point_cost,
                attack_range,
                upgradable,
            } => {
                let mut state = self.shared_state.write().unwrap();
                // Apply update directly to skill_tree.
                if let Some(skill) = state.skill_tree.iter_mut().find(|s| s.skill_id == *skill_id) {
                    skill.skill_level = *skill_level;
                    skill.spell_point_cost = *spell_point_cost;
                    skill.attack_range = *attack_range;
                    skill.upgradable = if *upgradable { 1 } else { 0 };
                }
                state.skill_tree_generation += 1;
                return;
            }
            NetworkEvent::RemoveSkill { skill_id } => {
                let mut state = self.shared_state.write().unwrap();
                state.skill_tree.retain(|s| s.skill_id != *skill_id);
                state.skill_tree_generation += 1;
                return;
            }
            NetworkEvent::StatusChange {
                index,
                entity_id,
                active,
                duration_ms,
                remaining_ms,
                values,
            } => {
                let mut state = self.shared_state.write().unwrap();
                if *active {
                    // Add or update the status effect.
                    if let Some(existing) = state
                        .status_effects
                        .iter_mut()
                        .find(|e| e.index == *index && e.entity_id == *entity_id)
                    {
                        existing.duration_ms = *duration_ms;
                        existing.remaining_ms = *remaining_ms;
                        existing.values = *values;
                        existing.started = std::time::Instant::now();
                    } else {
                        state.status_effects.push(crate::shared_state::SharedStatusEffect {
                            index: *index,
                            entity_id: *entity_id,
                            active: true,
                            duration_ms: *duration_ms,
                            remaining_ms: *remaining_ms,
                            values: *values,
                            started: std::time::Instant::now(),
                        });
                    }
                } else {
                    state.status_effects.retain(|e| !(e.index == *index && e.entity_id == *entity_id));
                }
                state.status_effects_generation += 1;
                return;
            }
            NetworkEvent::StatusChangeSequence { index, entity_id, active } => {
                let mut state = self.shared_state.write().unwrap();
                if *active {
                    if !state.status_effects.iter().any(|e| e.index == *index && e.entity_id == *entity_id) {
                        state.status_effects.push(crate::shared_state::SharedStatusEffect {
                            index: *index,
                            entity_id: *entity_id,
                            active: true,
                            duration_ms: 0,
                            remaining_ms: 0,
                            values: [0; 3],
                            started: std::time::Instant::now(),
                        });
                    }
                } else {
                    state.status_effects.retain(|e| !(e.index == *index && e.entity_id == *entity_id));
                }
                state.status_effects_generation += 1;
                return;
            }
            _ => {}
        }

        // UI-only events and entity events: handle in a consuming match.
        self.process_map_event_owned(event, sim_events, net);
    }

    fn process_map_event_owned(
        &mut self,
        event: NetworkEvent,
        sim_events: &mut Vec<SimEvent>,
        net: &mut impl crate::network_command::NetworkSender,
    ) {
        // UI-only events: don't need collision data, process immediately.
        match event {
            NetworkEvent::OpenDialog { text, npc_id } => {
                let mut state = self.shared_state.write().unwrap();
                state.dialog.npc_id = Some(npc_id);
                state.dialog.text.push(text);
                state.dialog.has_next_button = false;
                state.dialog.has_close_button = false;
                state.dialog.choices.clear();
                state.dialog_generation += 1;
                self.frame_output
                    .lock()
                    .unwrap()
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenDialogWindow);
                return;
            }
            NetworkEvent::AddNextButton { npc_id } => {
                let mut state = self.shared_state.write().unwrap();
                state.dialog.npc_id = Some(npc_id);
                state.dialog.has_next_button = true;
                state.dialog_generation += 1;
                self.frame_output
                    .lock()
                    .unwrap()
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenDialogWindow);
                return;
            }
            NetworkEvent::AddCloseButton { npc_id } => {
                let mut state = self.shared_state.write().unwrap();
                state.dialog.npc_id = Some(npc_id);
                state.dialog.has_close_button = true;
                state.dialog_generation += 1;
                self.frame_output
                    .lock()
                    .unwrap()
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenDialogWindow);
                return;
            }
            NetworkEvent::AddChoiceButtons { choices, npc_id } => {
                let mut state = self.shared_state.write().unwrap();
                state.dialog.npc_id = Some(npc_id);
                state.dialog.choices = choices;
                state.dialog_generation += 1;
                self.frame_output
                    .lock()
                    .unwrap()
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenDialogWindow);
                return;
            }
            NetworkEvent::OpenShop { items } => {
                let mut state = self.shared_state.write().unwrap();
                state.shop = crate::shared_state::SharedShopState::Buying { items };
                state.shop_generation += 1;
                let mut frame = self.frame_output.lock().unwrap();
                frame
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::CloseWindowClass(
                        crate::shared_state::SimWindowClass::Dialog,
                    ));
                frame.interface_effects.push(crate::shared_state::SimInterfaceEffect::OpenBuyWindow);
                frame
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenBuyCartWindow);
                return;
            }
            NetworkEvent::AskBuyOrSell { shop_id } => {
                let mut state = self.shared_state.write().unwrap();
                state.shop = crate::shared_state::SharedShopState::AskBuyOrSell { shop_id };
                state.shop_generation += 1;
                self.frame_output
                    .lock()
                    .unwrap()
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenBuyOrSellWindow(shop_id));
                return;
            }
            NetworkEvent::BuyingCompleted { result } => {
                use ragnarok_packets::BuyShopItemsResult;
                match result {
                    BuyShopItemsResult::Success => {
                        let mut state = self.shared_state.write().unwrap();
                        state.shop = crate::shared_state::SharedShopState::Closed;
                        state.shop_generation += 1;
                        net.send(NetworkCommand::CloseShop);
                        let mut frame = self.frame_output.lock().unwrap();
                        frame
                            .interface_effects
                            .push(crate::shared_state::SimInterfaceEffect::CloseWindowClass(
                                crate::shared_state::SimWindowClass::Buy,
                            ));
                        frame
                            .interface_effects
                            .push(crate::shared_state::SimInterfaceEffect::CloseWindowClass(
                                crate::shared_state::SimWindowClass::BuyCart,
                            ));
                    }
                    BuyShopItemsResult::Error => {
                        self.frame_output
                            .lock()
                            .unwrap()
                            .interface_effects
                            .push(crate::shared_state::SimInterfaceEffect::ShowError(
                                "Failed to buy items".to_owned(),
                            ));
                    }
                }
                return;
            }
            NetworkEvent::SellItemList { items } => {
                let mut state = self.shared_state.write().unwrap();
                state.shop = crate::shared_state::SharedShopState::Selling { items };
                state.shop_generation += 1;
                let mut frame = self.frame_output.lock().unwrap();
                frame
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::CloseWindowClass(
                        crate::shared_state::SimWindowClass::Dialog,
                    ));
                frame
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenSellWindow);
                frame
                    .interface_effects
                    .push(crate::shared_state::SimInterfaceEffect::OpenSellCartWindow);
                return;
            }
            NetworkEvent::SellingCompleted { result } => {
                use ragnarok_packets::SellItemsResult;
                match result {
                    SellItemsResult::Success => {
                        let mut state = self.shared_state.write().unwrap();
                        state.shop = crate::shared_state::SharedShopState::Closed;
                        state.shop_generation += 1;
                        net.send(NetworkCommand::CloseShop);
                        let mut frame = self.frame_output.lock().unwrap();
                        frame
                            .interface_effects
                            .push(crate::shared_state::SimInterfaceEffect::CloseWindowClass(
                                crate::shared_state::SimWindowClass::Sell,
                            ));
                        frame
                            .interface_effects
                            .push(crate::shared_state::SimInterfaceEffect::CloseWindowClass(
                                crate::shared_state::SimWindowClass::SellCart,
                            ));
                    }
                    SellItemsResult::Error => {
                        self.frame_output
                            .lock()
                            .unwrap()
                            .interface_effects
                            .push(crate::shared_state::SimInterfaceEffect::ShowError(
                                "Failed to sell items".to_owned(),
                            ));
                    }
                }
                return;
            }
            NetworkEvent::SetHotkeyData { tab, rotate: _, hotkeys } => {
                // Only store tab 0 (current single hotbar).
                if tab.0 == 0 {
                    let mut state = self.shared_state.write().unwrap();
                    state.hotbar_slots = hotkeys;
                    state.hotbar_generation += 1;
                }
                return;
            }
            NetworkEvent::FriendRequest { requestee } => {
                self.frame_output.lock().unwrap().pending_friend_request = Some(requestee);
                return;
            }
            NetworkEvent::ItemObtained {
                item_id,
                quantity,
                is_identified,
            } => {
                sim_events.push(SimEvent::ItemObtained {
                    item_id,
                    quantity,
                    is_identified,
                });
                return;
            }
            NetworkEvent::HealEffect { entity_id, heal_amount } => {
                sim_events.push(SimEvent::HealEffect { entity_id, heal_amount });
                return;
            }
            NetworkEvent::VisualEffect { effect_path, entity_id } => {
                sim_events.push(SimEvent::VisualEffect { effect_path, entity_id });
                return;
            }
            NetworkEvent::AddQuestEffect { quest_effect } => {
                sim_events.push(SimEvent::AddQuestEffect { quest_effect });
                return;
            }
            NetworkEvent::RemoveQuestEffect { entity_id } => {
                sim_events.push(SimEvent::RemoveQuestEffect { entity_id });
                return;
            }
            NetworkEvent::AddSkillUnit {
                entity_id,
                unit_id,
                position,
            } => {
                sim_events.push(SimEvent::AddSkillUnit {
                    entity_id,
                    unit_id,
                    position,
                });
                return;
            }
            NetworkEvent::RemoveSkillUnit { entity_id } => {
                sim_events.push(SimEvent::RemoveSkillUnit { entity_id });
                return;
            }
            _ => {}
        }

        // Entity events that don't need collision data: process immediately.
        match event {
            NetworkEvent::RemoveEntity { entity_id, reason } => {
                let disappearance = if reason == ragnarok_packets::DisappearanceReason::Died {
                    crate::entity_state::DisappearanceState::Died
                } else {
                    crate::entity_state::DisappearanceState::Vanished
                };
                self.entities.retain(|e| e.entity_id != entity_id);
                sim_events.push(SimEvent::EntityDisappearing {
                    entity_id,
                    reason: disappearance,
                });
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
                if let Some(entity) = self.find_entity_mut(entity_id) {
                    entity.movement = None;
                    entity.idle = true;
                }
                return;
            }
            NetworkEvent::UpdateEntityDetails { entity_id, name } => {
                if let Some(entity) = self.find_entity_mut(entity_id) {
                    entity.details = Some(name);
                }
                return;
            }
            NetworkEvent::UpdateEntityHealth {
                entity_id,
                health_points,
                maximum_health_points,
            } => {
                if let Some(entity) = self.find_entity_mut(entity_id) {
                    entity.health_points = health_points as i64;
                    entity.maximum_health_points = maximum_health_points as i64;
                }
                return;
            }
            NetworkEvent::EntityPickUpItem { entity_id, item_entity_id } => {
                if let Some(item_pos) = self.ground_items.iter().find(|i| i.entity_id == item_entity_id).map(|i| i.position) {
                    sim_events.push(SimEvent::EntityPickingUpItem {
                        entity_id,
                        item_position: item_pos,
                    });
                }
                return;
            }
            NetworkEvent::AddGroundItem {
                entity_id,
                item_id,
                is_identified,
                quantity,
                position,
                x_offset,
                y_offset,
            } => {
                self.ground_items.push(crate::shared_state::SharedGroundItem {
                    entity_id,
                    item_id,
                    is_identified,
                    quantity,
                    position,
                    x_offset,
                    y_offset,
                });
                return;
            }
            NetworkEvent::RemoveGroundItem { entity_id } => {
                self.ground_items.retain(|i| i.entity_id != entity_id);
                if let Some(BufferedAction::PickUpItem { entity_id: id }) = &self.buffered_action {
                    if *id == entity_id {
                        self.buffered_action = None;
                    }
                }
                return;
            }
            NetworkEvent::DamageEffect {
                source_entity_id,
                destination_entity_id,
                damage_amount,
                attack_duration,
                is_critical,
            } => {
                if let Some(entity) = self.find_entity_mut(destination_entity_id) {
                    entity.movement = None;
                    entity.idle = true;
                }
                sim_events.push(SimEvent::DamageEffect {
                    source_entity_id,
                    destination_entity_id,
                    damage_amount,
                    attack_duration,
                    is_critical,
                });
                return;
            }
            NetworkEvent::ChangeJob { account_id, job_id } => {
                let entity_id = EntityId(account_id.0);
                if let Some(entity) = self.find_entity_mut(entity_id) {
                    entity.job_id = job_id;
                }
                sim_events.push(SimEvent::EntityJobChanged { entity_id, job_id });
                return;
            }
            NetworkEvent::ChangeHair { account_id, hair_id } => {
                let entity_id = EntityId(account_id.0);
                if let Some(entity) = self.find_entity_mut(entity_id) {
                    entity.head = hair_id as u16;
                }
                sim_events.push(SimEvent::EntityHairChanged {
                    entity_id,
                    hair_id: hair_id as u16,
                });
                return;
            }
            NetworkEvent::ResurrectPlayer { entity_id: _ } => {
                self.frame_output.lock().unwrap().player_resurrected = true;
                return;
            }
            _ => {}
        }

        // Player AddEntity can be handled without collision data — just update
        // tile position and fields. World position will be corrected when
        // SetCollisionData arrives.
        if let NetworkEvent::AddEntity { entity_data } = &event {
            if let Some(player) = self.player.as_mut() {
                if player.entity_id == entity_data.entity_id {
                    let tile_pos = entity_data.position.tile_position();
                    player.tile_position = tile_pos;
                    player.job_id = entity_data.job_id;
                    player.head = entity_data.head;
                    player.sex = entity_data.sex;
                    player.health_points = entity_data.health_points as i64;
                    player.maximum_health_points = entity_data.maximum_health_points as i64;
                    player.movement_speed = entity_data.movement_speed as usize;
                    if let Some(ref cd) = self.collision_data {
                        if let Some(pos) = cd.get_world_position(tile_pos) {
                            player.position = pos;
                        }
                        if let Some(dest) = &entity_data.destination {
                            player.move_from_to(
                                cd.as_ref(),
                                &mut self.path_finder,
                                tile_pos,
                                dest.tile_position(),
                                self.current_tick,
                            );
                        }
                    }
                    return;
                }
            }
        }

        // Entity events that need collision data for pathfinding/world position.
        // Defer if collision data is unavailable.
        if let Some(ref cd) = self.collision_data {
            match event {
                NetworkEvent::AddEntity { entity_data } => {
                    let tile_pos = entity_data.position.tile_position();

                    // Existing NPC/monster: update movement if re-announced.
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
                        // New NPC/monster entity.
                        let world_pos = cd.get_world_position(tile_pos).unwrap_or(Point3::new(0.0, 0.0, 0.0));
                        let mut new_entity = SimEntityState {
                            entity_id: entity_data.entity_id,
                            position: world_pos,
                            tile_position: tile_pos,
                            direction: Direction::South,
                            movement: None,
                            idle: true,
                            movement_interpolation: None,
                            movement_speed: entity_data.movement_speed as usize,
                            job_id: entity_data.job_id,
                            head: entity_data.head,
                            sex: entity_data.sex,
                            details: None,
                            health_points: entity_data.health_points as i64,
                            maximum_health_points: entity_data.maximum_health_points as i64,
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
                NetworkEvent::EntityMove {
                    entity_id,
                    origin,
                    destination,
                    starting_timestamp,
                } => {
                    // Check player first, then entities.
                    let entity = self
                        .player
                        .as_mut()
                        .filter(|p| p.entity_id == entity_id)
                        .or_else(|| self.entities.iter_mut().find(|e| e.entity_id == entity_id));
                    if let Some(entity) = entity {
                        entity.move_from_to(
                            cd.as_ref(),
                            &mut self.path_finder,
                            origin.tile_position(),
                            destination.tile_position(),
                            starting_timestamp,
                        );
                    }
                }
                NetworkEvent::PlayerMove {
                    origin,
                    destination,
                    starting_timestamp,
                } => {
                    if let Some(player) = self.player.as_mut() {
                        player.move_from_to(
                            cd.as_ref(),
                            &mut self.path_finder,
                            origin.tile_position(),
                            destination.tile_position(),
                            starting_timestamp,
                        );
                    }
                }
                NetworkEvent::AttackFailed {
                    target_entity_id,
                    target_position,
                    player_position,
                    attack_range,
                } => {
                    if let Some(path) =
                        self.path_finder
                            .find_walkable_path_in_range(cd.as_ref(), player_position, target_position, attack_range)
                    {
                        if let Some(nearest_tile) = path.last() {
                            net.send(NetworkCommand::PlayerMove(ragnarok_packets::WorldPosition {
                                x: nearest_tile.x,
                                y: nearest_tile.y,
                                direction: ragnarok_packets::Direction::North,
                            }));
                            self.buffered_action = Some(BufferedAction::AttackEntity {
                                entity_id: target_entity_id,
                            });
                        }
                    }
                }
                // All other events are consumed by the sim thread or handled
                // in the early-return sections above.
                _ => {}
            }
        } else {
            // No collision data yet. Entity events that need pathfinding or
            // world position conversion are dropped. The server shouldn't send
            // entity events before receiving the MapLoaded confirmation, so
            // this is a rare edge case. If entities do arrive early, they'll
            // be re-announced by the server after MapLoaded.
            match event {
                NetworkEvent::AddEntity { entity_data } => {
                    // Create entity with tile position but placeholder world position.
                    // Position will be corrected when collision data arrives.
                    let tile_pos = entity_data.position.tile_position();
                    if self.entities.iter().all(|e| e.entity_id != entity_data.entity_id) {
                        self.entities.push(SimEntityState {
                            entity_id: entity_data.entity_id,
                            position: Point3::new(0.0, 0.0, 0.0),
                            tile_position: tile_pos,
                            direction: Direction::South,
                            movement: None,
                            idle: true,
                            movement_interpolation: None,
                            movement_speed: entity_data.movement_speed as usize,
                            job_id: entity_data.job_id,
                            head: entity_data.head,
                            sex: entity_data.sex,
                            details: None,
                            health_points: entity_data.health_points as i64,
                            maximum_health_points: entity_data.maximum_health_points as i64,
                        });
                    }
                }
                // Movement and pathfinding events are dropped without collision
                // data — can't compute paths. Server will resend after MapLoaded.
                _ => {}
            }
        }
    }
}
