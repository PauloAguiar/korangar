//! Non-debug game UI rendered with egui.
//!
//! Shows a status effect bar and multiple independent hotbar windows.
//! A toggle button switches into "edit mode" where elements become
//! movable and a panel lists all bars with enable/disable toggles.

use std::path::PathBuf;

use egui_wgpu::RendererOptions;
use korangar_simulation::shared_state::SharedStatusEffect;
use korangar_simulation::HotbarSlot;
use serde::{Deserialize, Serialize};
use winit::window::Window;

use crate::state::hotbar::{Hotbar, HotbarSlotContent, SLOTS_PER_ROW};
use crate::world::{Library, StateIconCategory, StateIconInfo};

const GAME_UI_STATE_FILE: &str = "client/game_ui_state.ron";
const GAME_UI_THEMES_PATH: &str = "client/game_ui_themes";

// ── Theme system ────────────────────────────────────────────────

/// Built-in theme presets.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum BuiltInTheme {
    Dark,
    Light,
}

impl BuiltInTheme {
    const ALL: &[Self] = &[Self::Dark, Self::Light];

    fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    fn theme(self) -> GameUiTheme {
        match self {
            Self::Dark => GameUiTheme::dark(),
            Self::Light => GameUiTheme::light(),
        }
    }
}

/// Identifies which theme is active.
#[derive(Clone, Serialize, Deserialize)]
enum ThemeSelection {
    BuiltIn(BuiltInTheme),
    Custom(String),
}

impl Default for ThemeSelection {
    fn default() -> Self {
        Self::BuiltIn(BuiltInTheme::Dark)
    }
}

impl ThemeSelection {
    fn display_name(&self) -> String {
        match self {
            Self::BuiltIn(preset) => preset.label().to_owned(),
            Self::Custom(name) => name.clone(),
        }
    }
}

/// All themeable color and style properties for the egui game UI.
///
/// Colors are stored as `[u8; 4]` (RGBA) so themes can use both dark
/// (semi-transparent black) and light (opaque gray/white) backgrounds.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct GameUiTheme {
    // ── Backgrounds (RGBA) ──
    /// Bar window background.
    bar_background: [u8; 4],
    /// Individual slot background (base — hover/click add to alpha).
    slot_background: [u8; 4],
    /// Slot border color.
    slot_border: [u8; 4],
    /// Edit panel / controls panel background.
    panel_background: [u8; 4],

    // ── Rounding & borders ──
    slot_corner_radius: f32,
    bar_corner_radius: f32,
    /// Slot border thickness in pixels.
    slot_border_width: f32,

    // ── Text / foreground ──
    /// Primary text color (labels, key hints, level numbers).
    text_color: [u8; 3],
    /// Muted text color (subtitles, disabled items).
    text_muted: [u8; 3],

    // ── Content colors ──
    skill_color: [u8; 3],
    item_color: [u8; 3],

    // ── Status effects ──
    buff_color: [u8; 3],
    debuff_color: [u8; 3],
    toggle_color: [u8; 3],
    unknown_effect_color: [u8; 3],

    // ── UI chrome ──
    accent_color: [u8; 3],
    secondary_accent_color: [u8; 3],
    /// Panel border / separator stroke color.
    border_color: [u8; 4],

    // ── Interactive states ──
    /// Disabled / inactive button fill.
    button_inactive: [u8; 4],
    /// Drop-target highlight color.
    drop_target_color: [u8; 3],

    // ── Font scaling ──
    slot_text_scale: f32,
}

impl Default for GameUiTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl GameUiTheme {
    fn dark() -> Self {
        Self {
            bar_background: [0, 0, 0, 210],
            slot_background: [0, 0, 0, 200],
            slot_border: [255, 255, 255, 60],
            panel_background: [0, 0, 0, 230],
            slot_corner_radius: 3.0,
            bar_corner_radius: 4.0,
            slot_border_width: 1.0,
            text_color: [255, 255, 255],
            text_muted: [255, 255, 255],   // will use lower alpha in code
            skill_color: [100, 180, 255],
            item_color: [200, 180, 100],
            buff_color: [60, 180, 80],
            debuff_color: [200, 60, 60],
            toggle_color: [60, 120, 200],
            unknown_effect_color: [150, 150, 150],
            accent_color: [60, 140, 60],
            secondary_accent_color: [50, 100, 160],
            border_color: [255, 255, 255, 50],
            button_inactive: [0, 0, 0, 100],
            drop_target_color: [100, 200, 100],
            slot_text_scale: 1.0,
        }
    }

    /// Light theme inspired by egui's built-in light visuals.
    fn light() -> Self {
        Self {
            bar_background: [248, 248, 248, 240],
            slot_background: [230, 230, 230, 255],
            slot_border: [190, 190, 190, 255],
            panel_background: [248, 248, 248, 245],
            slot_corner_radius: 4.0,
            bar_corner_radius: 6.0,
            slot_border_width: 1.0,
            text_color: [60, 60, 60],
            text_muted: [120, 120, 120],
            skill_color: [0, 100, 200],
            item_color: [140, 110, 20],
            buff_color: [30, 140, 50],
            debuff_color: [200, 40, 40],
            toggle_color: [0, 100, 180],
            unknown_effect_color: [120, 120, 120],
            accent_color: [40, 130, 40],
            secondary_accent_color: [0, 90, 180],
            border_color: [190, 190, 190, 255],
            button_inactive: [220, 220, 220, 255],
            drop_target_color: [60, 180, 60],
            slot_text_scale: 1.0,
        }
    }

    // ── Color conversion helpers ──

    fn rgba(c: [u8; 4]) -> egui::Color32 {
        egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
    }

    fn rgb(c: [u8; 3]) -> egui::Color32 {
        egui::Color32::from_rgb(c[0], c[1], c[2])
    }

    fn bar_bg(&self) -> egui::Color32 { Self::rgba(self.bar_background) }
    fn panel_bg(&self) -> egui::Color32 { Self::rgba(self.panel_background) }
    fn text32(&self) -> egui::Color32 { Self::rgb(self.text_color) }
    fn text_muted32(&self) -> egui::Color32 { Self::rgb(self.text_muted) }
    fn skill_color32(&self) -> egui::Color32 { Self::rgb(self.skill_color) }
    fn item_color32(&self) -> egui::Color32 { Self::rgb(self.item_color) }
    fn buff_color32(&self) -> egui::Color32 { Self::rgb(self.buff_color) }
    fn debuff_color32(&self) -> egui::Color32 { Self::rgb(self.debuff_color) }
    fn toggle_color32(&self) -> egui::Color32 { Self::rgb(self.toggle_color) }
    fn unknown_effect_color32(&self) -> egui::Color32 { Self::rgb(self.unknown_effect_color) }
    fn accent_color32(&self) -> egui::Color32 { Self::rgb(self.accent_color) }
    fn secondary_accent_color32(&self) -> egui::Color32 { Self::rgb(self.secondary_accent_color) }
    fn border32(&self) -> egui::Color32 { Self::rgba(self.border_color) }
    fn button_inactive32(&self) -> egui::Color32 { Self::rgba(self.button_inactive) }
    fn drop_target_color32(&self) -> egui::Color32 { Self::rgb(self.drop_target_color) }

    fn controls_bg(&self) -> egui::Color32 {
        let [r, g, b, a] = self.panel_background;
        egui::Color32::from_rgba_unmultiplied(r, g, b, a.saturating_sub(30))
    }

    fn is_light(&self) -> bool {
        let [r, g, b, _] = self.panel_background;
        (r as u16 + g as u16 + b as u16) > 384
    }

    /// Produce egui `Visuals` that match this theme so all standard egui
    /// widgets (dropdowns, sliders, collapsing headers, etc.) look consistent.
    fn to_egui_visuals(&self) -> egui::Visuals {
        let is_light = self.is_light();
        let mut vis = if is_light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };

        let text = Self::rgb(self.text_color);
        let text_muted = Self::rgb(self.text_muted);
        let panel = Self::rgba(self.panel_background);
        let border = Self::rgba(self.border_color);
        let btn_inactive = Self::rgba(self.button_inactive);
        let accent = Self::rgb(self.accent_color);

        vis.override_text_color = Some(text);
        vis.window_fill = panel;
        vis.panel_fill = panel;
        vis.window_stroke = egui::Stroke::new(1.0, border);

        // Extreme bg (text edits, scroll areas).
        vis.extreme_bg_color = if is_light {
            egui::Color32::WHITE
        } else {
            egui::Color32::from_gray(20)
        };

        // Faint bg.
        vis.faint_bg_color = if is_light {
            egui::Color32::from_gray(242)
        } else {
            egui::Color32::from_gray(35)
        };

        // Selection.
        vis.selection.bg_fill = accent;
        vis.selection.stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);

        // Noninteractive widgets (labels, separators).
        vis.widgets.noninteractive.bg_fill = panel;
        vis.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border);
        vis.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, text_muted);

        // Inactive widgets (buttons at rest).
        vis.widgets.inactive.bg_fill = btn_inactive;
        vis.widgets.inactive.bg_stroke = egui::Stroke::new(0.5, border);
        vis.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, text);

        // Hovered widgets.
        let hovered_bg = if is_light {
            egui::Color32::from_gray(210)
        } else {
            egui::Color32::from_gray(80)
        };
        vis.widgets.hovered.bg_fill = hovered_bg;
        vis.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent);
        vis.widgets.hovered.fg_stroke = egui::Stroke::new(1.5, text);

        // Active (clicked) widgets.
        vis.widgets.active.bg_fill = accent;
        vis.widgets.active.bg_stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
        vis.widgets.active.fg_stroke = egui::Stroke::new(2.0, egui::Color32::WHITE);

        // Open widgets (expanded combobox, etc.).
        vis.widgets.open.bg_fill = btn_inactive;
        vis.widgets.open.bg_stroke = egui::Stroke::new(1.0, accent);
        vis.widgets.open.fg_stroke = egui::Stroke::new(1.0, text);

        vis
    }

    /// Blend the slot background with hover/click animation values.
    fn slot_bg_animated(&self, hover_t: f32, click_t: f32, alpha_mul: f32) -> egui::Color32 {
        let [r, g, b, a] = self.slot_background;
        let extra = (hover_t * 30.0 + click_t * 50.0) as i16;
        // For dark themes (low RGB), brighten; for light themes (high RGB), darken.
        let is_light = (r as u16 + g as u16 + b as u16) > 384;
        let adj = |v: u8| {
            if is_light {
                (v as i16 - extra).clamp(0, 255) as u8
            } else {
                // Dark: push alpha up instead.
                v
            }
        };
        let new_a = if is_light {
            (a as f32 * alpha_mul) as u8
        } else {
            ((a as u16 + extra as u16).min(255) as f32 * alpha_mul) as u8
        };
        egui::Color32::from_rgba_unmultiplied(adj(r), adj(g), adj(b), new_a)
    }

    /// Slot border color with hover/click brightness boost.
    fn slot_border_animated(&self, hover_t: f32, click_t: f32, alpha_mul: f32) -> egui::Color32 {
        let [r, g, b, a] = self.slot_border;
        // Boost alpha slightly on hover/click.
        let boost = (hover_t * 40.0 + click_t * 30.0) as u16;
        let new_a = ((a as u16 + boost).min(255) as f32 * alpha_mul) as u8;
        egui::Color32::from_rgba_unmultiplied(r, g, b, new_a)
    }

    /// Click flash overlay color — white flash for dark themes, dark flash for light.
    fn click_flash(&self, click_t: f32) -> egui::Color32 {
        let is_light = (self.slot_background[0] as u16 + self.slot_background[1] as u16 + self.slot_background[2] as u16) > 384;
        let alpha = (click_t * 60.0) as u8;
        if is_light {
            egui::Color32::from_black_alpha(alpha)
        } else {
            egui::Color32::from_white_alpha(alpha)
        }
    }
}

// ── Theme file I/O ──

fn save_custom_theme(name: &str, theme: &GameUiTheme) {
    let _ = std::fs::create_dir_all(GAME_UI_THEMES_PATH);
    let path = format!("{GAME_UI_THEMES_PATH}/{name}.ron");
    if let Ok(data) = ron::ser::to_string_pretty(theme, ron::ser::PrettyConfig::new()) {
        let _ = std::fs::write(path, data);
    }
}

fn load_custom_theme(name: &str) -> Option<GameUiTheme> {
    let path = format!("{GAME_UI_THEMES_PATH}/{name}.ron");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|data| ron::from_str(&data).ok())
}

fn list_custom_themes() -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(GAME_UI_THEMES_PATH) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("ron") {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_owned())
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
}

fn delete_custom_theme(name: &str) {
    let path = format!("{GAME_UI_THEMES_PATH}/{name}.ron");
    let _ = std::fs::remove_file(path);
}

// ── Color picker helpers ──

fn edit_rgb(ui: &mut egui::Ui, label: &str, rgb: &mut [u8; 3], label_color: egui::Color32) {
    ui.horizontal(|ui| {
        let mut color = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        ui.label(egui::RichText::new(label).color(label_color).size(11.0));
        if egui::color_picker::color_edit_button_srgba(ui, &mut color, egui::color_picker::Alpha::Opaque).changed() {
            *rgb = [color.r(), color.g(), color.b()];
        }
    });
}

fn edit_rgba(ui: &mut egui::Ui, label: &str, rgba: &mut [u8; 4], label_color: egui::Color32) {
    ui.horizontal(|ui| {
        let mut color = egui::Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
        ui.label(egui::RichText::new(label).color(label_color).size(11.0));
        if egui::color_picker::color_edit_button_srgba(ui, &mut color, egui::color_picker::Alpha::OnlyBlend).changed() {
            *rgba = [color.r(), color.g(), color.b(), color.a()];
        }
    });
}

/// Maximum number of independent hotbar bars.
const MAX_BARS: usize = 6;

/// Number of floating individual slot buttons (slots 30-37 per tab, 2 tabs).
const MAX_FLOATING: usize = 16;

