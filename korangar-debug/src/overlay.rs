use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub use ::egui;

use egui::Color32;
use egui_wgpu::{RendererOptions, ScreenDescriptor};
use wgpu::{
    CommandBuffer, CommandEncoderDescriptor, Device, LoadOp, Operations, Queue, RenderPassColorAttachment, RenderPassDescriptor, StoreOp,
    TextureFormat, TextureView,
};
use winit::event::WindowEvent;
use winit::window::Window;

use crate::profiling::{FrameData, FrameMeasurement, Profiler};

pub struct RendererInfo {
    pub adapter_name: String,
    pub backend: String,
    pub driver: String,
    pub driver_info: String,
    pub device_type: String,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub surface_format: String,
}

pub struct MapInfo {
    pub resource_name: String,
    pub ground_file: String,
    pub gat_file: String,
    pub version: String,
    pub object_count: usize,
    pub light_source_count: usize,
    pub sound_source_count: usize,
    pub effect_source_count: usize,
    pub entity_count: usize,
    pub ground_item_count: usize,
    pub water_settings: Option<WaterSettingsInfo>,
    pub light_settings: LightSettingsInfo,
}

pub struct WaterSettingsInfo {
    pub water_level: Option<f32>,
    pub water_type: Option<i32>,
    pub wave_height: Option<f32>,
    pub wave_speed: Option<f32>,
    pub wave_pitch: Option<f32>,
    pub texture_cycling_interval: Option<u32>,
}

pub struct LightSettingsInfo {
    pub light_longitude: Option<i32>,
    pub light_latitude: Option<i32>,
    pub diffuse_color: Option<[f32; 3]>,
    pub ambient_color: Option<[f32; 3]>,
    pub shadow_map_alpha: Option<f32>,
}

/// Audio debug information passed from the audio engine.
pub struct AudioInfo {
    /// Output device name.
    pub device_name: String,
    /// Device sample rate in Hz.
    pub sample_rate: u32,
    /// Number of output channels.
    pub channels: u16,
    /// Background music track name and state.
    pub background_music: Option<(String, String)>,
    /// Queued music track name.
    pub queued_music: Option<String>,
    /// Active spatial ambient tracks.
    pub active_ambient_count: usize,
    /// Cycling (repeating) ambient sounds.
    pub cycling_ambient_count: usize,
    /// Total ambient sound sources.
    pub total_ambient_count: usize,
    /// Sound effects queued for playback.
    pub queued_sfx_count: usize,
    /// Sound effects currently loading.
    pub loading_sfx_count: usize,
    /// Loaded sound effect paths.
    pub loaded_sfx_count: usize,
    /// Cache count and max.
    pub cache_count: u32,
    /// Cache max count.
    pub cache_max_count: u32,
    /// Cache size display string.
    pub cache_size: String,
    /// Cache max size display string.
    pub cache_max_size: String,
    /// Active ambient sounds (key, file path, is_cycling).
    pub active_ambients: Vec<(u32, String, bool)>,
    /// Queued sound effects (file path, type).
    pub queued_sfx_details: Vec<(String, String)>,
    /// Recently played sound effects (seconds ago, file path, type).
    pub recent_sfx: Vec<(f32, String, String)>,
    /// Whether audio is muted.
    pub is_muted: bool,
}

/// Audio control commands returned from the debug overlay.
pub enum AudioCommand {
    /// Set mute state.
    SetMute(bool),
    /// Set background music volume (0.0 to 1.0).
    SetBgmVolume(f32),
    /// Set sound effect volume (0.0 to 1.0).
    SetSfxVolume(f32),
    /// Set spatial sound effect volume (0.0 to 1.0).
    SetSpatialVolume(f32),
    /// Set main volume (0.0 to 1.0).
    SetMainVolume(f32),
}

/// A captured packet entry for the egui packet inspector.
pub struct PacketEntry {
    /// Packet type name (e.g. "LoginServerLoginSuccessPacket").
    pub name: String,
    /// Whether this is an incoming or outgoing packet.
    pub direction: PacketDirection,
    /// Whether this is a ping/keepalive packet.
    pub is_ping: bool,
    /// Debug representation of the packet contents.
    pub debug_content: String,
    /// Header bytes (first 2 bytes).
    pub header: u16,
    /// Raw packet bytes (header + payload) as received from the network.
    pub raw_bytes: Vec<u8>,
    /// Timestamp when the packet was captured.
    pub timestamp: Instant,
}

/// Parsed debug value tree for recursive rendering.
enum DebugValue {
    /// A simple scalar: number, string, bool, enum variant without data.
    Simple(String),
    /// A named struct: `Name { field: value, ... }`
    Struct { name: String, fields: Vec<(String, DebugValue)> },
    /// A tuple struct: `Name(val, ...)` or bare tuple `(val, ...)`
    Tuple { name: String, elements: Vec<DebugValue> },
    /// An array or vec: `[elem, ...]`
    Array(Vec<DebugValue>),
}

/// Direction of a captured packet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PacketDirection {
    Incoming,
    Outgoing,
}

/// Per-cache statistics for the debug overlay.
pub struct CacheEntry {
    pub name: String,
    pub count: u32,
    pub max_count: u32,
    pub size: String,
    pub max_size: String,
}

/// All cache statistics.
pub struct CacheInfo {
    pub caches: Vec<CacheEntry>,
}

/// Pre-fetched profiler data for a single thread, ready for rendering.
pub struct ProfilerFrameData {
    pub thread_name: &'static str,
    pub frames: Vec<FrameData>,
    pub longest_frame: Duration,
}

/// Sim thread performance data for the debug overlay.
#[derive(Default, Clone)]
pub struct SimPerformanceData {
    pub tick_duration_us: u32,
    pub target_tick_duration_us: u32,
    pub entity_count: u16,
    pub commands_processed: u16,
    pub network_events_processed: u16,
    pub packets_sent: u64,
    pub packets_received: u64,
    pub bytes_sent: u64,
    pub bytes_received: u64,
}

/// How many seconds of frame history to keep for the graph.
const GRAPH_HISTORY_SECONDS: f64 = 10.0;
/// Minimum interval between refreshing cached audio/cache/loader data.
const DATA_REFRESH_INTERVAL: Duration = Duration::from_millis(250);
/// A load event passed from the async loader for display in the overlay.
pub struct LoaderEvent {
    /// When the load started, as seconds since some epoch.
    pub start_time_secs: f64,
    /// Duration of the load in milliseconds.
    pub duration_ms: f64,
    /// Category (e.g. "Map", "Animation", "ItemSprite").
    pub category: String,
    /// GRF file path or resource description.
    pub resource: String,
    /// Whether the load succeeded.
    pub success: bool,
    /// Whether the load has completed.
    pub completed: bool,
}

/// A full tab of hotbar data for the debug overlay.
#[derive(Clone, Default)]
pub struct HotbarTabData {
    pub tab: u16,
    pub rotate: u8,
    pub slots: Vec<HotbarSlotEntry>,
}

/// A single hotbar slot.
#[derive(Clone)]
pub struct HotbarSlotEntry {
    pub index: u16,
    pub is_bound: bool,
    /// "Skill" or "Item"
    pub hotkey_type: String,
    pub id: u32,
    pub level_or_count: u16,
}

/// Commands generated by the hotbar inspector.
pub enum HotbarCommand {
    /// Set a hotbar slot to a skill/item.
    SetSlot {
        tab: u16,
        slot: u16,
        is_skill: bool,
        id: u32,
        level_or_count: u16,
    },
    /// Clear a hotbar slot.
    ClearSlot { tab: u16, slot: u16 },
    /// Use a skill/item from a hotbar slot.
    UseSlot { slot: u16, is_skill: bool, id: u32, level: u16 },
    /// Set the row shift for a tab.
    SetRowShift { tab: u16, rotate: u8 },
}

/// A single keybinding entry for display in the overlay.
#[derive(Clone)]
pub struct KeybindingDisplayEntry {
    /// Human-readable action name (e.g. "Toggle Inventory").
    pub action: String,
    /// Key name (e.g. "KeyE", "Escape").
    pub key: String,
    /// Modifier flags.
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    /// Trigger mode name (e.g. "OnPress", "WhileHeld", "PressAndRelease").
    pub trigger: String,
    /// Whether this is a debug-only binding.
    pub debug_only: bool,
    /// Category for grouping (e.g. "Window", "Skill", "Settings", "Camera").
    pub category: String,
    /// Exclusive binding mode (e.g. "Normal", "DebugCamera"). Two bindings
    /// only conflict if they share the same mode.
    pub mode: String,
}

/// Commands generated by the keybinding editor to be processed by the app.
pub enum KeybindingCommand {
    /// Update a binding at the given index with a new key and modifiers.
    UpdateKey {
        index: usize,
        new_key: String,
        alt: bool,
        ctrl: bool,
        shift: bool,
    },
    /// Clear the key combo of a binding at the given index (unbind it).
    ClearKey { index: usize },
    /// Reset a single binding at the given index to its default key combo.
    ResetKey { index: usize },
    /// Reset all keybindings to their defaults.
    ResetToDefaults,
    /// Save keybindings to disk.
    Save,
}

/// A single inventory item for display in the debug overlay.
#[derive(Clone)]
pub struct InventoryDebugEntry {
    pub index: u16,
    pub item_id: u32,
    pub name: String,
    pub item_type: u8,
    pub amount: u16,
    pub identified: bool,
    pub equipped: String,
    /// Raw bitmask of the position the item is currently equipped in (0 = not equipped).
    pub equipped_position_raw: u32,
    pub equip_slot: String,
    /// Raw equip position bitmask of where the item CAN be equipped (for equip commands).
    pub equip_position_raw: u32,
    pub refinement: u8,
    pub slots: [u32; 4],
    pub is_equippable: bool,
    /// Item description lines from the library.
    pub description: Vec<String>,
}

/// A single skill for display in the debug overlay.
#[derive(Clone)]
pub struct SkillDebugEntry {
    pub skill_id: u16,
    pub name: String,
    pub level: u16,
    pub skill_type: String,
    pub sp_cost: u16,
    pub attack_range: u16,
    pub upgradable: bool,
}

/// An active status effect entry for the debug overlay.
#[derive(Clone)]
pub struct StatusEffectEntry {
    pub index: u16,
    pub entity_id: u32,
    pub name: String,
    pub category: String,
    pub description: String,
    pub elapsed_secs: f32,
    pub duration_secs: f32,
    pub remaining_secs: f32,
    pub values: [u32; 3],
}

/// Player stats data for display in the debug overlay.
#[derive(Clone, Default)]
pub struct PlayerStatsData {
    // Character info
    pub name: String,
    pub job_id: u32,
    pub base_level: u32,
    pub job_level: u32,
    pub hair_id: u32,
    // Position
    pub map_name: String,
    pub tile_x: u16,
    pub tile_y: u16,
    pub direction: u8,
    pub movement_speed: u32,
    // Health/Resources
    pub hp: u32,
    pub max_hp: u32,
    pub sp: u32,
    pub max_sp: u32,
    pub ap: u32,
    pub max_ap: u32,
    // Base stats (base + bonus + cost)
    pub str_base: i32,
    pub str_bonus: i32,
    pub str_cost: u8,
    pub agi_base: i32,
    pub agi_bonus: i32,
    pub agi_cost: u8,
    pub vit_base: i32,
    pub vit_bonus: i32,
    pub vit_cost: u8,
    pub int_base: i32,
    pub int_bonus: i32,
    pub int_cost: u8,
    pub dex_base: i32,
    pub dex_bonus: i32,
    pub dex_cost: u8,
    pub luk_base: i32,
    pub luk_bonus: i32,
    pub luk_cost: u8,
    // Points
    pub stat_points: u32,
    pub skill_points: u32,
    pub attack_speed: u32,
    // Combat stats (from StatType updates, stored as key-value pairs)
    pub combat_stats: Vec<(String, String)>,
    // Equipped items (slot name, item name, item id, refinement, cards)
    pub equipped_items: Vec<EquippedItemEntry>,
}

/// An equipped item entry for the player stats overlay.
#[derive(Clone, Default)]
pub struct EquippedItemEntry {
    pub slot: String,
    pub name: String,
    pub item_id: u32,
    pub refinement: u8,
    pub cards: [u32; 4],
    /// Inventory index, needed for the unequip command.
    pub inventory_index: u16,
}

/// A node in the hierarchical file tree for the file browser overlay.
pub struct FileTreeNode {
    pub name: String,
    pub children: Vec<FileTreeNode>,
    pub archive: Option<String>,
    pub is_file: bool,
}

impl FileTreeNode {
    pub fn new_dir(name: String) -> Self {
        Self { name, children: Vec::new(), archive: None, is_file: false }
    }

    pub fn insert(&mut self, parts: &[&str], archive: &str) {
        if parts.is_empty() {
            return;
        }
        if parts.len() == 1 {
            if !self.children.iter().any(|c| c.name == parts[0] && c.is_file) {
                self.children.push(FileTreeNode {
                    name: parts[0].to_owned(),
                    children: Vec::new(),
                    archive: Some(archive.to_owned()),
                    is_file: true,
                });
            }
            return;
        }
        let dir_name = parts[0];
        let child = if let Some(pos) = self.children.iter().position(|c| c.name == dir_name && !c.is_file) {
            &mut self.children[pos]
        } else {
            self.children.push(FileTreeNode::new_dir(dir_name.to_owned()));
            self.children.last_mut().unwrap()
        };
        child.insert(&parts[1..], archive);
    }

    pub fn sort(&mut self) {
        self.children.sort_by(|a, b| {
            match (a.is_file, b.is_file) {
                (false, true) => std::cmp::Ordering::Less,
                (true, false) => std::cmp::Ordering::Greater,
                _ => a.name.cmp(&b.name),
            }
        });
        for child in &mut self.children {
            child.sort();
        }
    }
}

/// Commands generated by the skills inspector.
pub enum SkillCommand {
    /// Cast or begin targeting a skill.
    Cast {
        skill_id: u16,
        skill_level: u16,
        /// The skill type string (e.g. "SelfCast", "Attack", "Ground", "Support", "Trap").
        skill_type: String,
    },
}

/// Commands generated by the inventory inspector.
pub enum InventoryCommand {
    /// Use an item by its inventory index.
    UseItem { index: u16 },
    /// Equip an equippable item by its inventory index and position bitmask.
    EquipItem { index: u16, equip_position: u32 },
    /// Unequip an equipped item by its inventory index.
    UnequipItem { index: u16 },
}

/// Commands generated by the equipment window.
pub enum EquipmentCommand {
    /// Unequip an item by its inventory index.
    UnequipItem { index: u16 },
}

/// Summary of a single library table for the library viewer.
#[derive(Clone)]
pub struct LibraryTableSummary {
    /// Table name (e.g. "Job Identity", "Item Info").
    pub name: String,
    /// Number of entries in the table.
    pub entry_count: usize,
    /// Source file paths that were loaded.
    pub source_files: Vec<String>,
    /// Column headers for the entry table.
    pub columns: Vec<String>,
    /// Row data — each inner Vec has one String per column.
    pub rows: Vec<Vec<String>>,
}

/// Summary of all library tables.
#[derive(Clone, Default)]
pub struct LibrarySummary {
    pub tables: Vec<LibraryTableSummary>,
}

/// A language overlay source entry shown in the library viewer UI.
#[derive(Clone)]
pub struct LanguageSourceEntry {
    /// Human-readable label (e.g., "English").
    pub label: String,
    /// Path to the Lua file (empty for the base game data source).
    pub path: String,
    /// Whether this source is active.
    pub enabled: bool,
    /// If true, this is the base game data source and cannot be removed.
    pub is_base: bool,
}

/// Commands generated by the library viewer.
pub enum LibraryCommand {
    /// Request a full reload of the library from disk.
    Reload,
    /// Replace the full list of language sources (after add/remove/reorder/toggle).
    UpdateSources(Vec<LanguageSourceEntry>),
}

/// Commands generated by the packet crafter.
pub enum PacketCrafterCommand {
    /// Send raw bytes to the map server.
    SendRawToMapServer { bytes: Vec<u8> },
}

/// Type of a packet field for the crafter form.
#[derive(Clone, Copy)]
pub enum PacketFieldType {
    U8,
    U16,
    U32,
    I16,
    I32,
    /// Fixed-length string (padded with zeros).
    FixedString(usize),
    /// Variable-length string (for variable_length packets).
    VarString,
    Bool,
}

/// A single field in a packet template.
#[derive(Clone)]
pub struct PacketFieldDef {
    pub name: String,
    pub field_type: PacketFieldType,
}

/// A packet template describing a known packet structure.
#[derive(Clone)]
pub struct PacketTemplate {
    pub name: String,
    pub header: u16,
    pub variable_length: bool,
    /// true = client→server (outgoing), false = server→client (incoming).
    pub is_outgoing: bool,
    pub fields: Vec<PacketFieldDef>,
}

impl PacketTemplate {
    /// Serialize field values into raw packet bytes.
    pub fn serialize(&self, values: &[String]) -> Result<Vec<u8>, String> {
        let mut payload = Vec::new();

        for (i, field) in self.fields.iter().enumerate() {
            let val = values.get(i).map(|s| s.as_str()).unwrap_or("0");
            match field.field_type {
                PacketFieldType::U8 => {
                    let v: u8 = val.parse().map_err(|e| format!("{}: {e}", field.name))?;
                    payload.push(v);
                }
                PacketFieldType::U16 => {
                    let v: u16 = val.parse().map_err(|e| format!("{}: {e}", field.name))?;
                    payload.extend_from_slice(&v.to_le_bytes());
                }
                PacketFieldType::U32 => {
                    let v: u32 = val.parse().map_err(|e| format!("{}: {e}", field.name))?;
                    payload.extend_from_slice(&v.to_le_bytes());
                }
                PacketFieldType::I16 => {
                    let v: i16 = val.parse().map_err(|e| format!("{}: {e}", field.name))?;
                    payload.extend_from_slice(&v.to_le_bytes());
                }
                PacketFieldType::I32 => {
                    let v: i32 = val.parse().map_err(|e| format!("{}: {e}", field.name))?;
                    payload.extend_from_slice(&v.to_le_bytes());
                }
                PacketFieldType::FixedString(len) => {
                    let bytes = val.as_bytes();
                    if bytes.len() > len {
                        return Err(format!("{}: string too long ({} > {len})", field.name, bytes.len()));
                    }
                    payload.extend_from_slice(bytes);
                    payload.resize(payload.len() + (len - bytes.len()), 0);
                }
                PacketFieldType::VarString => {
                    payload.extend_from_slice(val.as_bytes());
                    payload.push(0); // null terminator
                }
                PacketFieldType::Bool => {
                    let v: bool = val.parse().map_err(|e| format!("{}: {e}", field.name))?;
                    payload.push(v as u8);
                }
            }
        }

        let mut bytes = Vec::new();
        bytes.extend_from_slice(&self.header.to_le_bytes());
        if self.variable_length {
            let total_len = (2 + 2 + payload.len()) as u16; // header + length + payload
            bytes.extend_from_slice(&total_len.to_le_bytes());
        }
        bytes.extend(payload);
        Ok(bytes)
    }
}


/// State machine for the keybinding editor's rebind flow.
enum KeybindingEditorState {
    /// Idle — no rebinding in progress.
    Idle,
    /// Waiting for the user to press a key to rebind the binding at `index`.
    WaitingForKey { index: usize },
    /// A key was captured but it conflicts with another binding. Waiting for
    /// the user to confirm or cancel.
    ConfirmConflict {
        /// Index of the binding being rebound.
        index: usize,
        /// The captured key name (winit format).
        new_key: String,
        alt: bool,
        ctrl: bool,
        shift: bool,
        /// Index of the conflicting binding.
        conflict_index: usize,
        /// Display name of the conflicting action.
        conflict_action: String,
    },
}

impl Default for KeybindingEditorState {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Default, Clone)]
struct OverlayTiming {
    ui_build_ms: f64,
    tessellate_ms: f64,
    gpu_upload_ms: f64,
    section_map_ms: f64,
    section_performance_ms: f64,
    section_renderer_ms: f64,
    section_app_ms: f64,
    section_audio_ms: f64,
    section_cache_ms: f64,
    section_windows_ms: f64,
}

/// Cached headline frame time statistics to avoid recomputing every frame.
#[derive(Default, Clone)]
struct CachedFrameStats {
    avg: f64,
    min: f64,
    max: f64,
    p99: f64,
    /// Number of history entries when last computed.
    history_len: usize,
}

pub struct DebugOverlay {
    egui_ctx: egui::Context,
    egui_winit_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    visible: bool,
    pub show_map_details: bool,
    wants_pointer: bool,
    wants_keyboard: bool,
    overlay_time_ms: f64,
    pub selected_profiler_thread: usize,
    /// Frame times in ms for the last GRAPH_HISTORY_SECONDS, used for the FPS graph.
    frame_time_history: VecDeque<f64>,
    /// Full frame measurements matching frame_time_history, for click-to-inspect.
    frame_measurement_history: VecDeque<FrameMeasurement>,
    /// Running total of time in the history buffer, in ms.
    frame_time_history_total: f64,
    /// User-adjustable graph height.
    graph_height: f32,
    /// false = FPS line, true = frame time bars
    show_frame_time_bars: bool,
    /// Y-axis scale for frame time mode (ms), auto-adjusted
    frame_time_y_scale: f32,
    /// Overlay internal timing breakdown (ui build, tessellate, gpu upload, render pass).
    overlay_timing: OverlayTiming,
    /// Latest sim thread performance metrics.
    sim_performance: SimPerformanceData,
    /// Sim tick duration history for charting (ms).
    sim_tick_history: VecDeque<f64>,
    /// Network rate tracking for per-second display.
    net_last_packets_sent: u64,
    net_last_packets_received: u64,
    net_last_bytes_sent: u64,
    net_last_bytes_received: u64,
    net_last_sample: Instant,
    net_packets_sent_per_sec: f64,
    net_packets_received_per_sec: f64,
    net_bytes_sent_per_sec: f64,
    net_bytes_received_per_sec: f64,
    /// Cached headline stats to avoid recomputing every frame.
    cached_frame_stats: CachedFrameStats,
    /// Audio volume controls (persisted between frames).
    pub audio_muted: bool,
    pub audio_bgm_volume: f32,
    pub audio_sfx_volume: f32,
    pub audio_spatial_volume: f32,
    pub audio_main_volume: f32,
    /// Audio commands generated during the last frame.
    pub audio_commands: Vec<AudioCommand>,
    /// Frame selected for inspection (click on FPS graph).
    pub inspected_frame: Option<FrameMeasurement>,
    /// Cached audio info (refreshed at DATA_REFRESH_INTERVAL).
    cached_audio_info: Option<AudioInfo>,
    /// Cached cache info (refreshed at DATA_REFRESH_INTERVAL).
    cached_cache_info: Option<CacheInfo>,
    /// Cached loader events (refreshed at DATA_REFRESH_INTERVAL).
    cached_loader_events: Vec<LoaderEvent>,
    /// Cached profiler thread data (refreshed at DATA_REFRESH_INTERVAL).
    cached_profiler_threads: Vec<ProfilerFrameData>,
    /// Last time cached data was refreshed.
    last_data_refresh: Instant,
    /// Packet inspector: captured packets.
    packet_entries: Vec<PacketEntry>,
    /// Packet inspector: receiver for new packets.
    packet_receiver: std::sync::mpsc::Receiver<PacketEntry>,
    /// Packet inspector: whether the window is open.
    packet_window_open: bool,
    /// Packet inspector: whether we are actively capturing.
    packet_capturing: bool,
    /// Packet inspector: show incoming packets.
    packet_show_incoming: bool,
    /// Packet inspector: show outgoing packets.
    packet_show_outgoing: bool,
    /// Packet inspector: show ping packets.
    packet_show_pings: bool,
    /// Packet inspector: text filter.
    packet_filter: String,
    /// Packet inspector: whether auto-scroll is enabled.
    packet_auto_scroll: bool,
    /// Packet inspector: index of the selected packet (for detail view).
    packet_selected: Option<usize>,
    /// Admin panel: whether the window is open.
    admin_window_open: bool,
    /// Admin panel: commands queued to send to server.
    pub admin_commands: Vec<String>,
    /// Admin panel: input fields for various commands.
    admin_warp_map: String,
    admin_warp_x: String,
    admin_warp_y: String,
    admin_spawn_name: String,
    admin_spawn_count: String,
    admin_item_name: String,
    admin_item_count: String,
    admin_blvl: String,
    admin_jlvl: String,
    admin_zeny: String,
    admin_speed: String,
    admin_str: String,
    admin_agi: String,
    admin_vit: String,
    admin_int: String,
    admin_dex: String,
    admin_luk: String,
    admin_player_name: String,
    admin_broadcast_msg: String,
    admin_quick_warp: usize,
    admin_job_selected: usize,
    admin_disguise_id: String,
    admin_refine_amount: String,
    admin_set_var: String,
    admin_set_val: String,
    admin_ban_time: String,
    admin_mute_time: String,
    /// Keybinding editor: whether the window is open.
    keybinding_window_open: bool,
    /// Keybinding editor: current binding data for display.
    keybinding_entries: Vec<KeybindingDisplayEntry>,
    /// Keybinding editor: commands generated during the last frame.
    pub keybinding_commands: Vec<KeybindingCommand>,
    /// Keybinding editor: current rebind state.
    keybinding_state: KeybindingEditorState,
    /// Keybinding editor: text filter.
    keybinding_filter: String,
    /// Packet crafter: whether the window is open.
    crafter_window_open: bool,
    /// Packet crafter: registered templates from packet metadata.
    crafter_templates: Vec<PacketTemplate>,
    /// Packet crafter: selected template index.
    crafter_selected: usize,
    /// Packet crafter: field values for the selected template.
    crafter_field_values: Vec<String>,
    /// Packet crafter: raw mode header input.
    crafter_raw_header: String,
    /// Packet crafter: raw mode payload input.
    crafter_raw_payload: String,
    /// Packet crafter: whether raw mode is active.
    crafter_raw_mode: bool,
    /// Packet crafter: status message.
    crafter_status: String,
    /// Packet crafter: commands generated during the last frame.
    pub crafter_commands: Vec<PacketCrafterCommand>,
    /// Packet crafter: direction filter for template list.
    crafter_direction_filter: usize,
    /// Packet crafter: text filter.
    crafter_filter: String,
    /// Inventory inspector: whether the window is open.
    inventory_window_open: bool,
    /// Inventory inspector: cached item list.
    inventory_entries: Vec<InventoryDebugEntry>,
    /// Inventory inspector: text filter.
    inventory_filter: String,
    /// Inventory inspector: sort column (0=index, 1=id, 2=name, 3=amount).
    inventory_sort: usize,
    /// Inventory inspector: commands generated during the last frame.
    pub inventory_commands: Vec<InventoryCommand>,
    /// Skills inspector: whether the window is open.
    /// Hotbar inspector state.
    hotbar_window_open: bool,
    hotbar_tabs: Vec<HotbarTabData>,
    pub hotbar_commands: Vec<HotbarCommand>,
    hotbar_selected_tab: usize,
    hotbar_editing_slot: Option<u16>,
    hotbar_edit_is_skill: bool,
    hotbar_edit_id: String,
    hotbar_edit_level: String,
    skills_window_open: bool,
    /// Skills inspector: cached entries.
    skills_entries: Vec<SkillDebugEntry>,
    /// Skills inspector: text filter.
    skills_filter: String,
    /// Skills inspector: sort column.
    skills_sort: usize,
    /// Skills inspector: commands generated during the last frame.
    pub skill_commands: Vec<SkillCommand>,
    /// Player stats inspector: whether the window is open.
    player_stats_window_open: bool,
    /// Player stats inspector: cached data.
    player_stats: PlayerStatsData,
    /// File browser inspector.
    file_browser_window_open: bool,
    file_tree: Option<FileTreeNode>,
    file_browser_filter: String,
    /// Equipment inspector.
    equipment_window_open: bool,
    /// Equipment inspector: commands generated during the last frame.
    pub equipment_commands: Vec<EquipmentCommand>,
    /// Status effects inspector.
    status_effects_window_open: bool,
    status_effects: Vec<StatusEffectEntry>,
    /// Library viewer: whether the window is open.
    library_window_open: bool,
    /// Library viewer: summary data.
    library_summary: LibrarySummary,
    /// Library viewer: commands generated during the last frame.
    pub library_commands: Vec<LibraryCommand>,
    /// Lobby state inspector.
    lobby_window_open: bool,
    /// Lobby state snapshot (updated from main thread each frame).
    pub lobby_state_text: String,
    /// Network connection inspector.
    network_window_open: bool,
    /// Network connection snapshot (updated from main thread each frame).
    pub connection_info_text: String,
    /// Whether a sim history dump was requested this frame.
    pub dump_sim_history_requested: bool,
    /// Library viewer: text filter for table entries.
    library_filter: String,
    /// Library viewer: selected table index.
    library_selected_table: usize,
    /// Library viewer: language overlay sources (ordered, persisted via bridge).
    library_language_sources: Vec<LanguageSourceEntry>,
    /// Library viewer: text field for adding a new language source path.
    library_add_path: String,
    /// Library viewer: text field for the label of a new language source.
    library_add_label: String,
    /// Library viewer: current page index for the item table.
    library_page: usize,
    /// Config editor: whether the window is open.
    config_window_open: bool,
    /// Config editor: which file is selected (index into CONFIG_FILES).
    config_selected: usize,
    /// Config editor: loaded text content of the current file.
    config_text: String,
    /// Config editor: status message (saved/error/etc).
    config_status: String,
    /// Config editor: whether the text has been modified since last load.
    config_dirty: bool,
}

