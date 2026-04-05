#[cfg(feature = "debug")]
use korangar_debug::logging::{Colorize, print_debug};
use ron::ser::PrettyConfig;
use serde::{Deserialize, Serialize};

/// A single language overlay source in the priority list.
#[derive(Clone, Serialize, Deserialize)]
pub struct LanguageSource {
    /// Human-readable label (e.g., "English", "Spanish").
    pub label: String,
    /// Path to the Lua file on the local filesystem.
    /// Empty for the base game data source.
    pub path: String,
    /// Whether this source is active. Inactive sources are skipped during
    /// library construction but kept in the list for easy toggling.
    pub enabled: bool,
    /// If true, this is the base game data source (not a language overlay file).
    #[serde(default)]
    pub is_base: bool,
}

/// Persisted language overlay settings.
///
/// Stores an ordered list of item data sources including the base game data.
/// When the library is built, the sources are checked in order — for each
/// item ID, the first enabled source that contains it wins.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LanguageSettings {
    pub sources: Vec<LanguageSource>,
}

impl LanguageSettings {
    const FILE_NAME: &'static str = "client/language_settings.ron";

    pub fn new() -> Self {
        let mut settings = Self::load().unwrap_or_default();

        // Ensure there is always exactly one base entry. If an old settings
        // file was loaded without one, append it at the end (lowest priority).
        if !settings.sources.iter().any(|s| s.is_base) {
            settings.sources.push(LanguageSource {
                label: "Game Data (iteminfo.lub)".to_string(),
                path: String::new(),
                enabled: true,
                is_base: true,
            });
        }

        settings
    }

    fn load() -> Option<Self> {
        #[cfg(feature = "debug")]
        print_debug!("loading language settings from {}", Self::FILE_NAME.magenta());
        std::fs::read_to_string(Self::FILE_NAME)
            .ok()
            .and_then(|data| ron::from_str(&data).ok())
    }

    pub fn save(&self) {
        #[cfg(feature = "debug")]
        print_debug!("saving language settings to {}", Self::FILE_NAME.magenta());

        let data = ron::ser::to_string_pretty(self, PrettyConfig::new()).unwrap();

        if let Err(_error) = std::fs::write(Self::FILE_NAME, data) {
            #[cfg(feature = "debug")]
            print_debug!(
                "failed to save language settings to {}: {:?}",
                Self::FILE_NAME.magenta(),
                _error.red()
            );
        }
    }

    /// Return the file paths of enabled overlay sources that are positioned
    /// above the base game data in priority order. Only these overlays can
    /// override base item data (since "first match wins" and base has all IDs).
    pub fn enabled_overlay_paths(&self) -> Vec<std::path::PathBuf> {
        self.sources
            .iter()
            .take_while(|s| !s.is_base)
            .filter(|s| s.enabled)
            .map(|s| std::path::PathBuf::from(s.path.trim().trim_matches('"')))
            .collect()
    }
}