/// Direction in which new rows/columns are added.
///
/// - `Down`: rows fill left→right, new rows added below.
/// - `Up`: rows fill left→right, new rows added above.
/// - `Right`: columns fill top→down, new columns added to the right.
/// - `Left`: columns fill top→down, new columns added to the left.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum LayoutDirection {
    Down,
    Up,
    Right,
    Left,
}

impl LayoutDirection {
    /// Whether the primary axis is horizontal (rows) or vertical (columns).
    fn is_row_major(self) -> bool {
        matches!(self, Self::Down | Self::Up)
    }

    /// Toggle orientation (rows ↔ columns), keeping the same "positive" growth sense.
    fn toggle_orientation(self) -> Self {
        match self {
            Self::Down => Self::Right,
            Self::Up => Self::Left,
            Self::Right => Self::Down,
            Self::Left => Self::Up,
        }
    }

    /// Toggle growth direction within the current orientation.
    fn toggle_growth(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::Right => Self::Left,
            Self::Left => Self::Right,
        }
    }

    fn orientation_label(self) -> &'static str {
        if self.is_row_major() { "\u{2194} Rows" } else { "\u{2195} Columns" }
    }

    fn growth_label(self) -> &'static str {
        match self {
            Self::Down => "\u{2195} Down",
            Self::Up => "\u{2195} Up",
            Self::Right => "\u{2194} Right",
            Self::Left => "\u{2194} Left",
        }
    }
}

impl Default for LayoutDirection {
    fn default() -> Self {
        Self::Down
    }
}

/// Persisted state for a single hotbar bar.
#[derive(Clone, Serialize, Deserialize)]
struct HotbarBarState {
    enabled: bool,
    pos: Option<[f32; 2]>,
    #[serde(default = "default_bar_size")]
    size: f32,
    #[serde(default)]
    layout: LayoutDirection,
}

fn default_bar_size() -> f32 {
    36.0
}

impl Default for HotbarBarState {
    fn default() -> Self {
        Self {
            enabled: false,
            pos: None,
            size: 36.0,
            layout: LayoutDirection::Down,
        }
    }
}

/// Persisted state for a single floating hotbar slot button.
#[derive(Clone, Serialize, Deserialize)]
struct FloatingSlotState {
    enabled: bool,
    pos: Option<[f32; 2]>,
    #[serde(default = "default_bar_size")]
    size: f32,
}

impl Default for FloatingSlotState {
    fn default() -> Self {
        Self {
            enabled: false,
            pos: None,
            size: 36.0,
        }
    }
}

/// Label shown in the edit panel for each bar.
fn bar_label(index: usize) -> &'static str {
    match index {
        0 => "Tab 0: 1-10",
        1 => "Tab 0: 11-20",
        2 => "Tab 0: 21-30",
        3 => "Tab 1: 1-10",
        4 => "Tab 1: 11-20",
        5 => "Tab 1: 21-30",
        _ => "Unknown",
    }
}

/// Map a floating slot index (0-15) to (tab, absolute_slot_index).
/// Indices 0-7 → tab 0, slots 30-37. Indices 8-15 → tab 1, slots 30-37.
fn floating_slot_mapping(index: usize) -> (u16, u16) {
    if index < 8 {
        (0, 30 + index as u16)
    } else {
        (1, 30 + (index - 8) as u16)
    }
}

/// Human-readable label for a floating slot.
fn floating_slot_label(index: usize) -> String {
    let (tab, slot) = floating_slot_mapping(index);
    format!("T{}: Slot {}", tab, slot + 1)
}

/// Persisted positions, sizes, and layout for all game UI windows.
#[derive(Serialize, Deserialize)]
struct GameUiState {
    status_effects_pos: Option<[f32; 2]>,
    #[serde(default = "default_effect_size")]
    status_effects_size: f32,
    #[serde(default)]
    status_effects_layout: LayoutDirection,
    /// Items per row (horizontal-first) or per column (vertical-first).
    #[serde(default = "default_items_per_line")]
    status_effects_per_line: u8,
    /// Number of preview items shown in edit mode.
    #[serde(default = "default_preview_count")]
    status_effects_preview_count: u8,
    /// Grid snap size in pixels (default 10).
    #[serde(default = "default_grid_size")]
    grid_size: f32,
    /// Whether the grid is visible and snap is active.
    #[serde(default)]
    show_grid: bool,
    /// Independent hotbar bars (up to 6: 3 from tab 0, 3 from tab 1).
    #[serde(default = "default_bars")]
    bars: Vec<HotbarBarState>,
    /// Individual floating slot buttons (slots 30-37 per tab).
    #[serde(default = "default_floating")]
    floating_slots: Vec<FloatingSlotState>,
    /// Which theme is currently active.
    #[serde(default)]
    theme_selection: ThemeSelection,
    /// The active theme values (working copy).
    #[serde(default)]
    theme: GameUiTheme,
    /// Name typed into the "Save As" field (transient, not important if lost).
    #[serde(default)]
    save_theme_name: String,
    /// Whether the skills window is open.
    #[serde(default)]
    show_skills_window: bool,
}

fn default_effect_size() -> f32 {
    24.0
}

fn default_grid_size() -> f32 {
    10.0
}

fn default_items_per_line() -> u8 {
    10
}

fn default_preview_count() -> u8 {
    30
}

fn default_bars() -> Vec<HotbarBarState> {
    let mut bars = vec![HotbarBarState::default(); MAX_BARS];
    // Only the first bar is enabled by default.
    bars[0].enabled = true;
    bars
}

fn default_floating() -> Vec<FloatingSlotState> {
    vec![FloatingSlotState::default(); MAX_FLOATING]
}

impl Default for GameUiState {
    fn default() -> Self {
        Self {
            status_effects_pos: None,
            status_effects_size: 24.0,
            status_effects_layout: LayoutDirection::Down,
            status_effects_per_line: 10,
            status_effects_preview_count: 30,
            grid_size: 10.0,
            show_grid: false,
            bars: default_bars(),
            floating_slots: default_floating(),
            theme_selection: ThemeSelection::default(),
            theme: GameUiTheme::default(),
            save_theme_name: String::new(),
            show_skills_window: false,
        }
    }
}

/// Cursor sprite info for rendering the game cursor in egui.
pub(crate) struct CursorInfo {
    /// (texture, offset_x, offset_y, width, height) for each sprite clip.
    pub sprites: Vec<(std::sync::Arc<crate::graphics::Texture>, f32, f32, f32, f32)>,
}

/// Full skill tree snapshot organized by class tabs for the egui skills window.
///
/// Built in main.rs each frame. Fields are kept cheap to construct by using
/// `Arc`-shared data from the game state where possible.
pub(crate) struct SkillTreeSnapshot<'a> {
    pub layout: &'a crate::state::skills::SkillTreeLayout,
    pub learned_skills: &'a [crate::state::skills::LearnedSkill],
    pub available_skill_points: u32,
}

/// Where a drag originated from.
#[derive(Clone)]
enum DragSource {
    /// Dragging from a hotbar slot.
    HotbarSlot { tab: u16, slot: u16 },
    /// Dragging a skill from the skills window.
    SkillWindow { skill_id: u32, skill_level: u16, skill_name: String },
}

/// Actions produced by the game UI that the main loop should handle.
#[allow(dead_code)]
pub(crate) enum GameUiAction {
    /// Activate a hotbar slot (tab, slot).
    ActivateHotbarSlot { tab: u16, slot: u16 },
    /// Clear a hotbar slot (set to unbound).
    ClearHotbarSlot { tab: u16, slot: u16 },
    /// Change the skill level stored in a hotbar slot.
    SetHotbarSlotLevel { tab: u16, slot: u16, level: u16 },
    /// Swap the contents of two hotbar slots (or move if the target is empty).
    SwapHotbarSlots {
        from_tab: u16,
        from_slot: u16,
        to_tab: u16,
        to_slot: u16,
    },
    /// Rebind the keybinding for a hotbar slot.
    ChangeHotbarKeybinding {
        tab: u16,
        slot: u16,
        key_name: String,
        alt: bool,
        ctrl: bool,
        shift: bool,
    },
    /// Commit pending skill point allocations to the server.
    LevelUpSkills { skill_ids: Vec<u32> },
    /// Assign a skill from the skills window to a hotbar slot.
    AssignSkillToSlot {
        skill_id: u32,
        skill_level: u16,
        target_tab: u16,
        target_slot: u16,
    },
}

/// Non-debug game UI overlay backed by its own egui context.
pub(crate) struct GameUi {
    egui_ctx: egui::Context,
    egui_winit_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    wants_pointer: bool,
    saved_state: GameUiState,
    edit_mode: bool,
    /// When set, a modal captures the next key press to rebind this slot (tab, absolute_slot).
    capturing_key_for_slot: Option<(u16, u16)>,
    /// What is currently being dragged (hotbar slot or skill from skills window).
    dragging_from: Option<DragSource>,
    /// Maps skill_id → egui TextureId for registered sprite textures.
    skill_texture_cache: hashbrown::HashMap<u32, egui::TextureId>,
    /// Pending skill point allocations (skill IDs, may repeat). Cleared on confirm/reset.
    pending_skill_points: Vec<u32>,
    /// Maps cursor texture pointer → egui TextureId.
    cursor_texture_cache: hashbrown::HashMap<usize, egui::TextureId>,
    /// Draw data produced by [`Self::update`], consumed by [`Self::draw`].
    pending_output: Option<egui::FullOutput>,
}

impl GameUi {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat, window: &Window) -> Self {
        let egui_ctx = egui::Context::default();

        let saved_state: GameUiState = std::fs::read_to_string(GAME_UI_STATE_FILE)
            .ok()
            .and_then(|data| ron::from_str(&data).ok())
            .unwrap_or_default();

