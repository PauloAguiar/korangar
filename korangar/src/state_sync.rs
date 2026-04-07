use super::*;

/// Snapshot of data read from SharedGameState during the lock window.
/// Passed to sub-methods to avoid a huge number of individual parameters.
pub(crate) struct SharedStateSnapshot {
    pub(crate) ready: bool,
    pub(crate) entity_states: Option<Vec<korangar_simulation::SimEntityState>>,
    pub(crate) entity_states_generation: u64,
    pub(crate) buffered_target: Option<korangar_simulation::EntityId>,
    pub(crate) sim_events: Vec<korangar_simulation::SimEvent>,
    pub(crate) return_to_lobby: bool,
    pub(crate) stat_costs: Option<Option<korangar_simulation::StatCosts>>,
    pub(crate) stat_costs_generation: u64,
    pub(crate) player_stats: Option<Vec<korangar_simulation::StatType>>,
    pub(crate) player_stats_generation: u64,
    pub(crate) skill_tree: Option<Vec<korangar_simulation::SkillInformation>>,
    pub(crate) skill_tree_generation: u64,
    pub(crate) friend_list: Option<Vec<korangar_simulation::Friend>>,
    pub(crate) friend_list_generation: u64,
    pub(crate) chat_count: usize,
    pub(crate) new_chat_messages: Vec<korangar_simulation::shared_state::ChatMessage>,
    pub(crate) inventory: Option<Vec<korangar_simulation::InventoryItem<korangar_simulation::NoMetadata>>>,
    pub(crate) inventory_generation: u64,
    pub(crate) hotbar: Option<Vec<korangar_simulation::HotkeyState>>,
    pub(crate) hotbar_generation: u64,
    pub(crate) hotbar_tab1: Option<Vec<korangar_simulation::HotkeyState>>,
    pub(crate) hotbar_tab1_generation: u64,
    pub(crate) dialog: Option<korangar_simulation::SharedDialogState>,
    pub(crate) dialog_generation: u64,
    pub(crate) shop: Option<korangar_simulation::SharedShopState>,
    pub(crate) shop_generation: u64,
    pub(crate) ground_items: Option<Vec<korangar_simulation::SharedGroundItem>>,
    pub(crate) ground_items_generation: u64,
    pub(crate) client_tick_sync: Option<(ClientTick, std::time::Instant)>,
    pub(crate) pending_map_change: Option<korangar_simulation::PendingMapChange>,
    pub(crate) status_effects: Vec<korangar_simulation::shared_state::SharedStatusEffect>,
    #[cfg(feature = "debug")]
    pub(crate) sim_performance: korangar_simulation::SimPerformanceMetrics,
}

/// Tracks the last-seen generation counters for shared state polling.
/// Reset on map transitions to force re-application of all state.
pub(crate) struct SharedStateGenerations {
    pub(crate) entity_states: u64,
    pub(crate) stat_costs: u64,
    pub(crate) player_stats: u64,
    pub(crate) skill_tree: u64,
    pub(crate) friend_list: u64,
    pub(crate) inventory: u64,
    pub(crate) hotbar: u64,
    pub(crate) hotbar_tab1: u64,
    pub(crate) dialog: u64,
    pub(crate) shop: u64,
    pub(crate) ground_items: u64,
    pub(crate) lobby: u64,
    pub(crate) chat_count: usize,
}