impl DebugOverlay {
    pub fn new(device: &Device, surface_format: TextureFormat, window: &Window) -> Self {
        let (_dummy_sender, packet_receiver) = std::sync::mpsc::channel();
        Self::with_packet_receiver(device, surface_format, window, packet_receiver)
    }

    pub fn with_packet_receiver(device: &Device, surface_format: TextureFormat, window: &Window, packet_receiver: std::sync::mpsc::Receiver<PacketEntry>) -> Self {
        let egui_ctx = egui::Context::default();
        let mut style = (*egui_ctx.global_style()).clone();
        // Text selection in labels is disabled because egui's selection
        // doesn't properly release on mouse-up in the wgpu-v29 fork,
        // causing sticky selection that persists after clicking.
        style.interaction.selectable_labels = false;
        style.interaction.multi_widget_text_select = false;
        egui_ctx.set_global_style(style);
        let egui_winit_state = egui_winit::State::new(egui_ctx.clone(), egui_ctx.viewport_id(), window, None, None, None);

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
            visible: true,
            show_map_details: false,
            wants_pointer: false,
            wants_keyboard: false,
            overlay_time_ms: 0.0,
            selected_profiler_thread: 0,
            frame_time_history: VecDeque::new(),
            frame_measurement_history: VecDeque::new(),
            frame_time_history_total: 0.0,
            graph_height: 80.0,
            show_frame_time_bars: false,
            frame_time_y_scale: 0.0,
            overlay_timing: OverlayTiming::default(),
            sim_performance: SimPerformanceData::default(),
            sim_tick_history: VecDeque::new(),
            net_last_packets_sent: 0,
            net_last_packets_received: 0,
            net_last_bytes_sent: 0,
            net_last_bytes_received: 0,
            net_last_sample: Instant::now(),
            net_packets_sent_per_sec: 0.0,
            net_packets_received_per_sec: 0.0,
            net_bytes_sent_per_sec: 0.0,
            net_bytes_received_per_sec: 0.0,
            cached_frame_stats: CachedFrameStats::default(),
            audio_muted: false,
            audio_bgm_volume: 0.1,
            audio_sfx_volume: 1.0,
            audio_spatial_volume: 1.0,
            audio_main_volume: 1.0,
            audio_commands: Vec::new(),
            inspected_frame: None,
            cached_audio_info: None,
            cached_cache_info: None,
            cached_loader_events: Vec::new(),
            cached_profiler_threads: Vec::new(),
            last_data_refresh: Instant::now(),
            packet_entries: Vec::new(),
            packet_receiver,
            packet_window_open: false,
            packet_capturing: false,
            packet_show_incoming: true,
            packet_show_outgoing: true,
            packet_show_pings: false,
            packet_filter: String::new(),
            packet_auto_scroll: true,
            packet_selected: None,
            admin_window_open: false,
            admin_commands: Vec::new(),
            admin_warp_map: "prontera".to_owned(),
            admin_warp_x: "150".to_owned(),
            admin_warp_y: "150".to_owned(),
            admin_spawn_name: String::new(),
            admin_spawn_count: "1".to_owned(),
            admin_item_name: String::new(),
            admin_item_count: "1".to_owned(),
            admin_blvl: "10".to_owned(),
            admin_jlvl: "10".to_owned(),
            admin_zeny: "10000".to_owned(),
            admin_speed: "150".to_owned(),
            admin_str: "10".to_owned(),
            admin_agi: "10".to_owned(),
            admin_vit: "10".to_owned(),
            admin_int: "10".to_owned(),
            admin_dex: "10".to_owned(),
            admin_luk: "10".to_owned(),
            admin_player_name: String::new(),
            admin_broadcast_msg: String::new(),
            admin_quick_warp: 0,
            admin_job_selected: 0,
            admin_disguise_id: String::new(),
            admin_refine_amount: "10".to_owned(),
            admin_set_var: String::new(),
            admin_set_val: String::new(),
            admin_ban_time: "1d".to_owned(),
            admin_mute_time: "10".to_owned(),
            keybinding_window_open: false,
            keybinding_entries: Vec::new(),
            keybinding_commands: Vec::new(),
            keybinding_state: KeybindingEditorState::Idle,
            keybinding_filter: String::new(),
            crafter_window_open: false,
            crafter_templates: Vec::new(),
            crafter_selected: 0,
            crafter_field_values: Vec::new(),
            crafter_raw_header: String::new(),
            crafter_raw_payload: String::new(),
            crafter_raw_mode: false,
            crafter_status: String::new(),
            crafter_commands: Vec::new(),
            crafter_direction_filter: 0,
            crafter_filter: String::new(),
            hotbar_window_open: false,
            hotbar_tabs: Vec::new(),
            hotbar_commands: Vec::new(),
            hotbar_selected_tab: 0,
            hotbar_editing_slot: None,
            hotbar_edit_is_skill: true,
            hotbar_edit_id: String::new(),
            hotbar_edit_level: "1".to_owned(),
            skills_window_open: false,
            skills_entries: Vec::new(),
            skills_filter: String::new(),
            skills_sort: 0,
            skill_commands: Vec::new(),
            player_stats_window_open: false,
            player_stats: PlayerStatsData::default(),
            file_browser_window_open: false,
            file_tree: None,
            file_browser_filter: String::new(),
            equipment_window_open: false,
            equipment_commands: Vec::new(),
            status_effects_window_open: false,
            status_effects: Vec::new(),
            inventory_window_open: false,
            inventory_entries: Vec::new(),
            inventory_filter: String::new(),
            inventory_sort: 0,
            inventory_commands: Vec::new(),
            library_window_open: false,
            library_summary: LibrarySummary::default(),
            library_commands: Vec::new(),
            lobby_window_open: false,
            lobby_state_text: String::new(),
            network_window_open: false,
            connection_info_text: String::new(),
            dump_sim_history_requested: false,
            library_filter: String::new(),
            library_selected_table: 0,
            library_language_sources: vec![LanguageSourceEntry {
                label: "Game Data (iteminfo.lub)".to_string(),
                path: String::new(),
                enabled: true,
                is_base: true,
            }],
            library_add_path: String::new(),
            library_add_label: String::new(),
            library_page: 0,
            config_window_open: false,
            config_selected: 0,
            config_text: String::new(),
            config_status: String::new(),
            config_dirty: false,
        }
    }

    pub fn handle_event(&mut self, window: &Window, event: &WindowEvent) -> egui_winit::EventResponse {
        self.egui_winit_state.on_window_event(window, event)
    }

    /// Smoothed FPS computed from the rolling frame time history.
    pub fn smoothed_fps(&self) -> usize {
        if self.frame_time_history.is_empty() {
            return 0;
        }
        let avg_ms = self.frame_time_history_total / self.frame_time_history.len() as f64;
        if avg_ms > 0.0 { (1000.0 / avg_ms) as usize } else { 0 }
    }

    /// Set the packet templates for the crafter (built from packet metadata).
    pub fn set_sim_performance(&mut self, data: SimPerformanceData) {
        // Track sim tick duration history for charting.
        let tick_ms = data.tick_duration_us as f64 / 1000.0;
        self.sim_tick_history.push_back(tick_ms);
        while self.sim_tick_history.len() > 600 {
            self.sim_tick_history.pop_front();
        }

        // Compute network rates (per second).
        let now = Instant::now();
        let elapsed = now.duration_since(self.net_last_sample).as_secs_f64();
        if elapsed >= 1.0 {
            self.net_packets_sent_per_sec = (data.packets_sent - self.net_last_packets_sent) as f64 / elapsed;
            self.net_packets_received_per_sec = (data.packets_received - self.net_last_packets_received) as f64 / elapsed;
            self.net_bytes_sent_per_sec = (data.bytes_sent - self.net_last_bytes_sent) as f64 / elapsed;
            self.net_bytes_received_per_sec = (data.bytes_received - self.net_last_bytes_received) as f64 / elapsed;
            self.net_last_packets_sent = data.packets_sent;
            self.net_last_packets_received = data.packets_received;
            self.net_last_bytes_sent = data.bytes_sent;
            self.net_last_bytes_received = data.bytes_received;
            self.net_last_sample = now;
        }

        self.sim_performance = data;
    }

    pub fn set_packet_templates(&mut self, templates: Vec<PacketTemplate>) {
        self.crafter_templates = templates;
    }

    /// Update the hotbar data displayed in the hotbar inspector.
    /// Update a hotbar tab's data. Inserts or replaces the tab.
    pub fn set_hotbar_tab(&mut self, tab_data: HotbarTabData) {
        if let Some(existing) = self.hotbar_tabs.iter_mut().find(|t| t.tab == tab_data.tab) {
            *existing = tab_data;
        } else {
            self.hotbar_tabs.push(tab_data);
            self.hotbar_tabs.sort_by_key(|t| t.tab);
        }
    }

    /// Update the skill data displayed in the skills inspector.
    pub fn set_skills(&mut self, entries: Vec<SkillDebugEntry>) {
        self.skills_entries = entries;
    }

    /// Update the inventory data displayed in the inventory inspector.
    pub fn set_inventory(&mut self, entries: Vec<InventoryDebugEntry>) {
        self.inventory_entries = entries;
    }

    pub fn set_player_stats(&mut self, data: PlayerStatsData) {
        self.player_stats = data;
    }

    pub fn set_status_effects(&mut self, effects: Vec<StatusEffectEntry>) {
        self.status_effects = effects;
    }

    pub fn set_file_tree(&mut self, files: Vec<(String, String)>) {
        let mut root = FileTreeNode::new_dir("root".to_owned());
        for (path, archive) in &files {
            let parts: Vec<&str> = path.split('\\').collect();
            root.insert(&parts, archive);
        }
        root.sort();
        self.file_tree = Some(root);
    }

    /// Update the keybinding data displayed in the keybinding editor.
    pub fn set_keybindings(&mut self, entries: Vec<KeybindingDisplayEntry>) {
        self.keybinding_entries = entries;
    }

    /// Update the library summary data for the library viewer.
    pub fn set_library_summary(&mut self, summary: LibrarySummary) {
        self.library_summary = summary;
    }

    /// Set the language source list (called on startup to restore persisted state).
    pub fn set_language_sources(&mut self, sources: Vec<LanguageSourceEntry>) {
        self.library_language_sources = sources;
    }

    /// Whether the file browser window is currently open.
    pub fn is_file_browser_open(&self) -> bool {
        self.file_browser_window_open
    }

    /// Whether the library viewer window is currently open.
    pub fn is_library_open(&self) -> bool {
        self.library_window_open
    }

    /// Render the debug overlay.
    ///
    /// `profiler_threads` provides pre-fetched frame data for each profiler thread.
    ///
    /// `app_sections` is called inside the main Debug window for
    /// application-specific sections (e.g. render options).
    ///
    /// `app_windows` is called at the top level of the egui context for
    /// additional windows (e.g. map details editor).
    /// Update cached audio, cache, loader, and profiler data if the refresh
    /// interval has elapsed. Call this before `render()`.
    pub fn refresh_cached_data(
        &mut self,
        audio_info_fn: impl FnOnce() -> Option<AudioInfo>,
        cache_info_fn: impl FnOnce() -> Option<CacheInfo>,
        loader_events_fn: impl FnOnce() -> Vec<LoaderEvent>,
        profiler_threads_fn: impl FnOnce() -> Vec<ProfilerFrameData>,
    ) {
        if self.last_data_refresh.elapsed() >= DATA_REFRESH_INTERVAL {
            self.cached_audio_info = audio_info_fn();
            self.cached_cache_info = cache_info_fn();
            self.cached_loader_events = loader_events_fn();
            self.cached_profiler_threads = profiler_threads_fn();
            self.last_data_refresh = Instant::now();
        }
    }

    pub fn render(
        &mut self,
        device: &Device,
        queue: &Queue,
        window: &Window,
        frame_view: &TextureView,
        screen_size: [u32; 2],
        current_fps: usize,
        renderer_info: &RendererInfo,
        map_info: Option<&MapInfo>,
        latest_frame_time_ms: Option<f64>,
        current_frame_measurement: Option<FrameMeasurement>,
        mut app_sections: impl FnMut(&mut egui::Ui),
        mut app_windows: impl FnMut(&egui::Context, &mut bool),
    ) -> CommandBuffer {
        let overlay_start = Instant::now();

        // Record the latest frame time only when the profiler is not paused
        if !Profiler::get_halted() {
            if let Some(ms) = latest_frame_time_ms {
                self.frame_time_history.push_back(ms);
                self.frame_time_history_total += ms;

                // Store the frame measurement for click-to-inspect
                if let Some(measurement) = current_frame_measurement {
                    self.frame_measurement_history.push_back(measurement);
                }

                // Evict entries older than the time window
                let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
                while self.frame_time_history_total > window_ms {
                    if let Some(old) = self.frame_time_history.pop_front() {
                        self.frame_time_history_total -= old;
                        self.frame_measurement_history.pop_front();
                    } else {
                        break;
                    }
                }
            }
        }

        // Drain incoming packets from the channel.
        if self.packet_capturing {
            while let Ok(entry) = self.packet_receiver.try_recv() {
                self.packet_entries.push(entry);
            }
        } else {
            // Discard packets when not capturing.
            while self.packet_receiver.try_recv().is_ok() {}
        }

        let overlay_time_ms = self.overlay_time_ms;
        let overlay_timing = self.overlay_timing.clone();
        let cached_frame_stats = &mut self.cached_frame_stats;
        let selected_thread = &mut self.selected_profiler_thread;
        let frame_time_history = &self.frame_time_history;
        let graph_height = &mut self.graph_height;
        let inspected_frame = &mut self.inspected_frame;
        let frame_measurement_history = &self.frame_measurement_history;
        let show_frame_time_bars = &mut self.show_frame_time_bars;
        let frame_time_y_scale = &mut self.frame_time_y_scale;
        let sim_perf = &self.sim_performance;
        let sim_tick_history = &self.sim_tick_history;
        let net_pkt_in = self.net_packets_received_per_sec;
        let net_pkt_out = self.net_packets_sent_per_sec;
        let net_bytes_in = self.net_bytes_received_per_sec;
        let net_bytes_out = self.net_bytes_sent_per_sec;
        self.audio_commands.clear();
        let audio_commands = &mut self.audio_commands;
        let audio_muted = &mut self.audio_muted;
        let audio_bgm_volume = &mut self.audio_bgm_volume;
        let audio_sfx_volume = &mut self.audio_sfx_volume;
        let audio_spatial_volume = &mut self.audio_spatial_volume;
        let audio_main_volume = &mut self.audio_main_volume;
        let cached_audio_info = &self.cached_audio_info;
        let cached_cache_info = &self.cached_cache_info;
        let cached_loader_events = &self.cached_loader_events;
        let cached_profiler_threads = &self.cached_profiler_threads;
        let packet_entries = &mut self.packet_entries;
        let packet_window_open = &mut self.packet_window_open;
        let packet_capturing = &mut self.packet_capturing;
        let packet_show_incoming = &mut self.packet_show_incoming;
        let packet_show_outgoing = &mut self.packet_show_outgoing;
        let packet_show_pings = &mut self.packet_show_pings;
        let packet_filter = &mut self.packet_filter;
        let packet_auto_scroll = &mut self.packet_auto_scroll;
        let packet_selected = &mut self.packet_selected;
        let admin_window_open = &mut self.admin_window_open;
        let keybinding_window_open = &mut self.keybinding_window_open;
        let keybinding_entries = &mut self.keybinding_entries;
        self.keybinding_commands.clear();
        let keybinding_commands = &mut self.keybinding_commands;
        let keybinding_state = &mut self.keybinding_state;
        let keybinding_filter = &mut self.keybinding_filter;
        let crafter_window_open = &mut self.crafter_window_open;
        let crafter_templates = &self.crafter_templates;
        let crafter_selected = &mut self.crafter_selected;
        let crafter_field_values = &mut self.crafter_field_values;
        let crafter_raw_header = &mut self.crafter_raw_header;
        let crafter_raw_payload = &mut self.crafter_raw_payload;
        let crafter_raw_mode = &mut self.crafter_raw_mode;
        let crafter_status = &mut self.crafter_status;
        self.crafter_commands.clear();
        let crafter_commands = &mut self.crafter_commands;
        let crafter_direction_filter = &mut self.crafter_direction_filter;
        let crafter_filter = &mut self.crafter_filter;
        let hotbar_window_open = &mut self.hotbar_window_open;
        let hotbar_tabs = &self.hotbar_tabs;
        self.hotbar_commands.clear();
        let hotbar_commands = &mut self.hotbar_commands;
        let hotbar_selected_tab = &mut self.hotbar_selected_tab;
        let hotbar_editing_slot = &mut self.hotbar_editing_slot;
        let hotbar_edit_is_skill = &mut self.hotbar_edit_is_skill;
        let hotbar_edit_id = &mut self.hotbar_edit_id;
        let hotbar_edit_level = &mut self.hotbar_edit_level;
        let skills_window_open = &mut self.skills_window_open;
        let skills_entries = &self.skills_entries;
        let skills_filter = &mut self.skills_filter;
        let skills_sort = &mut self.skills_sort;
        self.skill_commands.clear();
        let skill_commands = &mut self.skill_commands;
        let player_stats_window_open = &mut self.player_stats_window_open;
        let player_stats = &self.player_stats;
        let file_browser_window_open = &mut self.file_browser_window_open;
        let file_tree = &self.file_tree;
        let file_browser_filter = &mut self.file_browser_filter;
        let equipment_window_open = &mut self.equipment_window_open;
        self.equipment_commands.clear();
        let equipment_commands = &mut self.equipment_commands;
        let status_effects_window_open = &mut self.status_effects_window_open;
        let status_effects = &self.status_effects;
        let inventory_window_open = &mut self.inventory_window_open;
        let inventory_entries = &self.inventory_entries;
        let inventory_filter = &mut self.inventory_filter;
        let inventory_sort = &mut self.inventory_sort;
        self.inventory_commands.clear();
        let inventory_commands = &mut self.inventory_commands;
        let library_window_open = &mut self.library_window_open;
        let library_summary = &self.library_summary;
        self.library_commands.clear();
        let library_commands = &mut self.library_commands;
        let library_filter = &mut self.library_filter;
        let library_selected_table = &mut self.library_selected_table;
        let library_language_sources = &mut self.library_language_sources;
        let library_add_path = &mut self.library_add_path;
        let library_add_label = &mut self.library_add_label;
        let library_page = &mut self.library_page;
        self.dump_sim_history_requested = false;
        let dump_sim_history = &mut self.dump_sim_history_requested;
        let config_window_open = &mut self.config_window_open;
        let config_selected = &mut self.config_selected;
        let config_text = &mut self.config_text;
        let config_status = &mut self.config_status;
        let config_dirty = &mut self.config_dirty;
        self.admin_commands.clear();
        let admin_commands = &mut self.admin_commands;
        let admin_warp_map = &mut self.admin_warp_map;
        let admin_warp_x = &mut self.admin_warp_x;
        let admin_warp_y = &mut self.admin_warp_y;
        let admin_spawn_name = &mut self.admin_spawn_name;
        let admin_spawn_count = &mut self.admin_spawn_count;
        let admin_item_name = &mut self.admin_item_name;
        let admin_item_count = &mut self.admin_item_count;
        let admin_blvl = &mut self.admin_blvl;
        let admin_jlvl = &mut self.admin_jlvl;
        let admin_zeny = &mut self.admin_zeny;
        let admin_speed = &mut self.admin_speed;
        let admin_str = &mut self.admin_str;
        let admin_agi = &mut self.admin_agi;
        let admin_vit = &mut self.admin_vit;
        let admin_int = &mut self.admin_int;
        let admin_dex = &mut self.admin_dex;
        let admin_luk = &mut self.admin_luk;
        let admin_player_name = &mut self.admin_player_name;
        let admin_broadcast_msg = &mut self.admin_broadcast_msg;
        let admin_quick_warp = &mut self.admin_quick_warp;
        let admin_job_selected = &mut self.admin_job_selected;
        let admin_disguise_id = &mut self.admin_disguise_id;
        let admin_refine_amount = &mut self.admin_refine_amount;
        let admin_set_var = &mut self.admin_set_var;
        let admin_set_val = &mut self.admin_set_val;
        let admin_ban_time = &mut self.admin_ban_time;
        let admin_mute_time = &mut self.admin_mute_time;

        let raw_input = self.egui_winit_state.take_egui_input(window);
        let default_height = screen_size[1] as f32 * 0.85;
        let mut show_map_details = self.show_map_details;

        let mut section_map_ms = 0.0;
        let mut section_performance_ms = 0.0;
        let mut section_renderer_ms = 0.0;
        let mut section_app_ms = 0.0;
        let mut section_audio_ms = 0.0;
        let mut section_cache_ms = 0.0;
        let mut section_windows_ms = 0.0;

        let ui_build_start = Instant::now();

        #[expect(deprecated)]
        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            egui::Window::new("Debug")
                .default_width(340.0)
                .default_height(default_height)
                .resizable(true)
                .constrain(false)
                .vscroll(true)
                .show(ctx, |ui| {
                    // Tools bar at the top
                    ui.horizontal_wrapped(|ui| {
                        if ui.selectable_label(show_map_details, "Map Viewer").clicked() {
                            show_map_details = !show_map_details;
                        }
                        if ui.selectable_label(*packet_window_open, "Packets").clicked() {
                            *packet_window_open = !*packet_window_open;
                        }
                        if ui.selectable_label(*admin_window_open, "Admin").clicked() {
                            *admin_window_open = !*admin_window_open;
                        }
                        if ui.selectable_label(*config_window_open, "Config").clicked() {
                            *config_window_open = !*config_window_open;
                            if *config_window_open && config_text.is_empty() {
                                if let Some(path) = Self::CONFIG_FILES.first() {
                                    *config_text = std::fs::read_to_string(path).unwrap_or_else(|e| format!("Error: {e}"));
                                    *config_dirty = false;
                                    config_status.clear();
                                }
                            }
                        }
                        if ui.selectable_label(*keybinding_window_open, "Keybindings").clicked() {
                            *keybinding_window_open = !*keybinding_window_open;
                        }
                        if ui.selectable_label(*hotbar_window_open, "Hotbar").clicked() {
                            *hotbar_window_open = !*hotbar_window_open;
                        }
                        if ui.selectable_label(*skills_window_open, "Skills").clicked() {
                            *skills_window_open = !*skills_window_open;
                        }
                        if ui.selectable_label(*inventory_window_open, "Inventory").clicked() {
                            *inventory_window_open = !*inventory_window_open;
                        }
                        if ui.selectable_label(*player_stats_window_open, "Player Stats").clicked() {
                            *player_stats_window_open = !*player_stats_window_open;
                        }
                        if ui.selectable_label(*status_effects_window_open, "Effects").clicked() {
                            *status_effects_window_open = !*status_effects_window_open;
                        }
                        if ui.selectable_label(*equipment_window_open, "Equipment").clicked() {
                            *equipment_window_open = !*equipment_window_open;
                        }
                        if ui.selectable_label(*file_browser_window_open, "Files").clicked() {
                            *file_browser_window_open = !*file_browser_window_open;
                        }
                        if ui.selectable_label(*library_window_open, "Library").clicked() {
                            *library_window_open = !*library_window_open;
                        }
                        if ui.selectable_label(self.lobby_window_open, "Lobby").clicked() {
                            self.lobby_window_open = !self.lobby_window_open;
                        }
                        if ui.selectable_label(self.network_window_open, "Network").clicked() {
                            self.network_window_open = !self.network_window_open;
                        }
                        ui.separator();
                        if ui.small_button("Dump State").clicked() {
                            Self::dump_state(
                                player_stats, status_effects, skills_entries, inventory_entries,
                                hotbar_tabs, keybinding_entries, packet_entries, file_tree,
                            );
                        }
                        if ui.small_button("Dump Sim History")
                            .on_hover_text("Dump last 30s of simulation ticks to a text file")
                            .clicked()
                        {
                            *dump_sim_history = true;
                        }
                    });
                    ui.separator();

                    let t = Instant::now();
                    Self::render_map_section(ui, map_info);
                    section_map_ms = t.elapsed().as_secs_f64() * 1000.0;

                    let t = Instant::now();
                    Self::render_performance_section(ui, current_fps, overlay_time_ms, &overlay_timing, cached_profiler_threads, selected_thread, frame_time_history, graph_height, cached_loader_events, inspected_frame, frame_measurement_history, show_frame_time_bars, frame_time_y_scale, cached_frame_stats, sim_perf, sim_tick_history, net_pkt_in, net_pkt_out, net_bytes_in, net_bytes_out);
                    section_performance_ms = t.elapsed().as_secs_f64() * 1000.0;

                    let t = Instant::now();
                    Self::render_renderer_info_section(ui, renderer_info);
                    section_renderer_ms = t.elapsed().as_secs_f64() * 1000.0;

                    let t = Instant::now();
                    app_sections(ui);
                    section_app_ms = t.elapsed().as_secs_f64() * 1000.0;

                    let t = Instant::now();
                    Self::render_audio_section(ui, cached_audio_info.as_ref(), audio_commands, audio_muted, audio_bgm_volume, audio_sfx_volume, audio_spatial_volume, audio_main_volume);
                    section_audio_ms = t.elapsed().as_secs_f64() * 1000.0;

                    let t = Instant::now();
                    Self::render_cache_section(ui, cached_cache_info.as_ref());
                    section_cache_ms = t.elapsed().as_secs_f64() * 1000.0;
                });

            let windows_start = Instant::now();

            app_windows(ctx, &mut show_map_details);

            // Packet inspector window
            if *packet_window_open {
                egui::Window::new("Packet Inspector")
                    .open(packet_window_open)
                    .default_width(600.0)
                    .default_height(600.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_packet_window(ui, packet_entries, packet_capturing, packet_show_incoming, packet_show_outgoing, packet_show_pings, packet_filter, packet_auto_scroll, packet_selected, crafter_window_open);
                    });
            }

            // Packet crafter window
            if *crafter_window_open {
                egui::Window::new("Packet Crafter")
                    .open(crafter_window_open)
                    .default_width(420.0)
                    .default_height(350.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_crafter_window(ui, crafter_templates, crafter_selected, crafter_field_values, crafter_raw_header, crafter_raw_payload, crafter_raw_mode, crafter_status, crafter_commands, crafter_direction_filter, crafter_filter);
                    });
            }

            // Admin panel window
            if *admin_window_open {
                egui::Window::new("Admin Panel")
                    .open(admin_window_open)
                    .default_width(360.0)
                    .default_height(500.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_admin_window(
                            ui, admin_commands,
                            admin_warp_map, admin_warp_x, admin_warp_y,
                            admin_spawn_name, admin_spawn_count,
                            admin_item_name, admin_item_count,
                            admin_blvl, admin_jlvl, admin_zeny, admin_speed,
                            admin_str, admin_agi, admin_vit, admin_int, admin_dex, admin_luk,
                            admin_player_name, admin_broadcast_msg, admin_quick_warp,
                            admin_job_selected, admin_disguise_id, admin_refine_amount,
                            admin_set_var, admin_set_val, admin_ban_time, admin_mute_time,
                        );
                    });
            }

            // Config editor window
            if *config_window_open {
                egui::Window::new("Config Editor")
                    .open(config_window_open)
                    .default_width(500.0)
                    .default_height(500.0)
                    .resizable(true)
                    .constrain(false)
                    .show(ctx, |ui| {
                        Self::render_config_window(ui, config_selected, config_text, config_status, config_dirty);
                    });
            }

            // Keybinding editor window
            if *keybinding_window_open {
                egui::Window::new("Keybinding Editor")
                    .open(keybinding_window_open)
                    .default_width(600.0)
                    .default_height(500.0)
                    .resizable(true)
                    .constrain(false)
                    .show(ctx, |ui| {
                        Self::render_keybinding_window(ui, keybinding_entries, keybinding_commands, keybinding_state, keybinding_filter);
                    });
            }

            // Hotbar inspector window
            if *hotbar_window_open {
                egui::Window::new("Hotbar Inspector")
                    .open(hotbar_window_open)
                    .default_width(450.0)
                    .default_height(350.0)
                    .resizable(true)
                    .constrain(false)
                    .show(ctx, |ui| {
                        Self::render_hotbar_window(ui, hotbar_tabs, hotbar_commands, hotbar_selected_tab, hotbar_editing_slot, hotbar_edit_is_skill, hotbar_edit_id, hotbar_edit_level);
                    });
            }

            // Skills inspector window
            if *skills_window_open {
                egui::Window::new("Skills Inspector")
                    .open(skills_window_open)
                    .default_width(550.0)
                    .default_height(400.0)
                    .resizable(true)
                    .constrain(false)
                    .show(ctx, |ui| {
                        Self::render_skills_window(ui, skills_entries, skills_filter, skills_sort, skill_commands);
                    });
            }

            // Inventory inspector window
            if *inventory_window_open {
                egui::Window::new("Inventory Inspector")
                    .open(inventory_window_open)
                    .default_width(650.0)
                    .default_height(500.0)
                    .resizable(true)
                    .constrain(false)
                    .show(ctx, |ui| {
                        Self::render_inventory_window(ui, inventory_entries, inventory_filter, inventory_sort, inventory_commands);
                    });
            }

            // Player stats window
            if *player_stats_window_open {
                egui::Window::new("Player Stats")
                    .open(player_stats_window_open)
                    .default_width(400.0)
                    .default_height(500.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_player_stats_window(ui, player_stats);
                    });
            }

            // Equipment window
            if *equipment_window_open {
                egui::Window::new("Equipment")
                    .open(equipment_window_open)
                    .default_width(450.0)
                    .default_height(300.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_equipment_window(ui, &player_stats.equipped_items, equipment_commands);
                    });
            }

            // File browser window
            if *file_browser_window_open {
                egui::Window::new("Loaded Files")
                    .open(file_browser_window_open)
                    .default_width(500.0)
                    .default_height(600.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_file_browser_window(ui, file_tree, file_browser_filter);
                    });
            }

            // Status effects window
            if *status_effects_window_open {
                egui::Window::new("Status Effects")
                    .open(status_effects_window_open)
                    .default_width(450.0)
                    .default_height(300.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_status_effects_window(ui, status_effects);
                    });
            }

            // Library viewer window
            if *library_window_open {
                egui::Window::new("Library Viewer")
                    .open(library_window_open)
                    .default_width(600.0)
                    .default_height(500.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_library_window(ui, library_summary, library_commands, library_filter, library_selected_table, library_language_sources, library_add_path, library_add_label, library_page);
                    });
            }

            // Lobby state inspector
            if self.lobby_window_open {
                egui::Window::new("Lobby State")
                    .open(&mut self.lobby_window_open)
                    .default_width(400.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);
                        ui.label(&self.lobby_state_text);
                    });
            }

            // Network connection inspector
            if self.network_window_open {
                egui::Window::new("Network Connections")
                    .open(&mut self.network_window_open)
                    .default_width(400.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);
                        ui.label(&self.connection_info_text);
                    });
            }

            // Frame inspector window
            if let Some(frame) = inspected_frame.as_ref() {
                let mut inspector_open = true;
                egui::Window::new("Frame Inspector")
                    .open(&mut inspector_open)
                    .default_width(600.0)
                    .default_height(300.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_frame_inspector(ui, frame);
                    });
                if !inspector_open {
                    *inspected_frame = None;
                }
            }

            section_windows_ms = windows_start.elapsed().as_secs_f64() * 1000.0;
        });

        let ui_build_ms = ui_build_start.elapsed().as_secs_f64() * 1000.0;

        self.show_map_details = show_map_details;
        self.wants_pointer = self.egui_ctx.egui_wants_pointer_input();
        self.wants_keyboard = self.egui_ctx.egui_wants_keyboard_input()
            || !matches!(self.keybinding_state, KeybindingEditorState::Idle);

        self.egui_winit_state.handle_platform_output(window, full_output.platform_output);

        let tessellate_start = Instant::now();
        let tris = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let tessellate_ms = tessellate_start.elapsed().as_secs_f64() * 1000.0;

        for (id, image_delta) in &full_output.textures_delta.set {
            self.egui_renderer.update_texture(device, queue, *id, image_delta);
        }

        let screen_descriptor = ScreenDescriptor {
            size_in_pixels: screen_size,
            pixels_per_point: full_output.pixels_per_point,
        };

        let gpu_start = Instant::now();

        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("egui command encoder"),
        });

        self.egui_renderer.update_buffers(device, queue, &mut encoder, &tris, &screen_descriptor);

        {
            let render_pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("egui render pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: frame_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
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

        let command_buffer = encoder.finish();
        let gpu_ms = gpu_start.elapsed().as_secs_f64() * 1000.0;

        self.overlay_time_ms = overlay_start.elapsed().as_secs_f64() * 1000.0;
        self.overlay_timing = OverlayTiming {
            ui_build_ms,
            tessellate_ms,
            gpu_upload_ms: gpu_ms,
            section_map_ms,
            section_performance_ms,
            section_renderer_ms,
            section_app_ms,
            section_audio_ms,
            section_cache_ms,
            section_windows_ms,
        };

        command_buffer
    }

    // Special tab indices for non-profiler tabs.
    const TAB_SIM_THREAD: usize = 100;
    const TAB_NETWORK: usize = 101;

    fn render_performance_section(
        ui: &mut egui::Ui,
        current_fps: usize,
        overlay_time_ms: f64,
        overlay_timing: &OverlayTiming,
        profiler_threads: &[ProfilerFrameData],
        selected_thread: &mut usize,
        frame_time_history: &VecDeque<f64>,
        graph_height: &mut f32,
        loader_events: &[LoaderEvent],
        inspected_frame: &mut Option<FrameMeasurement>,
        frame_measurement_history: &VecDeque<FrameMeasurement>,
        show_frame_time_bars: &mut bool,
        frame_time_y_scale: &mut f32,
        cached_frame_stats: &mut CachedFrameStats,
        sim_perf: &SimPerformanceData,
        sim_tick_history: &VecDeque<f64>,
        net_pkt_in: f64,
        net_pkt_out: f64,
        net_bytes_in: f64,
        net_bytes_out: f64,
    ) {
        egui::CollapsingHeader::new("Performance")
            .default_open(true)
            .show(ui, |ui| {
                // Controls bar: profiler threads + Sim Thread + Network
                ui.horizontal(|ui| {
                    for (i, thread) in profiler_threads.iter().enumerate() {
                        if ui.selectable_label(*selected_thread == i, thread.thread_name).clicked() {
                            *selected_thread = i;
                        }
                    }
                    if ui.selectable_label(*selected_thread == Self::TAB_SIM_THREAD, "Sim Thread").clicked() {
                        *selected_thread = Self::TAB_SIM_THREAD;
                    }
                    if ui.selectable_label(*selected_thread == Self::TAB_NETWORK, "Network").clicked() {
                        *selected_thread = Self::TAB_NETWORK;
                    }
                    ui.separator();
                    let halted = Profiler::get_halted();
                    let label = if halted { "Resume" } else { "Pause" };
                    if ui.button(label).clicked() {
                        Profiler::set_halted(!halted);
                    }
                });

                match *selected_thread {
                    Self::TAB_SIM_THREAD => {
                        Self::render_sim_thread_view(ui, sim_perf, sim_tick_history);
                    }
                    Self::TAB_NETWORK => {
                        Self::render_network_view(ui, sim_perf, net_pkt_in, net_pkt_out, net_bytes_in, net_bytes_out);
                    }
                    0 => {
                        if let Some(data) = profiler_threads.first() {
                            Self::render_main_thread_view(ui, current_fps, overlay_time_ms, overlay_timing, data, frame_time_history, graph_height, inspected_frame, frame_measurement_history, show_frame_time_bars, frame_time_y_scale, cached_frame_stats);
                        }
                    }
                    i => {
                        if profiler_threads.get(i).is_some() {
                            Self::render_loader_thread_view(ui, loader_events);
                        }
                    }
                }
            });
    }

    fn render_sim_thread_view(
        ui: &mut egui::Ui,
        sim: &SimPerformanceData,
        tick_history: &VecDeque<f64>,
    ) {
        let tick_us = sim.tick_duration_us;
        let target_us = sim.target_tick_duration_us;
        let tick_ms = tick_us as f64 / 1000.0;
        let target_ms = target_us as f64 / 1000.0;
        let usage = if target_us > 0 { tick_us as f64 / target_us as f64 } else { 0.0 };

        // Headline stats.
        ui.horizontal(|ui| {
            ui.strong(format!("Tick: {:.2}ms", tick_ms));
            ui.separator();
            ui.label(format!("Budget: {:.1}ms", target_ms));
            ui.separator();
            ui.label(format!("{:.1}%", usage * 100.0));
            ui.separator();
            ui.label(format!("{} ent", sim.entity_count));
            ui.separator();
            ui.label(format!("{} cmd", sim.commands_processed));
            ui.separator();
            ui.label(format!("{} evt", sim.network_events_processed));
        });

        // Progress bar shows utilization percentage.
        let bar = egui::ProgressBar::new(usage.clamp(0.0, 1.0) as f32)
            .text(format!("{:.2}ms / {:.1}ms ({:.1}%)", tick_ms, target_ms, usage * 100.0));
        ui.add(bar);

        // Tick duration chart — auto-scaled to actual data range.
        if !tick_history.is_empty() {
            ui.add_space(4.0);
            // Auto-scale: use the actual max tick time, with a minimum of 1ms
            // so bars are always visible. Show target as a reference line.
            let data_max = tick_history.iter().copied().fold(0.0f64, f64::max);
            let chart_max = data_max.max(1.0) * 1.3;
            let chart_height = 60.0_f32;
            let (response, painter) = ui.allocate_painter(
                egui::vec2(ui.available_width(), chart_height),
                egui::Sense::hover(),
            );
            let rect = response.rect;

            // Background.
            painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(30, 30, 30));

            // Target budget line (may be off-screen if data is much smaller).
            if target_ms <= chart_max {
                let target_y = rect.bottom() - (target_ms / chart_max) as f32 * chart_height;
                painter.line_segment(
                    [egui::pos2(rect.left(), target_y), egui::pos2(rect.right(), target_y)],
                    egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 200, 50)),
                );
                painter.text(
                    egui::pos2(rect.right() - 45.0, target_y - 12.0),
                    egui::Align2::LEFT_TOP,
                    format!("{:.1}ms", target_ms),
                    egui::FontId::proportional(9.0),
                    egui::Color32::from_rgb(255, 200, 50),
                );
            }

            // Y-axis label for chart max.
            painter.text(
                egui::pos2(rect.left() + 2.0, rect.top() + 1.0),
                egui::Align2::LEFT_TOP,
                format!("{:.2}ms", chart_max),
                egui::FontId::proportional(9.0),
                egui::Color32::GRAY,
            );

            // Bars.
            let bar_width = (rect.width() / tick_history.len().max(1) as f32).max(1.0);
            for (i, &ms) in tick_history.iter().enumerate() {
                let x = rect.left() + i as f32 * bar_width;
                let h = ((ms / chart_max) as f32 * chart_height).max(1.0); // min 1px so it's visible
                let color = if ms > target_ms {
                    egui::Color32::from_rgb(255, 80, 80)
                } else {
                    egui::Color32::from_rgb(80, 200, 80)
                };
                painter.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(x, rect.bottom() - h), egui::vec2(bar_width.max(1.0), h)),
                    0.0,
                    color,
                );
            }
        }
    }

    fn render_network_view(
        ui: &mut egui::Ui,
        sim: &SimPerformanceData,
        pkt_in: f64,
        pkt_out: f64,
        bytes_in: f64,
        bytes_out: f64,
    ) {
        egui::Grid::new("net_grid").num_columns(6).striped(true).show(ui, |ui| {
            ui.strong("");
            ui.strong("Pkt/s");
            ui.strong("Bytes/s");
            ui.strong("Total Pkt");
            ui.strong("Total Bytes");
            ui.end_row();

            ui.label("Inbound");
            ui.label(format!("{:.0}", pkt_in));
            ui.label(Self::format_bytes_rate(bytes_in));
            ui.label(format!("{}", sim.packets_received));
            ui.label(Self::format_bytes(sim.bytes_received));
            ui.end_row();

            ui.label("Outbound");
            ui.label(format!("{:.0}", pkt_out));
            ui.label(Self::format_bytes_rate(bytes_out));
            ui.label(format!("{}", sim.packets_sent));
            ui.label(Self::format_bytes(sim.bytes_sent));
            ui.end_row();
        });

        ui.add_space(4.0);
        ui.weak("Byte counts are approximate (struct sizes, not wire bytes).");
    }

    fn format_bytes_rate(bytes_per_sec: f64) -> String {
        if bytes_per_sec >= 1_048_576.0 {
            format!("{:.1} MB/s", bytes_per_sec / 1_048_576.0)
        } else if bytes_per_sec >= 1024.0 {
            format!("{:.1} KB/s", bytes_per_sec / 1024.0)
        } else {
            format!("{:.0} B/s", bytes_per_sec)
        }
    }

    fn format_bytes(bytes: u64) -> String {
        if bytes >= 1_048_576 {
            format!("{:.1} MB", bytes as f64 / 1_048_576.0)
        } else if bytes >= 1024 {
            format!("{:.1} KB", bytes as f64 / 1024.0)
        } else {
            format!("{} B", bytes)
        }
    }

    fn render_main_thread_view(
        ui: &mut egui::Ui,
        current_fps: usize,
        overlay_time_ms: f64,
        overlay_timing: &OverlayTiming,
        data: &ProfilerFrameData,
        frame_time_history: &VecDeque<f64>,
        graph_height: &mut f32,
        inspected_frame: &mut Option<FrameMeasurement>,
        frame_measurement_history: &VecDeque<FrameMeasurement>,
        show_frame_time_bars: &mut bool,
        frame_time_y_scale: &mut f32,
        cached_stats: &mut CachedFrameStats,
    ) {
        if data.frames.is_empty() {
            ui.label("Waiting for frames...");
            return;
        }

        // Recompute headline stats only when history size changes (new frames
        // added or old ones evicted), which is much cheaper than every frame.
        if frame_time_history.len() != cached_stats.history_len {
            if frame_time_history.is_empty() {
                *cached_stats = CachedFrameStats::default();
            } else {
                let n = frame_time_history.len() as f64;
                cached_stats.avg = frame_time_history.iter().sum::<f64>() / n;
                cached_stats.min = frame_time_history.iter().copied().fold(f64::INFINITY, f64::min);
                cached_stats.max = frame_time_history.iter().copied().fold(0.0f64, f64::max);

                let p99_index = frame_time_history.len() / 100;
                let mut top: Vec<f64> = frame_time_history.iter().copied().collect();
                top.select_nth_unstable_by(p99_index, |a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
                cached_stats.p99 = top.get(p99_index).copied().unwrap_or(cached_stats.max);
                cached_stats.history_len = frame_time_history.len();
            }
        }
        let CachedFrameStats { avg, min, max, p99, .. } = *cached_stats;

        ui.horizontal(|ui| {
            ui.strong(format!("{current_fps} FPS"));
            ui.separator();
            ui.label(format!("{avg:.1}ms avg"));
            ui.separator();
            ui.label(format!("{min:.1} / {max:.1}ms"));
            ui.separator();
            ui.weak(format!("1%: {p99:.1}ms"));
        });

        ui.add_space(2.0);

        // Mode toggle + Y-scale info
        ui.horizontal(|ui| {
            if ui.selectable_label(!*show_frame_time_bars, "FPS").clicked() {
                *show_frame_time_bars = false;
                *frame_time_y_scale = 0.0; // reset on mode switch
            }
            if ui.selectable_label(*show_frame_time_bars, "Frame Time").clicked() {
                *show_frame_time_bars = true;
                *frame_time_y_scale = 0.0;
            }
            ui.separator();
            if *frame_time_y_scale > 0.0 {
                let scale_label = if *show_frame_time_bars {
                    format!("Y: {:.0}ms", *frame_time_y_scale)
                } else {
                    format!("Y: {:.0}fps", *frame_time_y_scale)
                };
                ui.weak(&scale_label);
                if ui.small_button("Reset").clicked() {
                    *frame_time_y_scale = 0.0;
                }
            }
        });

        ui.add_space(2.0);

        if *show_frame_time_bars {
            Self::render_frame_time_bars(ui, frame_time_history, graph_height, inspected_frame, frame_measurement_history, frame_time_y_scale, overlay_time_ms);
        } else {
            Self::render_fps_graph(ui, frame_time_history, graph_height, inspected_frame, frame_measurement_history, frame_time_y_scale);
        }

        ui.add_space(2.0);

        // Measurement statistics table
        Self::render_stats_table(ui, frame_measurement_history);

        ui.add_space(2.0);
        egui::CollapsingHeader::new(format!("Overlay: {overlay_time_ms:.2}ms"))
            .id_salt("overlay_timing")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("overlay_timing_grid")
                    .num_columns(2)
                    .spacing([6.0, 2.0])
                    .show(ui, |ui| {
                        ui.label("UI build");
                        ui.label(format!("{:.2}ms", overlay_timing.ui_build_ms));
                        ui.end_row();
                        ui.label("Tessellate");
                        ui.label(format!("{:.2}ms", overlay_timing.tessellate_ms));
                        ui.end_row();
                        ui.label("GPU upload + render");
                        ui.label(format!("{:.2}ms", overlay_timing.gpu_upload_ms));
                        ui.end_row();
                    });

                egui::CollapsingHeader::new("UI Build Breakdown")
                    .id_salt("ui_build_breakdown")
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::Grid::new("ui_build_breakdown_grid")
                            .num_columns(2)
                            .spacing([6.0, 2.0])
                            .show(ui, |ui| {
                                let sections = [
                                    ("Map", overlay_timing.section_map_ms),
                                    ("Performance", overlay_timing.section_performance_ms),
                                    ("Renderer", overlay_timing.section_renderer_ms),
                                    ("App (render opts)", overlay_timing.section_app_ms),
                                    ("Audio", overlay_timing.section_audio_ms),
                                    ("Cache", overlay_timing.section_cache_ms),
                                    ("Windows", overlay_timing.section_windows_ms),
                                ];
                                for (name, ms) in sections {
                                    let color = if ms > 1.0 {
                                        Color32::from_rgb(255, 130, 100)
                                    } else if ms > 0.5 {
                                        Color32::from_rgb(255, 220, 100)
                                    } else {
                                        Color32::from_rgb(150, 220, 150)
                                    };
                                    ui.label(name);
                                    ui.label(egui::RichText::new(format!("{ms:.2}ms")).color(color));
                                    ui.end_row();
                                }
                            });
                    });
            });
    }

    fn render_loader_thread_view(ui: &mut egui::Ui, events: &[LoaderEvent]) {
        if events.is_empty() {
            ui.label("No load events recorded");
            return;
        }

        ui.label(format!("{} events", events.len()));
        ui.add_space(2.0);

        egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
            egui::Grid::new("loader_events_grid")
                .num_columns(4)
                .spacing([6.0, 2.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("Time");
                    ui.strong("Duration");
                    ui.strong("Type");
                    ui.strong("Resource");
                    ui.end_row();

                    for event in events.iter().rev() {
                        // Timestamp as mm:ss.mmm
                        let mins = (event.start_time_secs / 60.0) as u32;
                        let secs = (event.start_time_secs % 60.0).floor() as u32;
                        let millis = ((event.start_time_secs % 1.0) * 1000.0) as u32;
                        ui.label(format!("{mins:02}:{secs:02}.{millis:03}"));

                        // Duration, color-coded
                        let dur_color = if !event.success {
                            Color32::from_rgb(255, 60, 60)
                        } else if event.duration_ms > 500.0 {
                            Color32::from_rgb(255, 100, 100)
                        } else if event.duration_ms > 100.0 {
                            Color32::from_rgb(255, 220, 60)
                        } else {
                            Color32::from_rgb(180, 180, 180)
                        };
                        let status = if event.success { "" } else { " FAIL" };
                        ui.colored_label(dur_color, format!("{:.1}ms{status}", event.duration_ms));

                        // Category
                        ui.label(&event.category);

                        // Resource name (truncated by chars, full on hover)
                        let char_count = event.resource.chars().count();
                        let display_name = if char_count > 30 {
                            let suffix: String = event.resource.chars().skip(char_count - 27).collect();
                            format!("...{suffix}")
                        } else {
                            event.resource.clone()
                        };
                        let response = ui.label(display_name);
                        if char_count > 30 {
                            response.on_hover_text(&event.resource);
                        }

                        ui.end_row();
                    }
                });
        });
    }

    /// FPS line graph with a fixed time window on the x-axis.
    /// Y-axis shows FPS (higher = better = higher on chart).
    /// Bottom edge is draggable to resize.
    fn render_fps_graph(
        ui: &mut egui::Ui,
        history: &VecDeque<f64>,
        graph_height: &mut f32,
        inspected_frame: &mut Option<FrameMeasurement>,
        measurement_history: &VecDeque<FrameMeasurement>,
        y_scale: &mut f32,
    ) {
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), *graph_height), egui::Sense::click());
        let rect = response.rect;

        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        if history.len() < 2 {
            return;
        }

        // Dynamic Y scale: auto-fit to max visible FPS, with scroll zoom.
        // Consume the scroll delta so it doesn't also scroll the parent panel.
        let data_max_fps = history.iter().map(|&ms| if ms > 0.0 { 1000.0 / ms } else { 0.0 }).fold(0.0f64, f64::max);
        if *y_scale <= 0.0 {
            *y_scale = (data_max_fps * 1.2).max(30.0) as f32;
        }
        if response.hovered() {
            let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y);
            if scroll != 0.0 {
                let factor = (1.0 + scroll * 0.003).clamp(0.8, 1.25);
                *y_scale = (*y_scale * factor).clamp(10.0, 1000.0);
            }
        }
        let max_fps = *y_scale as f64;

        // Reference lines
        for (target_fps, label, color) in [
            (30.0, "30", Color32::from_rgb(200, 180, 60)),
            (60.0, "60", Color32::from_rgb(80, 180, 80)),
            (120.0, "120", Color32::from_rgb(80, 140, 180)),
        ] {
            let y = rect.bottom() - (target_fps / max_fps) as f32 * rect.height();
            if y > rect.top() + 5.0 {
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    egui::Stroke::new(1.0, color.gamma_multiply(0.3)),
                );
                painter.text(
                    egui::pos2(rect.left() + 2.0, y - 1.0),
                    egui::Align2::LEFT_BOTTOM,
                    label,
                    egui::FontId::proportional(8.0),
                    color.gamma_multiply(0.5),
                );
            }
        }

        // Build points right-to-left using cumulative time
        let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
        let pixels_per_ms = rect.width() as f64 / window_ms;

        // Build FPS line points from our history
        // Build FPS line points — each point tracks its index into the history deque
        let mut cumulative_ms = 0.0;
        let mut points: Vec<(egui::Pos2, f64, usize)> = Vec::with_capacity(history.len());

        for (rev_i, &ms) in history.iter().rev().enumerate() {
            let x = rect.right() - (cumulative_ms * pixels_per_ms) as f32;
            if x < rect.left() {
                break;
            }
            let fps = if ms > 0.0 { 1000.0 / ms } else { 0.0 };
            let y = rect.bottom() - (fps / max_fps).min(1.0) as f32 * rect.height();
            let history_index = history.len() - 1 - rev_i;
            points.push((egui::pos2(x, y.clamp(rect.top(), rect.bottom())), ms, history_index));
            cumulative_ms += ms;
        }
        points.reverse();

        // Draw FPS line
        for window in points.windows(2) {
            let ms = window[1].1;
            let color = if ms > 33.333 {
                Color32::from_rgb(255, 80, 80)
            } else if ms > 16.667 {
                Color32::from_rgb(255, 220, 60)
            } else {
                Color32::from_rgb(60, 255, 130)
            };
            painter.line_segment([window[0].0, window[1].0], egui::Stroke::new(2.0, color));
        }

        // Hover + click to inspect
        if let Some(hover_pos) = response.hover_pos() {
            // Crosshair
            painter.line_segment(
                [egui::pos2(hover_pos.x, rect.top()), egui::pos2(hover_pos.x, rect.bottom())],
                egui::Stroke::new(1.0, Color32::from_white_alpha(60)),
            );

            // Find closest point
            if let Some((_, ms, history_index)) = points.iter().min_by(|a, b| {
                (a.0.x - hover_pos.x).abs().partial_cmp(&(b.0.x - hover_pos.x).abs()).unwrap_or(std::cmp::Ordering::Equal)
            }) {
                let fps = if *ms > 0.0 { 1000.0 / ms } else { 0.0 };
                response.clone().on_hover_text_at_pointer(format!("{fps:.0} fps ({ms:.2}ms)\nClick to inspect frame"));

                if response.clicked() {
                    if let Some(measurement) = measurement_history.get(*history_index) {
                        *inspected_frame = Some(measurement.clone());
                    }
                }
            }
        }

        // Resize handle
        let handle_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.bottom() - 3.0),
            egui::vec2(rect.width(), 6.0),
        );
        let handle_response = ui.interact(handle_rect, response.id.with("resize"), egui::Sense::drag());
        if handle_response.dragged() {
            *graph_height = (*graph_height + handle_response.drag_delta().y).clamp(40.0, 300.0);
        }
        if handle_response.hovered() || handle_response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            painter.line_segment(
                [egui::pos2(rect.left(), rect.bottom()), egui::pos2(rect.right(), rect.bottom())],
                egui::Stroke::new(2.0, Color32::from_white_alpha(120)),
            );
        }
    }

    /// Stacked bar chart showing per-frame measurement breakdown (like the legacy profiler).
    fn render_frame_time_bars(
        ui: &mut egui::Ui,
        history: &VecDeque<f64>,
        graph_height: &mut f32,
        inspected_frame: &mut Option<FrameMeasurement>,
        measurement_history: &VecDeque<FrameMeasurement>,
        y_scale: &mut f32,
        overlay_time_ms: f64,
    ) {
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), *graph_height), egui::Sense::click());
        let rect = response.rect;
        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        if history.len() < 2 || measurement_history.is_empty() {
            return;
        }

        // Dynamic Y scale: auto-fit to max visible frame time, with scroll zoom
        let data_max_ms = history.iter().copied().fold(0.0f64, f64::max);
        if *y_scale <= 0.0 {
            *y_scale = (data_max_ms * 1.2).max(5.0) as f32;
        }
        if response.hovered() {
            let scroll = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta).y);
            if scroll != 0.0 {
                let factor = (1.0 - scroll * 0.003).clamp(0.8, 1.25);
                *y_scale = (*y_scale * factor).clamp(1.0, 500.0);
            }
        }
        let max_frame_ms = *y_scale as f64;

        // Reference lines
        for (target_ms, label, color) in [
            (16.667, "60fps", Color32::from_rgb(80, 180, 80)),
            (33.333, "30fps", Color32::from_rgb(200, 180, 60)),
        ] {
            let y = rect.bottom() - (target_ms / max_frame_ms) as f32 * rect.height();
            if y > rect.top() + 5.0 {
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    egui::Stroke::new(1.0, color.gamma_multiply(0.3)),
                );
                painter.text(
                    egui::pos2(rect.left() + 2.0, y - 1.0),
                    egui::Align2::LEFT_BOTTOM,
                    label,
                    egui::FontId::proportional(8.0),
                    color.gamma_multiply(0.5),
                );
            }
        }

        // Build bars right-to-left using cumulative time
        let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
        let pixels_per_ms = rect.width() as f64 / window_ms;

        struct BarInfo {
            x: f32,
            width: f32,
            history_index: usize,
        }
        let mut bars: Vec<BarInfo> = Vec::with_capacity(history.len());
        let mut cumulative_ms = 0.0;

        for (rev_i, &ms) in history.iter().rev().enumerate() {
            let bar_w = (ms * pixels_per_ms) as f32;
            let x = rect.right() - (cumulative_ms * pixels_per_ms) as f32 - bar_w;
            if x + bar_w < rect.left() {
                break;
            }
            let history_index = history.len() - 1 - rev_i;
            bars.push(BarInfo { x, width: bar_w.max(1.0), history_index });
            cumulative_ms += ms;
        }
        bars.reverse();

        // Draw stacked bars — skip per-child breakdown for thin bars (optimization)
        for bar in &bars {
            if let Some(frame) = measurement_history.get(bar.history_index) {
                let root = frame.root_measurement();
                let total_ms = root.total_time_taken().as_secs_f64() * 1000.0;

                if bar.width < 3.0 {
                    // Thin bar: draw single rect with color based on frame time
                    let h = (total_ms / max_frame_ms).min(1.0) as f32 * rect.height();
                    let color = if total_ms > 33.333 {
                        Color32::from_rgb(220, 70, 70)
                    } else if total_ms > 16.667 {
                        Color32::from_rgb(220, 200, 50)
                    } else {
                        Color32::from_rgb(60, 200, 100)
                    };
                    painter.rect_filled(
                        egui::Rect::from_min_max(egui::pos2(bar.x, rect.bottom() - h), egui::pos2(bar.x + bar.width, rect.bottom())),
                        0.0,
                        color,
                    );
                } else {
                    // Wide bar: draw per-child measurement breakdown
                    let mut y_offset = 0.0f32;

                    for &child_index in &root.indices {
                        let m = &frame[child_index];
                        let ms = m.total_time_taken().as_secs_f64() * 1000.0;
                        let h = (ms / max_frame_ms).min(1.0) as f32 * rect.height();
                        if h < 0.5 { y_offset += h; continue; }

                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(bar.x, rect.bottom() - y_offset - h),
                                egui::pos2(bar.x + bar.width, rect.bottom() - y_offset),
                            ),
                            0.0,
                            measurement_color(m.name),
                        );
                        y_offset += h;
                    }

                    // Overhead (unaccounted time)
                    let children_ms: f64 = root.indices.iter().map(|&i| frame[i].total_time_taken().as_secs_f64() * 1000.0).sum();
                    let overhead_ms = total_ms - children_ms;
                    if overhead_ms > 0.1 {
                        let h = (overhead_ms / max_frame_ms).min(1.0) as f32 * rect.height();
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(bar.x, rect.bottom() - y_offset - h),
                                egui::pos2(bar.x + bar.width, rect.bottom() - y_offset),
                            ),
                            0.0,
                            Color32::from_rgb(60, 60, 60),
                        );
                    }
                }
            }
        }

        // Overlay cost reference line
        if overlay_time_ms > 0.01 {
            let overlay_y = rect.bottom() - (overlay_time_ms / max_frame_ms) as f32 * rect.height();
            if overlay_y > rect.top() && overlay_y < rect.bottom() {
                let overlay_color = Color32::from_rgb(255, 140, 255);
                painter.line_segment(
                    [egui::pos2(rect.left(), overlay_y), egui::pos2(rect.right(), overlay_y)],
                    egui::Stroke::new(1.0, overlay_color.gamma_multiply(0.5)),
                );
                painter.text(
                    egui::pos2(rect.right() - 2.0, overlay_y - 1.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("overlay {overlay_time_ms:.1}ms"),
                    egui::FontId::proportional(8.0),
                    overlay_color.gamma_multiply(0.7),
                );
            }
        }

        // Hover + click
        if let Some(hover_pos) = response.hover_pos() {
            painter.line_segment(
                [egui::pos2(hover_pos.x, rect.top()), egui::pos2(hover_pos.x, rect.bottom())],
                egui::Stroke::new(1.0, Color32::from_white_alpha(80)),
            );

            if let Some(bar) = bars.iter().find(|b| hover_pos.x >= b.x && hover_pos.x < b.x + b.width) {
                let ms = history[bar.history_index];
                let fps = if ms > 0.0 { 1000.0 / ms } else { 0.0 };
                response.clone().on_hover_text_at_pointer(format!("{ms:.2}ms ({fps:.0} fps)\nClick to inspect"));

                painter.rect_stroke(
                    egui::Rect::from_min_size(egui::pos2(bar.x, rect.top()), egui::vec2(bar.width, rect.height())),
                    0.0,
                    egui::Stroke::new(1.0, Color32::WHITE),
                    egui::StrokeKind::Outside,
                );

                if response.clicked() {
                    if let Some(measurement) = measurement_history.get(bar.history_index) {
                        *inspected_frame = Some(measurement.clone());
                    }
                }
            }
        }

        // Resize handle
        let handle_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.bottom() - 3.0),
            egui::vec2(rect.width(), 6.0),
        );
        let handle_response = ui.interact(handle_rect, response.id.with("resize"), egui::Sense::drag());
        if handle_response.dragged() {
            *graph_height = (*graph_height + handle_response.drag_delta().y).clamp(40.0, 300.0);
        }
        if handle_response.hovered() || handle_response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            painter.line_segment(
                [egui::pos2(rect.left(), rect.bottom()), egui::pos2(rect.right(), rect.bottom())],
                egui::Stroke::new(2.0, Color32::from_white_alpha(120)),
            );
        }
    }

    /// Render a hierarchical timeline of a single frame's measurements.
    fn render_frame_inspector(ui: &mut egui::Ui, frame: &FrameMeasurement) {
        let root = frame.root_measurement();
        let total = root.total_time_taken();
        let total_ms = total.as_secs_f64() * 1000.0;

        ui.strong(format!("Frame total: {total_ms:.2}ms"));
        ui.add_space(4.0);

        let timeline_height = 200.0;
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), timeline_height), egui::Sense::click());
        let rect = response.rect;
        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        if total.is_zero() { return; }

        let pixels_per_sec = rect.width() as f64 / total.as_secs_f64();
        let root_start = root.start_time;

        struct MeasurementLayout { index: usize, depth: usize }

        fn collect_layouts(frame: &FrameMeasurement, index: usize, depth: usize, layouts: &mut Vec<MeasurementLayout>) {
            layouts.push(MeasurementLayout { index, depth });
            for &child_index in &frame[index].indices {
                collect_layouts(frame, child_index, depth + 1, layouts);
            }
        }

        let mut layouts = Vec::new();
        for &child_index in &root.indices {
            collect_layouts(frame, child_index, 0, &mut layouts);
        }

        let max_depth = layouts.iter().map(|l| l.depth).max().unwrap_or(0) + 1;
        let row_height = (rect.height() / max_depth as f32).min(24.0);

        let mut clicked_info: Option<(String, f64, usize, Vec<(String, f64)>)> = None;
        let mut hovered_info: Option<(String, f64)> = None;

        for layout in &layouts {
            let measurement = &frame[layout.index];
            let start_offset = measurement.start_time.duration_since(root_start).as_secs_f64();
            let duration_ms = measurement.total_time_taken().as_secs_f64() * 1000.0;

            let x = rect.left() + (start_offset * pixels_per_sec) as f32;
            let w = (measurement.total_time_taken().as_secs_f64() * pixels_per_sec) as f32;
            let y = rect.top() + layout.depth as f32 * row_height;
            if w < 0.5 { continue; }

            let color = measurement_color(measurement.name);
            let bar_rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, row_height - 1.0));
            painter.rect_filled(bar_rect, 1.0, color);

            if w > 30.0 {
                let label = if w > 80.0 { format!("{} {duration_ms:.1}ms", measurement.name) } else { format!("{duration_ms:.1}") };
                painter.text(bar_rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(9.0), Color32::WHITE);
            }

            if let Some(hover_pos) = response.hover_pos() {
                if bar_rect.contains(hover_pos) {
                    hovered_info = Some((measurement.name.to_owned(), duration_ms));
                    painter.rect_stroke(bar_rect, 1.0, egui::Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Outside);
                    if response.clicked() {
                        let children: Vec<(String, f64)> = measurement.indices.iter().map(|&ci| {
                            let cm = &frame[ci];
                            (cm.name.to_owned(), cm.total_time_taken().as_secs_f64() * 1000.0)
                        }).collect();
                        clicked_info = Some((measurement.name.to_owned(), duration_ms, layout.depth, children));
                    }
                }
            }
        }

        if let Some((name, ms)) = &hovered_info {
            let pct = ms / total_ms * 100.0;
            response.clone().on_hover_text_at_pointer(format!("{name}: {ms:.2}ms ({pct:.1}%)\nClick for details"));
        }

        let inspector_id = ui.id().with("inspector_selected");
        if let Some(info) = clicked_info {
            ui.data_mut(|d| d.insert_temp(inspector_id, info));
        }

        if let Some((name, ms, depth, children)) = ui.data_mut(|d| d.get_temp::<(String, f64, usize, Vec<(String, f64)>)>(inspector_id).clone()) {
            ui.add_space(4.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong(&name);
                ui.separator();
                ui.label(format!("{ms:.2}ms ({:.1}%)", ms / total_ms * 100.0));
                ui.separator();
                ui.weak(format!("depth {depth}"));
            });
            if !children.is_empty() {
                ui.add_space(2.0);
                egui::Grid::new("inspector_children_grid").num_columns(3).spacing([6.0, 2.0]).striped(true).show(ui, |ui| {
                    ui.strong("Child"); ui.strong("Duration"); ui.strong("% of parent"); ui.end_row();
                    let mut sorted = children;
                    sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                    for (child_name, child_ms) in &sorted {
                        let pct = if ms > 0.0 { child_ms / ms * 100.0 } else { 0.0 };
                        ui.horizontal(|ui| {
                            let c = measurement_color(child_name);
                            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 1.0, c);
                            ui.label(child_name.as_str());
                        });
                        ui.label(format!("{child_ms:.2}ms"));
                        ui.label(format!("{pct:.1}%"));
                        ui.end_row();
                    }
                });
            }
        }

        ui.add_space(4.0);
        egui::CollapsingHeader::new("All measurements").id_salt("frame_all_measurements").default_open(false).show(ui, |ui| {
            fn render_measurement_tree(ui: &mut egui::Ui, frame: &FrameMeasurement, indices: &[usize], total_ms: f64, depth: usize) {
                let mut entries: Vec<(usize, &str, f64)> = indices.iter().map(|&i| {
                    let m = &frame[i];
                    (i, m.name, m.total_time_taken().as_secs_f64() * 1000.0)
                }).collect();
                entries.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

                for (index, name, ms) in entries {
                    let pct = if total_ms > 0.0 { ms / total_ms * 100.0 } else { 0.0 };
                    let m = &frame[index];
                    let has_children = !m.indices.is_empty();
                    let indent = "  ".repeat(depth);

                    if has_children {
                        egui::CollapsingHeader::new(format!("{indent}{name}  {ms:.2}ms  ({pct:.1}%)"))
                            .id_salt(format!("meas_{index}"))
                            .default_open(false)
                            .show(ui, |ui| {
                                render_measurement_tree(ui, frame, &m.indices, ms, depth + 1);
                            });
                    } else {
                        ui.horizontal(|ui| {
                            let c = measurement_color(name);
                            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 1.0, c);
                            ui.label(format!("{indent}{name}  {ms:.2}ms  ({pct:.1}%)"));
                        });
                    }
                }
            }

            render_measurement_tree(ui, frame, &root.indices, total_ms, 0);
        });
    }

    fn render_stats_table(ui: &mut egui::Ui, measurement_history: &VecDeque<FrameMeasurement>) {
        if measurement_history.is_empty() {
            return;
        }

        egui::CollapsingHeader::new("Measurements")
            .id_salt("stats_measurements")
            .default_open(false)
            .show(ui, |ui| {
                let last_frame = measurement_history.back().unwrap();

                // Aggregate mean/min/max per measurement name (last 128 frames)
                let stats_frame_count = measurement_history.len().min(Profiler::SAVED_FRAME_COUNT);
                let stats_start = measurement_history.len().saturating_sub(stats_frame_count);
                let mut stats_map: std::collections::HashMap<&str, (f64, f64, f64, usize)> = std::collections::HashMap::new();
                for frame in measurement_history.iter().skip(stats_start) {
                    for m in frame.measurements() {
                        if m.name.is_empty() { continue; }
                        let ms = m.total_time_taken().as_secs_f64() * 1000.0;
                        let entry = stats_map.entry(m.name).or_insert((0.0, f64::INFINITY, 0.0, 0));
                        entry.0 += ms;
                        entry.1 = entry.1.min(ms);
                        entry.2 = entry.2.max(ms);
                        entry.3 += 1;
                    }
                }

                // Flatten the tree into a sorted list with depth info
                struct FlatEntry<'a> {
                    name: &'a str,
                    depth: usize,
                    mean: f64,
                    min: f64,
                    max: f64,
                }

                fn collect_flat<'a>(
                    frame: &'a FrameMeasurement,
                    indices: &[usize],
                    depth: usize,
                    stats_map: &std::collections::HashMap<&str, (f64, f64, f64, usize)>,
                    out: &mut Vec<FlatEntry<'a>>,
                ) {
                    let mut entries: Vec<(usize, &str, f64)> = indices.iter().map(|&i| {
                        let m = &frame[i];
                        let (sum, _, _, count) = stats_map.get(m.name).copied().unwrap_or((0.0, 0.0, 0.0, 1));
                        (i, m.name, if count > 0 { sum / count as f64 } else { 0.0 })
                    }).collect();
                    entries.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

                    for (index, name, mean) in entries {
                        let (_, min, max, _) = stats_map.get(name).copied().unwrap_or((0.0, 0.0, 0.0, 1));
                        out.push(FlatEntry { name, depth, mean, min, max });
                        let m = &frame[index];
                        if !m.indices.is_empty() {
                            collect_flat(frame, &m.indices, depth + 1, stats_map, out);
                        }
                    }
                }

                let root = last_frame.root_measurement();
                let mut flat: Vec<FlatEntry> = Vec::new();
                collect_flat(last_frame, &root.indices, 0, &stats_map, &mut flat);
                egui::Grid::new("stats_grid")
                    .num_columns(4)
                    .spacing([6.0, 2.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Name");
                        ui.strong("Mean");
                        ui.strong("Min");
                        ui.strong("Max");
                        ui.end_row();

                        for entry in &flat {
                            ui.horizontal(|ui| {
                                let c = measurement_color(entry.name);
                                let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, 1.0, c);
                                let indent = "  ".repeat(entry.depth);
                                let prefix = if entry.depth > 0 { "└ " } else { "" };
                                ui.label(format!("{indent}{prefix}{}", entry.name));
                            });
                            ui.label(format!("{:.2}ms", entry.mean));
                            ui.weak(format!("{:.2}", entry.min));
                            ui.weak(format!("{:.2}", entry.max));
                            ui.end_row();
                        }
                    });
            });
    }

    fn render_renderer_info_section(ui: &mut egui::Ui, info: &RendererInfo) {
        egui::CollapsingHeader::new("Renderer")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("renderer_info_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Adapter");
                        ui.strong(&info.adapter_name);
                        ui.end_row();

                        ui.label("Backend");
                        ui.strong(&info.backend);
                        ui.end_row();

                        ui.label("Device type");
                        ui.strong(&info.device_type);
                        ui.end_row();

                        ui.label("Driver");
                        ui.strong(&info.driver);
                        ui.end_row();

                        if !info.driver_info.is_empty() {
                            ui.label("Driver info");
                            ui.strong(&info.driver_info);
                            ui.end_row();
                        }

                        ui.label("Surface format");
                        ui.strong(&info.surface_format);
                        ui.end_row();

                        ui.label("Viewport");
                        ui.strong(format!("{}x{}", info.viewport_width, info.viewport_height));
                        ui.end_row();
                    });
            });
    }

    fn render_audio_section(
        ui: &mut egui::Ui,
        audio_info: Option<&AudioInfo>,
        audio_commands: &mut Vec<AudioCommand>,
        muted: &mut bool,
        bgm_volume: &mut f32,
        sfx_volume: &mut f32,
        spatial_volume: &mut f32,
        main_volume: &mut f32,
    ) {
        egui::CollapsingHeader::new("Audio")
            .id_salt("audio_section")
            .default_open(false)
            .show(ui, |ui| {
                let Some(info) = audio_info else {
                    ui.label("Audio info unavailable");
                    return;
                };

                egui::Grid::new("audio_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        // Device info
                        ui.label("Device");
                        ui.label(&info.device_name);
                        ui.end_row();

                        ui.label("Sample rate");
                        ui.label(format!("{} Hz", info.sample_rate));
                        ui.end_row();

                        ui.label("Channels");
                        ui.label(format!("{}", info.channels));
                        ui.end_row();

                        ui.label("");
                        ui.end_row();

                        // Background music
                        ui.label("Background music");
                        if let Some((name, state)) = &info.background_music {
                            ui.label(format!("{name} ({state})"));
                        } else {
                            ui.weak("None");
                        }
                        ui.end_row();

                        if let Some(queued) = &info.queued_music {
                            ui.label("Queued music");
                            ui.label(queued);
                            ui.end_row();
                        }

                        ui.label("");
                        ui.end_row();

                        // Ambient sounds
                        ui.label("Ambient sources");
                        ui.label(format!("{}", info.total_ambient_count));
                        ui.end_row();

                        ui.label("Active spatial");
                        ui.label(format!("{}", info.active_ambient_count));
                        ui.end_row();

                        ui.label("Cycling ambient");
                        ui.label(format!("{}", info.cycling_ambient_count));
                        ui.end_row();

                        ui.label("");
                        ui.end_row();

                        // Sound effects
                        ui.label("Loaded SFX paths");
                        ui.label(format!("{}", info.loaded_sfx_count));
                        ui.end_row();

                        ui.label("Loading SFX");
                        ui.label(format!("{}", info.loading_sfx_count));
                        ui.end_row();

                        ui.label("Queued SFX");
                        ui.label(format!("{}", info.queued_sfx_count));
                        ui.end_row();

                        ui.label("");
                        ui.end_row();

                        // Cache
                        ui.label("SFX cache");
                        ui.label(format!("{} / {} items", info.cache_count, info.cache_max_count));
                        ui.end_row();

                        ui.label("Cache size");
                        ui.label(format!("{} / {}", info.cache_size, info.cache_max_size));
                        ui.end_row();
                    });

                // Volume controls
                ui.add_space(4.0);
                ui.strong("Volume Controls");

                if ui.checkbox(muted, "Mute").changed() {
                    audio_commands.push(AudioCommand::SetMute(*muted));
                }

                egui::Grid::new("audio_volume_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Main");
                        if ui.add(egui::Slider::new(main_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetMainVolume(*main_volume));
                        }
                        ui.end_row();

                        ui.label("BGM");
                        if ui.add(egui::Slider::new(bgm_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetBgmVolume(*bgm_volume));
                        }
                        ui.end_row();

                        ui.label("SFX");
                        if ui.add(egui::Slider::new(sfx_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetSfxVolume(*sfx_volume));
                        }
                        ui.end_row();

                        ui.label("Spatial");
                        if ui.add(egui::Slider::new(spatial_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetSpatialVolume(*spatial_volume));
                        }
                        ui.end_row();
                    });

                // Recently played SFX
                if !info.recent_sfx.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!("Recent SFX ({})", info.recent_sfx.len()))
                        .id_salt("recent_sfx")
                        .default_open(true)
                        .show(ui, |ui| {
                            for (secs_ago, path, sfx_type) in &info.recent_sfx {
                                let alpha = (1.0 - secs_ago / 5.0).clamp(0.0, 1.0);
                                let color = egui::Color32::from_rgba_unmultiplied(200, 200, 200, (alpha * 255.0) as u8);
                                ui.colored_label(color, format!("{secs_ago:.1}s ago  {sfx_type}  {path}"));
                            }
                        });
                }

                // Active ambient sounds
                if !info.active_ambients.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!("Active Ambients ({})", info.active_ambients.len()))
                        .id_salt("active_ambients")
                        .default_open(false)
                        .show(ui, |ui| {
                            for (key, path, is_cycling) in &info.active_ambients {
                                let cycling_tag = if *is_cycling { " [cycling]" } else { "" };
                                ui.label(format!("#{key} {path}{cycling_tag}"));
                            }
                        });
                }

                // Queued sound effects
                if !info.queued_sfx_details.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!("Queued SFX ({})", info.queued_sfx_details.len()))
                        .id_salt("queued_sfx")
                        .default_open(false)
                        .show(ui, |ui| {
                            for (path, sfx_type) in &info.queued_sfx_details {
                                ui.label(format!("{path} ({sfx_type})"));
                            }
                        });
                }

            });
    }

    fn render_cache_section(ui: &mut egui::Ui, cache_info: Option<&CacheInfo>) {
        egui::CollapsingHeader::new("Caches")
            .id_salt("cache_section")
            .default_open(false)
            .show(ui, |ui| {
                let Some(info) = cache_info else {
                    ui.label("Cache info unavailable");
                    return;
                };

                // Summary bar showing total usage
                let total_count: u32 = info.caches.iter().map(|c| c.count).sum();
                let total_max: u32 = info.caches.iter().map(|c| c.max_count).sum();
                ui.label(format!("{total_count} / {total_max} total entries"));
                ui.add_space(4.0);

                egui::Grid::new("cache_grid")
                    .num_columns(4)
                    .spacing([6.0, 3.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Cache");
                        ui.strong("Items");
                        ui.strong("Size");
                        ui.strong("Usage");
                        ui.end_row();

                        for cache in &info.caches {
                            ui.label(&cache.name);

                            ui.label(format!("{} / {}", cache.count, cache.max_count));

                            ui.label(format!("{} / {}", cache.size, cache.max_size));

                            // Usage bar
                            let pct = if cache.max_count > 0 {
                                cache.count as f32 / cache.max_count as f32
                            } else {
                                0.0
                            };
                            let bar_width = 60.0;
                            let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(bar_width, 12.0), egui::Sense::hover());
                            let painter = ui.painter();
                            painter.rect_filled(bar_rect, 2.0, egui::Color32::from_rgb(40, 40, 50));
                            let fill_width = bar_rect.width() * pct;
                            let fill_color = if pct > 0.9 {
                                egui::Color32::from_rgb(220, 60, 60)
                            } else if pct > 0.7 {
                                egui::Color32::from_rgb(220, 180, 60)
                            } else {
                                egui::Color32::from_rgb(60, 180, 100)
                            };
                            painter.rect_filled(
                                egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_width, bar_rect.height())),
                                2.0,
                                fill_color,
                            );
                            painter.text(
                                bar_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                format!("{:.0}%", pct * 100.0),
                                egui::FontId::proportional(8.0),
                                egui::Color32::WHITE,
                            );

                            ui.end_row();
                        }
                    });
            });
    }

    // ── Debug value tree parser ───────────────────────────────────────

    /// Parse a complete `{:#?}` string into a [`DebugValue`] tree.
    fn parse_debug(debug_str: &str) -> DebugValue {
        let lines: Vec<&str> = debug_str.lines().collect();
        let mut pos = 0;
        Self::parse_value(&lines, &mut pos)
    }

    /// Parse one value starting at `lines[pos]`.
    fn parse_value(lines: &[&str], pos: &mut usize) -> DebugValue {
        let Some(raw) = lines.get(*pos) else {
            return DebugValue::Simple(String::new());
        };
        let line = raw.trim().trim_end_matches(',');

        if line.ends_with('{') {
            let name = line[..line.len() - 1].trim().to_owned();
            *pos += 1;
            let fields = Self::parse_struct_fields(lines, pos);
            DebugValue::Struct { name, fields }
        } else if line.ends_with('(') {
            let name = line[..line.len() - 1].trim().to_owned();
            *pos += 1;
            let elements = Self::parse_elements(lines, pos, ')');
            DebugValue::Tuple { name, elements }
        } else if line == "[" {
            *pos += 1;
            let elements = Self::parse_elements(lines, pos, ']');
            DebugValue::Array(elements)
        } else {
            *pos += 1;
            DebugValue::Simple(line.to_owned())
        }
    }

    /// Parse struct fields `field: value, ...` until a closing `}`.
    fn parse_struct_fields(lines: &[&str], pos: &mut usize) -> Vec<(String, DebugValue)> {
        let mut fields = Vec::new();
        while let Some(raw) = lines.get(*pos) {
            let trimmed = raw.trim().trim_end_matches(',');
            if trimmed == "}" {
                *pos += 1;
                break;
            }
            // Expect "field_name: value_start"
            if let Some(colon) = raw.find(": ") {
                let field_name = raw[..colon].trim().to_owned();
                let rest = raw[colon + 2..].trim().trim_end_matches(',');

                if rest.ends_with('{') {
                    let struct_name = rest[..rest.len() - 1].trim().to_owned();
                    *pos += 1;
                    let sub = Self::parse_struct_fields(lines, pos);
                    fields.push((field_name, DebugValue::Struct { name: struct_name, fields: sub }));
                } else if rest.ends_with('(') {
                    let tuple_name = rest[..rest.len() - 1].trim().to_owned();
                    *pos += 1;
                    let elems = Self::parse_elements(lines, pos, ')');
                    fields.push((field_name, DebugValue::Tuple { name: tuple_name, elements: elems }));
                } else if rest == "[" {
                    *pos += 1;
                    let elems = Self::parse_elements(lines, pos, ']');
                    fields.push((field_name, DebugValue::Array(elems)));
                } else {
                    *pos += 1;
                    fields.push((field_name, DebugValue::Simple(rest.to_owned())));
                }
            } else {
                *pos += 1; // skip unexpected line
            }
        }
        fields
    }

    /// Parse comma-separated elements (array or tuple) until `close`.
    fn parse_elements(lines: &[&str], pos: &mut usize, close: char) -> Vec<DebugValue> {
        let close_str: String = close.into();
        let mut elements = Vec::new();
        while let Some(raw) = lines.get(*pos) {
            let trimmed = raw.trim().trim_end_matches(',');
            if trimmed == close_str {
                *pos += 1;
                break;
            }
            elements.push(Self::parse_value(lines, pos));
        }
        elements
    }

    // ── Debug value rendering ───────────────────────────────────────

    // ── Value type classification for syntax coloring ──────────────

    /// Classify a simple value string for syntax coloring.
    fn value_color(s: &str) -> Color32 {
        if s == "true" || s == "false" {
            Color32::from_rgb(220, 150, 80)   // bool — orange
        } else if s.starts_with('"') || s.starts_with("\"") {
            Color32::from_rgb(150, 200, 120)   // string — green
        } else if s.parse::<i128>().is_ok() || s.starts_with("0x") {
            Color32::from_rgb(180, 140, 255)   // integer — purple
        } else if s.parse::<f64>().is_ok() {
            Color32::from_rgb(180, 140, 255)   // float — purple
        } else {
            Color32::from_rgb(220, 180, 120)   // enum variant / other — warm
        }
    }

    // ── Unified recursive renderer ──────────────────────────────────

    /// Render any [`DebugValue`] recursively into egui.
    fn render_debug_value(ui: &mut egui::Ui, val: &DebugValue, id_base: &str) {
        match val {
            DebugValue::Simple(s) => {
                ui.label(egui::RichText::new(s).monospace().size(11.0).color(Self::value_color(s)));
            }
            DebugValue::Tuple { name, elements } if elements.len() == 1 && matches!(elements[0], DebugValue::Simple(_)) => {
                // Newtype wrapper: show inline as `Name(value)`
                let inner = match &elements[0] {
                    DebugValue::Simple(s) => s.as_str(),
                    _ => unreachable!(),
                };
                let text = format!("{name}({inner})");
                ui.label(egui::RichText::new(text).monospace().size(11.0).color(Self::value_color(inner)));
            }
            DebugValue::Tuple { name, elements } => {
                let header = if name.is_empty() {
                    format!("({} values)", elements.len())
                } else {
                    format!("{name}({})", elements.len())
                };
                egui::CollapsingHeader::new(
                    egui::RichText::new(header).monospace().size(10.5).color(Color32::from_rgb(180, 210, 240)),
                )
                .id_salt(id_base)
                .default_open(true)
                .show(ui, |ui| {
                    for (i, elem) in elements.iter().enumerate() {
                        Self::render_debug_value(ui, elem, &format!("{id_base}_t{i}"));
                    }
                });
            }
            DebugValue::Struct { name, fields } => {
                let header = if name.is_empty() {
                    format!("{{ {} }}", fields.len())
                } else {
                    format!("{name} {{ {} }}", fields.len())
                };
                egui::CollapsingHeader::new(
                    egui::RichText::new(header).monospace().size(10.5).color(Color32::from_rgb(180, 210, 240)),
                )
                .id_salt(id_base)
                .default_open(true)
                .show(ui, |ui| {
                    for (i, (fname, fval)) in fields.iter().enumerate() {
                        let fid = format!("{id_base}_f{i}");
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(fname)
                                    .monospace()
                                    .size(10.0)
                                    .color(Color32::from_rgb(130, 170, 210)),
                            );
                            Self::render_debug_value(ui, fval, &fid);
                        });
                    }
                });
            }
            DebugValue::Array(elems) if elems.is_empty() => {
                ui.label(egui::RichText::new("[]").monospace().size(11.0).color(Color32::from_rgb(160, 160, 160)));
            }
            DebugValue::Array(elems) => {
                let header = format!("[{}]", elems.len());
                egui::CollapsingHeader::new(
                    egui::RichText::new(header).monospace().size(10.5).color(Color32::from_rgb(180, 210, 240)),
                )
                .id_salt(id_base)
                .default_open(true)
                .show(ui, |ui| {
                    for (i, elem) in elems.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{i}"))
                                    .monospace()
                                    .size(10.0)
                                    .color(Color32::from_rgb(120, 120, 120)),
                            );
                            Self::render_debug_value(ui, elem, &format!("{id_base}_a{i}"));
                        });
                    }
                });
            }
        }
    }

    fn render_packet_window(
        ui: &mut egui::Ui,
        entries: &mut Vec<PacketEntry>,
        capturing: &mut bool,
        show_incoming: &mut bool,
        show_outgoing: &mut bool,
        show_pings: &mut bool,
        filter: &mut String,
        auto_scroll: &mut bool,
        selected: &mut Option<usize>,
        crafter_open: &mut bool,
    ) {
        let first_timestamp = entries.first().map(|e| e.timestamp);

        // Toolbar
        ui.horizontal(|ui| {
            let (capture_icon, capture_color) = if *capturing {
                ("\u{23F9}", Color32::from_rgb(220, 80, 80))
            } else {
                ("\u{25B6}", Color32::from_rgb(80, 200, 80))
            };
            if ui
                .add(egui::Button::new(egui::RichText::new(capture_icon).color(capture_color).size(14.0)))
                .on_hover_text(if *capturing { "Stop capturing" } else { "Start capturing" })
                .clicked()
            {
                *capturing = !*capturing;
            }

            if ui.button("Clear").on_hover_text("Clear all").clicked() {
                entries.clear();
                *selected = None;
            }

            ui.separator();

            let in_color = if *show_incoming { Color32::from_rgb(100, 180, 255) } else { Color32::GRAY };
            if ui.add(egui::Button::new(egui::RichText::new("IN").color(in_color).size(11.0))).clicked() {
                *show_incoming = !*show_incoming;
            }

            let out_color = if *show_outgoing { Color32::from_rgb(255, 180, 100) } else { Color32::GRAY };
            if ui.add(egui::Button::new(egui::RichText::new("OUT").color(out_color).size(11.0))).clicked() {
                *show_outgoing = !*show_outgoing;
            }

            let ping_color = if *show_pings { Color32::from_rgb(180, 180, 180) } else { Color32::GRAY };
            if ui.add(egui::Button::new(egui::RichText::new("Ping").color(ping_color).size(11.0))).clicked() {
                *show_pings = !*show_pings;
            }

            ui.separator();
            ui.toggle_value(auto_scroll, "\u{2193}").on_hover_text("Auto-scroll");

            if ui.button("Craft").on_hover_text("Open packet crafter").clicked() {
                *crafter_open = !*crafter_open;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(format!("{}", entries.len())).weak().size(11.0));
            });
        });

        // Filter bar
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(filter).desired_width(ui.available_width()));
        });

        ui.add_space(2.0);

        let filter_lower = filter.to_lowercase();

        // Ensure selected index is still valid
        if let Some(sel) = *selected {
            if sel >= entries.len() {
                *selected = None;
            }
        }

        // Two-column layout: packet list on the left, detail panel on the right
        let has_selection = selected.is_some();

        ui.columns(if has_selection { 2 } else { 1 }, |columns| {
            // Left column: packet list
            let list_ui = &mut columns[0];

            egui::ScrollArea::vertical()
                .id_salt("packet_list_scroll")
                .stick_to_bottom(*auto_scroll)
                .show(list_ui, |ui| {
                    ui.style_mut().spacing.item_spacing.y = 0.0;

                    for (idx, entry) in entries.iter().enumerate() {
                        // Direction filter
                        match entry.direction {
                            PacketDirection::Incoming if !*show_incoming => continue,
                            PacketDirection::Outgoing if !*show_outgoing => continue,
                            _ => {}
                        }
                        if entry.is_ping && !*show_pings {
                            continue;
                        }
                        if !filter_lower.is_empty() && !entry.name.to_lowercase().contains(&filter_lower) {
                            continue;
                        }

                        let is_selected = *selected == Some(idx);
                        let (dir_tag, dir_color) = match entry.direction {
                            PacketDirection::Incoming => ("\u{2B07}", Color32::from_rgb(100, 180, 255)),
                            PacketDirection::Outgoing => ("\u{2B06}", Color32::from_rgb(255, 180, 100)),
                        };

                        // Relative timestamp
                        let time_str = if let Some(first) = first_timestamp {
                            let elapsed = entry.timestamp.duration_since(first);
                            format!("{:>3}.{:03}", elapsed.as_secs(), elapsed.subsec_millis())
                        } else {
                            "  0.000".to_owned()
                        };

                        // Build the row as a LayoutJob
                        let mut job = egui::text::LayoutJob::default();
                        job.append(&time_str, 0.0, egui::TextFormat {
                            font_id: egui::FontId::monospace(10.0),
                            color: Color32::from_rgb(120, 120, 120),
                            ..Default::default()
                        });
                        job.append(&format!(" {dir_tag} "), 0.0, egui::TextFormat {
                            font_id: egui::FontId::monospace(10.0),
                            color: dir_color,
                            ..Default::default()
                        });
                        job.append(&format!("{:04X} ", entry.header), 0.0, egui::TextFormat {
                            font_id: egui::FontId::monospace(10.0),
                            color: Color32::from_rgb(140, 140, 140),
                            ..Default::default()
                        });
                        let name_color = if is_selected {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(210, 210, 210)
                        };
                        job.append(&entry.name, 0.0, egui::TextFormat {
                            font_id: egui::FontId::monospace(10.0),
                            color: name_color,
                            ..Default::default()
                        });

                        let response = ui.selectable_label(is_selected, job);
                        if response.clicked() {
                            *selected = if is_selected { None } else { Some(idx) };
                        }
                    }
                });

            // Right column: detail panel
            if has_selection {
                let detail_ui = &mut columns[1];

                if let Some(sel_idx) = *selected {
                    if let Some(entry) = entries.get(sel_idx) {
                        Self::render_packet_detail(detail_ui, entry, first_timestamp);
                    }
                }
            }
        });
    }

    fn render_packet_detail(ui: &mut egui::Ui, entry: &PacketEntry, first_timestamp: Option<Instant>) {
        ui.set_min_width(ui.available_width());
        let (dir_label, dir_color) = match entry.direction {
            PacketDirection::Incoming => ("IN", Color32::from_rgb(100, 180, 255)),
            PacketDirection::Outgoing => ("OUT", Color32::from_rgb(255, 180, 100)),
        };

        // Header with packet name
        ui.label(egui::RichText::new(&entry.name).strong().size(13.0));

        // Metadata row
        ui.horizontal(|ui| {
            // Direction badge
            let (badge_rect, _) = ui.allocate_exact_size(egui::vec2(28.0, 14.0), egui::Sense::hover());
            ui.painter().rect_filled(badge_rect, 3.0, dir_color.linear_multiply(0.3));
            ui.painter().text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                dir_label,
                egui::FontId::monospace(9.0),
                dir_color,
            );

            ui.label(egui::RichText::new(format!("0x{:04X}", entry.header)).monospace().color(Color32::from_rgb(160, 160, 160)).size(11.0));

            if entry.is_ping {
                ui.label(egui::RichText::new("ping").color(Color32::from_rgb(120, 120, 120)).size(10.0));
            }

            if let Some(first) = first_timestamp {
                let elapsed = entry.timestamp.duration_since(first);
                ui.label(
                    egui::RichText::new(format!("{}.{:03}s", elapsed.as_secs(), elapsed.subsec_millis()))
                        .color(Color32::from_rgb(120, 120, 120))
                        .size(10.0),
                );
            }

            if ui.small_button("Copy").on_hover_text("Copy raw packet debug output").clicked() {
                ui.ctx().copy_text(entry.debug_content.clone());
            }
        });

        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);

        // Parse the debug output into a tree and render recursively
        egui::ScrollArea::vertical()
            .id_salt("packet_detail_scroll")
            .show(ui, |ui| {
                let tree = Self::parse_debug(&entry.debug_content);
                match &tree {
                    DebugValue::Struct { fields, .. } if !fields.is_empty() => {
                        // Render top-level fields directly (skip the outer collapsing header)
                        for (i, (fname, fval)) in fields.iter().enumerate() {
                            let fid = format!("pkt_detail_f{i}");
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(fname)
                                        .monospace()
                                        .size(10.0)
                                        .color(Color32::from_rgb(130, 170, 210)),
                                );
                                Self::render_debug_value(ui, fval, &fid);
                            });
                        }
                    }
                    _ => {
                        // Fallback: raw text for unknown/error/unparseable
                        ui.add(egui::Label::new(
                            egui::RichText::new(&entry.debug_content).monospace().size(10.5),
                        ).wrap());
                    }
                }

                // Raw bytes hex dump
                if !entry.raw_bytes.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!("Raw Bytes ({} bytes)", entry.raw_bytes.len()))
                        .id_salt("packet_raw_bytes")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.small_button("Copy Hex").clicked() {
                                    let hex: Vec<String> = entry.raw_bytes.iter().map(|b| format!("{b:02X}")).collect();
                                    ui.ctx().copy_text(hex.join(" "));
                                }
                                if ui.small_button("Copy Array").clicked() {
                                    let hex: Vec<String> = entry.raw_bytes.iter().map(|b| format!("0x{b:02X}")).collect();
                                    ui.ctx().copy_text(format!("[{}]", hex.join(", ")));
                                }
                            });
                            ui.add_space(2.0);

                            let mut hex_dump = String::new();
                            for (i, chunk) in entry.raw_bytes.chunks(16).enumerate() {
                                let offset = i * 16;
                                hex_dump.push_str(&format!("{offset:04X}  "));
                                for (j, byte) in chunk.iter().enumerate() {
                                    hex_dump.push_str(&format!("{byte:02X} "));
                                    if j == 7 { hex_dump.push(' '); }
                                }
                                let padding = 16 - chunk.len();
                                for _ in 0..padding { hex_dump.push_str("   "); }
                                if chunk.len() <= 8 { hex_dump.push(' '); }
                                hex_dump.push_str(" |");
                                for byte in chunk {
                                    if byte.is_ascii_graphic() || *byte == b' ' {
                                        hex_dump.push(*byte as char);
                                    } else {
                                        hex_dump.push('.');
                                    }
                                }
                                hex_dump.push_str("|\n");
                            }
                            ui.add(egui::Label::new(
                                egui::RichText::new(&hex_dump).monospace().size(10.0),
                            ).wrap());
                        });
                }
            });
    }

    // Town data for the quick-warp dropdown.
    const CONFIG_FILES: &'static [&'static str] = &[
        "client/graphics_settings.ron",
        "client/audio_settings.ron",
        "client/game_settings.ron",
        "client/interface_settings.ron",
        "client/keybinding_settings.ron",
        "client/login_settings.ron",
    ];

    const TOWNS: &'static [(&'static str, &'static str, u16, u16)] = &[
        ("Prontera", "prontera", 156, 180),
        ("Geffen", "geffen", 120, 68),
        ("Payon", "payon", 179, 100),
        ("Morocc", "morocc", 156, 93),
        ("Alberta", "alberta", 28, 234),
        ("Aldebaran", "aldebaran", 140, 131),
        ("Izlude", "izlude", 128, 114),
        ("Comodo", "comodo", 209, 143),
        ("Hugel", "hugel", 96, 145),
        ("Rachel", "rachel", 130, 110),
        ("Lighthalzen", "lighthalzen", 158, 92),
        ("Einbroch", "einbroch", 64, 200),
        ("Veins", "veins", 216, 123),
        ("Amatsu", "amatsu", 198, 84),
        ("Louyang", "louyang", 217, 100),
        ("Gonryun", "gonryun", 160, 120),
        ("Ayothaya", "ayothaya", 150, 163),
        ("Brasilis", "brasilis", 182, 239),
        ("Malangdo", "malangdo", 140, 114),
        ("Splendide", "splendide", 200, 174),
        ("Dewata", "dewata", 200, 180),
        ("Eclage", "eclage", 110, 39),
    ];

    // Job data for the job change dropdown.
    const JOBS: &'static [(&'static str, &'static str)] = &[
        // 1st Class
        ("Novice", "Novice"),
        ("Swordman", "Swordsman"),
        ("Magician", "Mage"),
        ("Archer", "Archer"),
        ("Acolyte", "Acolyte"),
        ("Merchant", "Merchant"),
        ("Thief", "Thief"),
        // 2nd Class
        ("Knight", "Knight"),
        ("Priest", "Priest"),
        ("Wizard", "Wizard"),
        ("Blacksmith", "Blacksmith"),
        ("Hunter", "Hunter"),
        ("Assassin", "Assassin"),
        ("Crusader", "Crusader"),
        ("Monk", "Monk"),
        ("Sage", "Sage"),
        ("Rogue", "Rogue"),
        ("Alchemist", "Alchemist"),
        ("Bard", "Bard"),
        ("Dancer", "Dancer"),
        // Rebirth 2nd Class
        ("Lord Knight", "Lord_Knight"),
        ("High Priest", "High_Priest"),
        ("High Wizard", "High_Wizard"),
        ("Whitesmith", "Whitesmith"),
        ("Sniper", "Sniper"),
        ("Assassin Cross", "Assassin_Cross"),
        ("Paladin", "Paladin"),
        ("Champion", "Champion"),
        ("Professor", "Professor"),
        ("Stalker", "Stalker"),
        ("Creator", "Creator"),
        ("Clown", "Clown"),
        ("Gypsy", "Gypsy"),
        // 3rd Class
        ("Rune Knight", "Rune_Knight"),
        ("Warlock", "Warlock"),
        ("Ranger", "Ranger"),
        ("Arch Bishop", "Arch_Bishop"),
        ("Mechanic", "Mechanic"),
        ("Guillotine Cross", "Guillotine_Cross"),
        ("Royal Guard", "Royal_Guard"),
        ("Sorcerer", "Sorcerer"),
        ("Minstrel", "Minstrel"),
        ("Wanderer", "Wanderer"),
        ("Sura", "Sura"),
        ("Genetic", "Genetic"),
        ("Shadow Chaser", "Shadow_Chaser"),
        // Extended
        ("Super Novice", "Super_Novice"),
        ("Gunslinger", "Gunslinger"),
        ("Ninja", "Ninja"),
        ("Taekwon", "Taekwon"),
        ("Star Gladiator", "Star_Gladiator"),
        ("Soul Linker", "Soul_Linker"),
        // 4th Class
        ("Dragon Knight", "Dragon_Knight"),
        ("Meister", "Meister"),
        ("Shadow Cross", "Shadow_Cross"),
        ("Arch Mage", "Arch_Mage"),
        ("Cardinal", "Cardinal"),
        ("Windhawk", "Windhawk"),
        ("Imperial Guard", "Imperial_Guard"),
        ("Biolo", "Biolo"),
        ("Abyss Chaser", "Abyss_Chaser"),
        ("Troubadour", "Troubadour"),
        ("Trouvere", "Trouvere"),
        ("Inquisitor", "Inquisitor"),
        ("Summoner", "Summoner"),
    ];

    #[allow(clippy::too_many_arguments)]
    fn parse_hex_bytes(hex: &str) -> Result<Vec<u8>, String> {
        let hex = hex.replace(' ', "");
        if hex.len() % 2 != 0 {
            return Err("Hex string must have even length".to_owned());
        }
        let mut bytes = Vec::with_capacity(hex.len() / 2);
        for i in (0..hex.len()).step_by(2) {
            let byte = u8::from_str_radix(&hex[i..i + 2], 16).map_err(|e| format!("Invalid hex at position {i}: {e}"))?;
            bytes.push(byte);
        }
        Ok(bytes)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_crafter_window(
        ui: &mut egui::Ui,
        templates: &[PacketTemplate],
        selected: &mut usize,
        field_values: &mut Vec<String>,
        raw_header: &mut String,
        raw_payload: &mut String,
        raw_mode: &mut bool,
        status: &mut String,
        commands: &mut Vec<PacketCrafterCommand>,
        direction_filter: &mut usize,
        filter: &mut String,
    ) {
        // Mode tabs
        ui.horizontal(|ui| {
            if ui.selectable_label(!*raw_mode, "Known Packets").clicked() {
                *raw_mode = false;
                status.clear();
            }
            if ui.selectable_label(*raw_mode, "Raw Hex").clicked() {
                *raw_mode = true;
                status.clear();
            }
        });
        ui.separator();

        if *raw_mode {
            Self::render_crafter_raw(ui, raw_header, raw_payload, status, commands);
        } else {
            Self::render_crafter_template(ui, templates, selected, field_values, status, commands, direction_filter, filter);
        }
    }

    fn render_crafter_raw(
        ui: &mut egui::Ui,
        header: &mut String,
        payload: &mut String,
        status: &mut String,
        commands: &mut Vec<PacketCrafterCommand>,
    ) {
        egui::Grid::new("crafter_raw_grid")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("Header (hex)");
                ui.add(egui::TextEdit::singleline(header).desired_width(80.0).hint_text("0064").font(egui::FontId::monospace(12.0)));
                ui.end_row();

                ui.label("Payload (hex)");
                ui.add(
                    egui::TextEdit::multiline(payload)
                        .desired_width(ui.available_width())
                        .desired_rows(4)
                        .hint_text("00 01 02 FF")
                        .font(egui::FontId::monospace(12.0)),
                );
                ui.end_row();
            });

        ui.add_space(4.0);

        let header_trimmed = header.trim().replace(' ', "");
        let payload_trimmed = payload.trim().replace(' ', "");
        let header_valid = header_trimmed.len() == 4 && u16::from_str_radix(&header_trimmed, 16).is_ok();
        let payload_valid = payload_trimmed.is_empty() || Self::parse_hex_bytes(&payload_trimmed).is_ok();

        ui.horizontal(|ui| {
            let can_send = header_valid && payload_valid;
            if ui.add_enabled(can_send, egui::Button::new("Send to Map Server")).clicked() {
                let h = u16::from_str_radix(&header_trimmed, 16).unwrap();
                let mut bytes = h.to_le_bytes().to_vec();
                if !payload_trimmed.is_empty() {
                    if let Ok(payload_bytes) = Self::parse_hex_bytes(&payload_trimmed) {
                        bytes.extend(payload_bytes);
                    }
                }
                *status = format!("Sent {} bytes (0x{})", bytes.len(), header_trimmed.to_uppercase());
                commands.push(PacketCrafterCommand::SendRawToMapServer { bytes });
            }
        });

        Self::render_crafter_status(ui, status);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_crafter_template(
        ui: &mut egui::Ui,
        templates: &[PacketTemplate],
        selected: &mut usize,
        field_values: &mut Vec<String>,
        status: &mut String,
        commands: &mut Vec<PacketCrafterCommand>,
        direction_filter: &mut usize,
        filter: &mut String,
    ) {
        // Direction filter + search
        ui.horizontal(|ui| {
            for (i, label) in ["All", "Outgoing", "Incoming"].iter().enumerate() {
                if ui.selectable_label(*direction_filter == i, *label).clicked() {
                    *direction_filter = i;
                }
            }
            ui.separator();
            ui.label("Search:");
            ui.add(egui::TextEdit::singleline(filter).desired_width(120.0));
        });

        ui.add_space(4.0);

        // Filter templates
        let filter_lower = filter.to_lowercase();
        let filtered: Vec<(usize, &PacketTemplate)> = templates
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                let dir_ok = match *direction_filter {
                    1 => t.is_outgoing,
                    2 => !t.is_outgoing,
                    _ => true,
                };
                let text_ok = filter_lower.is_empty()
                    || t.name.to_lowercase().contains(&filter_lower)
                    || format!("{:04X}", t.header).to_lowercase().contains(&filter_lower);
                dir_ok && text_ok
            })
            .collect();

        // Packet selector
        let selected_name = templates
            .get(*selected)
            .map(|t| {
                let dir = if t.is_outgoing { "OUT" } else { "IN" };
                format!("[{dir}] {} (0x{:04X})", t.name, t.header)
            })
            .unwrap_or_else(|| "Select packet...".to_owned());

        let prev_selected = *selected;
        egui::ComboBox::from_id_salt("crafter_packet_select")
            .selected_text(&selected_name)
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for (idx, template) in &filtered {
                    let dir = if template.is_outgoing { "OUT" } else { "IN" };
                    let dir_color = if template.is_outgoing {
                        Color32::from_rgb(255, 180, 100)
                    } else {
                        Color32::from_rgb(100, 180, 255)
                    };
                    let label = egui::RichText::new(format!("[{dir}] {} (0x{:04X})", template.name, template.header)).color(dir_color);
                    ui.selectable_value(selected, *idx, label);
                }
            });

        // If selection changed, reset field values
        if *selected != prev_selected {
            if let Some(template) = templates.get(*selected) {
                *field_values = template.fields.iter().map(|_| String::from("0")).collect();
            }
            status.clear();
        }

        // Ensure field_values matches the selected template
        if let Some(template) = templates.get(*selected) {
            if field_values.len() != template.fields.len() {
                *field_values = template.fields.iter().map(|_| String::from("0")).collect();
            }

            ui.add_space(4.0);

            ui.label(
                egui::RichText::new(format!(
                    "Header: 0x{:04X} | {} | {} fields",
                    template.header,
                    if template.variable_length { "variable length" } else { "fixed length" },
                    template.fields.len(),
                ))
                .monospace()
                .size(11.0),
            );

            ui.add_space(4.0);

            // Field form
            if template.fields.is_empty() {
                ui.weak("No fields (header-only packet)");
            } else {
                egui::Grid::new("crafter_fields_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        for (i, field) in template.fields.iter().enumerate() {
                            let type_hint = match field.field_type {
                                PacketFieldType::U8 => "u8",
                                PacketFieldType::U16 => "u16",
                                PacketFieldType::U32 => "u32",
                                PacketFieldType::I16 => "i16",
                                PacketFieldType::I32 => "i32",
                                PacketFieldType::FixedString(_) => "str",
                                PacketFieldType::VarString => "string",
                                PacketFieldType::Bool => "bool",
                            };
                            ui.label(format!("{} ({})", field.name, type_hint));

                            let width = match field.field_type {
                                PacketFieldType::FixedString(_) | PacketFieldType::VarString => 200.0,
                                _ => 100.0,
                            };
                            ui.add(egui::TextEdit::singleline(&mut field_values[i]).desired_width(width));
                            ui.end_row();
                        }
                    });
            }

            ui.add_space(8.0);

            // Send button
            ui.horizontal(|ui| {
                if ui.button("Send to Server").clicked() {
                    match template.serialize(field_values) {
                        Ok(bytes) => {
                            *status = format!("Sent {} bytes (0x{:04X} {})", bytes.len(), template.header, template.name);
                            commands.push(PacketCrafterCommand::SendRawToMapServer { bytes });
                        }
                        Err(e) => {
                            *status = format!("Error: {e}");
                        }
                    }
                }

                if ui.button("Reset Fields").clicked() {
                    *field_values = template.fields.iter().map(|_| String::from("0")).collect();
                    status.clear();
                }
            });
        }

        Self::render_crafter_status(ui, status);
    }

    fn render_crafter_status(ui: &mut egui::Ui, status: &str) {
        if !status.is_empty() {
            ui.add_space(4.0);
            let color = if status.starts_with("Error") {
                Color32::from_rgb(255, 100, 100)
            } else {
                Color32::from_rgb(100, 200, 100)
            };
            ui.label(egui::RichText::new(status).color(color).size(11.0));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_hotbar_window(
        ui: &mut egui::Ui,
        tabs: &[HotbarTabData],
        commands: &mut Vec<HotbarCommand>,
        selected_tab: &mut usize,
        editing_slot: &mut Option<u16>,
        edit_is_skill: &mut bool,
        edit_id: &mut String,
        edit_level: &mut String,
    ) {
        if tabs.is_empty() {
            ui.label("No hotbar data received yet.");
            return;
        }

        // Tab selector + row shift
        ui.horizontal(|ui| {
            for (i, tab) in tabs.iter().enumerate() {
                let label = format!("Tab {}", tab.tab + 1);
                if ui.selectable_label(*selected_tab == i, &label).clicked() {
                    *selected_tab = i;
                    *editing_slot = None;
                }
            }
        });

        let tab_index = (*selected_tab).min(tabs.len() - 1);
        let tab = &tabs[tab_index];

        ui.horizontal(|ui| {
            ui.label(format!("{} slots | Row shift: {}", tab.slots.len(), tab.rotate));
            ui.separator();
            for shift in 0..4u8 {
                if ui.selectable_label(tab.rotate == shift, format!("{shift}")).clicked() {
                    commands.push(HotbarCommand::SetRowShift {
                        tab: tab.tab,
                        rotate: shift,
                    });
                }
            }
        });

        ui.separator();

        // Edit panel
        if let Some(slot) = *editing_slot {
            ui.group(|ui| {
                ui.label(egui::RichText::new(format!("Edit Slot {}", slot + 1)).strong());

                ui.horizontal(|ui| {
                    ui.label("Type:");
                    ui.selectable_value(edit_is_skill, true, "Skill");
                    ui.selectable_value(edit_is_skill, false, "Item");
                });

                egui::Grid::new("hotbar_edit_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label(if *edit_is_skill { "Skill ID" } else { "Item ID" });
                        ui.add(egui::TextEdit::singleline(edit_id).desired_width(80.0));
                        ui.end_row();

                        ui.label(if *edit_is_skill { "Level" } else { "Quantity" });
                        ui.add(egui::TextEdit::singleline(edit_level).desired_width(80.0));
                        ui.end_row();
                    });

                ui.horizontal(|ui| {
                    let id_valid = edit_id.parse::<u32>().is_ok();
                    let level_valid = edit_level.parse::<u16>().is_ok();

                    if ui.add_enabled(id_valid && level_valid, egui::Button::new("Apply")).clicked() {
                        if let (Ok(id), Ok(level)) = (edit_id.parse::<u32>(), edit_level.parse::<u16>()) {
                            commands.push(HotbarCommand::SetSlot {
                                tab: tab.tab,
                                slot,
                                is_skill: *edit_is_skill,
                                id,
                                level_or_count: level,
                            });
                            *editing_slot = None;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        *editing_slot = None;
                    }
                });
            });
            ui.separator();
        }

        // Slot table
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::Grid::new("hotbar_grid")
                .num_columns(6)
                .spacing([8.0, 3.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Slot").strong().size(11.0));
                    ui.label(egui::RichText::new("Type").strong().size(11.0));
                    ui.label(egui::RichText::new("ID").strong().size(11.0));
                    ui.label(egui::RichText::new("Lv/Qty").strong().size(11.0));
                    ui.label(egui::RichText::new("").size(11.0));
                    ui.label(egui::RichText::new("").size(11.0));
                    ui.end_row();

                    for entry in &tab.slots {
                        ui.label(egui::RichText::new(format!("{}", entry.index + 1)).monospace().size(11.0));

                        if entry.is_bound {
                            let type_color = if entry.hotkey_type == "Skill" {
                                Color32::from_rgb(130, 200, 255)
                            } else {
                                Color32::from_rgb(255, 200, 100)
                            };
                            ui.label(egui::RichText::new(&entry.hotkey_type).color(type_color).size(11.0));
                            ui.label(egui::RichText::new(format!("{}", entry.id)).monospace().size(11.0));
                            ui.label(egui::RichText::new(format!("{}", entry.level_or_count)).size(11.0));

                            ui.horizontal(|ui| {
                                if ui.small_button("Use").clicked() {
                                    commands.push(HotbarCommand::UseSlot {
                                        slot: entry.index,
                                        is_skill: entry.hotkey_type == "Skill",
                                        id: entry.id,
                                        level: entry.level_or_count,
                                    });
                                }
                                if ui.small_button("Edit").clicked() {
                                    *editing_slot = Some(entry.index);
                                    *edit_is_skill = entry.hotkey_type == "Skill";
                                    *edit_id = entry.id.to_string();
                                    *edit_level = entry.level_or_count.to_string();
                                }
                                if ui.small_button("Clear").clicked() {
                                    commands.push(HotbarCommand::ClearSlot {
                                        tab: tab.tab,
                                        slot: entry.index,
                                    });
                                }
                            });
                        } else {
                            ui.label(egui::RichText::new("-").weak().size(11.0));
                            ui.label(egui::RichText::new("-").weak().size(11.0));
                            ui.label(egui::RichText::new("-").weak().size(11.0));

                            if ui.small_button("Set").clicked() {
                                *editing_slot = Some(entry.index);
                                *edit_is_skill = true;
                                *edit_id = String::new();
                                *edit_level = "1".to_owned();
                            }
                        }

                        ui.end_row();
                    }
                });
        });
    }

    fn render_skills_window(
        ui: &mut egui::Ui,
        entries: &[SkillDebugEntry],
        filter: &mut String,
        sort_col: &mut usize,
        commands: &mut Vec<SkillCommand>,
    ) {
        ui.horizontal(|ui| {
            ui.label(format!("{} skills", entries.len()));
            ui.separator();
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(filter).desired_width(120.0));
        });

        ui.separator();

        let filter_lower = filter.to_lowercase();
        let mut filtered: Vec<&SkillDebugEntry> = entries
            .iter()
            .filter(|e| {
                filter_lower.is_empty()
                    || e.name.to_lowercase().contains(&filter_lower)
                    || e.skill_id.to_string().contains(&filter_lower)
                    || e.skill_type.to_lowercase().contains(&filter_lower)
            })
            .collect();

        match *sort_col {
            0 => filtered.sort_by_key(|e| e.skill_id),
            1 => filtered.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            2 => filtered.sort_by_key(|e| std::cmp::Reverse(e.level)),
            3 => filtered.sort_by(|a, b| a.skill_type.cmp(&b.skill_type)),
            4 => filtered.sort_by_key(|e| std::cmp::Reverse(e.sp_cost)),
            _ => {}
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::Grid::new("skills_grid")
                .num_columns(8)
                .spacing([8.0, 2.0])
                .striped(true)
                .show(ui, |ui| {
                    let headers = [
                        (0, "ID"),
                        (1, "Name"),
                        (2, "Lv"),
                        (3, "Type"),
                        (4, "SP"),
                    ];
                    for (col, label) in headers {
                        let text = if *sort_col == col {
                            egui::RichText::new(format!("{label} *")).strong().size(11.0)
                        } else {
                            egui::RichText::new(label).strong().size(11.0)
                        };
                        if ui.selectable_label(false, text).clicked() {
                            *sort_col = col;
                        }
                    }
                    ui.label(egui::RichText::new("Range").strong().size(11.0));
                    ui.label(egui::RichText::new("Info").strong().size(11.0));
                    ui.label(egui::RichText::new("").size(11.0));
                    ui.end_row();

                    for entry in &filtered {
                        ui.label(egui::RichText::new(format!("{}", entry.skill_id)).monospace().size(11.0));

                        let name_color = match entry.skill_type.as_str() {
                            "Passive" => Color32::from_rgb(180, 180, 180),
                            "Attack" => Color32::from_rgb(255, 130, 100),
                            "Ground" => Color32::from_rgb(200, 180, 100),
                            "SelfCast" => Color32::from_rgb(100, 200, 100),
                            "Support" => Color32::from_rgb(100, 180, 255),
                            "Trap" => Color32::from_rgb(200, 130, 200),
                            _ => Color32::from_rgb(200, 200, 200),
                        };
                        ui.label(egui::RichText::new(&entry.name).color(name_color).size(11.0));

                        ui.label(egui::RichText::new(format!("{}", entry.level)).size(11.0));

                        ui.label(egui::RichText::new(&entry.skill_type).color(name_color).size(11.0));

                        let sp_text = if entry.sp_cost > 0 {
                            egui::RichText::new(format!("{}", entry.sp_cost)).size(11.0)
                        } else {
                            egui::RichText::new("-").weak().size(11.0)
                        };
                        ui.label(sp_text);

                        let range_text = if entry.attack_range > 0 {
                            egui::RichText::new(format!("{}", entry.attack_range)).size(11.0)
                        } else {
                            egui::RichText::new("-").weak().size(11.0)
                        };
                        ui.label(range_text);

                        let mut info = Vec::new();
                        if entry.upgradable {
                            info.push("upgradable");
                        }
                        ui.label(egui::RichText::new(info.join(", ")).weak().size(10.0));

                        // Cast button — only for active (non-passive, learned) skills.
                        if entry.level > 0 && entry.skill_type != "Passive" {
                            let label = match entry.skill_type.as_str() {
                                "SelfCast" => "Cast",
                                "Attack" | "Support" => "Target",
                                "Ground" | "Trap" => "Place",
                                _ => "Cast",
                            };
                            if ui.small_button(label).clicked() {
                                commands.push(SkillCommand::Cast {
                                    skill_id: entry.skill_id,
                                    skill_level: entry.level,
                                    skill_type: entry.skill_type.clone(),
                                });
                            }
                        } else {
                            ui.label("");
                        }

                        ui.end_row();
                    }
                });
        });
    }

    fn render_inventory_window(
        ui: &mut egui::Ui,
        entries: &[InventoryDebugEntry],
        filter: &mut String,
        sort_col: &mut usize,
        commands: &mut Vec<InventoryCommand>,
    ) {
        // Toolbar
        ui.horizontal(|ui| {
            ui.label(format!("{} items", entries.len()));
            ui.separator();
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(filter).desired_width(120.0));
        });

        ui.separator();

        let filter_lower = filter.to_lowercase();
        let mut filtered: Vec<&InventoryDebugEntry> = entries
            .iter()
            .filter(|e| {
                filter_lower.is_empty()
                    || e.name.to_lowercase().contains(&filter_lower)
                    || e.item_id.to_string().contains(&filter_lower)
                    || e.index.to_string().contains(&filter_lower)
            })
            .collect();

        // Sort
        match *sort_col {
            0 => filtered.sort_by_key(|e| e.index),
            1 => filtered.sort_by_key(|e| e.item_id),
            2 => filtered.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            3 => filtered.sort_by(|a, b| b.amount.cmp(&a.amount)),
            _ => {}
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::Grid::new("inventory_grid")
                .num_columns(9)
                .spacing([8.0, 2.0])
                .striped(true)
                .show(ui, |ui| {
                    // Header row — clickable for sorting
                    let headers = [
                        (0, "Idx"),
                        (1, "Item ID"),
                        (2, "Name"),
                        (3, "Qty"),
                    ];
                    for (col, label) in headers {
                        let text = if *sort_col == col {
                            egui::RichText::new(format!("{label} *")).strong().size(11.0)
                        } else {
                            egui::RichText::new(label).strong().size(11.0)
                        };
                        if ui.selectable_label(false, text).clicked() {
                            *sort_col = col;
                        }
                    }
                    ui.label(egui::RichText::new("Type").strong().size(11.0));
                    ui.label(egui::RichText::new("Equip").strong().size(11.0));
                    ui.label(egui::RichText::new("Details").strong().size(11.0));
                    ui.label(egui::RichText::new("").size(11.0)); // actions
                    ui.label(egui::RichText::new("").size(11.0)); // desc
                    ui.end_row();

                    for entry in &filtered {
                        // Index
                        ui.label(egui::RichText::new(format!("{}", entry.index)).monospace().size(11.0));

                        // Item ID
                        ui.label(egui::RichText::new(format!("{}", entry.item_id)).monospace().size(11.0));

                        // Name
                        let name_color = if !entry.identified {
                            Color32::from_rgb(200, 200, 100)
                        } else if entry.is_equippable {
                            Color32::from_rgb(130, 200, 255)
                        } else {
                            Color32::from_rgb(200, 200, 200)
                        };
                        let name_text = if entry.refinement > 0 {
                            format!("+{} {}", entry.refinement, entry.name)
                        } else {
                            entry.name.clone()
                        };
                        ui.label(egui::RichText::new(&name_text).color(name_color).size(11.0));

                        // Amount
                        let amount_text = if entry.amount > 1 {
                            egui::RichText::new(format!("{}", entry.amount)).size(11.0)
                        } else {
                            egui::RichText::new("1").weak().size(11.0)
                        };
                        ui.label(amount_text);

                        // Type
                        let type_label = match entry.item_type {
                            0 => "Heal",
                            2 => "Usable",
                            3 => "Etc",
                            4 => "Weapon",
                            5 => "Armor",
                            6 => "Card",
                            7 => "Egg",
                            10 => "Ammo",
                            11 => "Delay Use",
                            18 => "Cash Use",
                            _ => "?",
                        };
                        ui.label(egui::RichText::new(type_label).weak().size(11.0));

                        // Equipped position
                        if entry.equipped.is_empty() || entry.equipped == "NONE" {
                            ui.label(egui::RichText::new("-").weak().size(11.0));
                        } else {
                            ui.label(egui::RichText::new(&entry.equipped).color(Color32::from_rgb(100, 220, 100)).size(11.0));
                        }

                        // Details: slots, equip slot
                        let mut details = Vec::new();
                        if entry.is_equippable && !entry.equip_slot.is_empty() && entry.equip_slot != "NONE" {
                            details.push(format!("slot: {}", entry.equip_slot));
                        }
                        let non_zero_slots: Vec<_> = entry.slots.iter().filter(|&&s| s != 0).map(|s| format!("{s}")).collect();
                        if !non_zero_slots.is_empty() {
                            details.push(format!("cards: [{}]", non_zero_slots.join(",")));
                        }
                        if !entry.identified {
                            details.push("unidentified".to_owned());
                        }
                        ui.label(egui::RichText::new(details.join(" | ")).weak().size(10.0));

                        if entry.is_equippable {
                            let is_equipped = entry.equipped_position_raw != 0;
                            if is_equipped {
                                if ui.small_button("Unequip").clicked() {
                                    commands.push(InventoryCommand::UnequipItem { index: entry.index });
                                }
                            } else if ui.small_button("Equip").clicked() {
                                commands.push(InventoryCommand::EquipItem {
                                    index: entry.index,
                                    equip_position: entry.equip_position_raw,
                                });
                            }
                        } else if ui.small_button("Use").clicked() {
                            commands.push(InventoryCommand::UseItem { index: entry.index });
                        }

                        // Description tooltip button.
                        if entry.description.is_empty() {
                            ui.label(egui::RichText::new("-").weak().size(11.0));
                        } else {
                            ui.small_button("Desc").on_hover_ui(|ui| {
                                ui.set_max_width(350.0);
                                for line in &entry.description {
                                    ui.label(line);
                                }
                            });
                        }

                        ui.end_row();
                    }
                });
        });
    }

    fn render_player_stats_window(ui: &mut egui::Ui, stats: &PlayerStatsData) {
        let stat_row = |ui: &mut egui::Ui, label: &str, base: i32, bonus: i32, cost: u8| {
            ui.label(label);
            ui.label(format!("{base}"));
            if bonus != 0 {
                ui.colored_label(egui::Color32::from_rgb(100, 200, 100), format!("+{bonus}"));
            } else {
                ui.label("");
            }
            ui.label(format!("= {}", base + bonus));
            ui.label(format!("(cost: {cost})"));
            ui.end_row();
        };

        egui::CollapsingHeader::new("Character").default_open(true).show(ui, |ui| {
            egui::Grid::new("char_info").num_columns(2).striped(true).show(ui, |ui| {
                ui.label("Name"); ui.label(&stats.name); ui.end_row();
                ui.label("Job ID"); ui.label(format!("{}", stats.job_id)); ui.end_row();
                ui.label("Base Level"); ui.label(format!("{}", stats.base_level)); ui.end_row();
                ui.label("Job Level"); ui.label(format!("{}", stats.job_level)); ui.end_row();
                ui.label("Hair ID"); ui.label(format!("{}", stats.hair_id)); ui.end_row();
                ui.label("Map"); ui.label(&stats.map_name); ui.end_row();
                ui.label("Position"); ui.label(format!("{}, {}", stats.tile_x, stats.tile_y)); ui.end_row();
                ui.label("Direction"); ui.label(format!("{}", stats.direction)); ui.end_row();
                ui.label("Move Speed"); ui.label(format!("{}", stats.movement_speed)); ui.end_row();
            });
        });

        egui::CollapsingHeader::new("Health & Resources").default_open(true).show(ui, |ui| {
            egui::Grid::new("health").num_columns(3).striped(true).show(ui, |ui| {
                ui.label("HP"); ui.label(format!("{} / {}", stats.hp, stats.max_hp));
                if stats.max_hp > 0 {
                    let pct = stats.hp as f32 / stats.max_hp as f32;
                    let bar = egui::ProgressBar::new(pct).desired_width(120.0);
                    ui.add(bar);
                }
                ui.end_row();
                ui.label("SP"); ui.label(format!("{} / {}", stats.sp, stats.max_sp));
                if stats.max_sp > 0 {
                    let pct = stats.sp as f32 / stats.max_sp as f32;
                    let bar = egui::ProgressBar::new(pct).desired_width(120.0).fill(egui::Color32::from_rgb(60, 80, 200));
                    ui.add(bar);
                }
                ui.end_row();
                if stats.max_ap > 0 {
                    ui.label("AP"); ui.label(format!("{} / {}", stats.ap, stats.max_ap));
                    let pct = stats.ap as f32 / stats.max_ap as f32;
                    let bar = egui::ProgressBar::new(pct).desired_width(120.0).fill(egui::Color32::from_rgb(200, 160, 40));
                    ui.add(bar);
                    ui.end_row();
                }
            });
        });

        egui::CollapsingHeader::new("Base Attributes").default_open(true).show(ui, |ui| {
            egui::Grid::new("attrs").num_columns(5).striped(true).show(ui, |ui| {
                ui.label("Stat"); ui.label("Base"); ui.label("Bonus"); ui.label("Total"); ui.label("Cost");
                ui.end_row();
                stat_row(ui, "STR", stats.str_base, stats.str_bonus, stats.str_cost);
                stat_row(ui, "AGI", stats.agi_base, stats.agi_bonus, stats.agi_cost);
                stat_row(ui, "VIT", stats.vit_base, stats.vit_bonus, stats.vit_cost);
                stat_row(ui, "INT", stats.int_base, stats.int_bonus, stats.int_cost);
                stat_row(ui, "DEX", stats.dex_base, stats.dex_bonus, stats.dex_cost);
                stat_row(ui, "LUK", stats.luk_base, stats.luk_bonus, stats.luk_cost);
            });
            ui.label(format!("Stat Points: {}  |  Skill Points: {}  |  ASPD: {}", stats.stat_points, stats.skill_points, stats.attack_speed));
        });

        if !stats.combat_stats.is_empty() {
            egui::CollapsingHeader::new("Combat Stats").default_open(true).show(ui, |ui| {
                egui::Grid::new("combat").num_columns(2).striped(true).show(ui, |ui| {
                    for (name, value) in &stats.combat_stats {
                        ui.label(name);
                        ui.label(value);
                        ui.end_row();
                    }
                });
            });
        }

    }

    fn render_equipment_window(ui: &mut egui::Ui, items: &[EquippedItemEntry], commands: &mut Vec<EquipmentCommand>) {
        if items.is_empty() {
            ui.label("No items equipped.");
            return;
        }

        egui::Grid::new("equipment").num_columns(5).striped(true).show(ui, |ui| {
            ui.strong("Slot");
            ui.strong("Item");
            ui.strong("ID");
            ui.strong("Cards");
            ui.strong("");
            ui.end_row();

            for item in items {
                ui.label(&item.slot);
                let name = if item.refinement > 0 {
                    format!("+{} {}", item.refinement, item.name)
                } else {
                    item.name.clone()
                };
                ui.label(name);
                ui.label(format!("{}", item.item_id));

                let cards: Vec<String> = item.cards.iter()
                    .filter(|&&c| c != 0)
                    .map(|c| format!("{c}"))
                    .collect();
                if cards.is_empty() {
                    ui.label("-");
                } else {
                    ui.label(format!("[{}]", cards.join(", ")));
                }

                if ui.small_button("Unequip").clicked() {
                    commands.push(EquipmentCommand::UnequipItem { index: item.inventory_index });
                }
                ui.end_row();
            }
        });
    }

    fn render_status_effects_window(ui: &mut egui::Ui, effects: &[StatusEffectEntry]) {
        if effects.is_empty() {
            ui.label("No active status effects.");
            return;
        }

        ui.label(format!("{} active effect(s)", effects.len()));
        ui.separator();

        for effect in effects {
            let category_color = match effect.category.as_str() {
                "Buff" => egui::Color32::from_rgb(155, 202, 155),
                "Debuff" => egui::Color32::from_rgb(250, 100, 100),
                "Toggle" => egui::Color32::from_rgb(190, 190, 250),
                _ => egui::Color32::from_rgb(200, 200, 200),
            };

            ui.horizontal(|ui| {
                if !effect.name.is_empty() {
                    ui.colored_label(category_color, &effect.name);
                } else {
                    ui.colored_label(category_color, format!("Effect #{}", effect.index));
                }
                ui.colored_label(egui::Color32::from_rgb(140, 140, 140), format!("(ID: {})", effect.index));

                if effect.duration_secs > 0.0 {
                    let remaining = (effect.duration_secs - effect.elapsed_secs).max(0.0);
                    ui.colored_label(egui::Color32::from_rgb(255, 176, 98), format!("{:.0}s", remaining));
                    let progress = (effect.elapsed_secs / effect.duration_secs).min(1.0);
                    ui.add(egui::ProgressBar::new(1.0 - progress).desired_width(60.0));
                }
            });

            if !effect.description.is_empty() {
                ui.indent(format!("effect_{}", effect.index), |ui| {
                    ui.label(&effect.description);
                });
            }

            ui.separator();
        }
    }

    fn render_file_browser_window(ui: &mut egui::Ui, tree: &Option<FileTreeNode>, filter: &mut String) {
        let Some(root) = tree else {
            ui.label("No file data available yet.");
            return;
        };

        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.text_edit_singleline(filter);
        });
        ui.separator();

        let filter_lower = filter.to_lowercase();

        fn count_files(node: &FileTreeNode) -> usize {
            if node.is_file { 1 } else { node.children.iter().map(count_files).sum() }
        }

        fn render_node(ui: &mut egui::Ui, node: &FileTreeNode, filter: &str) {
            if node.is_file {
                if !filter.is_empty() && !node.name.contains(filter) {
                    return;
                }
                ui.horizontal(|ui| {
                    let file_color = match node.archive.as_deref() {
                        Some(a) if a.ends_with(".grf") => egui::Color32::from_rgb(180, 180, 220), // GRF: light blue
                        Some(a) if a.ends_with('/') || !a.contains('.') => egui::Color32::from_rgb(140, 220, 140), // Folder: green
                        Some(a) if a.ends_with(".7z") => egui::Color32::from_rgb(220, 180, 100), // 7z/cache: orange
                        _ => egui::Color32::from_rgb(200, 200, 200), // Unknown: gray
                    };
                    ui.colored_label(file_color, &node.name);
                    if let Some(archive) = &node.archive {
                        ui.colored_label(egui::Color32::from_rgb(110, 110, 110), format!("({archive})"));
                    }
                });
            } else {
                // Check if any child matches filter
                fn has_matching_child(node: &FileTreeNode, filter: &str) -> bool {
                    if node.is_file {
                        filter.is_empty() || node.name.contains(filter)
                    } else {
                        node.children.iter().any(|c| has_matching_child(c, filter))
                    }
                }

                if !filter.is_empty() && !has_matching_child(node, filter) {
                    return;
                }

                let file_count = count_files(node);
                let header = format!("{} ({file_count} files)", node.name);
                let open_by_default = !filter.is_empty();
                egui::CollapsingHeader::new(header)
                    .default_open(open_by_default)
                    .show(ui, |ui| {
                        for child in &node.children {
                            render_node(ui, child, filter);
                        }
                    });
            }
        }

        let total = count_files(root);
        ui.label(format!("{total} files loaded"));
        ui.separator();

        for child in &root.children {
            render_node(ui, child, &filter_lower);
        }
    }

    fn render_library_window(
        ui: &mut egui::Ui,
        summary: &LibrarySummary,
        commands: &mut Vec<LibraryCommand>,
        filter: &mut String,
        selected_table: &mut usize,
        sources: &mut Vec<LanguageSourceEntry>,
        add_path: &mut String,
        add_label: &mut String,
        page: &mut usize,
    ) {
        const PAGE_SIZE: usize = 100;

        if summary.tables.is_empty() {
            ui.label("No library data available yet.");
            return;
        }

        // Header with total entry count and reload button.
        let total_entries: usize = summary.tables.iter().map(|t| t.entry_count).sum();
        ui.horizontal(|ui| {
            ui.heading(format!("Library — {} tables, {} total entries", summary.tables.len(), total_entries));
            if ui.button("Reload").clicked() {
                commands.push(LibraryCommand::Reload);
            }
        });
        ui.separator();

        // Language sources — ordered list, first match per item ID wins.
        ui.label("Item Sources (first match per item wins):");

        let mut changed = false;
        let mut remove_index = None;
        let mut swap: Option<(usize, usize)> = None;
        let source_count = sources.len();

        for (i, source) in sources.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                // Priority controls.
                ui.add_enabled_ui(i > 0, |ui| {
                    if ui.small_button("\u{2191}").on_hover_text("Move up (higher priority)").clicked() {
                        swap = Some((i, i - 1));
                    }
                });
                ui.add_enabled_ui(i + 1 < source_count, |ui| {
                    if ui.small_button("\u{2193}").on_hover_text("Move down (lower priority)").clicked() {
                        swap = Some((i, i + 1));
                    }
                });

                // Enable/disable toggle.
                if ui.checkbox(&mut source.enabled, "").changed() {
                    changed = true;
                }

                // Label (and path for non-base sources).
                if source.is_base {
                    ui.label(&source.label);
                } else {
                    ui.label(format!("{} — {}", source.label, source.path));
                    // Remove button (only for user-added sources).
                    if ui.small_button("\u{2717}").on_hover_text("Remove").clicked() {
                        remove_index = Some(i);
                    }
                }
            });
        }

        // Apply swap.
        if let Some((a, b)) = swap {
            sources.swap(a, b);
            changed = true;
        }

        // Apply remove.
        if let Some(idx) = remove_index {
            sources.remove(idx);
            changed = true;
        }

        // Add new source.
        ui.horizontal(|ui| {
            ui.label("Label:");
            ui.add(egui::TextEdit::singleline(add_label).desired_width(100.0));
            ui.label("Path:");
            ui.add(egui::TextEdit::singleline(add_path).desired_width(300.0));
            if ui.button("Add").clicked() && !add_path.is_empty() {
                let label = if add_label.is_empty() {
                    // Derive label from filename.
                    std::path::Path::new(add_path.as_str())
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Unknown".to_string())
                } else {
                    add_label.clone()
                };
                let new_entry = LanguageSourceEntry {
                    label,
                    path: add_path.clone(),
                    enabled: true,
                    is_base: false,
                };
                // Insert before the base entry so new sources have
                // higher priority than the base game data by default.
                let base_pos = sources.iter().position(|s| s.is_base).unwrap_or(sources.len());
                sources.insert(base_pos, new_entry);
                add_path.clear();
                add_label.clear();
                changed = true;
            }
        });

        if changed {
            commands.push(LibraryCommand::UpdateSources(sources.clone()));
        }

        ui.separator();

        // Table selector tabs.
        ui.horizontal_wrapped(|ui| {
            for (i, table) in summary.tables.iter().enumerate() {
                let label = format!("{} ({})", table.name, table.entry_count);
                if ui.selectable_label(*selected_table == i, &label).clicked() {
                    *selected_table = i;
                    *page = 0; // reset page when switching tables
                }
            }
        });
        ui.separator();

        // Show selected table details.
        if let Some(table) = summary.tables.get(*selected_table) {
            ui.horizontal(|ui| {
                ui.label("Filter:");
                if ui.text_edit_singleline(filter).changed() {
                    *page = 0; // reset page when filter changes
                }
            });
            ui.separator();

            // Source files.
            egui::CollapsingHeader::new(format!("Source Files ({})", table.source_files.len()))
                .default_open(false)
                .show(ui, |ui| {
                    for file in &table.source_files {
                        ui.monospace(file);
                    }
                });
            ui.separator();

            // Entry table with pagination.
            if table.columns.is_empty() {
                ui.label(format!("{} entries (no column data)", table.entry_count));
            } else {
                let filter_lower = filter.to_lowercase();
                let filtered_rows: Vec<&Vec<String>> = if filter_lower.is_empty() {
                    table.rows.iter().collect()
                } else {
                    table
                        .rows
                        .iter()
                        .filter(|row| row.iter().any(|cell| cell.to_lowercase().contains(&filter_lower)))
                        .collect()
                };

                let total_filtered = filtered_rows.len();
                let total_pages = (total_filtered + PAGE_SIZE - 1) / PAGE_SIZE;

                // Clamp page to valid range.
                if *page >= total_pages && total_pages > 0 {
                    *page = total_pages - 1;
                }

                let start = *page * PAGE_SIZE;
                let end = (start + PAGE_SIZE).min(total_filtered);
                let page_rows = &filtered_rows[start..end];

                // Info + pagination controls.
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "Showing {}-{} of {} entries (filtered from {})",
                        if total_filtered == 0 { 0 } else { start + 1 },
                        end,
                        total_filtered,
                        table.entry_count
                    ));

                    if total_pages > 1 {
                        ui.separator();
                        if ui.add_enabled(*page > 0, egui::Button::new("<<")).clicked() {
                            *page = 0;
                        }
                        if ui.add_enabled(*page > 0, egui::Button::new("<")).clicked() {
                            *page -= 1;
                        }
                        ui.label(format!("Page {} / {}", *page + 1, total_pages));
                        if ui.add_enabled(*page + 1 < total_pages, egui::Button::new(">")).clicked() {
                            *page += 1;
                        }
                        if ui.add_enabled(*page + 1 < total_pages, egui::Button::new(">>")).clicked() {
                            *page = total_pages - 1;
                        }
                    }
                });
                ui.separator();

                // Header row + page of data.
                egui::Grid::new("library_table_grid")
                    .num_columns(table.columns.len())
                    .striped(true)
                    .min_col_width(40.0)
                    .show(ui, |ui| {
                        for col_name in &table.columns {
                            ui.strong(col_name);
                        }
                        ui.end_row();

                        for row_data in page_rows {
                            for cell in row_data.iter() {
                                ui.label(cell);
                            }
                            ui.end_row();
                        }
                    });
            }
        }
    }

    fn render_admin_window(
        ui: &mut egui::Ui,
        commands: &mut Vec<String>,
        warp_map: &mut String, warp_x: &mut String, warp_y: &mut String,
        spawn_name: &mut String, spawn_count: &mut String,
        item_name: &mut String, item_count: &mut String,
        blvl: &mut String, jlvl: &mut String, zeny: &mut String, speed: &mut String,
        stat_str: &mut String, stat_agi: &mut String, stat_vit: &mut String,
        stat_int: &mut String, stat_dex: &mut String, stat_luk: &mut String,
        player_name: &mut String, broadcast_msg: &mut String,
        quick_warp: &mut usize,
        job_selected: &mut usize, disguise_id: &mut String, refine_amount: &mut String,
        set_var: &mut String, set_val: &mut String, ban_time: &mut String, mute_time: &mut String,
    ) {
        // Helper: labeled input field
        let field = |ui: &mut egui::Ui, label: &str, val: &mut String, width: f32| {
            ui.label(egui::RichText::new(label).size(10.0));
            ui.add(egui::TextEdit::singleline(val).desired_width(width).font(egui::FontId::monospace(11.0)));
        };

        // Helper: button with tooltip
        let btn = |ui: &mut egui::Ui, label: &str, tooltip: &str| -> bool {
            ui.button(label).on_hover_text(tooltip).clicked()
        };

        // ── Player ──────────────────────────────────────────
        egui::CollapsingHeader::new("Player")
            .id_salt("admin_player")
            .default_open(true)
            .show(ui, |ui| {
                // Recovery
                ui.label(egui::RichText::new("Recovery").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Heal", "Fully restore HP and SP (@heal)") { commands.push("@heal".into()); }
                    if btn(ui, "Revive", "Resurrect your character (@alive)") { commands.push("@alive".into()); }
                });

                ui.add_space(4.0);

                // Level
                ui.label(egui::RichText::new("Level").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Base", blvl, 40.0);
                    if btn(ui, "+", "Add base levels (@blvl)") { commands.push(format!("@blvl {blvl}")); }
                    ui.add_space(4.0);
                    field(ui, "Job", jlvl, 40.0);
                    if btn(ui, "+", "Add job levels (@jlvl)") { commands.push(format!("@jlvl {jlvl}")); }
                });

                ui.add_space(4.0);

                // Stats
                ui.label(egui::RichText::new("Stats").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Max All", "Set all stats to max (@allstats)") { commands.push("@allstats".into()); }
                    if btn(ui, "Reset Stats", "Reset all stat points (@resetstat)") { commands.push("@resetstat".into()); }
                    if btn(ui, "Reset Both", "Reset stats and skills (@reset)") { commands.push("@reset".into()); }
                });
                egui::Grid::new("admin_stats_grid")
                    .num_columns(6)
                    .spacing([2.0, 2.0])
                    .show(ui, |ui| {
                        for (label, val, cmd) in [
                            ("STR", stat_str as &mut String, "str"),
                            ("AGI", stat_agi, "agi"),
                            ("VIT", stat_vit, "vit"),
                        ] {
                            ui.label(egui::RichText::new(label).monospace().size(10.0));
                            ui.add(egui::TextEdit::singleline(val).desired_width(30.0).font(egui::FontId::monospace(11.0)));
                            if ui.small_button("+").on_hover_text(format!("@{cmd} {{amount}}")).clicked() {
                                commands.push(format!("@{cmd} {val}"));
                            }
                        }
                        ui.end_row();
                        for (label, val, cmd) in [
                            ("INT", stat_int as &mut String, "int"),
                            ("DEX", stat_dex, "dex"),
                            ("LUK", stat_luk, "luk"),
                        ] {
                            ui.label(egui::RichText::new(label).monospace().size(10.0));
                            ui.add(egui::TextEdit::singleline(val).desired_width(30.0).font(egui::FontId::monospace(11.0)));
                            if ui.small_button("+").on_hover_text(format!("@{cmd} {{amount}}")).clicked() {
                                commands.push(format!("@{cmd} {val}"));
                            }
                        }
                        ui.end_row();
                    });

                ui.add_space(4.0);

                // Skills
                ui.label(egui::RichText::new("Skills").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "All Skills", "Learn all skills in current skill tree (@allskill)") { commands.push("@allskill".into()); }
                    if btn(ui, "Reset Skills", "Reset all skill points (@resetskill)") { commands.push("@resetskill".into()); }
                });

                ui.add_space(4.0);

                // Job Change
                ui.label(egui::RichText::new("Job").strong().size(10.5));
                ui.horizontal(|ui| {
                    let selected_name = Self::JOBS.get(*job_selected).map_or("Select...", |(name, _)| name);
                    egui::ComboBox::from_id_salt("admin_job_combo")
                        .selected_text(selected_name)
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for (i, (display, _cmd)) in Self::JOBS.iter().enumerate() {
                                ui.selectable_value(job_selected, i, *display);
                            }
                        });
                    if btn(ui, "Change", "Change to selected job class (@jobchange)") {
                        if let Some((_, cmd)) = Self::JOBS.get(*job_selected) {
                            commands.push(format!("@jobchange {cmd}"));
                        }
                    }
                });

                ui.add_space(4.0);

                // Appearance
                ui.label(egui::RichText::new("Appearance").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Sprite ID", disguise_id, 60.0);
                    if btn(ui, "Disguise", "Disguise as a monster or NPC sprite (@disguise)") {
                        commands.push(format!("@disguise {disguise_id}"));
                    }
                    if btn(ui, "Undisguise", "Remove disguise (@undisguise)") { commands.push("@undisguise".into()); }
                });
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Small", "Set character size to small (@size 1)") { commands.push("@size 1".into()); }
                    if btn(ui, "Normal", "Set character size to normal (@size 0)") { commands.push("@size 0".into()); }
                    if btn(ui, "Large", "Set character size to large (@size 2)") { commands.push("@size 2".into()); }
                });

                ui.add_space(4.0);

                // Resources
                ui.label(egui::RichText::new("Resources").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Zeny", zeny, 60.0);
                    if btn(ui, "+", "Add zeny (@zeny)") { commands.push(format!("@zeny {zeny}")); }
                    ui.add_space(4.0);
                    field(ui, "Speed", speed, 40.0);
                    if btn(ui, "Set", "Set movement speed, 0=fastest 1000=slowest (@speed)") { commands.push(format!("@speed {speed}")); }
                });

                ui.add_space(4.0);

                // Utility
                ui.label(egui::RichText::new("Utility").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Mount", "Toggle job mount (@mount)") { commands.push("@mount".into()); }
                    if btn(ui, "Hide", "Toggle GM invisibility (@hide)") { commands.push("@hide".into()); }
                    if btn(ui, "Storage", "Open Kafra storage (@storage)") { commands.push("@storage".into()); }
                    if btn(ui, "Save", "Set save point to current position (@save)") { commands.push("@save".into()); }
                    if btn(ui, "Autoloot", "Toggle autolooting dropped items (@autoloot)") { commands.push("@autoloot".into()); }
                    if btn(ui, "No Ask", "Toggle auto-reject trades/invites (@noask)") { commands.push("@noask".into()); }
                    if btn(ui, "Guild Storage", "Open guild storage (@guildstorage)") { commands.push("@guildstorage".into()); }
                    if btn(ui, "Mail", "Open mailbox (@mail)") { commands.push("@mail".into()); }
                    if btn(ui, "Identify All", "Identify all unappraised items (@identifyall)") { commands.push("@identifyall".into()); }
                    if btn(ui, "Repair All", "Repair all broken items (@repairall)") { commands.push("@repairall".into()); }
                    if btn(ui, "Die", "Kill your character (@die)") { commands.push("@die".into()); }
                });

                ui.add_space(4.0);

                // Equipment
                ui.label(egui::RichText::new("Equipment").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Refine +/-", refine_amount, 30.0);
                    if btn(ui, "All Equip", "Refine all equipped items by amount (@refine 0 amount)") {
                        commands.push(format!("@refine 0 {refine_amount}"));
                    }
                });
            });

        // ── Teleport ────────────────────────────────────────
        egui::CollapsingHeader::new("Teleport")
            .id_salt("admin_teleport")
            .default_open(false)
            .show(ui, |ui| {
                // Warp to map
                ui.label(egui::RichText::new("Warp to Map").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Map", warp_map, 80.0);
                    field(ui, "X", warp_x, 35.0);
                    field(ui, "Y", warp_y, 35.0);
                    if btn(ui, "Warp", "Warp to specified map and coordinates (@warp)") {
                        commands.push(format!("@warp {} {} {}", warp_map, warp_x, warp_y));
                    }
                });

                ui.add_space(4.0);

                // Quick warp dropdown
                ui.label(egui::RichText::new("Quick Warp").strong().size(10.5));
                ui.horizontal(|ui| {
                    let selected_name = Self::TOWNS.get(*quick_warp).map_or("Select...", |(name, ..)| name);
                    egui::ComboBox::from_id_salt("admin_quick_warp_combo")
                        .selected_text(selected_name)
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for (i, (name, map, x, y)) in Self::TOWNS.iter().enumerate() {
                                let label = format!("{name} ({map})");
                                if ui.selectable_value(quick_warp, i, label).clicked() {
                                    *warp_map = map.to_string();
                                    *warp_x = x.to_string();
                                    *warp_y = y.to_string();
                                }
                            }
                        });
                    if btn(ui, "Go", "Warp to the selected town") {
                        if let Some((_, map, x, y)) = Self::TOWNS.get(*quick_warp) {
                            commands.push(format!("@warp {map} {x} {y}"));
                        }
                    }
                });

                ui.add_space(4.0);

                // Navigation
                ui.label(egui::RichText::new("Navigation").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Random Jump", "Warp to a random spot on current map (@jump)") { commands.push("@jump".into()); }
                    if btn(ui, "Save Point", "Warp to your save point (@load)") { commands.push("@load".into()); }
                });

                ui.add_space(4.0);

                // Player teleport
                ui.label(egui::RichText::new("Player").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Name", player_name, 100.0);
                    if btn(ui, "Go To", "Warp to a player's location (@jumpto)") {
                        commands.push(format!("@jumpto {player_name}"));
                    }
                    if btn(ui, "Summon", "Summon a player to your location (@recall)") {
                        commands.push(format!("@recall {player_name}"));
                    }
                });
            });

        // ── Spawn & Items ───────────────────────────────────
        egui::CollapsingHeader::new("Spawn & Items")
            .id_salt("admin_spawn")
            .default_open(false)
            .show(ui, |ui| {
                // Spawn
                ui.label(egui::RichText::new("Monsters").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Name/ID", spawn_name, 100.0);
                    field(ui, "#", spawn_count, 30.0);
                    if btn(ui, "Spawn", "Spawn monsters at your location (@monster)") {
                        commands.push(format!("@monster {} {}", spawn_name, spawn_count));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Kill All", "Kill all monsters on the map (@killmonster)") { commands.push("@killmonster".into()); }
                    if btn(ui, "Kill (no drop)", "Kill all monsters without drops (@killmonster2)") { commands.push("@killmonster2".into()); }
                });

                ui.add_space(4.0);

                // Items
                ui.label(egui::RichText::new("Items").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Name/ID", item_name, 100.0);
                    field(ui, "#", item_count, 30.0);
                    if btn(ui, "Give", "Create item in your inventory (@item)") {
                        commands.push(format!("@item {} {}", item_name, item_count));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Item Reset", "Delete all inventory items (@itemreset)") { commands.push("@itemreset".into()); }
                    if btn(ui, "Clean Map", "Remove all floor items on the map (@cleanmap)") { commands.push("@cleanmap".into()); }
                    if btn(ui, "Store All", "Put all items into Kafra storage (@storeall)") { commands.push("@storeall".into()); }
                });
            });

        // ── Server ──────────────────────────────────────────
        egui::CollapsingHeader::new("Server")
            .id_salt("admin_server")
            .default_open(false)
            .show(ui, |ui| {
                // Broadcast
                ui.label(egui::RichText::new("Broadcast").strong().size(10.5));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(broadcast_msg).desired_width(160.0).font(egui::FontId::monospace(11.0)));
                    if btn(ui, "Global", "Broadcast message to entire server (@broadcast)") {
                        commands.push(format!("@broadcast {broadcast_msg}"));
                    }
                    if btn(ui, "Local", "Broadcast message on current map only (@localbroadcast)") {
                        commands.push(format!("@localbroadcast {broadcast_msg}"));
                    }
                });

                ui.add_space(4.0);

                // Time & Weather
                ui.label(egui::RichText::new("Time & Weather").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Day", "Set server to daytime (@day)") { commands.push("@day".into()); }
                    if btn(ui, "Night", "Set server to nighttime (@night)") { commands.push("@night".into()); }
                });
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Snow", "Toggle snow effect (@snow)") { commands.push("@snow".into()); }
                    if btn(ui, "Fog", "Toggle fog effect (@fog)") { commands.push("@fog".into()); }
                    if btn(ui, "Sakura", "Toggle sakura petals (@sakura)") { commands.push("@sakura".into()); }
                    if btn(ui, "Clouds", "Toggle cloud effect (@clouds)") { commands.push("@clouds".into()); }
                    if btn(ui, "Fireworks", "Toggle fireworks effect (@fireworks)") { commands.push("@fireworks".into()); }
                    if btn(ui, "Leaves", "Toggle falling leaves (@leaves)") { commands.push("@leaves".into()); }
                    if btn(ui, "Clear", "Stop all weather effects (@clearweather)") { commands.push("@clearweather".into()); }
                });

                ui.add_space(4.0);

                // Map Modes
                ui.label(egui::RichText::new("Map Modes").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "PvP On", "Enable PvP on this map (@pvpon)") { commands.push("@pvpon".into()); }
                    if btn(ui, "PvP Off", "Disable PvP on this map (@pvpoff)") { commands.push("@pvpoff".into()); }
                    if btn(ui, "GvG On", "Enable GvG on this map (@gvgon)") { commands.push("@gvgon".into()); }
                    if btn(ui, "GvG Off", "Disable GvG on this map (@gvgoff)") { commands.push("@gvgoff".into()); }
                    if btn(ui, "Skills On", "Enable skill usage on this map (@skillon)") { commands.push("@skillon".into()); }
                    if btn(ui, "Skills Off", "Disable skill usage on this map (@skilloff)") { commands.push("@skilloff".into()); }
                });

                ui.add_space(4.0);

                // Moderation
                ui.label(egui::RichText::new("Moderation").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Player", player_name, 100.0);
                });
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Kick", "Disconnect a player (@kick)") { commands.push(format!("@kick {player_name}")); }
                    if btn(ui, "Jail", "Send player to jail indefinitely (@jail)") { commands.push(format!("@jail {player_name}")); }
                    if btn(ui, "Unjail", "Release player from jail (@unjail)") { commands.push(format!("@unjail {player_name}")); }
                    if btn(ui, "Nuke", "Kill player with area splash damage (@nuke)") { commands.push(format!("@nuke {player_name}")); }
                });
                ui.horizontal(|ui| {
                    field(ui, "Ban time", ban_time, 40.0);
                    if btn(ui, "Ban", "Ban player account for duration, e.g. 1d, 2h (@ban)") {
                        commands.push(format!("@ban +{ban_time} {player_name}"));
                    }
                    if btn(ui, "Unban", "Unban player account (@unban)") { commands.push(format!("@unban {player_name}")); }
                });
                ui.horizontal(|ui| {
                    field(ui, "Mute time", mute_time, 40.0);
                    if btn(ui, "Mute", "Mute player for specified minutes (@mute)") {
                        commands.push(format!("@mute {mute_time} {player_name}"));
                    }
                    if btn(ui, "Unmute", "Unmute player (@unmute)") { commands.push(format!("@unmute {player_name}")); }
                });

                ui.add_space(4.0);

                // Mass actions
                ui.label(egui::RichText::new("Mass Actions").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Raise Map", "Revive all players on this map (@raisemap)") { commands.push("@raisemap".into()); }
                    if btn(ui, "Raise All", "Revive all players on the server (@raise)") { commands.push("@raise".into()); }
                    if btn(ui, "Kick All", "Disconnect all players (@kickall)") { commands.push("@kickall".into()); }
                    if btn(ui, "Doom Map", "Kill all players on this map (@doommap)") { commands.push("@doommap".into()); }
                });
            });

        // ── Info & Debug ─────────────────────────────────────
        // ── Info & Debug ─────────────────────────────────────
        egui::CollapsingHeader::new("Info & Debug")
            .id_salt("admin_info")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(egui::RichText::new("Server Info").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Rates", "Display server experience and drop rates (@rates)") { commands.push("@rates".into()); }
                    if btn(ui, "EXP", "Display current level progress (@exp)") { commands.push("@exp".into()); }
                    if btn(ui, "Stats", "Display your character stats (@stats)") { commands.push("@stats".into()); }
                    if btn(ui, "Time", "Display server time and day/night info (@time)") { commands.push("@time".into()); }
                    if btn(ui, "Uptime", "Display server uptime since last restart (@uptime)") { commands.push("@uptime".into()); }
                    if btn(ui, "Version", "Display server version (@version)") { commands.push("@version".into()); }
                });

                ui.add_space(4.0);
                ui.label(egui::RichText::new("Players & Map").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Who", "List online players with positions (@who)") { commands.push("@who".into()); }
                    if btn(ui, "Who (jobs)", "List online players with job classes (@who2)") { commands.push("@who2".into()); }
                    if btn(ui, "Who (guild)", "List online players with parties/guilds (@who3)") { commands.push("@who3".into()); }
                    if btn(ui, "Users", "Display player distribution per map (@users)") { commands.push("@users".into()); }
                    if btn(ui, "Map Info", "Display current map information and flags (@mapinfo)") { commands.push("@mapinfo".into()); }
                    if btn(ui, "Refresh", "Sync client position with server (@refresh)") { commands.push("@refresh".into()); }
                });

                ui.add_space(4.0);
                ui.label(egui::RichText::new("Variables").strong().size(10.5));
                ui.horizontal(|ui| {
                    field(ui, "Var", set_var, 80.0);
                    field(ui, "Value", set_val, 60.0);
                    if btn(ui, "Set", "Set a player/account variable (@set var value)") {
                        if set_val.is_empty() {
                            commands.push(format!("@set {set_var}"));
                        } else {
                            commands.push(format!("@set {set_var} {set_val}"));
                        }
                    }
                });

                ui.add_space(4.0);
                ui.label(egui::RichText::new("Server Admin").strong().size(10.5));
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Reload Scripts", "Reload all NPC scripts (@reloadscript)") { commands.push("@reloadscript".into()); }
                    if btn(ui, "Reload Items", "Reload item database (@reloaditemdb)") { commands.push("@reloaditemdb".into()); }
                    if btn(ui, "Reload Mobs", "Reload monster database (@reloadmobdb)") { commands.push("@reloadmobdb".into()); }
                    if btn(ui, "Reload Skills", "Reload skill database (@reloadskilldb)") { commands.push("@reloadskilldb".into()); }
                    if btn(ui, "Reload Battle", "Reload battle config, may need relog (@reloadbattleconf)") { commands.push("@reloadbattleconf".into()); }
                });
            });
    }

    fn render_config_window(
        ui: &mut egui::Ui,
        selected: &mut usize,
        text: &mut String,
        status: &mut String,
        dirty: &mut bool,
    ) {
        // File selector
        ui.horizontal(|ui| {
            let current_path = Self::CONFIG_FILES.get(*selected).copied().unwrap_or("");
            let current_label = current_path.rsplit('/').next().unwrap_or(current_path);
            egui::ComboBox::from_id_salt("config_file_combo")
                .selected_text(current_label)
                .width(200.0)
                .show_ui(ui, |ui| {
                    for (i, path) in Self::CONFIG_FILES.iter().enumerate() {
                        let label = path.rsplit('/').next().unwrap_or(path);
                        if ui.selectable_value(selected, i, label).clicked() {
                            // Load the new file
                            *text = std::fs::read_to_string(path).unwrap_or_else(|e| format!("Error: {e}"));
                            *dirty = false;
                            status.clear();
                        }
                    }
                });

            if ui.button("Reload").on_hover_text("Reload file from disk, discarding changes").clicked() {
                if let Some(path) = Self::CONFIG_FILES.get(*selected) {
                    *text = std::fs::read_to_string(path).unwrap_or_else(|e| format!("Error: {e}"));
                    *dirty = false;
                    *status = "Reloaded".to_owned();
                }
            }

            if ui.add_enabled(*dirty, egui::Button::new("Save")).on_hover_text("Write changes to disk").clicked() {
                if let Some(path) = Self::CONFIG_FILES.get(*selected) {
                    match std::fs::write(path, text.as_bytes()) {
                        Ok(()) => {
                            *dirty = false;
                            *status = "Saved".to_owned();
                        }
                        Err(e) => {
                            *status = format!("Error: {e}");
                        }
                    }
                }
            }

            if *dirty {
                ui.label(egui::RichText::new("(modified)").color(Color32::from_rgb(255, 200, 80)).size(10.0));
            }
            if !status.is_empty() {
                let color = if status.starts_with("Error") {
                    Color32::from_rgb(255, 100, 100)
                } else {
                    Color32::from_rgb(100, 200, 100)
                };
                ui.label(egui::RichText::new(status.as_str()).color(color).size(10.0));
            }
        });

        ui.separator();

        // Text editor
        egui::ScrollArea::both()
            .show(ui, |ui| {
                let response = ui.add(
                    egui::TextEdit::multiline(text)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(30)
                        .font(egui::FontId::monospace(11.0)),
                );
                if response.changed() {
                    *dirty = true;
                    status.clear();
                }
            });
    }

    /// Find a conflicting binding: same key+modifiers, same binding mode,
    /// different index.
    fn find_keybinding_conflict(
        entries: &[KeybindingDisplayEntry],
        index: usize,
        key: &str,
        alt: bool,
        ctrl: bool,
        shift: bool,
    ) -> Option<(usize, String)> {
        let source_mode = entries.get(index).map(|e| e.mode.as_str()).unwrap_or("");
        entries.iter().enumerate().find_map(|(i, e)| {
            if i != index && e.key == key && e.alt == alt && e.ctrl == ctrl && e.shift == shift && e.mode == source_mode {
                Some((i, e.action.clone()))
            } else {
                None
            }
        })
    }

    fn format_combo(key: &str, alt: bool, ctrl: bool, shift: bool) -> String {
        let mut parts = Vec::new();
        if ctrl {
            parts.push("Ctrl");
        }
        if alt {
            parts.push("Alt");
        }
        if shift {
            parts.push("Shift");
        }
        parts.push(Self::pretty_key_name(key));
        parts.join(" + ")
    }

    fn render_keybinding_row(
        ui: &mut egui::Ui,
        entry: &KeybindingDisplayEntry,
        idx: usize,
        is_waiting: bool,
        state: &mut KeybindingEditorState,
        commands: &mut Vec<KeybindingCommand>,
    ) {
        // Action name
        let action_text = if entry.debug_only {
            egui::RichText::new(&entry.action)
                .color(Color32::from_rgb(180, 180, 180))
                .size(11.0)
        } else {
            egui::RichText::new(&entry.action).size(11.0)
        };
        ui.label(action_text);

        // Key combo display
        let combo_str = Self::format_combo(&entry.key, entry.alt, entry.ctrl, entry.shift);
        let combo_text = if is_waiting {
            egui::RichText::new("...").color(Color32::from_rgb(255, 220, 100)).strong().size(11.0)
        } else {
            egui::RichText::new(&combo_str).color(Color32::from_rgb(130, 200, 255)).size(11.0)
        };
        ui.label(combo_text);

        // Trigger mode
        let trigger_color = match entry.trigger.as_str() {
            "OnPress" => Color32::from_rgb(150, 220, 150),
            "WhileHeld" => Color32::from_rgb(220, 180, 100),
            "PressAndRelease" => Color32::from_rgb(180, 150, 220),
            _ => Color32::GRAY,
        };
        ui.label(egui::RichText::new(&entry.trigger).color(trigger_color).size(11.0));

        // Rebind / Reset buttons
        ui.horizontal(|ui| {
            if ui.small_button("Rebind").clicked() {
                *state = KeybindingEditorState::WaitingForKey { index: idx };
            }
            if ui.small_button("Reset").on_hover_text("Reset to default").clicked() {
                commands.push(KeybindingCommand::ResetKey { index: idx });
            }
        });
        ui.end_row();
    }

    fn render_keybinding_window(
        ui: &mut egui::Ui,
        entries: &mut Vec<KeybindingDisplayEntry>,
        commands: &mut Vec<KeybindingCommand>,
        state: &mut KeybindingEditorState,
        filter: &mut String,
    ) {
        // Top toolbar
        ui.horizontal(|ui| {
            if ui.button("Save").on_hover_text("Save keybindings to disk").clicked() {
                commands.push(KeybindingCommand::Save);
            }
            if ui
                .button("Reset to Defaults")
                .on_hover_text("Reset all keybindings to their default values")
                .clicked()
            {
                commands.push(KeybindingCommand::ResetToDefaults);
                *state = KeybindingEditorState::Idle;
            }
            ui.separator();
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(filter).desired_width(120.0));
        });

        // State-dependent banner
        match state {
            KeybindingEditorState::Idle => {}
            KeybindingEditorState::WaitingForKey { index } => {
                let index = *index;
                ui.separator();
                let action_name = entries.get(index).map(|e| e.action.as_str()).unwrap_or("?");
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Press a key to rebind \"{action_name}\"..."))
                            .color(Color32::from_rgb(255, 220, 100))
                            .strong(),
                    );
                    if ui.button("Cancel").clicked() {
                        *state = KeybindingEditorState::Idle;
                    }
                });

                // Capture key press via egui input. Also detect modifier-only
                // presses (Shift, Ctrl, Alt) which egui doesn't emit as Key
                // events.
                let captured = ui.input(|i| {
                    for event in &i.events {
                        if let egui::Event::Key { key, pressed: true, modifiers, .. } = event {
                            return Some((Self::egui_key_to_winit_name(*key), modifiers.alt, modifiers.ctrl || modifiers.command, modifiers.shift));
                        }
                    }
                    // Detect modifier-only press: if a modifier is down but no
                    // regular key was pressed, treat the modifier itself as the key.
                    let m = &i.modifiers;
                    if m.shift && !m.ctrl && !m.alt && !m.command {
                        return Some((Some("ShiftLeft".to_owned()), false, false, false));
                    }
                    if m.ctrl && !m.shift && !m.alt && !m.command {
                        return Some((Some("ControlLeft".to_owned()), false, false, false));
                    }
                    if m.alt && !m.shift && !m.ctrl && !m.command {
                        return Some((Some("AltLeft".to_owned()), false, false, false));
                    }
                    None
                });

                if let Some((Some(key_name), alt, ctrl, shift)) = captured {

                        // Check for conflicts in the same binding mode
                        if let Some((conflict_idx, conflict_action)) =
                            Self::find_keybinding_conflict(entries, index, &key_name, alt, ctrl, shift)
                        {
                            *state = KeybindingEditorState::ConfirmConflict {
                                index,
                                new_key: key_name,
                                alt,
                                ctrl,
                                shift,
                                conflict_index: conflict_idx,
                                conflict_action,
                            };
                        } else {
                            // No conflict — apply immediately
                            commands.push(KeybindingCommand::UpdateKey {
                                index,
                                new_key: key_name,
                                alt,
                                ctrl,
                                shift,
                            });
                            *state = KeybindingEditorState::Idle;
                        }
                    }
                }
            KeybindingEditorState::ConfirmConflict {
                index,
                new_key,
                alt,
                ctrl,
                shift,
                conflict_index,
                conflict_action,
            } => {
                let index = *index;
                let conflict_index = *conflict_index;
                let new_key = new_key.clone();
                let alt = *alt;
                let ctrl = *ctrl;
                let shift = *shift;

                ui.separator();
                let combo_str = Self::format_combo(&new_key, alt, ctrl, shift);
                let source_action = entries.get(index).map(|e| e.action.as_str()).unwrap_or("?");
                ui.label(
                    egui::RichText::new(format!(
                        "{combo_str} is already bound to \"{conflict_action}\". Rebinding \"{source_action}\" will unbind it."
                    ))
                    .color(Color32::from_rgb(255, 130, 100))
                    .strong(),
                );
                ui.horizontal(|ui| {
                    if ui.button("Confirm").clicked() {
                        commands.push(KeybindingCommand::ClearKey { index: conflict_index });
                        commands.push(KeybindingCommand::UpdateKey {
                            index,
                            new_key: new_key.clone(),
                            alt,
                            ctrl,
                            shift,
                        });
                        *state = KeybindingEditorState::Idle;
                    }
                    if ui.button("Cancel").clicked() {
                        *state = KeybindingEditorState::Idle;
                    }
                });
            }
        }

        ui.separator();

        let is_idle = matches!(state, KeybindingEditorState::Idle);
        let filter_lower = filter.to_lowercase();
        let is_waiting_index = match state {
            KeybindingEditorState::WaitingForKey { index } => Some(*index),
            _ => None,
        };

        // Binding table (disabled when rebinding or confirming conflict)
        if !is_idle {
            ui.disable();
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            let categories = ["Window", "Settings", "Skill", "Camera", "Debug"];

            for category in &categories {
                let category_entries: Vec<(usize, &KeybindingDisplayEntry)> = entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| {
                        e.category == *category
                            && (filter_lower.is_empty()
                                || e.action.to_lowercase().contains(&filter_lower)
                                || e.key.to_lowercase().contains(&filter_lower))
                    })
                    .collect();

                if category_entries.is_empty() {
                    continue;
                }

                egui::CollapsingHeader::new(*category)
                    .id_salt(format!("keybinding_{category}"))
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        egui::Grid::new(format!("keybinding_grid_{category}"))
                            .num_columns(4)
                            .spacing([12.0, 4.0])
                            .min_col_width(0.0)
                            .striped(true)
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new("Action").strong().size(11.0));
                                ui.label(egui::RichText::new("Key").strong().size(11.0));
                                ui.label(egui::RichText::new("Trigger").strong().size(11.0));
                                ui.label(egui::RichText::new("").size(11.0));
                                ui.end_row();

                                for (idx, entry) in &category_entries {
                                    Self::render_keybinding_row(ui, entry, *idx, is_waiting_index == Some(*idx), state, commands);
                                }
                            });
                    });
            }
        });
    }

    /// Convert a winit KeyCode name to a human-friendly display string.
    fn pretty_key_name(winit_name: &str) -> &str {
        match winit_name {
            "F24" => "Unbound",
            s if s.starts_with("Key") => &s[3..],
            s if s.starts_with("Digit") => &s[5..],
            s if s.starts_with("Numpad") => s,
            "AltLeft" => "Left Alt",
            "AltRight" => "Right Alt",
            "ControlLeft" => "Left Ctrl",
            "ControlRight" => "Right Ctrl",
            "ShiftLeft" => "Left Shift",
            "ShiftRight" => "Right Shift",
            "SuperLeft" => "Left Super",
            "SuperRight" => "Right Super",
            "BracketLeft" => "[",
            "BracketRight" => "]",
            "Backquote" => "`",
            "Backslash" => "\\",
            "ArrowLeft" => "Left",
            "ArrowRight" => "Right",
            "ArrowUp" => "Up",
            "ArrowDown" => "Down",
            "NumpadAdd" => "Num +",
            "NumpadSubtract" => "Num -",
            "NumpadMultiply" => "Num *",
            "NumpadDivide" => "Num /",
            "NumpadDecimal" => "Num .",
            "NumpadEnter" => "Num Enter",
            "NumpadEqual" => "Num =",
            other => other,
        }
    }

    /// Map an egui Key to the corresponding winit KeyCode variant name.
    fn egui_key_to_winit_name(key: egui::Key) -> Option<String> {
        let name = match key {
            egui::Key::A => "KeyA",
            egui::Key::B => "KeyB",
            egui::Key::C => "KeyC",
            egui::Key::D => "KeyD",
            egui::Key::E => "KeyE",
            egui::Key::F => "KeyF",
            egui::Key::G => "KeyG",
            egui::Key::H => "KeyH",
            egui::Key::I => "KeyI",
            egui::Key::J => "KeyJ",
            egui::Key::K => "KeyK",
            egui::Key::L => "KeyL",
            egui::Key::M => "KeyM",
            egui::Key::N => "KeyN",
            egui::Key::O => "KeyO",
            egui::Key::P => "KeyP",
            egui::Key::Q => "KeyQ",
            egui::Key::R => "KeyR",
            egui::Key::S => "KeyS",
            egui::Key::T => "KeyT",
            egui::Key::U => "KeyU",
            egui::Key::V => "KeyV",
            egui::Key::W => "KeyW",
            egui::Key::X => "KeyX",
            egui::Key::Y => "KeyY",
            egui::Key::Z => "KeyZ",
            egui::Key::Num0 => "Digit0",
            egui::Key::Num1 => "Digit1",
            egui::Key::Num2 => "Digit2",
            egui::Key::Num3 => "Digit3",
            egui::Key::Num4 => "Digit4",
            egui::Key::Num5 => "Digit5",
            egui::Key::Num6 => "Digit6",
            egui::Key::Num7 => "Digit7",
            egui::Key::Num8 => "Digit8",
            egui::Key::Num9 => "Digit9",
            egui::Key::Escape => "Escape",
            egui::Key::Tab => "Tab",
            egui::Key::Backspace => "Backspace",
            egui::Key::Enter => "Enter",
            egui::Key::Space => "Space",
            egui::Key::Insert => "Insert",
            egui::Key::Delete => "Delete",
            egui::Key::Home => "Home",
            egui::Key::End => "End",
            egui::Key::PageUp => "PageUp",
            egui::Key::PageDown => "PageDown",
            egui::Key::ArrowLeft => "ArrowLeft",
            egui::Key::ArrowRight => "ArrowRight",
            egui::Key::ArrowUp => "ArrowUp",
            egui::Key::ArrowDown => "ArrowDown",
            egui::Key::F1 => "F1",
            egui::Key::F2 => "F2",
            egui::Key::F3 => "F3",
            egui::Key::F4 => "F4",
            egui::Key::F5 => "F5",
            egui::Key::F6 => "F6",
            egui::Key::F7 => "F7",
            egui::Key::F8 => "F8",
            egui::Key::F9 => "F9",
            egui::Key::F10 => "F10",
            egui::Key::F11 => "F11",
            egui::Key::F12 => "F12",
            egui::Key::Minus => "Minus",
            egui::Key::Plus | egui::Key::Equals => "Equal",
            egui::Key::OpenBracket => "BracketLeft",
            egui::Key::CloseBracket => "BracketRight",
            egui::Key::Backslash => "Backslash",
            egui::Key::Semicolon => "Semicolon",
            egui::Key::Quote => "Quote",
            egui::Key::Comma => "Comma",
            egui::Key::Period => "Period",
            egui::Key::Slash => "Slash",
            egui::Key::Backtick => "Backquote",
            _ => return None,
        };
        Some(name.to_owned())
    }

    fn render_map_section(ui: &mut egui::Ui, map_info: Option<&MapInfo>) {
        egui::CollapsingHeader::new("Map")
            .default_open(true)
            .show(ui, |ui| {
                let Some(info) = map_info else {
                    ui.label("No map loaded");
                    return;
                };

                egui::Grid::new("map_info_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Ground file");
                        ui.strong(&info.ground_file);
                        ui.end_row();

                        ui.label("GAT file");
                        ui.strong(&info.gat_file);
                        ui.end_row();

                        ui.label("Version");
                        ui.strong(&info.version);
                        ui.end_row();

                        ui.label("Resources");
                        ui.strong(format!(
                            "{} obj, {} lights, {} snd, {} fx",
                            info.object_count, info.light_source_count, info.sound_source_count, info.effect_source_count
                        ));
                        ui.end_row();

                        ui.label("Entities");
                        ui.strong(format!("{} entities, {} items", info.entity_count, info.ground_item_count));
                        ui.end_row();
                    });

            });
    }

    pub fn egui_context(&self) -> &egui::Context {
        &self.egui_ctx
    }

    pub fn toggle_visibility(&mut self) {
        self.visible = !self.visible;
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Returns true if egui wanted pointer input as of the last frame.
    pub fn wants_pointer_input(&self) -> bool {
        self.wants_pointer
    }

    /// Clear map editor selection and cached tile texture (call on map change).
    pub fn on_map_changed(&mut self) {
        // Clear selection and tile texture cache, but keep the map editor open
        let id = egui::Id::new("map_editor_state");
        self.egui_ctx.data_mut(|d| {
            d.remove_temp::<(String, u32)>(id.with("selected"));
            d.remove_temp::<(u16, u16)>(id.with("tile_texture").with("dims"));
        });
    }

    /// Returns true if egui wanted keyboard input as of the last frame.
    pub fn wants_keyboard_input(&self) -> bool {
        self.wants_keyboard
    }

    fn dump_state(
        player_stats: &PlayerStatsData,
        status_effects: &[StatusEffectEntry],
        skills: &[SkillDebugEntry],
        inventory: &[InventoryDebugEntry],
        hotbar_tabs: &[HotbarTabData],
        keybindings: &[KeybindingDisplayEntry],
        packets: &[PacketEntry],
        file_tree: &Option<FileTreeNode>,
    ) {
        use std::fmt::Write;
        let mut out = String::with_capacity(64 * 1024);

        let timestamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
        let _ = writeln!(out, "=== Debug State Dump ({timestamp}) ===\n");

        // Player Stats
        let _ = writeln!(out, "--- Player Stats ---");
        let _ = writeln!(out, "Name: {}", player_stats.name);
        let _ = writeln!(out, "Job: {} | Base Lv: {} | Job Lv: {}", player_stats.job_id, player_stats.base_level, player_stats.job_level);
        let _ = writeln!(out, "Map: {} ({}, {})", player_stats.map_name, player_stats.tile_x, player_stats.tile_y);
        let _ = writeln!(out, "HP: {}/{} | SP: {}/{} | AP: {}/{}", player_stats.hp, player_stats.max_hp, player_stats.sp, player_stats.max_sp, player_stats.ap, player_stats.max_ap);
        let _ = writeln!(out, "STR: {}+{} | AGI: {}+{} | VIT: {}+{}", player_stats.str_base, player_stats.str_bonus, player_stats.agi_base, player_stats.agi_bonus, player_stats.vit_base, player_stats.vit_bonus);
        let _ = writeln!(out, "INT: {}+{} | DEX: {}+{} | LUK: {}+{}", player_stats.int_base, player_stats.int_bonus, player_stats.dex_base, player_stats.dex_bonus, player_stats.luk_base, player_stats.luk_bonus);
        let _ = writeln!(out, "Stat Points: {} | Skill Points: {} | ASPD: {}", player_stats.stat_points, player_stats.skill_points, player_stats.attack_speed);
        for (name, val) in &player_stats.combat_stats {
            let _ = writeln!(out, "  {name}: {val}");
        }
        for item in &player_stats.equipped_items {
            let name = if item.refinement > 0 { format!("+{} {}", item.refinement, item.name) } else { item.name.clone() };
            let _ = writeln!(out, "  [{}] {} (ID: {})", item.slot, name, item.item_id);
        }

        // Status Effects
        let _ = writeln!(out, "\n--- Status Effects ({}) ---", status_effects.len());
        for e in status_effects {
            let _ = writeln!(out, "  ID: {} | Entity: {} | Duration: {:.1}s | Elapsed: {:.1}s | Values: {:?}", e.index, e.entity_id, e.duration_secs, e.elapsed_secs, e.values);
        }

        // Skills
        let _ = writeln!(out, "\n--- Skills ({}) ---", skills.len());
        for s in skills {
            let _ = writeln!(out, "  [{}] {} Lv.{} ({}) SP:{} Range:{}", s.skill_id, s.name, s.level, s.skill_type, s.sp_cost, s.attack_range);
        }

        // Inventory
        let _ = writeln!(out, "\n--- Inventory ({}) ---", inventory.len());
        for item in inventory {
            let equip = if item.equipped.is_empty() { String::new() } else { format!(" [{}]", item.equipped) };
            let _ = writeln!(out, "  #{} {} (ID:{}) x{}{}", item.index, item.name, item.item_id, item.amount, equip);
        }

        // Hotbar
        let _ = writeln!(out, "\n--- Hotbar ---");
        for tab in hotbar_tabs {
            let _ = writeln!(out, "  Tab {} (rotate: {})", tab.tab, tab.rotate);
            for slot in &tab.slots {
                if slot.is_bound {
                    let _ = writeln!(out, "    Slot {}: {} ID:{} Lv/Qty:{}", slot.index, slot.hotkey_type, slot.id, slot.level_or_count);
                }
            }
        }

        // Keybindings
        let _ = writeln!(out, "\n--- Keybindings ({}) ---", keybindings.len());
        for kb in keybindings {
            let mods = format!("{}{}{}",
                if kb.alt { "Alt+" } else { "" },
                if kb.ctrl { "Ctrl+" } else { "" },
                if kb.shift { "Shift+" } else { "" },
            );
            let _ = writeln!(out, "  {} -> {}{} ({})", kb.action, mods, kb.key, kb.trigger);
        }

        // Recent Packets
        let _ = writeln!(out, "\n--- Recent Packets ({}) ---", packets.len());
        for (i, p) in packets.iter().enumerate().rev().take(50) {
            let dir = match p.direction { PacketDirection::Incoming => "IN " , PacketDirection::Outgoing => "OUT" };
            let _ = writeln!(out, "  [{}] {} 0x{:04X} {} ({} bytes)", i, dir, p.header, p.name, p.raw_bytes.len());
        }

        // Loaded Files
        if let Some(root) = file_tree {
            fn count_files(node: &FileTreeNode) -> usize {
                if node.is_file { 1 } else { node.children.iter().map(count_files).sum() }
            }
            fn dump_tree(out: &mut String, node: &FileTreeNode, prefix: &str) {
                if node.is_file {
                    let archive = node.archive.as_deref().unwrap_or("?");
                    let _ = writeln!(out, "  {prefix}{} ({archive})", node.name);
                } else {
                    for child in &node.children {
                        let child_prefix = format!("{}{}/", prefix, node.name);
                        dump_tree(out, child, &child_prefix);
                    }
                }
            }
            let total = count_files(root);
            let _ = writeln!(out, "\n--- Loaded Files ({total}) ---");
            for child in &root.children {
                dump_tree(&mut out, child, "");
            }
        }

        let filename = format!("debug_dump_{timestamp}.txt");
        match std::fs::write(&filename, &out) {
            Ok(()) => println!("[debug] State dumped to {filename} ({} bytes)", out.len()),
            Err(e) => eprintln!("[debug] Failed to write dump: {e}"),
        }
    }
}

/// Generate a deterministic color for a measurement name using the golden
/// ratio conjugate, matching the existing profiler window's color scheme.
fn measurement_color(name: &str) -> Color32 {
    let mut hash: u32 = 0;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    let hue = (hash as f32 * 0.618_033_988) % 1.0;
    let (r, g, b) = hsv_to_rgb(hue, 0.6, 0.85);
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    match i % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}
