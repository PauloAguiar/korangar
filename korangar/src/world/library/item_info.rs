use std::path::Path;

use hashbrown::HashMap;
use korangar_simulation::ItemId;
use mlua::Lua;

use super::{HashMapExt, ItemName, ItemResource, Library, LuaExt, Table, fix_encoding};
use crate::loaders::GameFileLoader;

#[derive(Debug, Clone)]
pub struct ItemInfo {
    pub identified_name: ItemName,
    pub unidentified_name: ItemName,
    pub identified_resource: ItemResource,
    pub unidentified_resource: ItemResource,
    /// Item description lines (from identifiedDescriptionName).
    pub description: Vec<String>,
}

impl Table for ItemInfo {
    type Key<'a> = ItemId;
    type Storage = HashMap<ItemId, Self>;

    fn load(game_file_loader: &GameFileLoader) -> mlua::Result<Self::Storage> {
        let state = Lua::load_from_game_files(game_file_loader, &["data\\luafiles514\\lua files\\datainfo\\iteminfo.lub"])?;

        let globals = state.globals();
        let mut result = HashMap::new();

        if let Ok(table) = globals.get::<mlua::Table>("tbl") {
            for (item_id, item_table) in table.pairs::<u32, mlua::Table>().flatten() {
                let info = ItemInfo {
                    identified_name: ItemName::from_option(item_table.get("identifiedDisplayName").ok().map(fix_encoding)),
                    unidentified_name: ItemName::from_option(item_table.get("unidentifiedDisplayName").ok().map(fix_encoding)),
                    identified_resource: ItemResource::from_option(item_table.get("identifiedResourceName").ok().map(fix_encoding)),
                    unidentified_resource: ItemResource::from_option(item_table.get("unidentifiedResourceName").ok().map(fix_encoding)),
                    description: parse_description(&item_table, "identifiedDescriptionName"),
                };

                result.insert(ItemId(item_id), info);
            }
        }

        Ok(result.compact())
    }

    fn try_get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> Option<&'a Self> {
        // Check language overlay first, then base table.
        library
            .language_item_overlay
            .as_ref()
            .and_then(|overlay| overlay.get(&key))
            .or_else(|| library.item_info_table.get(&key))
    }

    fn get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> &'a Self {
        static DEFAULT: ItemInfo = ItemInfo {
            identified_name: ItemName::not_found_value(),
            unidentified_name: ItemName::not_found_value(),
            identified_resource: ItemResource::not_found_value(),
            unidentified_resource: ItemResource::not_found_value(),
            description: Vec::new(),
        };
        Self::try_get(library, key).unwrap_or(&DEFAULT)
    }
}

/// Parse a description array from a Lua table field.
fn parse_description(item_table: &mlua::Table, field: &str) -> Vec<String> {
    item_table
        .get::<mlua::Table>(field)
        .ok()
        .map(|desc_table| {
            desc_table
                .sequence_values::<String>()
                .flatten()
                .map(fix_encoding)
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a description array from a Lua table field (UTF-8, no encoding fix).
fn parse_description_utf8(item_table: &mlua::Table, field: &str) -> Vec<String> {
    item_table
        .get::<mlua::Table>(field)
        .ok()
        .map(|desc_table| desc_table.sequence_values::<String>().flatten().collect())
        .unwrap_or_default()
}

/// Load a language overlay from a Lua file on the local filesystem.
/// Returns a HashMap that can be used as `language_item_overlay` in the Library.
/// Only overrides display names and descriptions; resource names are preserved
/// from the base table since they reference Korean sprite files.
pub fn load_language_file(
    path: &Path,
    base_table: &HashMap<ItemId, ItemInfo>,
) -> Result<HashMap<ItemId, ItemInfo>, String> {
    let data = std::fs::read(path).map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;

    let state = Lua::new();
    state
        .load(&data)
        .exec()
        .map_err(|e| format!("Lua error in {}: {}", path.display(), e))?;

    let globals = state.globals();
    let table: mlua::Table = globals
        .get("tbl")
        .map_err(|e| format!("Missing 'tbl' in {}: {}", path.display(), e))?;

    let mut overlay = HashMap::new();
    let mut sample_logged = false;

    for (item_id, item_table) in table.pairs::<u32, mlua::Table>().flatten() {
        let id = ItemId(item_id);

        // Start from the base entry (to preserve resource names), or create a new one.
        let mut info = base_table.get(&id).cloned().unwrap_or(ItemInfo {
            identified_name: ItemName::not_found_value(),
            unidentified_name: ItemName::not_found_value(),
            identified_resource: ItemResource::not_found_value(),
            unidentified_resource: ItemResource::not_found_value(),
            description: Vec::new(),
        });

        // Override display names from the language file.
        // Language files are UTF-8, so we do NOT apply fix_encoding (which
        // assumes EUC-KR and would mangle accented characters).
        if let Ok(name) = item_table.get::<String>("identifiedDisplayName") {
            #[cfg(feature = "debug")]
            if !sample_logged {
                eprintln!("[language] item {} raw identifiedDisplayName: {:?}", item_id, name);
                sample_logged = true;
            }
            info.identified_name = ItemName::from_option(Some(name));
        }
        if let Ok(name) = item_table.get::<String>("unidentifiedDisplayName") {
            info.unidentified_name = ItemName::from_option(Some(name));
        }

        // Override description from the language file.
        let desc = parse_description_utf8(&item_table, "identifiedDescriptionName");
        if !desc.is_empty() {
            info.description = desc;
        }

        overlay.insert(id, info);
    }

    Ok(overlay)
}
