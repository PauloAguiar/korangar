use korangar_networking::MessageColor;
use ragnarok_packets::{AccountId, AttackRange, CharacterId, ClientTick, EntityId, EquipPosition, Friend, InventoryIndex, SkillId, SkillLevel, StatType};

use crate::state::{ChatMessage, GameplayState};
use crate::world::Entity;

/// Methods on GameplayState for handling pure gameplay state mutations.
/// These methods do NOT touch interface, audio, or networking -- they only
/// modify gameplay state. This makes them candidates for moving to the
/// simulation thread.
impl GameplayState {
    /// Set stat point costs for the player (from InitialStats event).
    pub fn set_stat_costs(
        &mut self,
        strength_cost: u8,
        agility_cost: u8,
        vitality_cost: u8,
        intelligence_cost: u8,
        dexterity_cost: u8,
        luck_cost: u8,
    ) {
        if let Some(Entity::Player(player)) = self.entities.first_mut() {
            player.strength_stat_points_cost = strength_cost;
            player.agility_stat_points_cost = agility_cost;
            player.vitality_stat_points_cost = vitality_cost;
            player.intelligence_stat_points_cost = intelligence_cost;
            player.dexterity_stat_points_cost = dexterity_cost;
            player.luck_stat_points_cost = luck_cost;
        }
    }

    /// Set an entity to idle animation (from PlayerStandUp event).
    pub fn set_entity_idle(&mut self, entity_id: EntityId, client_tick: ClientTick) {
        if let Some(entity) = self.entities.iter_mut().find(|e| e.get_entity_id() == entity_id) {
            entity.set_idle(client_tick);
        }
    }

    /// Update an entity's health points (from UpdateEntityHealth event).
    pub fn update_entity_health(&mut self, entity_id: EntityId, health_points: usize, maximum_health_points: usize) {
        let search = self
            .entities
            .iter_mut()
            .chain(self.dead_entities.iter_mut())
            .find(|entity| entity.get_entity_id() == entity_id);

        if let Some(entity) = search {
            entity.update_health(health_points, maximum_health_points);
        }
    }

    /// Update a player stat (from UpdateStat event).
    pub fn update_player_stat(&mut self, stat_type: StatType) {
        if let Some(Entity::Player(player)) = self.entities.first_mut() {
            player.update_stat(stat_type);
        }
    }

    /// Set entity details/name (from UpdateEntityDetails event).
    pub fn set_entity_details(&mut self, entity_id: EntityId, name: String) {
        let search = self
            .entities
            .iter_mut()
            .chain(self.dead_entities.iter_mut())
            .find(|entity| entity.get_entity_id() == entity_id);

        if let Some(entity) = search {
            entity.set_details(name);
        }
    }

    /// Process a character deletion confirmation.
    pub fn confirm_character_deleted(&mut self) {
        if let Some(character_id) = self.currently_deleting.take() {
            self.character_slots.remove_with_id(character_id);
        }
    }

    /// Cancel a pending character deletion.
    pub fn cancel_character_deletion(&mut self) {
        self.currently_deleting = None;
    }

    /// Process character slot switch confirmation.
    pub fn confirm_character_slot_switched(&mut self) {
        self.switch_request = None;
    }

    /// Set the friend list.
    pub fn set_friend_list(&mut self, friends: Vec<Friend>) {
        self.friend_list = friends;
    }

    /// Add a friend.
    pub fn add_friend(&mut self, friend: Friend) {
        self.friend_list.push(friend);
    }

    /// Remove a friend by account and character ID.
    pub fn remove_friend(&mut self, account_id: AccountId, character_id: CharacterId) {
        self.friend_list
            .retain(|friend| friend.account_id != account_id || friend.character_id != character_id);
    }

    /// Add a chat message.
    pub fn add_chat_message(&mut self, text: String, color: MessageColor) {
        self.chat_messages.push(ChatMessage::new(text, color));
    }

    /// Update a learned skill in the skill tree.
    pub fn update_skill(
        &mut self,
        skill_id: SkillId,
        skill_level: SkillLevel,
        spell_point_cost: u16,
        attack_range: AttackRange,
        upgradable: bool,
    ) {
        self.skill_tree
            .update_skill(skill_id, skill_level, spell_point_cost, attack_range, upgradable);
    }

    /// Remove an item from inventory.
    pub fn remove_inventory_item(&mut self, index: InventoryIndex, amount: u16) {
        self.inventory.remove_item(index, amount);
    }

    /// Update equipped position of an inventory item.
    pub fn update_equipped_position(&mut self, index: InventoryIndex, equipped_position: EquipPosition) {
        self.inventory.update_equipped_position(index, equipped_position);
    }

    /// Set a buffered attack action.
    pub fn buffer_attack(&mut self, entity_id: EntityId) {
        self.buffered_action = Some(super::BufferedAction::AttackEntity { entity_id });
    }

    /// Set a buffered pickup action.
    pub fn buffer_pickup(&mut self, entity_id: EntityId) {
        self.buffered_action = Some(super::BufferedAction::PickUpItem { entity_id });
    }