impl SharedStateGenerations {
    pub(crate) fn new() -> Self {
        Self {
            entity_states: 0,
            stat_costs: 0,
            player_stats: 0,
            skill_tree: 0,
            friend_list: 0,
            inventory: 0,
            hotbar: 0,
            hotbar_tab1: 0,
            dialog: 0,
            shop: 0,
            ground_items: 0,
            lobby: 0,
            chat_count: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new();
    }
}

impl Client {
    /// Read all fields from SharedGameState (read lock) and SimFrameOutput
    /// (mutex drain), then release both.
    pub(crate) fn consume_shared_state(&mut self) -> SharedStateSnapshot {
        // Read persistent state under a read lock (no write needed).
        let sim_state = self.sim_thread.lock_game_state();
        let ready = sim_state.ready;
        let entity_states_generation = sim_state.entity_states.generation();
        let entity_states = if entity_states_generation != self.generations.entity_states {
            Some(sim_state.entity_states.read().clone())
        } else {
            None
        };
        let buffered_target = sim_state.buffered_target;
        let stat_costs_generation = sim_state.stat_costs.generation();
        let stat_costs = if stat_costs_generation != self.generations.stat_costs {
            Some(sim_state.stat_costs.read().clone())
        } else {
            None
        };
        let player_stats_generation = sim_state.player_stats.generation();
        let player_stats = if player_stats_generation != self.generations.player_stats {
            Some(sim_state.player_stats.read().clone())
        } else {
            None
        };
        let skill_tree_generation = sim_state.skill_tree.generation();
        let skill_tree = if skill_tree_generation != self.generations.skill_tree {
            Some(sim_state.skill_tree.read().clone())
        } else {
            None
        };
        let friend_list_generation = sim_state.friend_list.generation();
        let friend_list = if friend_list_generation != self.generations.friend_list {
            Some(sim_state.friend_list.read().clone())
        } else {
            None
        };
        let chat_count = sim_state.chat_messages.len();
        let new_chat_messages: Vec<_> = if chat_count > self.generations.chat_count {
            sim_state.chat_messages[self.generations.chat_count..].to_vec()
        } else {
            Vec::new()
        };
        let inventory_generation = sim_state.inventory.generation();
        let inventory = if inventory_generation != self.generations.inventory {
            Some(sim_state.inventory.read().clone())
        } else {
            None
        };
        let hotbar_generation = sim_state.hotbar_slots.generation();
        let hotbar = if hotbar_generation != self.generations.hotbar {
            Some(sim_state.hotbar_slots.read().clone())
        } else {
            None
        };
        let hotbar_tab1_generation = sim_state.hotbar_slots_tab1.generation();
        let hotbar_tab1 = if hotbar_tab1_generation != self.generations.hotbar_tab1 {
            Some(sim_state.hotbar_slots_tab1.read().clone())
        } else {
            None
        };
        let dialog_generation = sim_state.dialog.generation();
        let dialog = if dialog_generation != self.generations.dialog {
            Some(sim_state.dialog.read().clone())
        } else {
            None
        };
        let shop_generation = sim_state.shop.generation();
        let shop = if shop_generation != self.generations.shop {
            Some(sim_state.shop.read().clone())
        } else {
            None
        };
        let ground_items_generation = sim_state.ground_items.generation();
        let ground_items = if ground_items_generation != self.generations.ground_items {
            Some(sim_state.ground_items.read().clone())
        } else {
            None
        };
        let status_effects = sim_state.status_effects.read().clone();
        #[cfg(feature = "debug")]
        let sim_performance = sim_state.sim_performance.clone();
        drop(sim_state);

        // Drain one-shot frame output from the separate Mutex.
        let frame = self.sim_thread.take_frame_output();

        SharedStateSnapshot {
            ready,
            entity_states,
            entity_states_generation,
            buffered_target,
            sim_events: frame.sim_events,
            return_to_lobby: frame.return_to_lobby,
            stat_costs,
            stat_costs_generation,
            player_stats,
            player_stats_generation,
            skill_tree,
            skill_tree_generation,
            friend_list,
            friend_list_generation,
            chat_count,
            new_chat_messages,
            inventory,
            inventory_generation,
            hotbar,
            hotbar_generation,
            hotbar_tab1,
            hotbar_tab1_generation,
            dialog,
            dialog_generation,
            shop,
            shop_generation,
            ground_items,
            ground_items_generation,
            status_effects,
            client_tick_sync: frame.client_tick_sync,
            pending_map_change: frame.pending_map_change,
            #[cfg(feature = "debug")]
            sim_performance,
        }
    }