        let egui_winit_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui_ctx.viewport_id(),
            window,
            None,
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            device,
            surface_format,
            RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                dithering: true,
                ..Default::default()
            },
        );

        Self {
            egui_ctx,
            egui_winit_state,
            egui_renderer,
            wants_pointer: false,
            saved_state,
            edit_mode: false,
            capturing_key_for_slot: None,
            dragging_from: None,
            skill_texture_cache: hashbrown::HashMap::new(),
            pending_skill_points: Vec::new(),
            cursor_texture_cache: hashbrown::HashMap::new(),
            pending_output: None,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging_from.is_some()
    }

    pub fn toggle_skills_window(&mut self) {
        self.saved_state.show_skills_window = !self.saved_state.show_skills_window;
    }

    pub fn save_state(&self) {
        if let Some(parent) = PathBuf::from(GAME_UI_STATE_FILE).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(data) = ron::to_string(&self.saved_state) {
            let _ = std::fs::write(GAME_UI_STATE_FILE, data);
        }
    }

    pub fn handle_event(&mut self, window: &Window, event: &winit::event::WindowEvent) -> egui_winit::EventResponse {
        self.egui_winit_state.on_window_event(window, event)
    }

    pub fn wants_pointer_input(&self) -> bool {
        self.wants_pointer
    }

    /// Run the egui UI logic: layout, input handling, and action collection.
    ///
    /// Returns any game actions produced by user interaction. The resulting
    /// draw data is stored internally and consumed by [`Self::draw`].
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        window: &Window,
        status_effects: &[SharedStatusEffect],
        hotbar: &Hotbar,
        extended_tab0: &[Option<HotbarSlotContent>],
        extended_tab1: &[Option<HotbarSlotContent>],
        library: &Library,
        hotbar_key_labels: &[String],
        skill_tree: &SkillTreeSnapshot<'_>,
        device: &wgpu::Device,
        cursor_info: Option<&CursorInfo>,
    ) -> Vec<GameUiAction> {
        let raw_input = self.egui_winit_state.take_egui_input(window);

        let mut actions = Vec::new();
        let mut saved_state = std::mem::take(&mut self.saved_state);
        let edit_mode = self.edit_mode;
        let mut toggle_edit = false;
        let mut capturing_key_for_slot = self.capturing_key_for_slot;
        let mut dragging_from = self.dragging_from.clone();

        let mut wants_pointer = false;
        let mut full_output = self.egui_ctx.run_ui(raw_input, |ctx| {
            ctx.global_style_mut(|style| style.interaction.tooltip_delay = 0.05);
            ctx.set_visuals(saved_state.theme.to_egui_visuals());

            // Dimmed background overlay in edit mode.
            if edit_mode {
                let screen = ctx.content_rect();
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Background,
                    egui::Id::new("edit_dim"),
                ));
                painter.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(120));
            }

            // Collect rects from each rendered panel for guide lines.
            let mut panel_rects: Vec<egui::Rect> = Vec::new();

            if let Some(rect) = Self::render_status_bar(ctx, status_effects, library, &mut saved_state, edit_mode) {
                panel_rects.push(rect);
            }

            // Render each enabled hotbar bar as an independent window.
            for bar_index in 0..MAX_BARS {
                if !saved_state.bars.get(bar_index).map_or(false, |b| b.enabled) {
                    continue;
                }
                if let Some(rect) = Self::render_hotbar_bar(
                    ctx, bar_index, hotbar, extended_tab0, extended_tab1,
                    &mut actions, &mut saved_state, edit_mode,
                    hotbar_key_labels, &mut capturing_key_for_slot,
                    &mut dragging_from, &self.skill_texture_cache,
                ) {
                    panel_rects.push(rect);
                }
            }

            // Render enabled floating slot buttons.
            while saved_state.floating_slots.len() < MAX_FLOATING {
                saved_state.floating_slots.push(FloatingSlotState::default());
            }
            for fi in 0..MAX_FLOATING {
                if !saved_state.floating_slots[fi].enabled {
                    continue;
                }
                if let Some(rect) = Self::render_floating_slot(
                    ctx, fi, hotbar, extended_tab0, extended_tab1,
                    &mut actions, &mut saved_state, edit_mode,
                    hotbar_key_labels, &mut capturing_key_for_slot,
                    &mut dragging_from, &self.skill_texture_cache,
                ) {
                    panel_rects.push(rect);
                }
            }

            // If a drag ended this frame without landing on a different slot, handle cleanup.
            // The drop handlers set dragging_from = None when a slot accepts the drop.
            // If we get here with dragging_from still set, no slot accepted it.
            if let Some(ref source) = dragging_from {
                if ctx.input(|i| i.pointer.any_released()) {
                    // Check if the pointer is over any hotbar panel — if so, the user
                    // released on the same cell, so keep the skill. If released outside
                    // all panels, clear the source slot (drag-away-to-remove).
                    let released_on_panel = ctx.input(|i| {
                        i.pointer.hover_pos().is_some_and(|pos| {
                            panel_rects.iter().any(|r| r.contains(pos))
                        })
                    });
                    if !released_on_panel {
                        if let DragSource::HotbarSlot { tab, slot } = source {
                            actions.push(GameUiAction::ClearHotbarSlot { tab: *tab, slot: *slot });
                        }
                    }
                    dragging_from = None;
                }
            }

            // Render a ghost icon at the cursor while dragging.
            if let Some(ref source) = dragging_from {
                if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("drag_ghost"),
                    ));
                    let ghost_size = 36.0;
                    let ghost_rect = egui::Rect::from_center_size(pos, egui::vec2(ghost_size, ghost_size));
                    painter.rect_filled(ghost_rect, 4.0, egui::Color32::from_black_alpha(180));
                    painter.rect_stroke(ghost_rect, 4.0, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(120)), egui::StrokeKind::Inside);

                    // Try to render sprite icon, fall back to letter.
                    let tex_id = match source {
                        DragSource::HotbarSlot { tab, slot } => {
                            let slot_content = Self::get_slot_content(*tab, *slot, hotbar, extended_tab0, extended_tab1);
                            match slot_content {
                                Some(HotbarSlotContent::Skill { skill, .. }) => {
                                    self.skill_texture_cache.get(&(skill.skill_id.0 as u32)).copied()
                                }
                                _ => None,
                            }
                        }
                        DragSource::SkillWindow { skill_id, .. } => {
                            self.skill_texture_cache.get(skill_id).copied()
                        }
                    };
                    let icon_rect = ghost_rect.shrink(3.0);
                    if let Some(tex_id) = tex_id {
                        painter.image(tex_id, icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    } else {
                        // Fallback to letter.
                        let (label, color) = match source {
                            DragSource::HotbarSlot { tab, slot } => {
                                let slot_content = Self::get_slot_content(*tab, *slot, hotbar, extended_tab0, extended_tab1);
                                match slot_content {
                                    Some(HotbarSlotContent::Skill { skill, .. }) => {
                                        (skill.skill_name.chars().next().unwrap_or('?').to_string(), saved_state.theme.skill_color32())
                                    }
                                    Some(HotbarSlotContent::Item { name, .. }) => {
                                        (name.chars().next().unwrap_or('?').to_string(), saved_state.theme.item_color32())
                                    }
                                    None => ("?".to_string(), egui::Color32::GRAY),
                                }
                            }
                            DragSource::SkillWindow { skill_name, .. } => {
                                (skill_name.chars().next().unwrap_or('?').to_string(), saved_state.theme.skill_color32())
                            }
                        };
                        painter.text(ghost_rect.center(), egui::Align2::CENTER_CENTER, &label, egui::FontId::proportional(ghost_size * 0.5), color);
                    }
                }
            }

            // Register any new skill sprite textures with egui (only check unregistered ones).
            for tab in &skill_tree.layout.tabs {
                for learnable in tab.skills.values() {
                    let sid = learnable.skill_id.0 as u32;
                    if !self.skill_texture_cache.contains_key(&sid) {
                        if let Some(ref sprite) = learnable.sprite {
                            if let Some(texture) = sprite.textures.first() {
                                let egui_tex = self.egui_renderer.register_native_texture(
                                    device,
                                    texture.get_texture_view(),
                                    wgpu::FilterMode::Linear,
                                );
                                self.skill_texture_cache.insert(sid, egui_tex);
                            }
                        }
                    }
                }
            }

            // Render the skills window.
            if !edit_mode {
                Self::render_skills_window(ctx, skill_tree, &saved_state.theme, &mut dragging_from, &mut saved_state.show_skills_window, &mut actions, &self.skill_texture_cache, &mut self.pending_skill_points);
            }

            toggle_edit = Self::render_edit_panel(ctx, edit_mode, &mut saved_state);

            if let Some(slot) = capturing_key_for_slot {
                Self::render_key_capture_modal(ctx, slot, &mut capturing_key_for_slot, &mut actions, &saved_state.theme);
            }

            if edit_mode {
                let alt_held = ctx.input(|i| i.modifiers.alt);
                let grid_size = saved_state.grid_size;
                let snap = saved_state.show_grid || alt_held;

                if snap {
                    // Snap status effects position.
                    if let Some(pos) = &mut saved_state.status_effects_pos {
                        pos[0] = (pos[0] / grid_size).round() * grid_size;
                        pos[1] = (pos[1] / grid_size).round() * grid_size;
                    }
                    // Snap each bar position.
                    for bar in &mut saved_state.bars {
                        if let Some(pos) = &mut bar.pos {
                            pos[0] = (pos[0] / grid_size).round() * grid_size;
                            pos[1] = (pos[1] / grid_size).round() * grid_size;
                        }
                    }
                    // Snap floating slot positions.
                    for fs in &mut saved_state.floating_slots {
                        if let Some(pos) = &mut fs.pos {
                            pos[0] = (pos[0] / grid_size).round() * grid_size;
                            pos[1] = (pos[1] / grid_size).round() * grid_size;
                        }
                    }
                }

                if saved_state.show_grid || alt_held {
                    Self::draw_grid(ctx, grid_size);
                }

                Self::draw_guide_lines_for_dragged(ctx, &panel_rects);
            }

            // Determine if the pointer is over any of our interactive panels.
            let pointer_over_panel = ctx.input(|i| {
                i.pointer.hover_pos().is_some_and(|pos| {
                    panel_rects.iter().any(|r| r.contains(pos))
                })
            });
            wants_pointer = ctx.egui_is_using_pointer()
                || pointer_over_panel
                || (saved_state.show_skills_window && ctx.is_pointer_over_egui())
                || edit_mode;

            // Always paint the game cursor via egui so it renders on top of everything.
            if let Some(cursor) = cursor_info {
                if let Some(mouse_pos) = ctx.input(|i| i.pointer.latest_pos()) {
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("game_cursor_layer"),
                    ));
                    for (texture, offset_x, offset_y, width, height) in &cursor.sprites {
                        let tex_id_key = std::sync::Arc::as_ptr(texture) as usize;
                        let egui_tex = *self.cursor_texture_cache.entry(tex_id_key).or_insert_with(|| {
                            self.egui_renderer.register_native_texture(
                                device,
                                texture.get_texture_view(),
                                wgpu::FilterMode::Nearest,
                            )
                        });
                        let pos = egui::pos2(
                            mouse_pos.x + offset_x - width * 0.5,
                            mouse_pos.y + offset_y - height * 0.5,
                        );
                        let rect = egui::Rect::from_min_size(pos, egui::vec2(*width, *height));
                        painter.image(
                            egui_tex,
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                }
            }
        });

        self.capturing_key_for_slot = capturing_key_for_slot;
        self.dragging_from = dragging_from;

        if toggle_edit {
            self.edit_mode = !self.edit_mode;
            if !self.edit_mode {
                self.save_state();
            }
        }

        self.saved_state = saved_state;
        self.wants_pointer = wants_pointer;

        let platform_output = std::mem::take(&mut full_output.platform_output);
        self.egui_winit_state
            .handle_platform_output(window, platform_output);

        self.pending_output = Some(full_output);

        actions
    }

    /// Tessellate and submit the draw data produced by the last [`Self::update`]
    /// call. Returns a GPU command buffer ready for submission.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame_view: &wgpu::TextureView,
        window_size: [u32; 2],
    ) -> Option<wgpu::CommandBuffer> {
        let full_output = self.pending_output.take()?;

        let tris = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, image_delta) in &full_output.textures_delta.set {
            self.egui_renderer.update_texture(device, queue, *id, image_delta);
        }

        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: window_size,
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("game ui encoder"),
        });

        self.egui_renderer.update_buffers(device, queue, &mut encoder, &tris, &screen_descriptor);

        {
            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("game ui render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut render_pass = render_pass.forget_lifetime();
            self.egui_renderer.render(&mut render_pass, &tris, &screen_descriptor);
        }

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        Some(encoder.finish())
    }

    // ── Edit mode panel ──────────────────────────────────────

    fn render_edit_panel(ctx: &egui::Context, edit_mode: bool, state: &mut GameUiState) -> bool {
        let mut toggled = false;
        let theme = &state.theme;
        let accent = theme.accent_color32();
        let secondary_accent = theme.secondary_accent_color32();
        let panel_bg = theme.panel_bg();
        let text = theme.text32();
        let text_muted = theme.text_muted32();
        let btn_inactive = theme.button_inactive32();
        let border = theme.border32();

        if !edit_mode {
            egui::Area::new(egui::Id::new("edit_mode_toggle"))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-8.0, -8.0))
                .show(ctx, |ui| {
                    let button = egui::Button::new(
                        egui::RichText::new("Edit UI")
                            .color(text)
                            .size(11.0),
                    )
                    .fill(theme.controls_bg());

                    if ui.add(button).clicked() {
                        toggled = true;
                    }
                });
        } else {
            // Movable edit panel window.
            egui::Window::new("edit_panel")
                .title_bar(false)
                .resizable(false)
                .default_pos(egui::pos2(
                    ctx.content_rect().center().x - 120.0,
                    ctx.content_rect().center().y - 100.0,
                ))
                .movable(true)
                .order(egui::Order::Foreground)
                .frame(
                    egui::Frame::NONE
                        .fill(panel_bg)
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(14))
                        .stroke(egui::Stroke::new(1.0, border)),
                )
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 60.0).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Edit UI Layout")
                                .color(text)
                                .size(16.0)
                                .strong(),
                        );

                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("Drag windows to reposition.")
                                .color(text_muted)
                                .size(11.0),
                        );

                        ui.add_space(8.0);

                        // Grid size control with show/hide toggle.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;

                            // Grid on/off toggle.
                            let (toggle_fill, toggle_text) = if state.show_grid {
                                (accent, egui::Color32::WHITE)
                            } else {
                                (btn_inactive, text_muted)
                            };
                            let toggle_label = if state.show_grid { "Grid: On" } else { "Grid: Off" };
                            let toggle_btn = egui::Button::new(
                                egui::RichText::new(toggle_label).color(toggle_text).size(12.0),
                            )
                            .fill(toggle_fill)
                            .min_size(egui::vec2(56.0, 18.0));
                            if ui.add(toggle_btn).clicked() {
                                state.show_grid = !state.show_grid;
                            }

                            let btn = |label: &str| {
                                egui::Button::new(
                                    egui::RichText::new(label).color(text).size(12.0),
                                )
                                .fill(btn_inactive)
                                .min_size(egui::vec2(20.0, 18.0))
                            };
                            if ui.add(btn("\u{2212}")).clicked() {
                                state.grid_size = (state.grid_size - 5.0).max(5.0);
                            }
                            ui.label(
                                egui::RichText::new(format!("{}px", state.grid_size as u32))
                                    .color(text)
                                    .size(12.0),
                            );
                            if ui.add(btn("+")).clicked() {
                                state.grid_size = (state.grid_size + 5.0).min(100.0);
                            }
                        });

                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // Hotbar bar toggles — numbered buttons.
                        ui.label(
                            egui::RichText::new("Bars (10 slots each)")
                                .color(text)
                                .size(13.0)
                                .strong(),
                        );
                        ui.add_space(4.0);

                        // Ensure we have enough bar state entries.
                        while state.bars.len() < MAX_BARS {
                            state.bars.push(HotbarBarState::default());
                        }

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for i in 0..MAX_BARS {
                                let enabled = state.bars[i].enabled;
                                let (fill, txt) = if enabled {
                                    (accent, egui::Color32::WHITE)
                                } else {
                                    (btn_inactive, text_muted)
                                };
                                let btn = egui::Button::new(
                                    egui::RichText::new(format!("{}", i + 1))
                                        .color(txt)
                                        .size(14.0),
                                )
                                .fill(fill)
                                .min_size(egui::vec2(28.0, 24.0));
                                if ui.add(btn).on_hover_text(bar_label(i)).clicked() {
                                    state.bars[i].enabled = !enabled;
                                }
                            }
                        });

                        ui.add_space(8.0);

                        // Floating slot toggles.
                        ui.label(
                            egui::RichText::new("Individual Slots (31-38)")
                                .color(text)
                                .size(13.0)
                                .strong(),
                        );
                        ui.add_space(4.0);

                        while state.floating_slots.len() < MAX_FLOATING {
                            state.floating_slots.push(FloatingSlotState::default());
                        }

                        // Tab 0 floating slots (indices 0-7 → tab 0, slots 30-37).
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            ui.label(egui::RichText::new("T0:").color(text_muted).size(11.0));
                            for i in 0..8 {
                                let enabled = state.floating_slots[i].enabled;
                                let (fill, txt) = if enabled {
                                    (secondary_accent, egui::Color32::WHITE)
                                } else {
                                    (btn_inactive, text_muted)
                                };
                                let btn = egui::Button::new(
                                    egui::RichText::new(format!("{}", 31 + i)).color(txt).size(10.0),
                                )
                                .fill(fill)
                                .min_size(egui::vec2(24.0, 20.0));
                                if ui.add(btn).clicked() {
                                    state.floating_slots[i].enabled = !enabled;
                                }
                            }
                        });
                        // Tab 1 floating slots (indices 8-15 → tab 1, slots 30-37).
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            ui.label(egui::RichText::new("T1:").color(text_muted).size(11.0));
                            for i in 8..16 {
                                let enabled = state.floating_slots[i].enabled;
                                let (fill, txt) = if enabled {
                                    (secondary_accent, egui::Color32::WHITE)
                                } else {
                                    (btn_inactive, text_muted)
                                };
                                let btn = egui::Button::new(
                                    egui::RichText::new(format!("{}", 31 + i - 8)).color(txt).size(10.0),
                                )
                                .fill(fill)
                                .min_size(egui::vec2(24.0, 20.0));
                                if ui.add(btn).clicked() {
                                    state.floating_slots[i].enabled = !enabled;
                                }
                            }
                        });

                        // ── Theme section ──
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        Self::render_theme_editor(ui, state);

                        ui.add_space(10.0);

                        let done_btn = egui::Button::new(
                            egui::RichText::new("Done")
                                .color(egui::Color32::WHITE)
                                .size(14.0),
                        )
                        .fill(accent)
                        .min_size(egui::vec2(80.0, 28.0));

                        if ui.add(done_btn).clicked() {
                            toggled = true;
                        }
                    });
                    });
                });
        }

        toggled
    }

    // ── Theme editor ────────────────────────────────────────────

    fn render_theme_editor(ui: &mut egui::Ui, state: &mut GameUiState) {
        let accent = state.theme.accent_color32();
        let text = state.theme.text32();
        let text_muted = state.theme.text_muted32();
        let btn_inactive = state.theme.button_inactive32();

        ui.label(
            egui::RichText::new("Theme")
                .color(text)
                .size(13.0)
                .strong(),
        );
        ui.add_space(4.0);

        // ── Theme selector ──
        let custom_themes = list_custom_themes();
        let current_label = state.theme_selection.display_name();
        let is_modified = match &state.theme_selection {
            ThemeSelection::BuiltIn(preset) => state.theme != preset.theme(),
            ThemeSelection::Custom(name) => {
                load_custom_theme(name).map_or(true, |saved| state.theme != saved)
            }
        };
        let display = if is_modified {
            format!("{current_label} *")
        } else {
            current_label.clone()
        };

        egui::ComboBox::from_id_salt("theme_selector")
            .selected_text(egui::RichText::new(&display).color(text).size(12.0))
            .width(140.0)
            .show_ui(ui, |ui| {
                for preset in BuiltInTheme::ALL {
                    let selected = matches!(&state.theme_selection, ThemeSelection::BuiltIn(p) if *p == *preset);
                    if ui.selectable_label(selected, preset.label()).clicked() {
                        state.theme = preset.theme();
                        state.theme_selection = ThemeSelection::BuiltIn(*preset);
                    }
                }
                for name in &custom_themes {
                    let selected = matches!(&state.theme_selection, ThemeSelection::Custom(n) if n == name);
                    if ui.selectable_label(selected, name).clicked() {
                        if let Some(loaded) = load_custom_theme(name) {
                            state.theme = loaded;
                            state.theme_selection = ThemeSelection::Custom(name.clone());
                        }
                    }
                }
            });

        ui.add_space(4.0);

        // ── Action buttons ──
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            let small_btn = |label: &str, fill: egui::Color32| {
                egui::Button::new(
                    egui::RichText::new(label).color(text).size(10.0),
                )
                .fill(fill)
                .min_size(egui::vec2(0.0, 18.0))
            };

            if ui.add(small_btn("Reset", btn_inactive)).clicked() {
                match &state.theme_selection {
                    ThemeSelection::BuiltIn(preset) => {
                        state.theme = preset.theme();
                    }
                    ThemeSelection::Custom(name) => {
                        if let Some(saved) = load_custom_theme(name) {
                            state.theme = saved;
                        }
                    }
                }
            }

            if ui.add(small_btn("Duplicate", btn_inactive)).clicked() {
                let base_name = state.theme_selection.display_name();
                let mut copy_name = format!("{base_name} (copy)");
                let existing = list_custom_themes();
                let mut n = 2;
                while existing.contains(&copy_name) {
                    copy_name = format!("{base_name} (copy {n})");
                    n += 1;
                }
                save_custom_theme(&copy_name, &state.theme);
                state.theme_selection = ThemeSelection::Custom(copy_name.clone());
                state.save_theme_name = copy_name;
            }

            if let ThemeSelection::Custom(name) = &state.theme_selection {
                let name = name.clone();
                if ui
                    .add(small_btn("Delete", egui::Color32::from_rgb(160, 50, 50)))
                    .clicked()
                {
                    delete_custom_theme(&name);
                    state.theme = GameUiTheme::dark();
                    state.theme_selection = ThemeSelection::BuiltIn(BuiltInTheme::Dark);
                }
            }
        });

        ui.add_space(4.0);

        // ── Save As New ──
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let response = ui.add(
                egui::TextEdit::singleline(&mut state.save_theme_name)
                    .desired_width(100.0)
                    .hint_text("Theme name")
                    .font(egui::FontId::proportional(11.0)),
            );
            let name_valid = !state.save_theme_name.trim().is_empty();
            let save_btn = egui::Button::new(
                egui::RichText::new("Save").color(egui::Color32::WHITE).size(10.0),
            )
            .fill(if name_valid { accent } else { btn_inactive })
            .min_size(egui::vec2(0.0, 18.0));
            if ui.add_enabled(name_valid, save_btn).clicked() {
                let name = state.save_theme_name.trim().to_owned();
                save_custom_theme(&name, &state.theme);
                state.theme_selection = ThemeSelection::Custom(name);
            }
            let _ = response;
        });

        ui.add_space(4.0);

        // ── Customize section ──
        egui::CollapsingHeader::new(
            egui::RichText::new("Customize")
                .color(text_muted)
                .size(12.0),
        )
        .id_salt("theme_customize")
        .show(ui, |ui| {
            Self::render_theme_customize(ui, &mut state.theme);
        });
    }

    fn render_theme_customize(ui: &mut egui::Ui, theme: &mut GameUiTheme) {
        ui.spacing_mut().item_spacing.y = 3.0;

        // Copy label color to avoid borrow conflict with &mut theme.
        let lbl = GameUiTheme::rgb(theme.text_muted);
        let hdr = GameUiTheme::rgb(theme.text_color);

        macro_rules! section {
            ($ui:expr, $title:expr, $id:expr, $body:expr) => {
                egui::CollapsingHeader::new(
                    egui::RichText::new($title).color(hdr).size(11.0),
                )
                .id_salt($id)
                .show($ui, $body);
            };
        }

        // ── Backgrounds ──
        section!(ui, "Backgrounds", "theme_bg", |ui: &mut egui::Ui| {
            edit_rgba(ui, "Bar", &mut theme.bar_background, lbl);
            edit_rgba(ui, "Slot", &mut theme.slot_background, lbl);
            edit_rgba(ui, "Slot border", &mut theme.slot_border, lbl);
            edit_rgba(ui, "Panel", &mut theme.panel_background, lbl);
            edit_rgba(ui, "Button inactive", &mut theme.button_inactive, lbl);
            edit_rgba(ui, "Border/stroke", &mut theme.border_color, lbl);
        });

        // ── Shape ──
        section!(ui, "Shape", "theme_rounding", |ui: &mut egui::Ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Bar radius").color(lbl).size(10.0));
                ui.add(egui::Slider::new(&mut theme.bar_corner_radius, 0.0..=20.0).fixed_decimals(1));
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Slot radius").color(lbl).size(10.0));
                ui.add(egui::Slider::new(&mut theme.slot_corner_radius, 0.0..=20.0).fixed_decimals(1));
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Border width").color(lbl).size(10.0));
                ui.add(egui::Slider::new(&mut theme.slot_border_width, 0.0..=4.0).fixed_decimals(1));
            });
        });

        // ── Text ──
        section!(ui, "Text", "theme_text", |ui: &mut egui::Ui| {
            edit_rgb(ui, "Text color", &mut theme.text_color, lbl);
            edit_rgb(ui, "Muted text", &mut theme.text_muted, lbl);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Text scale").color(lbl).size(10.0));
                ui.add(egui::Slider::new(&mut theme.slot_text_scale, 0.5..=2.0).fixed_decimals(2));
            });
        });

        // ── Content Colors ──
        section!(ui, "Content Colors", "theme_colors", |ui: &mut egui::Ui| {
            edit_rgb(ui, "Skill", &mut theme.skill_color, lbl);
            edit_rgb(ui, "Item", &mut theme.item_color, lbl);
            edit_rgb(ui, "Accent", &mut theme.accent_color, lbl);
            edit_rgb(ui, "Secondary", &mut theme.secondary_accent_color, lbl);
            edit_rgb(ui, "Drop target", &mut theme.drop_target_color, lbl);
        });

        // ── Status Effects ──
        section!(ui, "Status Effects", "theme_effects", |ui: &mut egui::Ui| {
            edit_rgb(ui, "Buff", &mut theme.buff_color, lbl);
            edit_rgb(ui, "Debuff", &mut theme.debuff_color, lbl);
            edit_rgb(ui, "Toggle", &mut theme.toggle_color, lbl);
            edit_rgb(ui, "Unknown", &mut theme.unknown_effect_color, lbl);
        });
    }

    // ── Skills window ────────────────────────────────────────

    const SKILL_TREE_COLUMNS: usize = 7;

    /// Recursively collect all skill IDs needed to bring `skill_id` to `target_level`,
    /// respecting dependencies. Appends to `out`. Returns remaining points.
    fn collect_points_for_skill(
        skill_id: u32,
        target_level: u16,
        all_skills: &hashbrown::HashMap<u32, &crate::state::skills::LearnableSkill>,
        effective_levels: &hashbrown::HashMap<u32, u16>,
        out: &mut Vec<u32>,
        mut remaining: u32,
    ) -> u32 {
        let current = effective_levels.get(&skill_id).copied().unwrap_or(0)
            + out.iter().filter(|&&id| id == skill_id).count() as u16;
        if current >= target_level || remaining == 0 {
            return remaining;
        }
        // First, satisfy requirements.
        if let Some(skill) = all_skills.get(&skill_id) {
            for (req_id, req_lvl) in &skill.required_skills {
                remaining = Self::collect_points_for_skill(req_id.0 as u32, req_lvl.0, all_skills, effective_levels, out, remaining);
                if remaining == 0 {
                    return 0;
                }
            }
        }
        // Then add points for this skill.
        let needed = (target_level - current) as u32;
        let can_add = needed.min(remaining);
        for _ in 0..can_add {
            out.push(skill_id);
        }
        remaining - can_add
    }

    /// Recursively collect ALL ancestor skill IDs (full dependency tree).
    fn collect_all_requirements(
        skill_id: u32,
        all_skills: &hashbrown::HashMap<u32, &crate::state::skills::LearnableSkill>,
        out: &mut hashbrown::HashMap<u32, u16>, // skill_id → required_level
    ) {
        if let Some(skill) = all_skills.get(&skill_id) {
            for (req_id, req_lvl) in &skill.required_skills {
                let rid = req_id.0 as u32;
                let rlvl = req_lvl.0;
                let entry = out.entry(rid).or_insert(0);
                if rlvl > *entry {
                    *entry = rlvl;
                }
                Self::collect_all_requirements(rid, all_skills, out);
            }
        }
    }

    fn render_skills_window(
        ctx: &egui::Context,
        skill_tree: &SkillTreeSnapshot,
        theme: &GameUiTheme,
        dragging_from: &mut Option<DragSource>,
        show: &mut bool,
        actions: &mut Vec<GameUiAction>,
        texture_cache: &hashbrown::HashMap<u32, egui::TextureId>,
        pending_points: &mut Vec<u32>,
    ) {
        // Toggle button.
        egui::Area::new(egui::Id::new("skills_toggle"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-8.0, -32.0))
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let btn = egui::Button::new(
                    egui::RichText::new("Skills").color(theme.text32()).size(11.0),
                )
                .fill(theme.controls_bg());
                if ui.add(btn).clicked() {
                    *show = !*show;
                }
            });

        if !*show {
            return;
        }

        // Build global lookups — zero-copy, just references.
        let all_skills: hashbrown::HashMap<u32, &crate::state::skills::LearnableSkill> = skill_tree.layout.tabs.iter()
            .flat_map(|tab| tab.skills.values())
            .map(|s| (s.skill_id.0 as u32, s))
            .collect();

        // Build learned level lookup from server-side data.
        let learned_lookup: hashbrown::HashMap<u32, &crate::state::skills::LearnedSkill> = skill_tree.learned_skills.iter()
            .map(|ls| (ls.skill_id.0 as u32, ls))
            .collect();

        // Compute effective levels (learned + pending).
        let mut effective_levels: hashbrown::HashMap<u32, u16> = hashbrown::HashMap::new();
        for (&sid, learned) in &learned_lookup {
            effective_levels.insert(sid, learned.skill_level.0);
        }
        for &sid in pending_points.iter() {
            *effective_levels.entry(sid).or_insert(0) += 1;
        }

        let points_spent = pending_points.len() as u32;
        let points_available = skill_tree.available_skill_points.saturating_sub(points_spent);
        let has_pending = !pending_points.is_empty();

        // Hovered skill from previous frame.
        let hover_mem_id = egui::Id::new("skills_hovered_id");
        let prev_hovered: Option<u32> = ctx.data(|d| d.get_temp(hover_mem_id)).flatten();

        // Build full recursive highlight set. Only include requirements with MISSING levels.
        let mut highlighted: hashbrown::HashMap<u32, Option<u16>> = hashbrown::HashMap::new();
        if let Some(hid) = prev_hovered {
            highlighted.insert(hid, None);
            // Collect full recursive requirement tree.
            let mut all_reqs: hashbrown::HashMap<u32, u16> = hashbrown::HashMap::new();
            Self::collect_all_requirements(hid, &all_skills, &mut all_reqs);
            for (req_id, req_lvl) in all_reqs {
                let eff = effective_levels.get(&req_id).copied().unwrap_or(0);
                if eff < req_lvl {
                    // Missing levels — highlight with required level.
                    highlighted.insert(req_id, Some(req_lvl));
                }
            }
            // Only show the requirement tree (ancestors), not forward dependents.
        }

        let highlighted_tab_indices: hashbrown::HashSet<usize> = skill_tree.layout.tabs.iter()
            .enumerate()
            .filter(|(_, tab)| tab.skills.values().any(|s| highlighted.contains_key(&(s.skill_id.0 as u32))))
            .map(|(i, _)| i)
            .collect();

        // Fixed width to fit the 7-column grid; vertically resizable.
        let grid_width = Self::SKILL_TREE_COLUMNS as f32 * (44.0 + 10.0) - 10.0;
        let window_width = grid_width + 40.0; // inner margin + scrollbar + padding
        let screen_height = ctx.content_rect().height();
        let default_height = (screen_height - 40.0).max(200.0); // fill screen minus a small margin
        egui::Window::new("Skills")
            .resizable([false, true])
            .collapsible(false)
            .default_size(egui::vec2(window_width, default_height))
            .frame(
                egui::Frame::NONE
                    .fill(theme.panel_bg())
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::same(10))
                    .stroke(egui::Stroke::new(1.0, theme.border32())),
            )
            .show(ctx, |ui| {
                if skill_tree.layout.tabs.is_empty() {
                    ui.label(egui::RichText::new("No skill data available.").color(theme.text_muted32()).size(12.0).italics());
                    return;
                }

                // ── Skill points header ──
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Skill Points: {}", points_available)).color(theme.text32()).size(13.0));
                    if has_pending {
                        ui.label(egui::RichText::new(format!("({} pending)", points_spent)).color(theme.accent_color32()).size(12.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if has_pending {
                            if ui.button("Reset").clicked() {
                                pending_points.clear();
                            }
                            if ui.button("Confirm").clicked() {
                                actions.push(GameUiAction::LevelUpSkills { skill_ids: pending_points.clone() });
                                pending_points.clear();
                            }
                        }
                    });
                });
                ui.add_space(4.0);

                // ── Tabs ──
                let _ = egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut hovered_skill_id: Option<u32> = None;

                    for (tab_idx, tab) in skill_tree.layout.tabs.iter().enumerate() {
                        let tab_has_active_highlight = highlighted_tab_indices.contains(&tab_idx) && prev_hovered.is_some();
                        let header_color = if tab_has_active_highlight { theme.accent_color32() } else { theme.text32() };

                        let header_text = if tab_has_active_highlight {
                            let count = tab.skills.values().filter(|s| highlighted.contains_key(&(s.skill_id.0 as u32))).count();
                            if count > 0 { format!("{} ({})", tab.name, count) } else { tab.name.clone() }
                        } else {
                            tab.name.clone()
                        };

                        egui::CollapsingHeader::new(
                            egui::RichText::new(&header_text).color(header_color).size(16.0).strong(),
                        )
                        .id_salt(egui::Id::new("skill_tab").with(tab_idx))
                        .default_open(true)
                        .show(ui, |ui| {
                            Self::render_skill_tab(
                                ui, ctx, tab, theme, dragging_from,
                                texture_cache, &mut hovered_skill_id,
                                &highlighted, &effective_levels, &all_skills,
                                &learned_lookup, pending_points, points_available,
                            );
                        });
                    }

                    ctx.data_mut(|d| d.insert_temp(hover_mem_id, hovered_skill_id));
                });
            });
    }

    fn render_skill_tab(
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        tab: &crate::state::skills::SkillTabLayout,
        theme: &GameUiTheme,
        dragging_from: &mut Option<DragSource>,
        texture_cache: &hashbrown::HashMap<u32, egui::TextureId>,
        hovered_skill_id: &mut Option<u32>,
        highlighted: &hashbrown::HashMap<u32, Option<u16>>,
        effective_levels: &hashbrown::HashMap<u32, u16>,
        all_skills: &hashbrown::HashMap<u32, &crate::state::skills::LearnableSkill>,
        learned_lookup: &hashbrown::HashMap<u32, &crate::state::skills::LearnedSkill>,
        pending_points: &mut Vec<u32>,
        points_available: u32,
    ) {
        if tab.skills.is_empty() {
            ui.label(egui::RichText::new("No skills in this tree.").color(theme.text_muted32()).size(11.0).italics());
            return;
        }

        // Build a flat view of skills with derived data for rendering.
        struct SkillView<'a> {
            skill_id: u32,
            skill_name: &'a str,
            grid_position: usize,
            max_level: u16,
            can_select_level: bool,
            is_passive: bool,
            required_skills: &'a hashbrown::HashMap<korangar_simulation::SkillId, korangar_simulation::SkillLevel>,
            spell_point_cost: u16,
            upgradable: bool,
        }
        let skill_views: Vec<SkillView<'_>> = tab.skills.iter().map(|(&grid_pos, learnable)| {
            let sid = learnable.skill_id.0 as u32;
            let learned = learned_lookup.get(&sid);
            SkillView {
                skill_id: sid,
                skill_name: &learnable.skill_name,
                grid_position: grid_pos,
                max_level: learnable.maximum_level.0,
                can_select_level: learnable.can_select_level,
                is_passive: learned.map(|l| l.skill_type == korangar_simulation::SkillType::Passive).unwrap_or(false),
                required_skills: &learnable.required_skills,
                spell_point_cost: learned.map(|l| l.spell_point_cost).unwrap_or(0),
                upgradable: learned.map(|l| l.upgradable).unwrap_or(false),
            }
        }).collect();

        let cell_size = 44.0;
        let label_height = 14.0;
        let cell_spacing_x = 10.0;
        let cell_spacing_y = 10.0 + label_height;
        let cell_step_x = cell_size + cell_spacing_x;
        let cell_step_y = cell_size + cell_spacing_y;
        let cols = Self::SKILL_TREE_COLUMNS;

        let max_pos = skill_views.iter().map(|s| s.grid_position).max().unwrap_or(0);
        let row_count = max_pos / cols + 1;

        let grid_width = cols as f32 * cell_step_x - cell_spacing_x;
        let grid_height = row_count as f32 * cell_step_y - cell_spacing_y + label_height;

        let (grid_rect, _) = ui.allocate_exact_size(egui::vec2(grid_width, grid_height), egui::Sense::hover());
        let painter = ui.painter();
        let accent = theme.accent_color32();
        let has_highlight = !highlighted.is_empty();

        for skill in &skill_views {
            let col = skill.grid_position % cols;
            let row = skill.grid_position / cols;
            let cell_min = egui::pos2(
                grid_rect.min.x + col as f32 * cell_step_x,
                grid_rect.min.y + row as f32 * cell_step_y,
            );
            let rect = egui::Rect::from_min_size(cell_min, egui::vec2(cell_size, cell_size));

            let eff_level = effective_levels.get(&skill.skill_id).copied().unwrap_or(0);
            let is_learned = eff_level > 0;
            let has_pending_for_this = pending_points.iter().any(|&id| id == skill.skill_id);
            let can_level_up = eff_level < skill.max_level && points_available > 0;

            // All skills are interactive (click to spend, or drag if learned).
            let response = ui.interact(rect, egui::Id::new("skill_cell").with(skill.skill_id), egui::Sense::click_and_drag());

            // Drag (only for learned, non-passive skills).
            if is_learned && !skill.is_passive && response.drag_started() {
                *dragging_from = Some(DragSource::SkillWindow {
                    skill_id: skill.skill_id,
                    skill_level: eff_level,
                    skill_name: skill.skill_name.to_string(),
                });
            }

            // Click to spend points.
            if response.clicked() && can_level_up {
                let target = eff_level + 1;
                let mut new_points = Vec::new();
                Self::collect_points_for_skill(
                    skill.skill_id, target, all_skills, effective_levels,
                    &mut new_points, points_available,
                );
                pending_points.extend(new_points);
            }

            if response.hovered() {
                *hovered_skill_id = Some(skill.skill_id);
            }

            let hover_id = response.id.with("hover");
            let is_hovered = response.hovered();
            let hover_t = ctx.animate_bool_with_time(hover_id, is_hovered, 0.15);

            let is_in_chain = highlighted.contains_key(&skill.skill_id);
            let is_missing_req = matches!(highlighted.get(&skill.skill_id), Some(Some(_)));
            // Gentle dim for non-chain skills; requirements and hovered skill stay full brightness.
            let dimmed_by_highlight = has_highlight && !is_in_chain && !has_pending_for_this;
            let alpha_mul = if is_in_chain || has_pending_for_this {
                1.0  // requirements and pending always full
            } else if dimmed_by_highlight {
                0.6  // gentle dim, still visible
            } else if is_learned {
                1.0
            } else {
                0.7  // unlearned skills still fairly visible
            };

            let req_red = egui::Color32::from_rgb(200, 60, 60);

            // Background — noticeable green tint for skills with pending points.
            let pending_bg = egui::Color32::from_rgba_unmultiplied(80, 200, 80, 50);
            let bg = if has_pending_for_this {
                pending_bg
            } else {
                theme.slot_bg_animated(hover_t, 0.0, alpha_mul)
            };
            painter.rect_filled(rect, theme.slot_corner_radius, bg);

            // Glow for highlighted/pending skills.
            if has_pending_for_this {
                // Green glow + green border for pending.
                let glow_rect = rect.expand(3.0);
                let pending_glow = egui::Color32::from_rgba_unmultiplied(60, 200, 60, 120);
                painter.rect_filled(glow_rect, theme.slot_corner_radius + 3.0, pending_glow);
                painter.rect_filled(rect, theme.slot_corner_radius, pending_bg);
                painter.rect_stroke(rect, theme.slot_corner_radius, egui::Stroke::new(1.5, egui::Color32::from_rgb(60, 190, 60)), egui::StrokeKind::Inside);
            } else if is_in_chain && has_highlight {
                let glow_rect = rect.expand(3.0);
                let glow_c = if is_missing_req { req_red } else { accent };
                let glow_color = egui::Color32::from_rgba_unmultiplied(glow_c.r(), glow_c.g(), glow_c.b(), 80);
                painter.rect_filled(glow_rect, theme.slot_corner_radius + 3.0, glow_color);
                painter.rect_filled(rect, theme.slot_corner_radius, bg);
            }
            let border_color = theme.slot_border_animated(hover_t, 0.0, alpha_mul);
            let border_width = theme.slot_border_width + hover_t;
            painter.rect_stroke(rect, theme.slot_corner_radius, egui::Stroke::new(border_width, border_color), egui::StrokeKind::Inside);

            // Icon.
            let icon_rect = rect.shrink(5.0);
            if let Some(&tex_id) = texture_cache.get(&skill.skill_id) {
                let tint_alpha = (255.0 * alpha_mul) as u8;
                let tint = egui::Color32::from_white_alpha(tint_alpha);
                painter.image(tex_id, icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
            } else {
                let initial = skill.skill_name.chars().next().unwrap_or('?').to_string();
                let [r, g, b] = theme.skill_color;
                let color = egui::Color32::from_rgba_unmultiplied(r, g, b, (255.0 * alpha_mul) as u8);
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, &initial, egui::FontId::proportional(cell_size * 0.45), color);
            }

            // Red underline for missing requirements.
            if is_missing_req {
                let line_y = rect.max.y + 1.0;
                let margin = 4.0;
                painter.line_segment(
                    [egui::pos2(rect.min.x + margin, line_y), egui::pos2(rect.max.x - margin, line_y)],
                    egui::Stroke::new(2.0, req_red),
                );
            }

            // Level label below the cell.
            let level_y = rect.max.y + 3.0;
            let pending_count = pending_points.iter().filter(|&&id| id == skill.skill_id).count() as u16;
            let pending_green_text = egui::Color32::from_rgb(20, 170, 20);
            if pending_count > 0 {
                // Show "3/10 (+3)" — faux-bold by drawing twice with 0.5px offset.
                let base_text = format!("{}/{}", eff_level, skill.max_level);
                let plus_text = format!(" (+{})", pending_count);
                let font = egui::FontId::proportional(13.0);
                let base_galley = painter.layout_no_wrap(base_text.clone(), font.clone(), theme.text32());
                let plus_galley = painter.layout_no_wrap(plus_text.clone(), font.clone(), pending_green_text);
                let total_width = base_galley.size().x + plus_galley.size().x;
                let start_x = rect.center().x - total_width * 0.5;
                let base_pos = egui::pos2(start_x, level_y);
                let plus_pos = egui::pos2(start_x + base_galley.size().x, level_y);
                let bold_offset = egui::vec2(0.5, 0.0);
                // Draw twice for faux-bold.
                painter.text(base_pos, egui::Align2::LEFT_TOP, &base_text, font.clone(), theme.text32());
                painter.text(base_pos + bold_offset, egui::Align2::LEFT_TOP, &base_text, font.clone(), theme.text32());
                painter.text(plus_pos, egui::Align2::LEFT_TOP, &plus_text, font.clone(), pending_green_text);
                painter.text(plus_pos + bold_offset, egui::Align2::LEFT_TOP, &plus_text, font, pending_green_text);
            } else {
                let level_text = format!("{}/{}", eff_level, skill.max_level);
                let level_color = if is_missing_req {
                    req_red
                } else if eff_level > 0 {
                    theme.text32()
                } else {
                    theme.text_muted32()
                };
                painter.text(egui::pos2(rect.center().x, level_y), egui::Align2::CENTER_TOP, &level_text, egui::FontId::proportional(12.0), level_color);
            }

            // Requirement badge when highlighted as missing.
            if let Some(Some(req_lvl)) = highlighted.get(&skill.skill_id) {
                let badge_text = format!("Need {}", req_lvl);
                let font = egui::FontId::proportional(12.0);
                let galley = painter.layout_no_wrap(badge_text.clone(), font.clone(), req_red);
                let badge_center = egui::pos2(rect.center().x, rect.min.y - galley.size().y * 0.5 - 3.0);
                let badge_rect = egui::Rect::from_center_size(badge_center, galley.size()).expand2(egui::vec2(5.0, 2.0));
                painter.rect_filled(badge_rect, 4.0, req_red);
                painter.text(badge_center, egui::Align2::CENTER_CENTER, &badge_text, font, egui::Color32::WHITE);
            }

            // Tooltip.
            response.on_hover_ui(|ui| {
                ui.set_max_width(220.0);
                ui.label(egui::RichText::new(skill.skill_name).size(14.0));
                ui.label(format!("Level: {} / {}", eff_level, skill.max_level));
                if is_learned {
                    if skill.is_passive {
                        ui.label(egui::RichText::new("Passive").italics());
                    } else {
                        ui.label(format!("SP Cost: {}", skill.spell_point_cost));
                    }
                    if skill.can_select_level {
                        ui.label(egui::RichText::new("Supports level selection").italics());
                    }
                    if skill.upgradable && eff_level < skill.max_level {
                        ui.label(egui::RichText::new("Click to level up").italics());
                    }
                    if !skill.is_passive {
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new("Drag to hotbar to assign").italics());
                    }
                } else {
                    ui.label(egui::RichText::new("Not yet learned").italics());
                    if can_level_up {
                        ui.label(egui::RichText::new("Click to learn").italics());
                    }
                    if !skill.required_skills.is_empty() {
                        ui.add_space(2.0);
                        ui.label("Requires:");
                        for (req_id, req_lvl) in skill.required_skills {
                            let rid = req_id.0 as u32;
                            let rlvl = req_lvl.0;
                            let req_name = all_skills.get(&rid).map(|s| s.skill_name.as_str()).unwrap_or("???");
                            let req_eff = effective_levels.get(&rid).copied().unwrap_or(0);
                            let met = req_eff >= rlvl;
                            let text = format!("  {} Lv{}/{}", req_name, req_eff, rlvl);
                            if met {
                                ui.label(text);
                            } else {
                                ui.colored_label(req_red, text);
                            }
                        }
                    }
                }
            });
        }
    }

    // ── Grid and guide lines ──────────────────────────────────

    fn draw_grid(ctx: &egui::Context, grid_size: f32) {
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Background,
            egui::Id::new("snap_grid"),
        ));
        let grid_color = egui::Color32::from_white_alpha(15);
        let stroke = egui::Stroke::new(1.0, grid_color);

        let mut x = (screen.min.x / grid_size).ceil() * grid_size;
        while x < screen.max.x {
            painter.line_segment([egui::pos2(x, screen.min.y), egui::pos2(x, screen.max.y)], stroke);
            x += grid_size;
        }
        let mut y = (screen.min.y / grid_size).ceil() * grid_size;
        while y < screen.max.y {
            painter.line_segment([egui::pos2(screen.min.x, y), egui::pos2(screen.max.x, y)], stroke);
            y += grid_size;
        }
    }

    fn draw_guide_lines_for_dragged(ctx: &egui::Context, panels: &[egui::Rect]) {
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("guide_lines"),
        ));

        let border_color = egui::Color32::from_rgba_unmultiplied(255, 80, 80, 200);
        let line_color = egui::Color32::from_rgba_unmultiplied(255, 60, 60, 160);
        let text_color = egui::Color32::from_rgba_unmultiplied(255, 100, 100, 220);
        let stroke = egui::Stroke::new(1.0, line_color);
        let font = egui::FontId::proportional(14.0);

        let is_dragging = ctx.input(|i| i.pointer.is_decidedly_dragging());
        let mouse_pos = ctx.input(|i| i.pointer.interact_pos());

        for rect in panels {
            painter.rect_stroke(*rect, 4.0, egui::Stroke::new(2.0, border_color), egui::StrokeKind::Inside);

            // Only draw measurement lines if THIS window is being dragged.
            let is_this_dragged = is_dragging && mouse_pos.map_or(false, |p| rect.expand(4.0).contains(p));
            if !is_this_dragged { continue; }

            let center = rect.center();

            if rect.min.x > screen.min.x + 1.0 {
                painter.line_segment([egui::pos2(screen.min.x, center.y), egui::pos2(rect.min.x, center.y)], stroke);
                painter.text(egui::pos2((screen.min.x + rect.min.x) / 2.0, center.y - 8.0), egui::Align2::CENTER_BOTTOM, format!("{:.0}", rect.min.x - screen.min.x), font.clone(), text_color);
            }
            if rect.max.x < screen.max.x - 1.0 {
                painter.line_segment([egui::pos2(rect.max.x, center.y), egui::pos2(screen.max.x, center.y)], stroke);
                painter.text(egui::pos2((rect.max.x + screen.max.x) / 2.0, center.y - 8.0), egui::Align2::CENTER_BOTTOM, format!("{:.0}", screen.max.x - rect.max.x), font.clone(), text_color);
            }
            if rect.min.y > screen.min.y + 1.0 {
                painter.line_segment([egui::pos2(center.x, screen.min.y), egui::pos2(center.x, rect.min.y)], stroke);
                painter.text(egui::pos2(center.x + 4.0, (screen.min.y + rect.min.y) / 2.0), egui::Align2::LEFT_CENTER, format!("{:.0}", rect.min.y - screen.min.y), font.clone(), text_color);
            }
            if rect.max.y < screen.max.y - 1.0 {
                painter.line_segment([egui::pos2(center.x, rect.max.y), egui::pos2(center.x, screen.max.y)], stroke);
                painter.text(egui::pos2(center.x + 4.0, (rect.max.y + screen.max.y) / 2.0), egui::Align2::LEFT_CENTER, format!("{:.0}", screen.max.y - rect.max.y), font.clone(), text_color);
            }
        }
    }

    // ── Size buttons (shared) ────────────────────────────────

    fn render_controls_panel(
        ctx: &egui::Context,
        window_id: &str,
        window_rect: egui::Rect,
        label: &str,
        size: &mut f32,
        min_size: f32,
        max_size: f32,
        layout: Option<(&mut LayoutDirection, bool)>,
        extra_controls: Option<&mut dyn FnMut(&mut egui::Ui)>,
        theme: &GameUiTheme,
    ) {
        let area_id = egui::Id::new(window_id).with("controls");
        let gap = 4.0;
        // Estimate controls panel height (~22px). If not enough room above, flip below.
        let panel_height = 22.0;
        let above = window_rect.min.y - gap - panel_height >= 0.0;
        let (anchor_y, pivot) = if above {
            (window_rect.min.y - gap, egui::Align2::CENTER_BOTTOM)
        } else {
            (window_rect.max.y + gap, egui::Align2::CENTER_TOP)
        };

        egui::Area::new(area_id)
            .fixed_pos(egui::pos2(window_rect.center().x, anchor_y))
            .pivot(pivot)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme.controls_bg())
                    .corner_radius(3.0)
                    .inner_margin(egui::Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        let txt = theme.text32();
                        let txt_muted = theme.text_muted32();
                        let btn_fill = theme.button_inactive32();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;

                            // Label.
                            ui.label(
                                egui::RichText::new(label)
                                    .color(txt)
                                    .size(11.0),
                            );

                            ui.separator();

                            // Size controls.
                            let btn = |text: &str| {
                                egui::Button::new(egui::RichText::new(text).color(txt).size(12.0))
                                    .fill(btn_fill)
                                    .min_size(egui::vec2(18.0, 14.0))
                            };
                            if ui.add(btn("\u{2212}")).clicked() {
                                *size = (*size - 4.0).max(min_size);
                            }
                            ui.label(egui::RichText::new(format!("{}px", *size as u32)).color(txt_muted).size(10.0));
                            if ui.add(btn("+")).clicked() {
                                *size = (*size + 4.0).min(max_size);
                            }

                            // Orientation toggle (optional), growth toggle (if requested).
                            if let Some((layout, show_growth)) = layout {
                                ui.separator();
                                let orient_btn = egui::Button::new(egui::RichText::new(layout.orientation_label()).color(txt).size(11.0))
                                    .fill(btn_fill)
                                    .min_size(egui::vec2(58.0, 14.0));
                                if ui.add(orient_btn).clicked() {
                                    *layout = layout.toggle_orientation();
                                }
                                if show_growth {
                                    let growth_btn = egui::Button::new(egui::RichText::new(layout.growth_label()).color(txt).size(11.0))
                                        .fill(btn_fill)
                                        .min_size(egui::vec2(52.0, 14.0));
                                    if ui.add(growth_btn).clicked() {
                                        *layout = layout.toggle_growth();
                                    }
                                }
                            }

                            // Extra controls (e.g. per-line, preview count for status effects).
                            if let Some(extra) = extra_controls {
                                extra(ui);
                            }
                        });
                    });
            });
    }

    // ── Status effects bar ───────────────────────────────────

    fn render_status_bar(
        ctx: &egui::Context,
        raw_effects: &[SharedStatusEffect],
        library: &Library,
        state: &mut GameUiState,
        edit_mode: bool,
    ) -> Option<egui::Rect> {
        let effects: Vec<_> = raw_effects
            .iter()
            .filter(|e| e.active)
            .filter_map(|e| {
                let info = library.try_get::<StateIconInfo>(e.index)?;
                let elapsed_secs = e.started.elapsed().as_secs_f32();
                let remaining_secs = (e.remaining_ms as f32 / 1000.0 - elapsed_secs).max(0.0);
                let duration_secs = e.duration_ms as f32 / 1000.0;
                Some((info, remaining_secs, duration_secs))
            })
            .collect();

        let item_count = if edit_mode {
            state.status_effects_preview_count as usize
        } else {
            effects.len()
        };

        if item_count == 0 {
            return None;
        }

        let frame = egui::Frame::NONE
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(4));

        let saved_pos = state.status_effects_pos.map(|p| egui::pos2(p[0], p[1]));
        let fallback_pos = egui::pos2(ctx.content_rect().right() - 200.0, 10.0);

        let mut win = egui::Window::new("status_effects")
            .title_bar(false)
            .resizable(false)
            .default_pos(fallback_pos)
            .frame(frame);
        if let Some(pos) = saved_pos {
            win = win.current_pos(pos);
        }
        let response = win
            .movable(edit_mode)
            .show(ctx, |ui| {
                let icon_px = state.status_effects_size;
                let per_line = (state.status_effects_per_line as usize).max(1);
                let layout = state.status_effects_layout;
                let spacing = 4.0;

                // Determine grid dimensions.
                // Row-major (Down/Up): `per_line` columns, rows grow.
                // Column-major (Right/Left): `per_line` rows, columns grow.
                let (cols, rows) = if layout.is_row_major() {
                    let cols = per_line;
                    let rows = (item_count + cols - 1) / cols;
                    (cols, rows)
                } else {
                    let rows = per_line;
                    let cols = (item_count + rows - 1) / rows;
                    (cols, rows)
                };

                let cell = icon_px + spacing;
                let total_w = cols as f32 * icon_px + (cols.saturating_sub(1)) as f32 * spacing;
                let total_h = rows as f32 * icon_px + (rows.saturating_sub(1)) as f32 * spacing;
                let (grid_rect, _) = ui.allocate_exact_size(egui::vec2(total_w, total_h), egui::Sense::hover());

                for idx in 0..item_count {
                    // Compute logical (col, row) based on fill order.
                    let (col, row) = if layout.is_row_major() {
                        (idx % cols, idx / cols)
                    } else {
                        (idx / rows, idx % rows)
                    };

                    // Flip axes for Up / Left so new lines appear in the opposite direction.
                    let x = match layout {
                        LayoutDirection::Left => grid_rect.max.x - icon_px - col as f32 * cell,
                        _ => grid_rect.min.x + col as f32 * cell,
                    };
                    let y = match layout {
                        LayoutDirection::Up => grid_rect.max.y - icon_px - row as f32 * cell,
                        _ => grid_rect.min.y + row as f32 * cell,
                    };
                    let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(icon_px, icon_px));

                    if let Some((info, remaining_secs, duration_secs)) = effects.get(idx) {
                        // Real effect.
                        let color = match info.category {
                            StateIconCategory::Buff => state.theme.buff_color32(),
                            StateIconCategory::Debuff => state.theme.debuff_color32(),
                            StateIconCategory::Toggle => state.theme.toggle_color32(),
                            StateIconCategory::Unknown => state.theme.unknown_effect_color32(),
                        };
                        ui.painter().rect_filled(rect, 3.0, color);
                        let initial = info.name.chars().next().unwrap_or('?').to_string();
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, &initial, egui::FontId::proportional(icon_px * 0.6), egui::Color32::WHITE);
                        if *duration_secs > 0.0 {
                            let fraction = (remaining_secs / duration_secs).clamp(0.0, 1.0);
                            let bar_rect = egui::Rect::from_min_size(egui::pos2(rect.min.x, rect.max.y), egui::vec2(icon_px * fraction, (icon_px * 0.08).max(2.0)));
                            ui.painter().rect_filled(bar_rect, 0.0, egui::Color32::WHITE);
                        }
                        if !edit_mode {
                            let response = ui.interact(rect, ui.id().with(idx), egui::Sense::hover());
                            response.on_hover_ui(|ui| {
                                ui.set_max_width(300.0);
                                let category_label = match info.category {
                                    StateIconCategory::Buff => "Buff",
                                    StateIconCategory::Debuff => "Debuff",
                                    StateIconCategory::Toggle => "Toggle",
                                    StateIconCategory::Unknown => "Unknown",
                                };
                                ui.horizontal(|ui| {
                                    ui.strong(&info.name);
                                    ui.weak(format!("({})", category_label));
                                });
                                if *duration_secs > 0.0 {
                                    let mins = (*remaining_secs / 60.0) as u32;
                                    let secs = (*remaining_secs % 60.0) as u32;
                                    ui.label(format!("Time remaining: {}:{:02}", mins, secs));
                                }
                                if !info.description.is_empty() {
                                    ui.separator();
                                    for line in &info.description {
                                        ui.label(line);
                                    }
                                }
                            });
                        }
                    } else {
                        // Preview placeholder in edit mode — cycle through category colors.
                        let preview_colors = [
                            state.theme.buff_color32(),
                            state.theme.debuff_color32(),
                            state.theme.toggle_color32(),
                            egui::Color32::from_rgb(180, 140, 60),  // yellow
                            egui::Color32::from_rgb(140, 60, 180),  // purple
                        ];
                        let color = preview_colors[idx % preview_colors.len()];
                        let dimmed = egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 140);
                        ui.painter().rect_filled(rect, 3.0, dimmed);
                        let label = format!("{}", idx + 1);
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, &label, egui::FontId::proportional(icon_px * 0.45), state.theme.text_muted32());
                    }
                }
            });

        if let Some(inner) = response {
            let rect = inner.response.rect;
            state.status_effects_pos = Some([rect.min.x, rect.min.y]);
            if edit_mode {
                let txt = state.theme.text32();
                let txt_m = state.theme.text_muted32();
                let bf = state.theme.button_inactive32();
                let mut extra = |ui: &mut egui::Ui| {
                    let btn = |text: &str| {
                        egui::Button::new(egui::RichText::new(text).color(txt).size(12.0))
                            .fill(bf)
                            .min_size(egui::vec2(18.0, 14.0))
                    };

                    ui.separator();
                    ui.label(egui::RichText::new("Per line:").color(txt_m).size(10.0));
                    if ui.add(btn("\u{2212}")).clicked() {
                        state.status_effects_per_line = state.status_effects_per_line.saturating_sub(1).max(1);
                    }
                    ui.label(egui::RichText::new(format!("{}", state.status_effects_per_line)).color(txt).size(11.0));
                    if ui.add(btn("+")).clicked() {
                        state.status_effects_per_line = (state.status_effects_per_line + 1).min(30);
                    }

                    ui.separator();
                    ui.label(egui::RichText::new("Preview:").color(txt_m).size(10.0));
                    if ui.add(btn("\u{2212}")).clicked() {
                        state.status_effects_preview_count = state.status_effects_preview_count.saturating_sub(1).max(1);
                    }
                    ui.label(egui::RichText::new(format!("{}", state.status_effects_preview_count)).color(txt).size(11.0));
                    if ui.add(btn("+")).clicked() {
                        state.status_effects_preview_count = (state.status_effects_preview_count + 1).min(100);
                    }
                };
                Self::render_controls_panel(
                    ctx, "status_effects", rect, "Status Effects",
                    &mut state.status_effects_size, 12.0, 64.0,
                    Some((&mut state.status_effects_layout, true)),
                    Some(&mut extra),
                    &state.theme,
                );
            }
            return Some(rect);
        }
        None
    }


    // ── Independent hotbar bar ───────────────────────────────

    /// Map a bar index to (tab, first_slot_index).
    fn bar_mapping(bar_index: usize) -> (u16, u16) {
        match bar_index {
            0 => (0, 0),
            1 => (0, 10),
            2 => (0, 20),
            3 => (1, 0),
            4 => (1, 10),
            5 => (1, 20),
            _ => (0, 0),
        }
    }

    /// Get slot content for a given (tab, slot_index) from the combined data sources.
    fn get_slot_content<'a>(
        tab: u16,
        slot_index: u16,
        hotbar: &'a Hotbar,
        extended_tab0: &'a [Option<HotbarSlotContent>],
        extended_tab1: &'a [Option<HotbarSlotContent>],
    ) -> &'a Option<HotbarSlotContent> {
        match tab {
            0 if (slot_index as usize) < 10 => hotbar.get_slot(HotbarSlot(slot_index)),
            0 => extended_tab0.get(slot_index as usize - 10).unwrap_or(&None),
            1 => extended_tab1.get(slot_index as usize).unwrap_or(&None),
            _ => &None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_hotbar_bar(
        ctx: &egui::Context,
        bar_index: usize,
        hotbar: &Hotbar,
        extended_tab0: &[Option<HotbarSlotContent>],
        extended_tab1: &[Option<HotbarSlotContent>],
        actions: &mut Vec<GameUiAction>,
        state: &mut GameUiState,
        edit_mode: bool,
        hotbar_key_labels: &[String],
        capturing_key_for_slot: &mut Option<(u16, u16)>,
        dragging_from: &mut Option<DragSource>,
        texture_cache: &hashbrown::HashMap<u32, egui::TextureId>,
    ) -> Option<egui::Rect> {
        let bar_state = &state.bars[bar_index];
        let slot_size = bar_state.size;
        let layout = bar_state.layout;
        let (tab, first_slot) = Self::bar_mapping(bar_index);

        let theme = &state.theme;
        let frame = egui::Frame::NONE
            .fill(theme.bar_bg())
            .corner_radius(theme.bar_corner_radius)
            .inner_margin(egui::Margin::same(4));

        let total_width = SLOTS_PER_ROW as f32 * slot_size + (SLOTS_PER_ROW - 1) as f32 * 4.0 + 8.0;
        let screen = ctx.content_rect();

        let saved_pos = bar_state.pos.map(|p| egui::pos2(p[0], p[1]));
        let fallback_pos = egui::pos2(
            (screen.width() - total_width) / 2.0,
            screen.height() - 50.0 - bar_index as f32 * (slot_size + 20.0),
        );

        let window_id = format!("hotbar_bar_{}", bar_index);
        let mut win = egui::Window::new(&window_id)
            .title_bar(false)
            .resizable(false)
            .default_pos(fallback_pos)
            .frame(frame)
            .movable(edit_mode);
        if let Some(pos) = saved_pos {
            win = win.current_pos(pos);
        }
        let response = win
            .show(ctx, |ui| {
                let slot_count = SLOTS_PER_ROW.min(38usize.saturating_sub(first_slot as usize));
                let add_slots = |ui: &mut egui::Ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    for i in 0..slot_count as u16 {
                        let absolute_slot = first_slot + i;
                        let slot = Self::get_slot_content(tab, absolute_slot, hotbar, extended_tab0, extended_tab1);

                        let sense = if edit_mode {
                            egui::Sense::hover()
                        } else {
                            egui::Sense::click_and_drag()
                        };
                        let response = ui.push_id(egui::Id::new("hotbar_slot").with(tab).with(absolute_slot), |ui| {
                            ui.allocate_exact_size(egui::vec2(slot_size, slot_size), sense)
                        }).inner;
                        let (rect, response) = response;

                        // Drag-and-drop: start drag on non-empty slots.
                        let is_drag_source = matches!(&*dragging_from, Some(DragSource::HotbarSlot { tab: t, slot: s }) if *t == tab && *s == absolute_slot);
                        if !edit_mode && slot.is_some() && response.drag_started() {
                            *dragging_from = Some(DragSource::HotbarSlot { tab, slot: absolute_slot });
                        }

                        // Drag-and-drop: accept drop on this slot.
                        if let Some(ref source) = *dragging_from {
                            let is_same_slot = matches!(source, DragSource::HotbarSlot { tab: t, slot: s } if *t == tab && *s == absolute_slot);
                            if !is_same_slot
                                && response.hovered()
                                && ctx.input(|i| i.pointer.any_released())
                            {
                                match source.clone() {
                                    DragSource::HotbarSlot { tab: from_tab, slot: from_slot } => {
                                        actions.push(GameUiAction::SwapHotbarSlots {
                                            from_tab,
                                            from_slot,
                                            to_tab: tab,
                                            to_slot: absolute_slot,
                                        });
                                    }
                                    DragSource::SkillWindow { skill_id, skill_level, .. } => {
                                        actions.push(GameUiAction::AssignSkillToSlot {
                                            skill_id,
                                            skill_level,
                                            target_tab: tab,
                                            target_slot: absolute_slot,
                                        });
                                    }
                                }
                                *dragging_from = None;
                            }
                        }

                        // Only activate on click when not dragging.
                        let was_clicked = !edit_mode && !is_drag_source && dragging_from.is_none() && response.clicked();
                        if was_clicked {
                            actions.push(GameUiAction::ActivateHotbarSlot { tab, slot: absolute_slot });
                        }

                        // Hover/click animation.
                        let hover_id = response.id.with("hover");
                        let is_hovered = !edit_mode && !is_drag_source && response.hovered();
                        let hover_t = ctx.animate_bool_with_time(hover_id, is_hovered, 0.15);
                        let click_id = response.id.with("click");
                        if was_clicked {
                            ctx.animate_value_with_time(click_id, 1.0, 0.0);
                        }
                        let click_t = ctx.animate_value_with_time(click_id, 0.0, 0.25);

                        let expand = hover_t * 2.0;
                        let draw_rect = rect.expand(expand);

                        // Dim the source slot while dragging.
                        let alpha_mul = if is_drag_source { 0.4 } else { 1.0 };

                        ui.painter().rect_filled(draw_rect, theme.slot_corner_radius, theme.slot_bg_animated(hover_t, click_t, alpha_mul));

                        // Highlight valid drop targets while dragging.
                        let is_drop_target = dragging_from.is_some() && !is_drag_source && response.hovered();
                        let border_color = if is_drop_target {
                            theme.drop_target_color32()
                        } else {
                            theme.slot_border_animated(hover_t, click_t, alpha_mul)
                        };
                        let border_width = if is_drop_target { theme.slot_border_width + 1.0 } else { theme.slot_border_width + hover_t };
                        ui.painter().rect_stroke(draw_rect, theme.slot_corner_radius, egui::Stroke::new(border_width, border_color), egui::StrokeKind::Inside);

                        if click_t > 0.01 {
                            ui.painter().rect_filled(draw_rect, theme.slot_corner_radius, theme.click_flash(click_t));
                        }

                        let content_alpha = if is_drag_source { 80 } else { 255 };
                        let text_scale = theme.slot_text_scale;
                        match slot {
                            Some(HotbarSlotContent::Skill { skill, selected_level }) => {
                                let icon_rect = draw_rect.shrink(3.0);
                                let sid = skill.skill_id.0 as u32;
                                if let Some(&tex_id) = texture_cache.get(&sid) {
                                    let tint = egui::Color32::from_white_alpha(content_alpha);
                                    ui.painter().image(tex_id, icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
                                } else {
                                    let initial = skill.skill_name.chars().next().unwrap_or('?').to_string();
                                    let sc = theme.skill_color;
                                    let color = egui::Color32::from_rgba_premultiplied(sc[0], sc[1], sc[2], content_alpha);
                                    ui.painter().text(draw_rect.center(), egui::Align2::CENTER_CENTER, &initial, egui::FontId::proportional(slot_size * 0.44 * text_scale), color);
                                }
                                ui.painter().text(egui::pos2(draw_rect.max.x - 2.0, draw_rect.max.y - 2.0), egui::Align2::RIGHT_BOTTOM, format!("{}", selected_level.0), egui::FontId::proportional(slot_size * 0.28 * text_scale), {
                                    let [r, g, b] = theme.text_color;
                                    egui::Color32::from_rgba_unmultiplied(r, g, b, (180.0 * alpha_mul) as u8)
                                });
                            }
                            Some(HotbarSlotContent::Item { name, .. }) => {
                                let initial = name.chars().next().unwrap_or('?').to_string();
                                let ic = theme.item_color;
                                let color = egui::Color32::from_rgba_premultiplied(ic[0], ic[1], ic[2], content_alpha);
                                ui.painter().text(draw_rect.center(), egui::Align2::CENTER_CENTER, &initial, egui::FontId::proportional(slot_size * 0.44 * text_scale), color);
                            }
                            None => {}
                        }

                        // Key label.
                        let global_index = tab as usize * 38 + absolute_slot as usize;
                        let key_label = hotbar_key_labels
                            .get(global_index)
                            .map(|s| s.as_str())
                            .unwrap_or("");
                        if !key_label.is_empty() {
                            ui.painter().text(egui::pos2(draw_rect.min.x + 2.0, draw_rect.min.y + 1.0), egui::Align2::LEFT_TOP, key_label, egui::FontId::proportional(slot_size * 0.25), theme.text_muted32());
                        }

                        // Tooltip.
                        if !edit_mode && capturing_key_for_slot.is_none() {
                            match slot {
                                Some(HotbarSlotContent::Skill { skill, selected_level }) => {
                                    response.clone().on_hover_text(format!("{} (Lv {})", skill.skill_name, selected_level.0));
                                }
                                Some(HotbarSlotContent::Item { name, .. }) => {
                                    response.clone().on_hover_text(name);
                                }
                                None => {}
                            }
                        }

                        // Right-click context menu.
                        if !edit_mode && capturing_key_for_slot.is_none() {
                            response.context_menu(|ui| {
                                Self::render_slot_context_menu(ui, slot, tab, absolute_slot, actions, hotbar_key_labels, capturing_key_for_slot);
                            });
                        }
                    }
                };
                if layout.is_row_major() {
                    ui.horizontal(add_slots);
                } else {
                    ui.vertical(add_slots);
                }
            });

        if let Some(inner) = response {
            let rect = inner.response.rect;
            let bar = &mut state.bars[bar_index];
            bar.pos = Some([rect.min.x, rect.min.y]);
            if edit_mode {
                Self::render_controls_panel(
                    ctx, &window_id, rect, bar_label(bar_index),
                    &mut bar.size, 20.0, 80.0,
                    Some((&mut bar.layout, false)),
                    None,
                    &state.theme,
                );
            }
            return Some(rect);
        }
        None
    }

    // ── Floating individual slot buttons ────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_floating_slot(
        ctx: &egui::Context,
        floating_index: usize,
        hotbar: &Hotbar,
        extended_tab0: &[Option<HotbarSlotContent>],
        extended_tab1: &[Option<HotbarSlotContent>],
        actions: &mut Vec<GameUiAction>,
        state: &mut GameUiState,
        edit_mode: bool,
        hotbar_key_labels: &[String],
        capturing_key_for_slot: &mut Option<(u16, u16)>,
        dragging_from: &mut Option<DragSource>,
        texture_cache: &hashbrown::HashMap<u32, egui::TextureId>,
    ) -> Option<egui::Rect> {
        let (tab, absolute_slot) = floating_slot_mapping(floating_index);
        let slot_size = state.floating_slots[floating_index].size;
        let theme = &state.theme;

        let frame = egui::Frame::NONE
            .fill(theme.bar_bg())
            .corner_radius(theme.bar_corner_radius)
            .inner_margin(egui::Margin::same(4));

        let screen = ctx.content_rect();
        let saved_pos = state.floating_slots[floating_index].pos.map(|p| egui::pos2(p[0], p[1]));
        let fallback_pos = egui::pos2(
            10.0 + floating_index as f32 * (slot_size + 16.0),
            screen.height() - 100.0,
        );

        let window_id = format!("floating_{}", floating_index);
        let mut win = egui::Window::new(&window_id)
            .title_bar(false)
            .resizable(false)
            .default_pos(fallback_pos)
            .frame(frame)
            .movable(edit_mode);
        if let Some(pos) = saved_pos {
            win = win.current_pos(pos);
        }
        let response = win
            .show(ctx, |ui| {
                let slot = Self::get_slot_content(tab, absolute_slot, hotbar, extended_tab0, extended_tab1);

                let sense = if edit_mode {
                    egui::Sense::hover()
                } else {
                    egui::Sense::click_and_drag()
                };
                let (rect, response) = ui.push_id(egui::Id::new("hotbar_slot").with(tab).with(absolute_slot), |ui| {
                    ui.allocate_exact_size(egui::vec2(slot_size, slot_size), sense)
                }).inner;

                // Drag-and-drop: start drag on non-empty slots.
                let is_drag_source = matches!(&*dragging_from, Some(DragSource::HotbarSlot { tab: t, slot: s }) if *t == tab && *s == absolute_slot);
                if !edit_mode && slot.is_some() && response.drag_started() {
                    *dragging_from = Some(DragSource::HotbarSlot { tab, slot: absolute_slot });
                }

                // Drag-and-drop: accept drop on this slot.
                if let Some(ref source) = *dragging_from {
                    let is_same_slot = matches!(source, DragSource::HotbarSlot { tab: t, slot: s } if *t == tab && *s == absolute_slot);
                    if !is_same_slot
                        && response.hovered()
                        && ctx.input(|i| i.pointer.any_released())
                    {
                        match source.clone() {
                            DragSource::HotbarSlot { tab: from_tab, slot: from_slot } => {
                                actions.push(GameUiAction::SwapHotbarSlots {
                                    from_tab,
                                    from_slot,
                                    to_tab: tab,
                                    to_slot: absolute_slot,
                                });
                            }
                            DragSource::SkillWindow { skill_id, skill_level, .. } => {
                                actions.push(GameUiAction::AssignSkillToSlot {
                                    skill_id,
                                    skill_level,
                                    target_tab: tab,
                                    target_slot: absolute_slot,
                                });
                            }
                        }
                        *dragging_from = None;
                    }
                }

                // Only activate on click when not dragging.
                let was_clicked = !edit_mode && !is_drag_source && dragging_from.is_none() && response.clicked();
                if was_clicked {
                    actions.push(GameUiAction::ActivateHotbarSlot { tab, slot: absolute_slot });
                }

                // Hover/click animation.
                let hover_id = response.id.with("hover");
                let is_hovered = !edit_mode && !is_drag_source && response.hovered();
                let hover_t = ctx.animate_bool_with_time(hover_id, is_hovered, 0.15);
                let click_id = response.id.with("click");
                if was_clicked {
                    ctx.animate_value_with_time(click_id, 1.0, 0.0);
                }
                let click_t = ctx.animate_value_with_time(click_id, 0.0, 0.25);

                let expand = hover_t * 2.0;
                let draw_rect = rect.expand(expand);

                // Dim the source slot while dragging.
                let alpha_mul = if is_drag_source { 0.4 } else { 1.0 };

                ui.painter().rect_filled(draw_rect, theme.slot_corner_radius, theme.slot_bg_animated(hover_t, click_t, alpha_mul));

                // Highlight valid drop targets while dragging.
                let is_drop_target = dragging_from.is_some() && !is_drag_source && response.hovered();
                let border_color = if is_drop_target {
                    theme.drop_target_color32()
                } else {
                    theme.slot_border_animated(hover_t, click_t, alpha_mul)
                };
                let border_width = if is_drop_target { theme.slot_border_width + 1.0 } else { theme.slot_border_width + hover_t };
                ui.painter().rect_stroke(draw_rect, theme.slot_corner_radius, egui::Stroke::new(border_width, border_color), egui::StrokeKind::Inside);

                if click_t > 0.01 {
                    ui.painter().rect_filled(draw_rect, theme.slot_corner_radius, egui::Color32::from_white_alpha((click_t * 60.0) as u8));
                }

                let content_alpha = if is_drag_source { 80 } else { 255 };
                let text_scale = theme.slot_text_scale;
                match slot {
                    Some(HotbarSlotContent::Skill { skill, selected_level }) => {
                        let icon_rect = draw_rect.shrink(3.0);
                        let sid = skill.skill_id.0 as u32;
                        if let Some(&tex_id) = texture_cache.get(&sid) {
                            let tint = egui::Color32::from_white_alpha(content_alpha);
                            ui.painter().image(tex_id, icon_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
                        } else {
                            let initial = skill.skill_name.chars().next().unwrap_or('?').to_string();
                            let sc = theme.skill_color;
                            let color = egui::Color32::from_rgba_premultiplied(sc[0], sc[1], sc[2], content_alpha);
                            ui.painter().text(draw_rect.center(), egui::Align2::CENTER_CENTER, &initial, egui::FontId::proportional(slot_size * 0.44 * text_scale), color);
                        }
                        ui.painter().text(egui::pos2(draw_rect.max.x - 2.0, draw_rect.max.y - 2.0), egui::Align2::RIGHT_BOTTOM, format!("{}", selected_level.0), egui::FontId::proportional(slot_size * 0.28 * text_scale), {
                                    let [r, g, b] = theme.text_color;
                                    egui::Color32::from_rgba_unmultiplied(r, g, b, (180.0 * alpha_mul) as u8)
                                });
                    }
                    Some(HotbarSlotContent::Item { name, .. }) => {
                        let initial = name.chars().next().unwrap_or('?').to_string();
                        let ic = theme.item_color;
                        let color = egui::Color32::from_rgba_premultiplied(ic[0], ic[1], ic[2], content_alpha);
                        ui.painter().text(draw_rect.center(), egui::Align2::CENTER_CENTER, &initial, egui::FontId::proportional(slot_size * 0.44 * text_scale), color);
                    }
                    None => {}
                }

                // Tooltip.
                if !edit_mode && capturing_key_for_slot.is_none() {
                    match slot {
                        Some(HotbarSlotContent::Skill { skill, selected_level }) => {
                            response.clone().on_hover_text(format!("{} (Lv {})", skill.skill_name, selected_level.0));
                        }
                        Some(HotbarSlotContent::Item { name, .. }) => {
                            response.clone().on_hover_text(name);
                        }
                        None => {}
                    }
                }

                // Right-click context menu.
                if !edit_mode && capturing_key_for_slot.is_none() {
                    response.context_menu(|ui| {
                        Self::render_slot_context_menu(ui, slot, tab, absolute_slot, actions, hotbar_key_labels, capturing_key_for_slot);
                    });
                }
            });

        if let Some(inner) = response {
            let rect = inner.response.rect;
            state.floating_slots[floating_index].pos = Some([rect.min.x, rect.min.y]);
            if edit_mode {
                let fl_label = floating_slot_label(floating_index);
                Self::render_controls_panel(
                    ctx, &window_id, rect, &fl_label,
                    &mut state.floating_slots[floating_index].size, 20.0, 80.0,
                    None,
                    None,
                    &state.theme,
                );
            }
            return Some(rect);
        }
        None
    }

    // ── Slot context menu ────────────────────────────────────

    fn render_slot_context_menu(
        ui: &mut egui::Ui,
        slot: &Option<HotbarSlotContent>,
        tab: u16,
        slot_index: u16,
        actions: &mut Vec<GameUiAction>,
        hotbar_key_labels: &[String],
        capturing_key_for_slot: &mut Option<(u16, u16)>,
    ) {
        // Header.
        let global_index = tab as usize * 38 + slot_index as usize;
        let current_key = hotbar_key_labels
            .get(global_index)
            .map(|s| s.as_str())
            .unwrap_or("None");
        ui.label(
            egui::RichText::new(format!("Slot {} — Key: {}", slot_index + 1, current_key))
                .size(12.0),
        );
        ui.separator();

        // Level slider (for skills with max level > 1).
        if let Some(HotbarSlotContent::Skill { skill, selected_level }) = slot {
            let max = skill.maximum_level.0;
            if max > 1 {
                let level_id = egui::Id::new("slot_level").with(tab).with(slot_index);
                let mut level: u16 = ui.ctx().data(|d| d.get_temp(level_id)).unwrap_or(selected_level.0);
                level = level.clamp(1, max);
                let prev = level;
                ui.horizontal(|ui| {
                    ui.label("Level:");
                    ui.add(egui::Slider::new(&mut level, 1..=max).show_value(true));
                });
                ui.ctx().data_mut(|d| d.insert_temp(level_id, level));
                if level != prev {
                    actions.push(GameUiAction::SetHotbarSlotLevel { tab, slot: slot_index, level });
                }
                ui.separator();
            }
        }

        // Change/set hotkey — available for all slots.
        let has_key = hotbar_key_labels
            .get(global_index)
            .is_some_and(|s| !s.is_empty());
        if has_key {
            if ui.button("Change Hotkey...").clicked() {
                *capturing_key_for_slot = Some((tab, slot_index));
                ui.close();
            }
        } else {
            if ui.button("Set Hotkey...").clicked() {
                *capturing_key_for_slot = Some((tab, slot_index));
                ui.close();
            }
        }

        // Clear.
        if slot.is_some() {
            if ui.button("Clear").clicked() {
                actions.push(GameUiAction::ClearHotbarSlot { tab, slot: slot_index });
                ui.close();
            }
        } else {
            ui.label(
                egui::RichText::new("Drag a skill or item here")
                    .size(11.0)
                    .italics(),
            );
        }
    }

    // ── Key capture modal ────────────────────────────────────

    fn render_key_capture_modal(
        ctx: &egui::Context,
        (tab, slot): (u16, u16),
        capturing_key_for_slot: &mut Option<(u16, u16)>,
        actions: &mut Vec<GameUiAction>,
        theme: &GameUiTheme,
    ) {
        let captured = ctx.input(|i| {
            for event in &i.events {
                if let egui::Event::Key { key, pressed: true, modifiers, .. } = event {
                    if *key == egui::Key::Escape {
                        return Some(None);
                    }
                    return Some(Some((*key, *modifiers)));
                }
            }
            None
        });

        match captured {
            Some(None) => { *capturing_key_for_slot = None; return; }
            Some(Some((key, modifiers))) => {
                if let Some(key_name) = egui_key_to_input_key_name(key) {
                    actions.push(GameUiAction::ChangeHotbarKeybinding {
                        tab,
                        slot,
                        key_name,
                        alt: modifiers.alt,
                        ctrl: modifiers.ctrl,
                        shift: modifiers.shift,
                    });
                }
                *capturing_key_for_slot = None;
                return;
            }
            None => {}
        }

        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("key_capture_overlay")));
        painter.rect_filled(screen, 0.0, egui::Color32::from_black_alpha(160));

        egui::Area::new(egui::Id::new("key_capture_modal"))
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme.panel_bg())
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(20))
                    .stroke(egui::Stroke::new(1.0, theme.border32()))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new(format!("Rebind Slot {}", slot + 1)).color(theme.text32()).size(16.0).strong());
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("Press any key (Escape to cancel)").color(theme.text_muted32()).size(13.0));
                        });
                    });
            });
    }
}

