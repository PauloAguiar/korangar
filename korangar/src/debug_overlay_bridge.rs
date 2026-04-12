use super::*;

use std::collections::HashMap;

use korangar_debug::overlay::{
    AudioCommand, CacheEntry, CacheInfo, EquipmentCommand, EquippedItemEntry, HotbarCommand, HotbarSlotEntry, HotbarTabData,
    InventoryCommand, InventoryDebugEntry, KeybindingCommand, KeybindingDisplayEntry, LightSettingsInfo, MapInfo, PacketCrafterCommand,
    PacketFieldDef, PacketFieldType, PacketTemplate, RendererInfo, SimPerformanceData, SkillCommand, SkillDebugEntry, StatusEffectEntry,
};
use korangar_debug::profiling::Profiler;
use korangar_simulation::{HotkeyState, HotkeyType, InventoryItemDetails};

use crate::interface::debug_overlay::{ActionHistory, EntityInfo, PerformanceRateTracker, PlayerActionInfo};
use crate::state::{client_state, this_entity, this_player, ClientStatePathExt};
use crate::state::inventory::InventoryPathExt;
use crate::state::skills::SkillTreePathExt;
use crate::world::StateIconInfo;

/// Borrows everything the debug overlay bridge needs from `Client` for a single
/// frame of update + render.
pub(crate) struct DebugOverlayContext<'a> {
    // GPU/window
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub window: &'a winit::window::Window,
    pub frame_view: &'a wgpu::TextureView,
    pub window_size: [u32; 2],
    pub adapter_info: wgpu::AdapterInfo,
    pub surface_format: wgpu::TextureFormat,

    // State
    pub client_state: &'a mut State<crate::state::ClientState>,
    pub sim_entity_states: &'a [korangar_simulation::SimEntityState],
    pub sim_performance: &'a korangar_simulation::SimPerformanceMetrics,
    pub sim_buffered_target: Option<korangar_simulation::EntityId>,
    pub current_map_name: &'a str,

    // Subsystems (for cache stats and data feeds)
    pub texture_loader: &'a crate::loaders::TextureLoader,
    pub sprite_loader: &'a crate::loaders::SpriteLoader,
    pub font_loader: &'a crate::loaders::FontLoader,
    pub audio_engine: &'a korangar_audio::AudioEngine<crate::loaders::GameFileLoader>,
    pub action_loader: &'a crate::loaders::ActionLoader,
    pub animation_loader: &'a crate::loaders::AnimationLoader,
    pub effect_loader: &'a crate::loaders::EffectLoader,
    pub async_loader: &'a crate::loaders::AsyncLoader,
    pub game_file_loader: &'a crate::loaders::GameFileLoader,
    pub library: &'a crate::world::Library,

    // Sim thread (for commands)
    pub sim_thread: &'a korangar_simulation::SimThreadHandle,

    // Cameras (debug camera needs mut for reset commands)
    pub player_camera: &'a PlayerCamera,
    pub debug_camera: &'a mut DebugCamera,

    // Map (unsafe mut for editor, plus Arc ref for dimensions)
    pub map: Option<&'a std::sync::Arc<crate::world::Map>>,

    // Data that lives on Client but the bridge reads/writes
    pub raw_hotkeys: &'a mut Vec<(u16, u16, korangar_simulation::HotkeyState)>,
    pub hotkey_rotates: &'a mut HashMap<u16, u8>,
    pub cached_combat_stats: &'a [(String, String)],

    // Keybinding settings (bridge needs to read and also process commands)
    pub keybinding_settings: &'a mut crate::settings::PersistentKeybindingSettings,
    pub keybinding_lookup: &'a mut korangar_input::KeybindingLookup,

    // Input event buffer (for hotbar UseSlot)
    pub input_event_buffer: &'a mut Vec<crate::input::InputEvent>,
}

/// Consolidated debug overlay: owns the egui overlay, action history, and
/// performance rate tracker.
pub(crate) struct DebugOverlayBridge {
    overlay: korangar_debug::overlay::DebugOverlay,
    action_history: ActionHistory,
    #[allow(dead_code)]
    perf_rate_tracker: PerformanceRateTracker,
    /// Set to true when the library viewer requests a reload.
    /// The main loop should check this, reload the library, and reset it.
    pub library_reload_requested: bool,
    /// Language overlay settings — ordered list of language sources.
    /// Persisted to disk and passed to Library::new on reload.
    pub language_settings: crate::settings::LanguageSettings,
    /// Cached library summary — only rebuilt on first open or reload.
    cached_library_summary: Option<korangar_debug::overlay::LibrarySummary>,
}

