use hashbrown::HashMap;
use korangar_loaders::FileLoader;
use mlua::Lua;

use super::{Library, Table};
use crate::loaders::GameFileLoader;

/// Display information for a status effect icon.
pub struct StateIconInfo {
    /// Human-readable name of the status effect.
    pub name: String,
    /// Whether this is a buff, debuff, or toggle.
    pub category: StateIconCategory,
    /// Description lines.
    pub description: Vec<String>,
}

/// Category of a status effect based on its title color.
#[derive(Clone, Copy, Debug)]
pub enum StateIconCategory {
    Buff,
    Debuff,
    Toggle,
    Unknown,
}

impl Table for StateIconInfo {
    type Key<'a> = u16;
    type Storage = HashMap<u16, Self>;

    fn load(game_file_loader: &GameFileLoader) -> mlua::Result<Self::Storage> {
        let state = Lua::new();

        let files = [
            "data\\luafiles514\\lua files\\stateicon\\efstids.lub",
            "data\\luafiles514\\lua files\\stateicon\\stateiconinfo.lub",
        ];

        for file in files {
            let data = match game_file_loader.get(file) {
                Ok(data) => {
                    #[cfg(feature = "debug")]
                    korangar_debug::logging::print_debug!("State icon: loaded {} ({} bytes)", file, data.len());
                    data
                }
                Err(_e) => {
                    #[cfg(feature = "debug")]
                    korangar_debug::logging::print_debug!("State icon: failed to load {}: {:?}", file, _e);
                    return Ok(HashMap::new());
                }
            };
            if let Err(_e) = state.load(&data).exec() {
                #[cfg(feature = "debug")]
                korangar_debug::logging::print_debug!("State icon: Lua exec error for {}: {}", file, _e);
                return Ok(HashMap::new());
            }
        }

        let globals = state.globals();
        let state_icon_list: mlua::Table = match globals.get("StateIconList") {
            Ok(t) => {
                #[cfg(feature = "debug")]
                korangar_debug::logging::print_debug!("State icon: StateIconList table found");
                t
            }
            Err(_e) => {
                #[cfg(feature = "debug")]
                korangar_debug::logging::print_debug!("State icon: StateIconList not found: {}", _e);
                return Ok(HashMap::new());
            }
        };

        // Read the color constants to identify buff/debuff/toggle.
        let color_buff: Option<mlua::Table> = globals.get("COLOR_TITLE_BUFF").ok();
        let color_debuff: Option<mlua::Table> = globals.get("COLOR_TITLE_DEBUFF").ok();
        let color_toggle: Option<mlua::Table> = globals.get("COLOR_TITLE_TOGGLE").ok();

        fn table_to_rgb(t: &mlua::Table) -> (u8, u8, u8) {
            let r = t.get::<u8>(1).unwrap_or(0);
            let g = t.get::<u8>(2).unwrap_or(0);
            let b = t.get::<u8>(3).unwrap_or(0);
            (r, g, b)
        }

        let buff_rgb = color_buff.as_ref().map(table_to_rgb);
        let debuff_rgb = color_debuff.as_ref().map(table_to_rgb);
        let toggle_rgb = color_toggle.as_ref().map(table_to_rgb);

        let mut result = HashMap::new();

        for pair in state_icon_list.pairs::<u16, mlua::Table>() {
            let (efst_id, entry): (u16, mlua::Table) = match pair {
                Ok(p) => p,
                Err(_) => continue,
            };

            let descript: mlua::Table = match entry.get("descript") {
                Ok(d) => d,
                Err(_) => continue,
            };

            let mut name = String::new();
            let mut category = StateIconCategory::Unknown;
            let mut description = Vec::new();

            for line_pair in descript.pairs::<usize, mlua::Table>() {
                let (_, line) = match line_pair {
                    Ok(p) => p,
                    Err(_) => continue,
                };

                let text: String = match line.get(1) {
                    Ok(t) => t,
                    Err(_) => continue,
                };

                // Check if this line has a color (second element is a table).
                let line_color: Option<mlua::Table> = line.get(2).ok();
                let line_rgb = line_color.as_ref().map(table_to_rgb);

                if name.is_empty() && text != "%s" {
                    name = text.clone();
                    // Determine category from the first line's color.
                    category = match line_rgb {
                        Some(rgb) if Some(rgb) == buff_rgb => StateIconCategory::Buff,
                        Some(rgb) if Some(rgb) == debuff_rgb => StateIconCategory::Debuff,
                        Some(rgb) if Some(rgb) == toggle_rgb => StateIconCategory::Toggle,
                        _ => StateIconCategory::Unknown,
                    };
                } else if text != "%s" && !text.is_empty() {
                    description.push(text);
                }
            }

            if !name.is_empty() {
                result.insert(efst_id, StateIconInfo {
                    name,
                    category,
                    description,
                });
            }
        }

        Ok(result)
    }

    fn try_get<'a>(library: &'a Library, key: Self::Key<'_>) -> Option<&'a Self> {
        library.state_icon_info_table.get(&key)
    }

    fn get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> &'a Self
    where
        Self: Sized,
    {
        Self::try_get(library, key).expect("missing state icon info")
    }
}