/// Map an egui Key to the InputKeyCode name string.
fn egui_key_to_input_key_name(key: egui::Key) -> Option<String> {
    Some(match key {
        egui::Key::A => "KeyA", egui::Key::B => "KeyB", egui::Key::C => "KeyC",
        egui::Key::D => "KeyD", egui::Key::E => "KeyE", egui::Key::F => "KeyF",
        egui::Key::G => "KeyG", egui::Key::H => "KeyH", egui::Key::I => "KeyI",
        egui::Key::J => "KeyJ", egui::Key::K => "KeyK", egui::Key::L => "KeyL",
        egui::Key::M => "KeyM", egui::Key::N => "KeyN", egui::Key::O => "KeyO",
        egui::Key::P => "KeyP", egui::Key::Q => "KeyQ", egui::Key::R => "KeyR",
        egui::Key::S => "KeyS", egui::Key::T => "KeyT", egui::Key::U => "KeyU",
        egui::Key::V => "KeyV", egui::Key::W => "KeyW", egui::Key::X => "KeyX",
        egui::Key::Y => "KeyY", egui::Key::Z => "KeyZ",
        egui::Key::Num0 => "Digit0", egui::Key::Num1 => "Digit1", egui::Key::Num2 => "Digit2",
        egui::Key::Num3 => "Digit3", egui::Key::Num4 => "Digit4", egui::Key::Num5 => "Digit5",
        egui::Key::Num6 => "Digit6", egui::Key::Num7 => "Digit7", egui::Key::Num8 => "Digit8",
        egui::Key::Num9 => "Digit9",
        egui::Key::F1 => "F1", egui::Key::F2 => "F2", egui::Key::F3 => "F3",
        egui::Key::F4 => "F4", egui::Key::F5 => "F5", egui::Key::F6 => "F6",
        egui::Key::F7 => "F7", egui::Key::F8 => "F8", egui::Key::F9 => "F9",
        egui::Key::F10 => "F10", egui::Key::F11 => "F11", egui::Key::F12 => "F12",
        egui::Key::Space => "Space", egui::Key::Tab => "Tab", egui::Key::Enter => "Enter",
        egui::Key::Backspace => "Backspace", egui::Key::Delete => "Delete",
        egui::Key::Insert => "Insert", egui::Key::Home => "Home", egui::Key::End => "End",
        egui::Key::PageUp => "PageUp", egui::Key::PageDown => "PageDown",
        egui::Key::ArrowLeft => "ArrowLeft", egui::Key::ArrowRight => "ArrowRight",
        egui::Key::ArrowUp => "ArrowUp", egui::Key::ArrowDown => "ArrowDown",
        egui::Key::Minus => "Minus", egui::Key::Plus => "Equal",
        egui::Key::OpenBracket => "BracketLeft", egui::Key::CloseBracket => "BracketRight",
        egui::Key::Backslash => "Backslash", egui::Key::Semicolon => "Semicolon",
        egui::Key::Comma => "Comma", egui::Key::Period => "Period", egui::Key::Slash => "Slash",
        _ => return None,
    }.to_string())
}