impl DebugOverlayBridge {
    /// Create a new bridge, initialising the overlay with packet receiver,
    /// keybindings, and packet templates.
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        window: &winit::window::Window,
        packet_receiver: Option<std::sync::mpsc::Receiver<korangar_debug::overlay::PacketEntry>>,
        keybinding_settings: &crate::settings::PersistentKeybindingSettings,
    ) -> Self {
        let mut overlay = if let Some(receiver) = packet_receiver {
            korangar_debug::overlay::DebugOverlay::with_packet_receiver(device, surface_format, window, receiver)
        } else {
            korangar_debug::overlay::DebugOverlay::new(device, surface_format, window)
        };
        overlay.set_keybindings(build_keybinding_display_entries(keybinding_settings));
        overlay.set_packet_templates(build_packet_templates());

        let language_settings = crate::settings::LanguageSettings::new();

        // Restore persisted language sources into the overlay UI.
        overlay.set_language_sources(
            language_settings
                .sources
                .iter()
                .map(|s| korangar_debug::overlay::LanguageSourceEntry {
                    label: s.label.clone(),
                    path: s.path.clone(),
                    enabled: s.enabled,
                    is_base: s.is_base,
                })
                .collect(),
        );

        // If there are enabled non-base language sources, trigger an initial
        // library reload so the overlays are applied.
        let library_reload_requested = language_settings.sources.iter().any(|s| s.enabled && !s.is_base);

        Self {
            overlay,
            action_history: ActionHistory::new(),
            perf_rate_tracker: PerformanceRateTracker::new(),
            library_reload_requested,
            language_settings,
            cached_library_summary: None,
        }
    }

    /// Toggle visibility of the overlay.
    pub fn toggle_visibility(&mut self) {
        self.overlay.toggle_visibility();
    }

    /// Whether the overlay is currently visible.
    pub fn is_visible(&self) -> bool {
        self.overlay.is_visible()
    }

    /// Whether the overlay wants to capture pointer input.
    pub fn wants_pointer_input(&self) -> bool {
        self.overlay.wants_pointer_input()
    }

    /// Whether the overlay wants to capture keyboard input.
    pub fn wants_keyboard_input(&self) -> bool {
        self.overlay.wants_keyboard_input()
    }

    /// Forward a winit event to the egui overlay.
    pub fn handle_event(
        &mut self,
        window: &winit::window::Window,
        event: &winit::event::WindowEvent,
    ) -> egui_winit::EventResponse {
        self.overlay.handle_event(window, event)
    }

    /// Get the FPS smoothed by the overlay's rolling average.
    #[allow(dead_code)]
    pub fn smoothed_fps(&self) -> f64 {
        self.overlay.smoothed_fps() as f64
    }

    /// Collect all data from the context, render the overlay, and process
    /// commands. Returns the GPU command buffer for the overlay pass.
    pub fn update_and_render(&mut self, ctx: DebugOverlayContext<'_>) -> wgpu::CommandBuffer {
        let overlay = &mut self.overlay;

        let _data_collection = Profiler::start_measurement("overlay data collection");

        // 1. Build RendererInfo.
        let renderer_info = RendererInfo {
            adapter_name: ctx.adapter_info.name.clone(),
            backend: ctx.adapter_info.backend.to_string(),
            driver: ctx.adapter_info.driver.clone(),
            driver_info: ctx.adapter_info.driver_info.clone(),
            device_type: format!("{:?}", ctx.adapter_info.device_type),
            viewport_width: ctx.window_size[0],
            viewport_height: ctx.window_size[1],
            surface_format: format!("{:?}", ctx.surface_format),
        };

        // 2. Build MapInfo.
        let map_info = ctx.map.as_ref().map(|map| {
            let map_data = map.get_map_data();
            MapInfo {
                resource_name: ctx.current_map_name.to_owned(),
                ground_file: map_data.ground_file.clone(),
                gat_file: map_data.gat_file.clone(),
                version: format!("{}.{}", map_data.version.major, map_data.version.minor),
                object_count: map.objects_iter().count(),
                light_source_count: map.light_sources_iter().count(),
                sound_source_count: map.sound_sources().len(),
                effect_source_count: map.effect_sources().len(),
                entity_count: ctx.client_state.follow(client_state()).entities.len(),
                ground_item_count: ctx.client_state.follow(client_state()).ground_items.len(),
                water_settings: None,
                light_settings: LightSettingsInfo {
                    light_longitude: map_data.light_settings.light_longitude,
                    light_latitude: map_data.light_settings.light_latitude,
                    diffuse_color: map_data.light_settings.diffuse_color.as_ref().map(|c| [c.red, c.green, c.blue]),
                    ambient_color: map_data.light_settings.ambient_color.as_ref().map(|c| [c.red, c.green, c.blue]),
                    shadow_map_alpha: map_data.light_settings.shadow_map_alpha,
                },
            }
        });

        // 3. Get frame time from profiler.
        let current_fps = overlay.smoothed_fps();

        let (latest_frame_time_ms, current_frame_measurement) = if !Profiler::get_halted() {
            let num_frames = korangar_debug::profiling::get_number_of_saved_frames(threads::Enum::Main);
            if num_frames > 0 {
                let frame = korangar_debug::profiling::get_frame_by_index(threads::Enum::Main, num_frames - 1);
                let ms = frame.root_measurement().total_time_taken().as_secs_f64() * 1000.0;
                (Some(ms), Some(frame))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };

        // 4. Refresh cached data at a throttled rate (4x/sec).
        overlay.refresh_cached_data(
            || None, // TODO: AudioInfo (needs AudioEngine::debug_info())
            || {
                fn fmt_cache(name: &str, s: korangar_container::CacheStatistics) -> CacheEntry {
                    CacheEntry {
                        name: name.to_owned(),
                        count: s.count,
                        max_count: s.max_count,
                        size: format!("{}", s.size),
                        max_size: format!("{}", s.max_size),
                    }
                }
                Some(CacheInfo {
                    caches: vec![
                        fmt_cache("Texture", ctx.texture_loader.cache_statistics()),
                        fmt_cache("Sprite", ctx.sprite_loader.cache_statistics()),
                        fmt_cache("Font", ctx.font_loader.cache_statistics()),
                        fmt_cache("Sound", ctx.audio_engine.cache_statistics()),
                        fmt_cache("Action", ctx.action_loader.cache_statistics()),
                        fmt_cache("Animation", ctx.animation_loader.cache_statistics()),
                        fmt_cache("Effect", ctx.effect_loader.cache_statistics()),
                    ],
                })
            },
            || {
                ctx.async_loader
                    .load_events_snapshot()
                    .into_iter()
                    .map(|(start_time_secs, duration_ms, category, resource, success, completed)| {
                        korangar_debug::overlay::LoaderEvent {
                            start_time_secs,
                            duration_ms,
                            category,
                            resource,
                            success,
                            completed,
                        }
                    })
                    .collect()
            },
            || {
                use korangar_debug::profiling::get_frame_data;
                vec![
                    {
                        let (frames, longest_frame) = get_frame_data(threads::Enum::Main);
                        korangar_debug::overlay::ProfilerFrameData {
                            thread_name: "Main",
                            frames,
                            longest_frame,
                        }
                    },
                    {
                        let (frames, longest_frame) = get_frame_data(threads::Enum::Loader);
                        korangar_debug::overlay::ProfilerFrameData {
                            thread_name: "Loader",
                            frames,
                            longest_frame,
                        }
                    },
                ]
            },
        );

        // 5. Feed sim thread performance metrics to the overlay.
        overlay.set_sim_performance(SimPerformanceData {
            tick_duration_us: ctx.sim_performance.tick_duration_us,
            target_tick_duration_us: ctx.sim_performance.target_tick_duration_us,
            entity_count: ctx.sim_performance.entity_count,
            commands_processed: ctx.sim_performance.commands_processed,
            network_events_processed: ctx.sim_performance.network_events_processed,
            packets_sent: ctx.sim_performance.packets_sent,
            packets_received: ctx.sim_performance.packets_received,
            bytes_sent: ctx.sim_performance.bytes_sent,
            bytes_received: ctx.sim_performance.bytes_received,
        });

        // 5b. Feed lobby state and connection info to the overlay.
        {
            let lobby = ctx.sim_thread.lock_lobby_state();
            let lobby_state = lobby.lobby.read();

            // Lobby state text.
            let mut text = String::new();
            text.push_str(&format!("Generation: {}\n", lobby.lobby.generation()));
            text.push_str(&format!("Errors: {}\n\n", lobby.errors.len()));
            match &*lobby_state {
                korangar_simulation::LobbyState::Disconnected => {
                    text.push_str("State: Disconnected\n");
                }
                korangar_simulation::LobbyState::LoginServer { login_data, character_servers } => {
                    text.push_str("State: LoginServer\n\n");
                    text.push_str(&format!("Account ID: {}\n", login_data.account_id.0));
                    text.push_str(&format!("Login ID1:  {}\n", login_data.login_id1));
                    text.push_str(&format!("Login ID2:  {}\n", login_data.login_id2));
                    text.push_str(&format!("Sex:        {:?}\n\n", login_data.sex));
                    text.push_str(&format!("Character Servers: {}\n", character_servers.len()));
                    for (i, server) in character_servers.iter().enumerate() {
                        text.push_str(&format!("  [{}] {} ({:?}:{}) - {} users\n",
                            i, server.server_name, server.server_ip, server.server_port, server.user_count));
                    }
                }
                korangar_simulation::LobbyState::CharacterServer { login_data, characters, normal_slot_count } => {
                    text.push_str("State: CharacterServer\n\n");
                    text.push_str(&format!("Account ID: {}\n", login_data.account_id.0));
                    text.push_str(&format!("Slots:      {}\n", normal_slot_count));
                    text.push_str(&format!("Characters: {}\n", characters.len()));
                    for (i, c) in characters.iter().enumerate() {
                        text.push_str(&format!("  [{}] {} (Base {} / Job {}) - {}\n",
                            i, c.name, c.base_level, c.job_level, c.map_name));
                    }
                }
            }
            overlay.lobby_state_text = text;

            // Connection info text.
            let conn = &lobby.connection_info;
            let mut ctext = String::new();
            let fmt_conn = |info: &Option<korangar_simulation::ServerConnectionInfo>, name: &str| -> String {
                match info {
                    Some(info) => format!(
                        "{name}:\n  Remote: {}\n  Local:  {}\n  State:  {:?}\n  Pkt Version: {}\n",
                        info.remote_address,
                        info.local_port.map(|p| p.to_string()).unwrap_or_else(|| "N/A".to_string()),
                        info.state,
                        info.packet_version.map(|v| v.to_string()).unwrap_or_else(|| "N/A".to_string()),
                    ),
                    None => format!("{name}: Not connected\n"),
                }
            };
            ctext.push_str(&fmt_conn(&conn.login_server, "Login Server"));
            ctext.push_str("\n");
            ctext.push_str(&fmt_conn(&conn.character_server, "Character Server"));
            ctext.push_str("\n");
            ctext.push_str(&fmt_conn(&conn.map_server, "Map Server"));
            ctext.push_str("\n");
            ctext.push_str(&format!("Packets Sent:     {}\n", ctx.sim_performance.packets_sent));
            ctext.push_str(&format!("Packets Received: {}\n", ctx.sim_performance.packets_received));
            ctext.push_str(&format!("Bytes Sent:       {}\n", ctx.sim_performance.bytes_sent));
            ctext.push_str(&format!("Bytes Received:   {}\n", ctx.sim_performance.bytes_received));
            overlay.connection_info_text = ctext;
        }

        // 6. Update hotbar debug data from raw hotkey state (all tabs).
        {
            let mut tab_ids: Vec<u16> = ctx.raw_hotkeys.iter().map(|(_, t, _)| *t).collect();
            tab_ids.sort();
            tab_ids.dedup();

            for tab_id in tab_ids {
                let slots: Vec<HotbarSlotEntry> = ctx
                    .raw_hotkeys
                    .iter()
                    .filter(|(_, t, _)| *t == tab_id)
                    .map(|(slot, _, state)| match state {
                        HotkeyState::Bound(hk) => HotbarSlotEntry {
                            index: *slot,
                            is_bound: true,
                            hotkey_type: if hk.hotkey_type == HotkeyType::Skill {
                                "Skill".to_owned()
                            } else {
                                "Item".to_owned()
                            },
                            id: hk.item_or_skill_id,
                            level_or_count: hk.quantity_or_skill_level,
                        },
                        HotkeyState::Unbound => HotbarSlotEntry {
                            index: *slot,
                            is_bound: false,
                            hotkey_type: String::new(),
                            id: 0,
                            level_or_count: 0,
                        },
                    })
                    .collect();

                overlay.set_hotbar_tab(HotbarTabData {
                    tab: tab_id,
                    rotate: ctx.hotkey_rotates.get(&tab_id).copied().unwrap_or(0),
                    slots,
                });
            }
        }

        // 7. Update skills debug data.
        {
            let skills = ctx.client_state.follow(client_state().skill_tree().skills());
            let entries: Vec<SkillDebugEntry> = skills
                .iter()
                .map(|s| SkillDebugEntry {
                    skill_id: s.skill_id.0,
                    name: s.skill_name.clone(),
                    level: s.skill_level.0,
                    skill_type: format!("{:?}", s.skill_type),
                    sp_cost: s.spell_point_cost,
                    attack_range: s.attack_range.0,
                    upgradable: s.upgradable,
                })
                .collect();
            overlay.set_skills(entries);
        }

        // 8. Update inventory debug data.
        {
            let items = ctx.client_state.follow(client_state().inventory().items());
            let entries: Vec<InventoryDebugEntry> = items
                .iter()
                .map(|item| {
                    let (amount, equipped, equipped_position_raw, equip_slot, equip_position_raw, refinement, is_equippable) =
                        match &item.details {
                            InventoryItemDetails::Regular {
                                amount,
                                equipped_position,
                                ..
                            } => (
                                *amount,
                                format!("{equipped_position:?}"),
                                equipped_position.bits(),
                                String::new(),
                                0u32,
                                0,
                                false,
                            ),
                            InventoryItemDetails::Equippable {
                                equipped_position,
                                equip_position,
                                refinement_level,
                                ..
                            } => (
                                1,
                                format!("{equipped_position:?}"),
                                equipped_position.bits(),
                                format!("{equip_position:?}"),
                                equip_position.bits(),
                                *refinement_level,
                                true,
                            ),
                        };

                    let description = ctx
                        .library
                        .try_get::<crate::world::ItemInfo>(item.item_id)
                        .map(|info| info.description.clone())
                        .unwrap_or_default();

                    InventoryDebugEntry {
                        index: item.index.0,
                        item_id: item.item_id.0,
                        name: item.metadata.name.clone(),
                        item_type: item.item_type,
                        amount,
                        identified: item.is_identified(),
                        equipped,
                        equipped_position_raw,
                        equip_slot,
                        equip_position_raw,
                        refinement,
                        slots: item.slot,
                        is_equippable,
                        description,
                    }
                })
                .collect();
            overlay.set_inventory(entries);
        }

        // 9. Collect player stats for overlay.
        if let Some(player) = ctx.client_state.try_follow(this_player()) {
            let common = player.get_common();
            let mut stats_data = korangar_debug::overlay::PlayerStatsData {
                name: ctx.client_state.follow(client_state().player_name()).clone(),
                job_id: common.job_id.0 as u32,
                base_level: player.base_level as u32,
                job_level: player.job_level as u32,
                hair_id: player.hair_id as u32,
                map_name: ctx.current_map_name.to_owned(),
                tile_x: common.tile_position.x,
                tile_y: common.tile_position.y,
                direction: common.direction as u8,
                movement_speed: common.movement_speed as u32,
                hp: common.health_points as u32,
                max_hp: common.maximum_health_points as u32,
                sp: player.spell_points as u32,
                max_sp: player.maximum_spell_points as u32,
                ap: player.activity_points as u32,
                max_ap: player.maximum_activity_points as u32,
                str_base: player.strength,
                str_bonus: player.bonus_strength,
                str_cost: player.strength_stat_points_cost,
                agi_base: player.agility,
                agi_bonus: player.bonus_agility,
                agi_cost: player.agility_stat_points_cost,
                vit_base: player.vitality,
                vit_bonus: player.bonus_vitality,
                vit_cost: player.vitality_stat_points_cost,
                int_base: player.intelligence,
                int_bonus: player.bonus_intelligence,
                int_cost: player.intelligence_stat_points_cost,
                dex_base: player.dexterity,
                dex_bonus: player.bonus_dexterity,
                dex_cost: player.dexterity_stat_points_cost,
                luk_base: player.luck,
                luk_bonus: player.bonus_luck,
                luk_cost: player.luck_stat_points_cost,
                stat_points: player.stat_points,
                skill_points: player.skill_points,
                attack_speed: player.attack_speed,
                combat_stats: Vec::new(),
                equipped_items: Vec::new(),
            };
            // Add combat stats from the cached stat updates.
            for (name, val) in ctx.cached_combat_stats {
                stats_data.combat_stats.push((name.clone(), val.clone()));
            }
            // Collect equipped items from inventory.
            let items = ctx.client_state.follow(client_state().inventory().items());
            for item in items.iter() {
                let (equipped_position, refinement) = match &item.details {
                    InventoryItemDetails::Equippable {
                        equipped_position,
                        refinement_level,
                        ..
                    } if !equipped_position.is_empty() => (*equipped_position, *refinement_level),
                    _ => continue,
                };
                let slot_name = format!("{equipped_position:?}");
                let name = item.metadata.name.clone();
                stats_data.equipped_items.push(EquippedItemEntry {
                    slot: slot_name,
                    name,
                    item_id: item.item_id.0,
                    refinement,
                    cards: item.slot,
                    inventory_index: item.index.0,
                });
            }
            overlay.set_player_stats(stats_data);
        }

        // 10. Collect status effects from shared game state.
        {
            let shared_effects = ctx.sim_thread.lock_game_state().status_effects.read().clone();
            let now = std::time::Instant::now();
            let effects: Vec<StatusEffectEntry> = shared_effects
                .iter()
                .map(|e| {
                    let info = ctx.library.try_get::<StateIconInfo>(e.index);
                    StatusEffectEntry {
                        index: e.index,
                        entity_id: e.entity_id.0,
                        name: info.map(|i| i.name.clone()).unwrap_or_default(),
                        category: info.map(|i| format!("{:?}", i.category)).unwrap_or_default(),
                        description: info.map(|i| i.description.join(" | ")).unwrap_or_default(),
                        elapsed_secs: now.duration_since(e.started).as_secs_f32(),
                        duration_secs: e.duration_ms as f32 / 1000.0,
                        remaining_secs: e.remaining_ms as f32 / 1000.0,
                        values: e.values,
                    }
                })
                .collect();
            overlay.set_status_effects(effects);
        }

        // 11. Collect loaded files for file browser (only when open).
        if overlay.is_file_browser_open() {
            let files = ctx.game_file_loader.accessed_files_snapshot();
            overlay.set_file_tree(files);
        }

        // 11b. Collect library summary for library viewer (cached — only rebuilt on first access or reload).
        if overlay.is_library_open() && self.cached_library_summary.is_none() {
            use korangar_debug::overlay::{LibrarySummary, LibraryTableSummary};

            let lib = ctx.library;

            // Job Identity table rows.
            let mut job_rows: Vec<Vec<String>> = lib.job_identities().iter()
                .map(|(id, ident)| vec![id.0.to_string(), ident.as_str().to_owned()])
                .collect();
            job_rows.sort_by(|a, b| a[0].parse::<u16>().unwrap_or(0).cmp(&b[0].parse::<u16>().unwrap_or(0)));

            // Item Info table rows.
            let mut item_rows: Vec<Vec<String>> = lib.item_infos().iter()
                .map(|(id, info)| vec![
                    id.0.to_string(),
                    info.identified_name.to_string(),
                    info.unidentified_name.to_string(),
                    info.identified_resource.to_string(),
                ])
                .collect();
            item_rows.sort_by(|a, b| a[0].parse::<u32>().unwrap_or(0).cmp(&b[0].parse::<u32>().unwrap_or(0)));

            // Map Sky Data table rows.
            let mut sky_rows: Vec<Vec<String>> = lib.map_sky_data_entries().iter()
                .map(|(name, data)| vec![
                    name.clone(),
                    if data.bg_fog() { "Yes" } else { "No" }.to_owned(),
                    if data.star_effect() { "Yes" } else { "No" }.to_owned(),
                    data.cloud_effect_count().to_string(),
                ])
                .collect();
            sky_rows.sort_by(|a, b| a[0].cmp(&b[0]));

            // Skill Information table rows.
            let mut skill_info_rows: Vec<Vec<String>> = lib.skill_informations().iter()
                .map(|(id, info)| vec![
                    id.0.to_string(),
                    info.name.clone(),
                    info.file_name.clone(),
                    info.maximum_level.0.to_string(),
                    if info.can_select_level { "Yes" } else { "No" }.to_owned(),
                    format!("{:?}", info.acquisition),
                ])
                .collect();
            skill_info_rows.sort_by(|a, b| a[0].parse::<u16>().unwrap_or(0).cmp(&b[0].parse::<u16>().unwrap_or(0)));

            // Skill Requirements table rows.
            let mut skill_req_rows: Vec<Vec<String>> = lib.skill_requirements().iter()
                .map(|(key, req)| vec![
                    format!("{:?}", key),
                    req.required_skills.len().to_string(),
                    req.required_for_skills.len().to_string(),
                ])
                .collect();
            skill_req_rows.sort_by(|a, b| a[0].cmp(&b[0]));

            // Skill Tree table rows.
            let mut skill_tree_rows: Vec<Vec<String>> = lib.skill_trees().iter()
                .map(|(id, layout)| {
                    let total_skills: usize = layout.tabs.iter().map(|t| t.skills.len()).sum();
                    let tab_names: Vec<String> = layout.tabs.iter().map(|t| t.name.clone()).collect();
                    vec![
                        id.0.to_string(),
                        layout.tabs.len().to_string(),
                        total_skills.to_string(),
                        tab_names.join(", "),
                    ]
                })
                .collect();
            skill_tree_rows.sort_by(|a, b| a[0].parse::<u16>().unwrap_or(0).cmp(&b[0].parse::<u16>().unwrap_or(0)));

            // Baby Job table rows.
            let mut baby_rows: Vec<Vec<String>> = lib.baby_jobs().iter()
                .map(|(id, is_baby)| vec![
                    id.0.to_string(),
                    if is_baby.0 { "Yes" } else { "No" }.to_owned(),
                ])
                .collect();
            baby_rows.sort_by(|a, b| a[0].parse::<u16>().unwrap_or(0).cmp(&b[0].parse::<u16>().unwrap_or(0)));

            // State Icon Info table rows.
            let mut icon_rows: Vec<Vec<String>> = lib.state_icon_infos().iter()
                .map(|(id, info)| vec![
                    id.to_string(),
                    info.name.clone(),
                    format!("{:?}", info.category),
                    info.description.join("; "),
                ])
                .collect();
            icon_rows.sort_by(|a, b| a[0].parse::<u16>().unwrap_or(0).cmp(&b[0].parse::<u16>().unwrap_or(0)));

            let summary = LibrarySummary {
                tables: vec![
                    LibraryTableSummary {
                        name: "Job Identity".to_owned(),
                        entry_count: lib.job_identities().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\datainfo\\jobidentity.lub".to_owned(),
                            "data\\luafiles514\\lua files\\datainfo\\npcidentity.lub".to_owned(),
                        ],
                        columns: vec!["Job ID".to_owned(), "Identity".to_owned()],
                        rows: job_rows,
                    },
                    LibraryTableSummary {
                        name: "Item Info".to_owned(),
                        entry_count: lib.item_infos().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\datainfo\\iteminfo.lub".to_owned(),
                        ],
                        columns: vec!["Item ID".to_owned(), "Name".to_owned(), "Unidentified".to_owned(), "Resource".to_owned()],
                        rows: item_rows,
                    },
                    LibraryTableSummary {
                        name: "Map Sky Data".to_owned(),
                        entry_count: lib.map_sky_data_entries().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\mapskydata\\mapskydata.lub".to_owned(),
                        ],
                        columns: vec!["Map".to_owned(), "Fog".to_owned(), "Stars".to_owned(), "Clouds".to_owned()],
                        rows: sky_rows,
                    },
                    LibraryTableSummary {
                        name: "Skill Info".to_owned(),
                        entry_count: lib.skill_informations().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\skillinfoz\\jobinheritlist.lub".to_owned(),
                            "data\\luafiles514\\lua files\\skillinfoz\\skillid.lub".to_owned(),
                            "data\\luafiles514\\lua files\\skillinfoz\\skillinfolist.lub".to_owned(),
                        ],
                        columns: vec!["Skill ID".to_owned(), "Name".to_owned(), "File".to_owned(), "Max Lv".to_owned(), "Select Lv".to_owned(), "Acquisition".to_owned()],
                        rows: skill_info_rows,
                    },
                    LibraryTableSummary {
                        name: "Skill Req".to_owned(),
                        entry_count: lib.skill_requirements().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\skillinfoz\\jobinheritlist.lub".to_owned(),
                            "data\\luafiles514\\lua files\\skillinfoz\\skillid.lub".to_owned(),
                            "data\\luafiles514\\lua files\\skillinfoz\\skillinfolist.lub".to_owned(),
                        ],
                        columns: vec!["Key".to_owned(), "Required".to_owned(), "Required For".to_owned()],
                        rows: skill_req_rows,
                    },
                    LibraryTableSummary {
                        name: "Skill Tree".to_owned(),
                        entry_count: lib.skill_trees().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\skillinfoz\\jobinheritlist.lub".to_owned(),
                            "data\\luafiles514\\lua files\\skillinfoz\\skillid.lub".to_owned(),
                            "data\\lua-scaffolding\\skill-tree-tab-name.lua".to_owned(),
                            "data\\luafiles514\\lua files\\skillinfoz\\skilltreeview.lub".to_owned(),
                            "data\\lua-scaffolding\\skill-tree-tab-for-job.lua".to_owned(),
                        ],
                        columns: vec!["Job ID".to_owned(), "Tabs".to_owned(), "Skills".to_owned(), "Tab Names".to_owned()],
                        rows: skill_tree_rows,
                    },
                    LibraryTableSummary {
                        name: "Baby Job".to_owned(),
                        entry_count: lib.baby_jobs().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\datainfo\\jobidentity.lub".to_owned(),
                            "data\\lua-scaffolding\\baby-job-lookup.lua".to_owned(),
                        ],
                        columns: vec!["Job ID".to_owned(), "Is Baby".to_owned()],
                        rows: baby_rows,
                    },
                    LibraryTableSummary {
                        name: "State Icons".to_owned(),
                        entry_count: lib.state_icon_infos().len(),
                        source_files: vec![
                            "data\\luafiles514\\lua files\\stateicon\\efstids.lub".to_owned(),
                            "data\\luafiles514\\lua files\\stateicon\\stateiconinfo.lub".to_owned(),
                        ],
                        columns: vec!["EFST ID".to_owned(), "Name".to_owned(), "Category".to_owned(), "Description".to_owned()],
                        rows: icon_rows,
                    },
                ],
            };
            self.cached_library_summary = Some(summary);
        }
        if overlay.is_library_open() {
            if let Some(summary) = &self.cached_library_summary {
                overlay.set_library_summary(summary.clone());
            }
        }

        // 12. Build player action info from entity + sim state.
        let sim_states = ctx.sim_entity_states;
        let sim_buffered_target = ctx.sim_buffered_target;
        let player_action_info = ctx.client_state.try_follow(this_entity()).map(|entity| {
            let common = entity.get_common();
            let anim = common.animation_state();
            let entity_id = common.entity_id;

            let sim_state = sim_states.iter().find(|s| s.entity_id == entity_id);

            PlayerActionInfo {
                animation_action: anim.action_name(),
                animation_progress: anim.progress(),
                animation_looping: anim.is_looping(),
                sim_idle: sim_state.map_or(true, |s| s.idle),
                sim_moving: sim_state.map_or(false, |s| !s.idle),
                sim_tile: sim_state.map_or((0, 0), |s| (s.tile_position.x, s.tile_position.y)),
                sim_world_pos: sim_state.map_or((0.0, 0.0, 0.0), |s| (s.position.x, s.position.y, s.position.z)),
                sim_direction: sim_state.map_or_else(|| "?".to_string(), |s| format!("{:?}", s.direction)),
                sim_movement_speed: sim_state.map_or(0, |s| s.movement_speed),
                sim_picking_up: None, // TODO: detect pickup state
                buffered_target: sim_buffered_target,
                entity_direction: format!("{:?}", common.direction),
                health: (common.health_points, common.maximum_health_points),
            }
        });

        // Build entity list for map details window.
        let entity_infos: Vec<EntityInfo> = ctx
            .client_state
            .follow(client_state())
            .entities
            .iter()
            .map(|entity| {
                let common = entity.get_common();
                let sim_state = sim_states.iter().find(|s| s.entity_id == common.entity_id);
                EntityInfo {
                    entity_id: common.entity_id.0,
                    entity_type: format!("{:?}", entity.get_entity_type()),
                    job_id: common.job_id.0 as u32,
                    name: sim_state.and_then(|s| s.details.clone()).unwrap_or_default(),
                    tile_x: sim_state.map_or(0, |s| s.tile_position.x),
                    tile_y: sim_state.map_or(0, |s| s.tile_position.y),
                    world_pos: sim_state.map_or([0.0; 3], |s| [s.position.x, s.position.y, s.position.z]),
                    hp: common.health_points,
                    max_hp: common.maximum_health_points,
                    move_speed: sim_state.map_or(0, |s| s.movement_speed),
                    scale: 1.0, // TODO: get actual entity scale
                    is_dead: entity.get_common().is_dead(),
                }
            })
            .collect();

        _data_collection.stop();

        let _render_measurement = Profiler::start_measurement("overlay render");

        // 13. Render the overlay. Unsafe mut access to the map for the editor.
        // SAFETY: Debug-only mutable access to the map for the overlay editor.
        // The Arc may have other references (cache), but no one else mutates during rendering.
        let mut map_mut = ctx.map.as_ref().map(|arc| unsafe { &mut *(Arc::as_ptr(arc) as *mut Map) });
        let current_map_name = ctx.current_map_name;

        let mut warp_request = None;

        let action_history = &mut self.action_history;

        let command_buffer = overlay.render(
            ctx.device,
            ctx.queue,
            ctx.window,
            ctx.frame_view,
            ctx.window_size,
            current_fps,
            &renderer_info,
            map_info.as_ref(),
            latest_frame_time_ms,
            current_frame_measurement,
            |ui| {
                // Render options checkboxes.
                let mut render_options = *ctx.client_state.follow(client_state().render_options());
                crate::interface::debug_overlay::render_options_section(ui, &mut render_options);
                *ctx.client_state.follow_mut(client_state().render_options()) = render_options;

                // Player actions panel.
                if let Some(info) = &player_action_info {
                    crate::interface::debug_overlay::render_player_actions_panel(ui, info, action_history);
                }

                // Read camera commands set by the render options buttons.
                let cmd: Option<String> =
                    ui.ctx().data_mut(|d| d.remove_temp(korangar_debug::overlay::egui::Id::new("camera_cmd")));
                if let Some(cmd) = cmd {
                    match cmd.as_str() {
                        "reset_to_player" => {
                            ctx.debug_camera.set_from_camera(
                                ctx.player_camera.camera_position(),
                                ctx.player_camera.view_direction(),
                            );
                        }
                        "center_on_map" => {
                            if let Some(map) = ctx.map.as_ref() {
                                let (w, h) = map.map_dimensions();
                                ctx.debug_camera.center_on_map(w as f32, h as f32);
                            }
                        }
                        _ => {}
                    }
                }
            },
            |egui_ctx, show_map_details| {
                if let Some(map) = &mut map_mut {
                    warp_request = crate::interface::debug_overlay::render_map_details_window(
                        egui_ctx,
                        show_map_details,
                        map,
                        current_map_name,
                        &entity_infos,
                    );
                }
            },
        );

        _render_measurement.stop();

        // 14. Handle warp request from map details window.
        if let Some((map_name, position)) = warp_request {
            ctx.sim_thread.send_game(korangar_simulation::GameCommand::WarpToMap { map_name, position });
        }

        // 15. Process audio commands from the debug overlay.
        for cmd in overlay.audio_commands.drain(..) {
            match cmd {
                AudioCommand::SetMute(muted) => ctx.audio_engine.mute(muted),
                AudioCommand::SetBgmVolume(v) => ctx.audio_engine.set_background_music_volume(v),
                AudioCommand::SetSfxVolume(v) => ctx.audio_engine.set_sound_effect_volume(v),
                AudioCommand::SetSpatialVolume(v) => ctx.audio_engine.set_spatial_sound_effect_volume(v),
                AudioCommand::SetMainVolume(v) => ctx.audio_engine.set_main_volume(v),
            }
        }

        // 16. Process keybinding commands from the debug overlay.
        let keybinding_cmds: Vec<_> = overlay.keybinding_commands.drain(..).collect();
        for cmd in keybinding_cmds {
            match cmd {
                KeybindingCommand::UpdateKey {
                    index,
                    new_key,
                    alt,
                    ctrl,
                    shift,
                } => {
                    if ctx.keybinding_settings.update_key(index, &new_key, alt, ctrl, shift) {
                        *ctx.keybinding_lookup = ctx.keybinding_settings.build_lookup();
                        overlay.set_keybindings(build_keybinding_display_entries(ctx.keybinding_settings));
                    }
                }
                KeybindingCommand::ClearKey { index } => {
                    ctx.keybinding_settings.clear_key(index);
                    *ctx.keybinding_lookup = ctx.keybinding_settings.build_lookup();
                    overlay.set_keybindings(build_keybinding_display_entries(ctx.keybinding_settings));
                }
                KeybindingCommand::ResetKey { index } => {
                    ctx.keybinding_settings.reset_key(index);
                    *ctx.keybinding_lookup = ctx.keybinding_settings.build_lookup();
                    overlay.set_keybindings(build_keybinding_display_entries(ctx.keybinding_settings));
                }
                KeybindingCommand::ResetToDefaults => {
                    **ctx.keybinding_settings = korangar_input::KeybindingSettings::default();
                    *ctx.keybinding_lookup = ctx.keybinding_settings.build_lookup();
                    overlay.set_keybindings(build_keybinding_display_entries(ctx.keybinding_settings));
                }
                KeybindingCommand::Save => {
                    ctx.keybinding_settings.save();
                }
            }
        }

        // 17. Process hotbar commands from the debug overlay.
        for cmd in overlay.hotbar_commands.drain(..) {
            match cmd {
                HotbarCommand::SetSlot {
                    tab,
                    slot,
                    is_skill,
                    id,
                    level_or_count,
                } => {
                    let hotkey_type = if is_skill { HotkeyType::Skill } else { HotkeyType::Item };
                    let hotkey_data = korangar_simulation::HotkeyData {
                        hotkey_type,
                        item_or_skill_id: id,
                        quantity_or_skill_level: level_or_count,
                    };
                    ctx.sim_thread.send_game(korangar_simulation::GameCommand::SetHotkeyData {
                        tab: korangar_simulation::HotbarTab(tab),
                        slot: korangar_simulation::HotbarSlot(slot),
                        hotkey_data: hotkey_data.clone(),
                    });

                    // Optimistic update: apply locally since the server
                    // doesn't echo back hotbar changes.
                    if let Some(entry) = ctx.raw_hotkeys.iter_mut().find(|(s, t, _)| *s == slot && *t == tab) {
                        entry.2 = HotkeyState::Bound(hotkey_data);
                    }
                }
                HotbarCommand::UseSlot { slot, .. } => {
                    ctx.input_event_buffer.push(crate::input::InputEvent::Game(
                        crate::input::GameEvent::ActivateHotbarSlot {
                            slot: korangar_simulation::HotbarSlot(slot),
                        },
                    ));
                }
                HotbarCommand::ClearSlot { tab, slot } => {
                    ctx.sim_thread.send_game(korangar_simulation::GameCommand::SetHotkeyData {
                        tab: korangar_simulation::HotbarTab(tab),
                        slot: korangar_simulation::HotbarSlot(slot),
                        hotkey_data: korangar_simulation::HotkeyData {
                            hotkey_type: HotkeyType::Item,
                            item_or_skill_id: 0,
                            quantity_or_skill_level: 0,
                        },
                    });

                    // Optimistic update.
                    if let Some(entry) = ctx.raw_hotkeys.iter_mut().find(|(s, t, _)| *s == slot && *t == tab) {
                        entry.2 = HotkeyState::Unbound;
                    }
                }
                HotbarCommand::SetRowShift { tab, rotate } => {
                    ctx.sim_thread.send_game(korangar_simulation::GameCommand::SetHotkeyRowShift {
                        tab: korangar_simulation::HotbarTab(tab),
                        rotate,
                    });

                    // Optimistic update.
                    ctx.hotkey_rotates.insert(tab, rotate);
                }
            }
        }

        // 18. Process skill commands from the debug overlay.
        //
        // We send RequestSkillTargeting to the sim thread, which looks up
        // the skill type and either casts immediately (SelfCast) or enters
        // targeting mode (Attack/Support/Ground/Trap) — exactly like the
        // hotbar does. The sim thread sets pending_skill_targeting and
        // emits SkillTargetingRequested, which the main thread picks up
        // next frame to set buffered_action and show the targeting cursor.
        for cmd in overlay.skill_commands.drain(..) {
            match cmd {
                SkillCommand::Cast {
                    skill_id,
                    skill_level,
                    ..
                } => {
                    ctx.sim_thread.send_game(korangar_simulation::GameCommand::RequestSkillTargeting {
                        skill_id: korangar_simulation::SkillId(skill_id),
                        skill_level: korangar_simulation::SkillLevel(skill_level),
                    });
                }
            }
        }

        // 19. Process inventory commands from the debug overlay.
        for cmd in overlay.inventory_commands.drain(..) {
            match cmd {
                InventoryCommand::UseItem { index } => {
                    ctx.sim_thread
                        .send_game(korangar_simulation::GameCommand::UseItem(korangar_simulation::InventoryIndex(index)));
                }
                InventoryCommand::EquipItem { index, equip_position } => {
                    ctx.sim_thread.send_game(korangar_simulation::GameCommand::EquipItem {
                        index: korangar_simulation::InventoryIndex(index),
                        position: korangar_simulation::EquipPosition::from_bits_truncate(equip_position),
                    });
                }
                InventoryCommand::UnequipItem { index } => {
                    ctx.sim_thread
                        .send_game(korangar_simulation::GameCommand::UnequipItem(korangar_simulation::InventoryIndex(index)));
                }
            }
        }

        // 20. Process equipment commands from the debug overlay.
        for cmd in overlay.equipment_commands.drain(..) {
            match cmd {
                EquipmentCommand::UnequipItem { index } => {
                    ctx.sim_thread
                        .send_game(korangar_simulation::GameCommand::UnequipItem(korangar_simulation::InventoryIndex(index)));
                }
            }
        }

        // 21. Process packet crafter commands from the debug overlay.
        for cmd in overlay.crafter_commands.drain(..) {
            match cmd {
                PacketCrafterCommand::SendRawToMapServer { bytes } => {
                    ctx.sim_thread.send_game(korangar_simulation::GameCommand::SendRawToMapServer(bytes));
                }
            }
        }

        // 22. Process library commands from the debug overlay.
        // The reload flag is stored on the bridge and read by rendering.rs,
        // which owns the Library Arc and can reconstruct it.
        for cmd in overlay.library_commands.drain(..) {
            match cmd {
                korangar_debug::overlay::LibraryCommand::Reload => {
                    self.library_reload_requested = true;
                    self.cached_library_summary = None;
                }
                korangar_debug::overlay::LibraryCommand::UpdateSources(sources) => {
                    self.language_settings.sources = sources
                        .into_iter()
                        .map(|s| crate::settings::LanguageSource {
                            label: s.label,
                            path: s.path,
                            enabled: s.enabled,
                            is_base: s.is_base,
                        })
                        .collect();
                    self.language_settings.save();
                    self.library_reload_requested = true;
                    self.cached_library_summary = None;
                }
            }
        }

        // 22b. Process sim history dump request.
        if overlay.dump_sim_history_requested {
            ctx.sim_thread.send_game(korangar_simulation::GameCommand::DumpSimHistory);
        }

        // 23. Process admin commands (sent as chat messages to the server).
        let player_name = ctx.client_state.follow(client_state().player_name()).clone();
        for cmd in overlay.admin_commands.drain(..) {
            ctx.sim_thread.send_game(korangar_simulation::GameCommand::SendMessage {
                player_name: player_name.clone(),
                text: cmd,
            });
        }

        command_buffer
    }
}