    /// Process sim events and apply persistent state changes from the shared
    /// game state snapshot.
    pub(crate) fn apply_persistent_state(&mut self, snapshot: SharedStateSnapshot, client_tick: ClientTick) {
        for effect in snapshot.sim_events {
            self.process_sim_event(effect, client_tick);
        }

        // Client tick sync -- apply from shared state.
        if let Some((tick, received_at)) = snapshot.client_tick_sync {
            self.game_timer.set_client_tick(tick, received_at);
        }

        // Apply persistent state from SharedGameState. Only apply when changed.
        {
            let client = self.client_state.follow_mut(client_state());

            // Stat costs (InitialStats) -- only apply when generation changed.
            if let Some(stat_costs_opt) = snapshot.stat_costs {
                if let Some(costs) = &stat_costs_opt {
                    client.set_stat_costs(
                        costs.strength,
                        costs.agility,
                        costs.vitality,
                        costs.intelligence,
                        costs.dexterity,
                        costs.luck,
                    );
                }
                self.generations.stat_costs = snapshot.stat_costs_generation;
            }

            // Player stat updates -- only re-apply when generation changed.
            if let Some(stats) = snapshot.player_stats {
                for stat_type in &stats {
                    client.update_player_stat(stat_type.clone());
                    #[cfg(feature = "debug")]
                    Self::update_combat_stat(&mut self.cached_combat_stats, stat_type);
                }
                self.generations.player_stats = snapshot.player_stats_generation;
            }

            // Skill tree -- only re-apply when generation changed.
            // The sim thread applies UpdateSkill/RemoveSkill directly to
            // skill_tree, so it always reflects current state.
            if let Some(skills) = snapshot.skill_tree {
                client.skill_tree.set_skills(skills.into_iter().map(LearnedSkill::new).collect());
                self.generations.skill_tree = snapshot.skill_tree_generation;
            }

            // Friend list -- only re-apply when generation changed.
            if let Some(friends) = snapshot.friend_list {
                client.set_friend_list(friends);
                self.generations.friend_list = snapshot.friend_list_generation;
            }
        }

        // Chat messages -- only process new ones since last frame.
        if !snapshot.new_chat_messages.is_empty() {
            let chat = self.client_state.follow_mut(client_state().chat_messages());
            for msg in snapshot.new_chat_messages {
                chat.push(crate::state::ChatMessage::new(msg.text, msg.color));
            }
            self.generations.chat_count = snapshot.chat_count;
        }

        // Inventory -- reload from shared state when generation changes.
        if let Some(items) = snapshot.inventory {
            self.client_state
                .follow_mut(client_state())
                .inventory
                .fill(&self.async_loader, items);
            self.generations.inventory = snapshot.inventory_generation;
        }

        // Hotbar -- rebuild from shared state when generation changes.
        if let Some(hotkeys) = snapshot.hotbar {
            // Update raw_hotkeys for debug overlay (tab 0 only currently).
            #[cfg(feature = "debug")]
            {
                self.raw_hotkeys = hotkeys
                    .iter()
                    .enumerate()
                    .map(|(i, state)| (i as u16, 0u16, state.clone()))
                    .collect();
            }

            if let Some(job_id) = self.client_state.try_follow(this_entity()).map(Entity::get_job_id) {
                // First 10 slots go into the RustState-tracked Hotbar.
                for (index, hotkey) in hotkeys.iter().take(10).enumerate() {
                    match hotkey {
                        HotkeyState::Bound(hotkey) => match hotkey.hotkey_type {
                            HotkeyType::Skill => {
                                let skill_id = SkillId(hotkey.item_or_skill_id as u16);

                                if let Some(skill) = self.async_loader.request_learnable_skill_load(job_id, skill_id, client_tick) {
                                    let selected_level = korangar_simulation::SkillLevel(hotkey.quantity_or_skill_level);
                                    self.client_state
                                        .follow_mut(client_state())
                                        .hotbar
                                        .set_skill_slot(HotbarSlot(index as u16), skill, selected_level);
                                }
                            }
                            HotkeyType::Item => {
                                let item_id = ItemId(hotkey.item_or_skill_id);
                                let name = self
                                    .library
                                    .get::<ItemName>(ItemNameKey {
                                        item_id,
                                        is_identified: true,
                                    })
                                    .to_string();
                                self.client_state
                                    .follow_mut(client_state())
                                    .hotbar
                                    .set_item_slot(HotbarSlot(index as u16), item_id, name);
                            }
                        },
                        HotkeyState::Unbound => self
                            .client_state
                            .follow_mut(client_state())
                            .hotbar
                            .unset_slot(HotbarSlot(index as u16)),
                    }
                }

                // Extended slots (10..37) go into the separate Vec for the egui game UI.
                Self::resolve_hotkey_slots(
                    &self.async_loader, &self.library, job_id, client_tick,
                    hotkeys.iter().skip(10), &mut self.extended_hotbar_tab0,
                );
            }
            self.generations.hotbar = snapshot.hotbar_generation;
        }

        // Hotbar tab 1 -- populate extended slots for egui game UI.
        if let Some(hotkeys) = snapshot.hotbar_tab1 {
            if let Some(job_id) = self.client_state.try_follow(this_entity()).map(Entity::get_job_id) {
                Self::resolve_hotkey_slots(
                    &self.async_loader, &self.library, job_id, client_tick,
                    hotkeys.iter(), &mut self.extended_hotbar_tab1,
                );
            }
            self.generations.hotbar_tab1 = snapshot.hotbar_tab1_generation;
        }

        // Dialog -- apply from shared state when generation changes.
        if let Some(dialog) = snapshot.dialog {
            if let Some(npc_id) = dialog.npc_id {
                let dw = self.client_state.follow_mut(client_state().dialog_window());
                dw.initialize(npc_id);
                // Replace all text in the dialog window.
                // The shared dialog state accumulates text blocks.
                for text in dialog.text {
                    dw.add_text(text);
                }
                if dialog.has_next_button {
                    dw.add_next_button();
                }
                if dialog.has_close_button {
                    dw.add_close_button();
                }
                if !dialog.choices.is_empty() {
                    dw.add_choice_buttons(dialog.choices);
                }
                // OpenDialogWindow is emitted by sim thread via
                // SimEvent.
            }
            self.generations.dialog = snapshot.dialog_generation;
        }

        // Shop -- apply from shared state when generation changes.
        // Shop -- only load metadata for display. Window effects and CloseShop
        // are handled by the sim thread via SimEvent.
        if let Some(shop) = snapshot.shop {
            use korangar_simulation::shared_state::SharedShopState;
            match shop {
                SharedShopState::Buying { items } => {
                    self.client_state.follow_mut(client_state().dialog_window()).end();
                    self.client_state.follow_mut(client_state()).shop_items = items
                        .into_iter()
                        .map(|item| self.async_loader.request_shop_item_metadata_load(item))
                        .collect();
                }
                SharedShopState::Selling { items } => {
                    self.client_state.follow_mut(client_state().dialog_window()).end();
                    let inventory_items = self.client_state.follow(client_state().inventory().items());
                    let sell_items = items
                        .into_iter()
                        .map(|item| {
                            let inventory_item = inventory_items
                                .iter()
                                .find(|inventory_item| inventory_item.index == item.inventory_index)
                                .expect("item not in inventory");

                            let name = inventory_item.metadata.name.clone();
                            let texture = inventory_item.metadata.texture.clone();
                            let quantity = match &inventory_item.details {
                                korangar_simulation::InventoryItemDetails::Regular { amount, .. } => *amount,
                                korangar_simulation::InventoryItemDetails::Equippable { .. } => 1,
                            };

                            SellItem {
                                metadata: (ResourceMetadata { name, texture }, quantity),
                                inventory_index: item.inventory_index,
                                price: item.price,
                                overcharge_price: item.overcharge_price,
                            }
                        })
                        .collect();
                    self.client_state.follow_mut(client_state()).sell_items = sell_items;
                }
                SharedShopState::Closed => {
                    self.client_state.follow_mut(client_state()).clear_buy_cart();
                    self.client_state.follow_mut(client_state()).clear_sell_cart();
                }
                _ => {}
            }
            self.generations.shop = snapshot.shop_generation;
        }

        // Ground items -- reactive sync from shared state.
        if let Some(shared_ground_items) = snapshot.ground_items {
            let client = self.client_state.follow_mut(client_state());

            // Remove rendering items that no longer exist in shared state.
            let shared_ids: std::collections::HashSet<_> = shared_ground_items.iter().map(|i| i.entity_id).collect();
            for item in client.ground_items.iter_mut() {
                if !shared_ids.contains(&item.get_entity_id()) {
                    item.fade_out(client_tick);
                }
            }

            // Add new items that don't have rendering objects yet.
            let existing_ids: std::collections::HashSet<_> = client.ground_items.iter().map(|i| i.get_entity_id()).collect();
            for shared_item in &shared_ground_items {
                if !existing_ids.contains(&shared_item.entity_id) {
                    if let Some(collision) = self.map_collision_data.as_ref() {
                        if let Some(mut ground_item) = GroundItem::new(
                            |pos| collision.get_world_position(pos),
                            shared_item.item_id,
                            shared_item.entity_id,
                            shared_item.is_identified,
                            shared_item.quantity,
                            shared_item.position,
                            shared_item.x_offset,
                            shared_item.y_offset,
                            client_tick,
                        ) {
                            let entity_part_files = ground_item.get_entity_part_files(&self.library);
                            if let Some(animation_data) =
                                self.async_loader
                                    .request_animation_data_load(shared_item.entity_id, EntityType::Npc, entity_part_files)
                            {
                                ground_item.set_animation_data(animation_data);
                            }
                            client.ground_items.push(ground_item);
                        }
                    }
                }
            }

            self.generations.ground_items = snapshot.ground_items_generation;
        }

        // Map change -- from shared state.
        if let Some(map_change) = snapshot.pending_map_change {
            // Sim thread already cleared its entities when it saw this event.
            self.map = None;
            self.map_collision_data = None;

            self.particle_holder.clear();
            self.effect_holder.clear();
            self.point_light_manager.clear();
            self.audio_engine.clear_ambient_sound();

            // Only the player must stay alive between map changes.
            self.client_state.follow_mut(client_state()).clear_for_map_change();

            // Close any remaining dialogs.
            self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Dialog));