    /// Clear all gameplay state on disconnect (map server disconnect).
    pub fn clear_on_disconnect(&mut self) {
        self.entities.clear();
        self.dead_entities.clear();
        self.ground_items.clear();
        self.buffered_action = None;
    }

    /// Clear non-player state for map change. Keeps the player entity
    /// but removes everything else.
    pub fn clear_for_map_change(&mut self) {
        self.entities.truncate(1);
        self.dead_entities.clear();
        self.ground_items.clear();
        self.buffered_action = None;
    }

    /// Handle player move command -- clear buffered action.
    pub fn clear_buffered_action(&mut self) {
        self.buffered_action = None;
    }

    /// Check if the player has stopped moving and take the buffered action
    /// if any. Returns the action that should be executed (caller handles
    /// networking).
    pub fn take_buffered_action_if_stopped(&mut self) -> Option<super::BufferedAction> {
        let player_stopped = self.entities.first().is_some_and(|e| e.stopped_moving());

        if player_stopped {
            self.buffered_action.take()
        } else {
            None
        }
    }

    /// Check if a ground item with the given entity ID exists.
    pub fn has_ground_item(&self, entity_id: EntityId) -> bool {
        self.ground_items.iter().any(|item| item.get_entity_id() == entity_id)
    }

    /// Start deleting a character (tracks which one is being deleted).
    pub fn start_character_deletion(&mut self, character_id: ragnarok_packets::CharacterId) {
        if self.currently_deleting.is_none() {
            self.currently_deleting = Some(character_id);
        }
    }

    /// Check if a character deletion is already in progress.
    pub fn is_deletion_in_progress(&self) -> bool {
        self.currently_deleting.is_some()
    }

    /// Clear shop carts on shop close.
    pub fn clear_shop_carts(&mut self) {
        self.buy_cart.clear();
        self.sell_cart.clear();
    }

    /// Clear buy cart after successful purchase.
    pub fn clear_buy_cart(&mut self) {
        self.buy_cart.clear();
    }

    /// Clear sell cart after successful sale.
    pub fn clear_sell_cart(&mut self) {
        self.sell_cart.clear();
    }

    /// Add a character to character slots.
    pub fn add_character(&mut self, character_information: ragnarok_packets::CharacterInformation) {
        self.character_slots.add_character(character_information);
    }

    /// Set characters from server response.
    pub fn set_characters(&mut self, characters: Vec<ragnarok_packets::CharacterInformation>) {
        self.character_slots.set_characters(characters);
    }

    /// Set character servers list.
    pub fn set_character_servers(&mut self, servers: Vec<ragnarok_packets::CharacterServerInformation>) {
        self.character_servers = servers;
    }

    /// Add an entity to the entity list.
    pub fn add_entity(&mut self, entity: Entity) {
        self.entities.push(entity);
    }