/// Build keybinding display entries for the overlay from the current settings.
pub(crate) fn build_keybinding_display_entries(
    settings: &crate::settings::PersistentKeybindingSettings,
) -> Vec<KeybindingDisplayEntry> {
    settings
        .bindings
        .iter()
        .map(|b| KeybindingDisplayEntry {
            action: b.action.display_name().to_owned(),
            key: b.combo.key.name().to_owned(),
            alt: b.combo.alt,
            ctrl: b.combo.ctrl,
            shift: b.combo.shift,
            trigger: format!("{:?}", b.trigger),
            debug_only: b.action.is_debug_only(),
            category: b.action.category().to_owned(),
            mode: b.action.binding_mode().to_owned(),
        })
        .collect()
}

/// Build packet template definitions for the overlay's packet crafter.
pub(crate) fn build_packet_templates() -> Vec<PacketTemplate> {
    ragnarok_packets::all_packet_metadata()
        .map(|meta| {
            let fields = meta
                .fields
                .iter()
                .map(|f| {
                    let field_type = match f.field_type {
                        "u8" => PacketFieldType::U8,
                        "u16" => PacketFieldType::U16,
                        "u32" => PacketFieldType::U32,
                        "i8" => PacketFieldType::U8,
                        "i16" => PacketFieldType::I16,
                        "i32" => PacketFieldType::I32,
                        "bool" => PacketFieldType::Bool,
                        "String" => match f.length {
                            Some(n) => PacketFieldType::FixedString(n),
                            None => PacketFieldType::VarString,
                        },
                        // Newtype wrappers around primitives.
                        t if t.contains("u32") => PacketFieldType::U32,
                        t if t.contains("u16") => PacketFieldType::U16,
                        t if t.contains("u8") => PacketFieldType::U8,
                        t if t.contains("i32") => PacketFieldType::I32,
                        t if t.contains("i16") => PacketFieldType::I16,
                        // Default to raw u8 for unknown types.
                        _ => PacketFieldType::U8,
                    };
                    PacketFieldDef {
                        name: f.name.to_owned(),
                        field_type,
                    }
                })
                .collect();

            let is_outgoing = ragnarok_packets::is_client_packet(meta.header).unwrap_or(false);

            PacketTemplate {
                name: meta.name.to_owned(),
                header: meta.header,
                variable_length: meta.variable_length,
                is_outgoing,
                fields,
            }
        })
        .collect()
}