            self.async_loader.request_map_load(map_change.map_name, Some(map_change.position));
        }

        if snapshot.return_to_lobby {
            self.handle_return_to_lobby(client_tick);
        }
    }

    /// Resolve an iterator of `HotkeyState` into a Vec of `Option<HotbarSlotContent>`.
    fn resolve_hotkey_slots<'a>(
        async_loader: &crate::loaders::AsyncLoader,
        library: &crate::world::Library,
        job_id: korangar_simulation::JobId,
        client_tick: ClientTick,
        hotkeys: impl Iterator<Item = &'a korangar_simulation::HotkeyState>,
        target: &mut Vec<Option<crate::state::hotbar::HotbarSlotContent>>,
    ) {
        use korangar_simulation::{HotkeyState, HotkeyType, ItemId, SkillId};
        use crate::world::{ItemName, ItemNameKey};

        for (i, hotkey) in hotkeys.enumerate() {
            let content = match hotkey {
                HotkeyState::Bound(hk) => match hk.hotkey_type {
                    HotkeyType::Skill => {
                        let skill_id = SkillId(hk.item_or_skill_id as u16);
                        async_loader
                            .request_learnable_skill_load(job_id, skill_id, client_tick)
                            .map(|skill| {
                                let selected_level = korangar_simulation::SkillLevel(hk.quantity_or_skill_level);
                                crate::state::hotbar::HotbarSlotContent::Skill { skill, selected_level }
                            })
                    }
                    HotkeyType::Item => {
                        let item_id = ItemId(hk.item_or_skill_id);
                        let name = library
                            .get::<ItemName>(ItemNameKey {
                                item_id,
                                is_identified: true,
                            })
                            .to_string();
                        Some(crate::state::hotbar::HotbarSlotContent::Item { item_id, name })
                    }
                },
                HotkeyState::Unbound => None,
            };
            if i < target.len() {
                target[i] = content;
            }
        }
    }
}
