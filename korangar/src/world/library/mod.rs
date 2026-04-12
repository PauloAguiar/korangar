mod baby_job;
mod item_info;
mod item_name;
mod item_resource;
mod job_identity;
mod map_sky_data;
mod skill_effect;
mod skill_information;
mod skill_requirements;
mod skill_tree;
mod state_icon_info;

use std::hash::Hash;

use encoding_rs::EUC_KR;
use hashbrown::HashMap;
use korangar_loaders::FileLoader;
use mlua::Lua;

pub use self::baby_job::IsBabyJob;
pub use self::item_info::ItemInfo;
pub use self::item_name::{ItemName, ItemNameKey};
pub use self::item_resource::{ItemResource, ItemResourceKey};
pub use self::job_identity::JobIdentity;
pub use self::map_sky_data::MapSkyData;
pub use self::skill_effect::{EffectLayerDef, SkillEffectDef, SkillVisualEffectDef, SkillVisualLayerDef};
pub use self::skill_tree::SkillTreeLayout;
pub use self::state_icon_info::{StateIconCategory, StateIconInfo};
use crate::loaders::GameFileLoader;
pub use crate::world::library::skill_information::SkillListInformation;
pub use crate::world::library::skill_requirements::{SkillListKey, SkillListRequirements};

pub struct Library {
    job_identity_table: <JobIdentity as Table>::Storage,
    item_info_table: <ItemInfo as Table>::Storage,
    /// Language overlay: when set, item lookups check this first before falling
    /// back to the base `item_info_table`. Loaded from a local filesystem Lua file.
    language_item_overlay: Option<<ItemInfo as Table>::Storage>,
    map_sky_data_table: <MapSkyData as Table>::Storage,
    skill_effect_table: <SkillEffectDef as Table>::Storage,
    skill_visual_effect_table: <SkillVisualEffectDef as Table>::Storage,
    skill_information_table: <SkillListInformation as Table>::Storage,
    skill_requirements_table: <SkillListRequirements as Table>::Storage,
    skill_tree_table: <SkillTreeLayout as Table>::Storage,
    baby_job_table: <IsBabyJob as Table>::Storage,
    state_icon_info_table: <StateIconInfo as Table>::Storage,
}

impl Library {
    pub fn new(game_file_loader: &GameFileLoader, language_files: &[std::path::PathBuf]) -> mlua::Result<Self> {
        let job_identity_table = JobIdentity::load(game_file_loader)?;
        let item_info_table = ItemInfo::load(game_file_loader)?;
        let map_sky_data_table = MapSkyData::load(game_file_loader)?;
        let skill_effect_table = SkillEffectDef::load(game_file_loader)?;
        let skill_visual_effect_table = SkillVisualEffectDef::load(game_file_loader)?;
        let skill_information_table = SkillListInformation::load(game_file_loader)?;
        let skill_requirements_table = SkillListRequirements::load(game_file_loader)?;
        let skill_tree_table = SkillTreeLayout::load(game_file_loader)?;
        let baby_job_table = IsBabyJob::load(game_file_loader)?;
        let state_icon_info_table = StateIconInfo::load(game_file_loader).unwrap_or_default();
        #[cfg(feature = "debug")]
        korangar_debug::logging::print_debug!("Loaded {} state icon entries", state_icon_info_table.len());

        // Build merged language overlay from the priority-ordered list of files.
        // Files are processed in reverse order so that earlier entries (higher
        // priority) overwrite later ones — giving "first match wins" semantics.
        let language_item_overlay = if language_files.is_empty() {
            None
        } else {
            let mut merged = HashMap::new();
            for path in language_files.iter().rev() {
                match item_info::load_language_file(path, &item_info_table) {
                    Ok(overlay) => {
                        #[cfg(feature = "debug")]
                        korangar_debug::logging::print_debug!(
                            "Loaded language overlay from {} ({} items)",
                            path.display(),
                            overlay.len()
                        );
                        // Higher-priority files processed later overwrite lower-priority ones.
                        merged.extend(overlay);
                    }
                    Err(e) => {
                        #[cfg(feature = "debug")]
                        korangar_debug::logging::print_debug!("Failed to load language file {}: {}", path.display(), e);
                        eprintln!("[Library] Failed to load language file {}: {}", path.display(), e);
                    }
                }
            }
            if merged.is_empty() { None } else { Some(merged) }
        };

        Ok(Self {
            job_identity_table,
            item_info_table,
            language_item_overlay,
            map_sky_data_table,
            skill_effect_table,
            skill_visual_effect_table,
            skill_information_table,
            skill_requirements_table,
            skill_tree_table,
            baby_job_table,
            state_icon_info_table,
        })
    }