    /// Find a mutable entity by ID.
    pub fn find_entity_mut(&mut self, entity_id: EntityId) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.get_entity_id() == entity_id)
    }

    /// Find a mutable entity in both living and dead lists.
    pub fn find_entity_any_mut(&mut self, entity_id: EntityId) -> Option<&mut Entity> {
        self.entities
            .iter_mut()
            .chain(self.dead_entities.iter_mut())
            .find(|e| e.get_entity_id() == entity_id)
    }

    /// Move an entity from living to dead list.
    pub fn move_entity_to_dead(&mut self, entity_id: EntityId) -> Option<Entity> {
        if let Some(index) = self.entities.iter().position(|e| e.get_entity_id() == entity_id) {
            let entity = self.entities.remove(index);
            self.dead_entities.push(entity.clone());
            Some(entity)
        } else {
            None
        }
    }

    /// Remove all entities except the player (index 0). Used on map change.
    pub fn clear_non_player_entities(&mut self) {
        self.entities.truncate(1);
    }

    /// Add a dead entity.
    pub fn add_dead_entity(&mut self, entity: Entity) {
        self.dead_entities.push(entity);
    }

    /// Replace or add an entity. Inherits fade state if the entity already
    /// existed. Returns true if entity was replaced (already existed).
    pub fn replace_or_add_entity(&mut self, mut entity: Entity, client_tick: ClientTick) -> bool {
        let entity_id = entity.get_entity_id();

        // Inherit fade state from existing entity.
        if let Some(existing) = self.entities.iter().find(|e| e.get_entity_id() == entity_id) {
            entity.inherit_fade_state(existing, client_tick);
        }

        // Remove any existing entity with the same ID.
        let was_existing = self.entities.iter().any(|e| e.get_entity_id() == entity_id);
        self.entities.retain(|e| e.get_entity_id() != entity_id);

        self.entities.push(entity);
        was_existing
    }

    /// Handle entity death. Returns Some(entity_id) if the player entity died
    /// (so the interface can show the respawn window).
    pub fn handle_entity_death(&mut self, entity_id: EntityId, client_tick: ClientTick) -> Option<EntityId> {
        let entity = self.entities.iter_mut().find(|e| e.get_entity_id() == entity_id)?;
        let entity_type = entity.get_entity_type();

        if entity_type == crate::world::EntityType::Monster {
            let mut dead = entity.clone();
            dead.set_dead(client_tick);
            dead.stop_movement();

            self.entities.retain(|e| e.get_entity_id() != entity_id);
            self.dead_entities.push(dead);
            None
        } else if entity_type == crate::world::EntityType::Player {
            entity.set_dead(client_tick);

            // Check if this is the player's own entity.
            let is_own_player = self.entities.first().map(|e| e.get_entity_id()) == Some(entity_id);
            is_own_player.then_some(entity_id)
        } else {
            None
        }
    }

    /// Handle entity disappearance (non-death). Start fading out.
    pub fn handle_entity_disappear(&mut self, entity_id: EntityId, reason: ragnarok_packets::DisappearanceReason, client_tick: ClientTick) {
        if let Some(entity) = self.entities.iter_mut().find(|e| e.get_entity_id() == entity_id) {
            entity.fade_out(reason, client_tick);
        }
    }

    /// Start fading out a ground item and clear buffered pickup if it was for this item.
    pub fn remove_ground_item(&mut self, entity_id: EntityId, client_tick: ClientTick) {
        if let Some(item) = self.ground_items.iter_mut().find(|i| i.get_entity_id() == entity_id) {
            item.fade_out(client_tick);
        }

        if self.buffered_action.as_ref().is_some_and(|a| a.is_pick_up_item(entity_id)) {
            self.buffered_action = None;
        }
    }

    /// Handle an entity picking up an item. Rotates the entity toward the
    /// item and plays the pickup animation (for players/hidden entities).
    pub fn entity_pick_up_item(&mut self, entity_id: EntityId, item_entity_id: EntityId, client_tick: ClientTick) {
        let item_position = self
            .ground_items
            .iter()
            .find(|i| i.get_entity_id() == item_entity_id)
            .map(|i| i.get_tile_position());

        if let Some(entity) = self.entities.iter_mut().find(|e| e.get_entity_id() == entity_id) {
            if let Some(item_position) = item_position {
                entity.rotate_towards(item_position);
            }

            if matches!(entity.get_entity_type(), crate::world::EntityType::Player | crate::world::EntityType::Hidden) {
                entity.set_pickup(client_tick);
            }
        }
    }

    /// Update ground items and remove faded entities/items each tick.
    pub fn cleanup_faded(&mut self, client_tick: ClientTick) {
        // Update ground item animations.
        self.ground_items.iter_mut().for_each(|item| item.update(client_tick));

        // Remove entities that have finished fading out.
        self.entities.retain(|entity| !entity.should_be_removed(client_tick));
        self.dead_entities.retain(|entity| !entity.should_be_removed(client_tick));
        self.ground_items.retain(|item| !item.should_be_removed(client_tick));
    }

    /// Process dead entity fade-out. Call after entity updates.
    pub fn process_dead_entity_fades(&mut self, client_tick: ClientTick) {
        for entity in &mut self.dead_entities {
            if entity.is_death_animation_over() && !entity.is_fading() {
                entity.fade_out(ragnarok_packets::DisappearanceReason::Died, client_tick);
            }
        }
    }

    /// Get the world position of an entity by ID. Falls back to the player
    /// entity if the given entity is not found.
    pub fn get_entity_position(&self, entity_id: EntityId) -> Option<cgmath::Point3<f32>> {
        self.entities
            .iter()
            .find(|e| e.get_entity_id() == entity_id)
            .or_else(|| self.entities.first())
            .map(|e| e.get_position())
    }

    /// Handle damage effect gameplay logic: auto-attack continuation,
    /// source entity rotation + attack animation.
    /// Returns the target entity's position for particle spawning by the interface.
    pub fn handle_damage_effect(
        &mut self,
        source_entity_id: EntityId,
        destination_entity_id: EntityId,
        attack_duration: u32,
        is_critical: bool,
        is_own_player: bool,
        auto_attack: bool,
        client_tick: ClientTick,
    ) -> Option<cgmath::Point3<f32>> {
        // Auto attack logic: if we're the source and have a buffered attack, repeat it.
        if is_own_player {
            if let Some(super::BufferedAction::AttackEntity { entity_id: _ }) = self.buffered_action {
                // Return the entity_id so the caller can send the attack packet.
                // We handle the buffered action state here.
                if !auto_attack {
                    self.buffered_action = None;
                }
                // Note: the caller needs to send the attack packet for entity_id.
                // We can't do it here because we don't have networking_system.
            }
        }

        let target_position = self
            .entities
            .iter()
            .find(|e| e.get_entity_id() == destination_entity_id)
            .map(|e| e.get_tile_position());

        // Rotate source entity toward target and set attack animation.
        if let Some(entity) = self.entities.iter_mut().find(|e| e.get_entity_id() == source_entity_id) {
            if let Some(target_pos) = target_position {
                entity.rotate_towards(target_pos);
            }
            entity.set_attack(attack_duration, is_critical, client_tick);
        }

        // Return the target entity's world position for particle spawning.
        self.entities
            .iter()
            .find(|e| e.get_entity_id() == destination_entity_id)
            .map(|e| e.get_position())
    }
}
