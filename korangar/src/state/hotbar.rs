use korangar_interface::element::StateElement;
use korangar_simulation::{HotbarSlot, HotbarTab, HotkeyData, HotkeyType, ItemId};
use rust_state::RustState;

use crate::state::skills::LearnableSkill;

#[derive(Clone, RustState, StateElement)]
pub enum HotbarSlotContent {
    Skill(LearnableSkill),
    Item {
        item_id: ItemId,
        name: String,
    },
}

impl HotbarSlotContent {
    fn to_hotkey_data(&self) -> HotkeyData {
        match self {
            HotbarSlotContent::Skill(skill) => HotkeyData {
                hotkey_type: HotkeyType::Skill,
                item_or_skill_id: skill.skill_id.0 as u32,
                quantity_or_skill_level: skill.maximum_level.0,
            },
            HotbarSlotContent::Item { item_id, .. } => HotkeyData {
                hotkey_type: HotkeyType::Item,
                item_or_skill_id: item_id.0,
                quantity_or_skill_level: 0,
            },
        }
    }
}

#[derive(Default, RustState, StateElement)]
pub struct Hotbar {
    slots: [Option<HotbarSlotContent>; 10],
}

impl Hotbar {
    /// Set a skill slot without notifying the map server.
    pub fn set_skill_slot(&mut self, slot: HotbarSlot, skill: LearnableSkill) {
        self.slots[slot.0 as usize] = Some(HotbarSlotContent::Skill(skill));
    }

    /// Set an item slot without notifying the map server.
    pub fn set_item_slot(&mut self, slot: HotbarSlot, item_id: ItemId, name: String) {
        self.slots[slot.0 as usize] = Some(HotbarSlotContent::Item { item_id, name });
    }

    /// Update the slot and notify the map server.
    pub fn update_slot(&mut self, send_hotkey: &impl Fn(HotbarTab, HotbarSlot, HotkeyData), slot: HotbarSlot, skill: LearnableSkill) {
        let content = HotbarSlotContent::Skill(skill);
        send_hotkey(HotbarTab(0), slot, content.to_hotkey_data());
        self.slots[slot.0 as usize] = Some(content);
    }

    /// Swap two slots in the hotbar and notify the map server.
    pub fn swap_slot(
        &mut self,
        send_hotkey: &impl Fn(HotbarTab, HotbarSlot, HotkeyData),
        source_slot: HotbarSlot,
        destination_slot: HotbarSlot,
    ) {
        if source_slot != destination_slot {
            let first = self.slots[source_slot.0 as usize].take();
            let second = self.slots[destination_slot.0 as usize].take();

            let first_data = first
                .as_ref()
                .map(|content| content.to_hotkey_data())
                .unwrap_or(HotkeyData::UNBOUND);

            let second_data = second
                .as_ref()
                .map(|content| content.to_hotkey_data())
                .unwrap_or(HotkeyData::UNBOUND);

            send_hotkey(HotbarTab(0), destination_slot, first_data);
            send_hotkey(HotbarTab(0), source_slot, second_data);

            self.slots[source_slot.0 as usize] = second;
            self.slots[destination_slot.0 as usize] = first;
        }
    }

    /// Clear the slot without notifying the map server.
    pub fn unset_slot(&mut self, slot: HotbarSlot) {
        self.slots[slot.0 as usize] = None;
    }

    /// Clear the slot and notify the map server.
    pub fn clear_slot(&mut self, send_hotkey: &impl Fn(HotbarTab, HotbarSlot, HotkeyData), slot: HotbarSlot) {
        send_hotkey(HotbarTab(0), slot, HotkeyData::UNBOUND);
        self.slots[slot.0 as usize] = None;
    }

    pub fn get_slot(&self, slot: HotbarSlot) -> &Option<HotbarSlotContent> {
        &self.slots[slot.0 as usize]
    }

    pub fn slots_mut(&mut self) -> &mut [Option<HotbarSlotContent>; 10] {
        &mut self.slots
    }
}