    #[inline(always)]
    pub fn get<T: Table>(&self, key: T::Key<'_>) -> &T {
        T::get(self, key)
    }


    #[inline(always)]
    pub fn try_get<T: Table>(&self, key: T::Key<'_>) -> Option<&T> {
        T::try_get(self, key)
    }

    /// Debug: iterate over the job identity table.
    #[cfg(feature = "debug")]
    pub fn job_identities(&self) -> &HashMap<korangar_simulation::JobId, JobIdentity> {
        &self.job_identity_table
    }

    /// Debug: iterate over the item info table.
    #[cfg(feature = "debug")]
    pub fn item_infos(&self) -> &HashMap<korangar_simulation::ItemId, ItemInfo> {
        &self.item_info_table
    }

    /// Debug: iterate over the map sky data table.
    #[cfg(feature = "debug")]
    pub fn map_sky_data_entries(&self) -> &HashMap<String, MapSkyData> {
        &self.map_sky_data_table
    }

    /// Debug: iterate over the skill information table.
    #[cfg(feature = "debug")]
    pub fn skill_informations(&self) -> &HashMap<korangar_simulation::SkillId, SkillListInformation> {
        &self.skill_information_table
    }

    /// Debug: iterate over the skill requirements table.
    #[cfg(feature = "debug")]
    pub fn skill_requirements(&self) -> &HashMap<SkillListKey, SkillListRequirements> {
        &self.skill_requirements_table
    }

    /// Debug: iterate over the skill tree table.
    #[cfg(feature = "debug")]
    pub fn skill_trees(&self) -> &HashMap<korangar_simulation::JobId, SkillTreeLayout> {
        &self.skill_tree_table
    }

    /// Debug: iterate over the baby job table.
    #[cfg(feature = "debug")]
    pub fn baby_jobs(&self) -> &HashMap<korangar_simulation::JobId, IsBabyJob> {
        &self.baby_job_table
    }

    /// Debug: iterate over the state icon info table.
    #[cfg(feature = "debug")]
    pub fn state_icon_infos(&self) -> &HashMap<u16, StateIconInfo> {
        &self.state_icon_info_table
    }
}

/// Trait for compacting a hash map after it is completely populated.
trait HashMapExt {
    /// Compact the hash map, possibly by creating a second one.
    fn compact(self) -> Self;
}

impl<K, V> HashMapExt for HashMap<K, V>
where
    K: Eq + Hash,
{
    fn compact(self) -> Self {
        HashMap::from_iter(self)
    }
}

trait LuaExt: Sized {
    fn load_from_game_files(game_file_loader: &GameFileLoader, files: &[&str]) -> mlua::Result<Self>;
}

impl LuaExt for Lua {
    fn load_from_game_files(game_file_loader: &GameFileLoader, files: &[&str]) -> mlua::Result<Self> {
        let state = Lua::new();

        for file in files {
            let data = game_file_loader
                .get(file)
                .unwrap_or_else(|_| panic!("failed to open lua file {}", file));

            state.load(&data).exec()?;
        }

        Ok(state)
    }
}

/// Trait for data that can be stored in a table and retrieved using a key.
pub trait Table {
    type Key<'a>;
    type Storage;

    fn load(game_file_loader: &GameFileLoader) -> mlua::Result<Self::Storage>;

    fn try_get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> Option<&'a Self>
    where
        Self: Sized;

    fn get<'a, 'b>(library: &'a Library, key: Self::Key<'b>) -> &'a Self
    where
        Self: Sized;
}

fn fix_encoding(broken: String) -> String {
    let bytes: Vec<u8> = broken.chars().map(|char| char as u8).collect();
    match EUC_KR.decode_without_bom_handling_and_without_replacement(&bytes) {
        None => broken.to_string(),
        Some(char) => char.to_string(),
    }
}
