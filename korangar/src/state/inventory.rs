use std::sync::Arc;

use korangar_interface::element::StateElement;
use korangar_simulation::{EquipPosition, InventoryIndex, InventoryItem, InventoryItemDetails, ItemId, NoMetadata};
use rust_state::RustState;

use crate::graphics::Texture;
use crate::loaders::AsyncLoader;
use crate::world::ResourceMetadata;

#[derive(Default, RustState, StateElement)]
pub struct Inventory {
    // TODO: Unhide this.
    #[hidden_element]
    items: Vec<InventoryItem<ResourceMetadata>>,
}

impl Inventory {
    pub fn fill(&mut self, async_loader: &AsyncLoader, items: Vec<InventoryItem<NoMetadata>>) {
        self.items = items
            .into_iter()
            .map(|item| async_loader.request_inventory_item_metadata_load(item))
            .collect();
    }

    pub fn add_item(&mut self, async_loader: &AsyncLoader, item: InventoryItem<NoMetadata>) {
        if let Some(found_item) = self.items.iter_mut().find(|inventory_item| inventory_item.index == item.index) {
            // Stack regular items by adding amounts.
            if let (InventoryItemDetails::Regular { amount, .. }, InventoryItemDetails::Regular { amount: added_amount, .. }) =
                (&mut found_item.details, &item.details)
            {
                *amount += added_amount;
            } else {
                // Item type changed (e.g., equippable replacing regular) -- replace entirely.
                *found_item = async_loader.request_inventory_item_metadata_load(item);
            }
        } else {
            let item = async_loader.request_inventory_item_metadata_load(item);

            self.items.push(item);
        }
    }

    pub fn update_item_sprite(&mut self, item_id: ItemId, texture: Arc<Texture>) {
        self.items.iter_mut().filter(|item| item.item_id == item_id).for_each(|item| {
            item.metadata.texture = Some(texture.clone());
        });
    }

    pub fn remove_item(&mut self, index: InventoryIndex, remove_amount: u16) {
        let Some(position) = self.items.iter().position(|item| item.index == index) else {
            // Item may have already been removed (e.g. @itemreset sends
            // multiple deletion packets).
            return;
        };

        if let InventoryItemDetails::Regular { amount, .. } = &mut self.items[position].details
            && *amount > remove_amount
        {
            *amount -= remove_amount;
            return;
        }

        self.items.remove(position);
    }

    pub fn set_item_amount(&mut self, index: InventoryIndex, new_amount: u16) {
        let position = self
            .items
            .iter()
            .position(|item| item.index == index)
            .expect("item not in inventory");

        if new_amount == 0 {
            self.items.remove(position);
            return;
        }

        if let InventoryItemDetails::Regular { amount, .. } = &mut self.items[position].details {
            *amount = new_amount;
        }
    }

    /// Re-resolve all item names from the library. Called after a library
    /// reload so that language overlay changes take effect immediately.
    #[cfg(feature = "debug")]
    pub fn refresh_names(&mut self, library: &crate::world::Library) {
        use crate::world::{ItemName, ItemNameKey};

        for item in &mut self.items {
            let is_identified = item.is_identified();
            let name = library
                .get::<ItemName>(ItemNameKey {
                    item_id: item.item_id,
                    is_identified,
                })
                .to_string();
            item.metadata.name = name;
        }
    }

    pub fn update_equipped_position(&mut self, index: InventoryIndex, new_equipped_position: EquipPosition) {
        let item = self.items.iter_mut().find(|item| item.index == index).unwrap();

        let InventoryItemDetails::Equippable { equipped_position, .. } = &mut item.details else {
            // This can happen for ammunition for example.
            return;
        };

        *equipped_position = new_equipped_position;
    }
}
