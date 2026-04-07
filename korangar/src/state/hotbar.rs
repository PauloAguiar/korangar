use korangar_interface::element::StateElement;
use korangar_simulation::{HotbarSlot, HotkeyData, HotkeyType, ItemId, SkillLevel};
use rust_state::RustState;

use crate::state::skills::LearnableSkill;

/// Number of slots displayed per hotbar row in the UI.
pub const SLOTS_PER_ROW: usize = 10;

#[derive(Clone, RustState, StateElement)]
pub enum HotbarSlotContent {
    Skill {
        skill: LearnableSkill,
        selected_level: SkillLevel,
    },
    Item { item_id: ItemId, name: String },
}

impl HotbarSlotContent {
    pub fn to_hotkey_data(&self) -> HotkeyData {
        match self {
            HotbarSlotContent::Skill { skill, selected_level } => HotkeyData {
                hotkey_type: HotkeyType::Skill,
                item_or_skill_id: skill.skill_id.0 as u32,
                quantity_or_skill_level: selected_level.0,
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
    pub fn set_skill_slot(&mut self, slot: HotbarSlot, skill: LearnableSkill, selected_level: SkillLevel) {
        self.slots[slot.0 as usize] = Some(HotbarSlotContent::Skill { skill, selected_level });
    }

    /// Set an item slot without notifying the map server.
    pub fn set_item_slot(&mut self, slot: HotbarSlot, item_id: ItemId, name: String) {
        self.slots[slot.0 as usize] = Some(HotbarSlotContent::Item { item_id, name });
    }

    /// Clear the slot without notifying the map server.
    pub fn unset_slot(&mut self, slot: HotbarSlot) {
        self.slots[slot.0 as usize] = None;
    }

    pub fn get_slot(&self, slot: HotbarSlot) -> &Option<HotbarSlotContent> {
        &self.slots[slot.0 as usize]
    }

    pub fn slots_mut(&mut self) -> &mut [Option<HotbarSlotContent>; 10] {
        &mut self.slots
    }
}
