use super::*;

// TODO: The number of point lights that can cast shadows should be configurable
// through the graphics settings. For now I just chose an arbitrary smaller
// number that should be playable on most devices.
pub(crate) const NUMBER_OF_POINT_LIGHTS_WITH_SHADOWS: usize = 6;

/// Parameters for the main rendering pass, collected during frame
/// orchestration and consumed by `render_world`.
pub(crate) struct FrameContext {
    pub(crate) client_tick: ClientTick,
    pub(crate) delta_time: f64,
    pub(crate) animation_timer_ms: f32,
    pub(crate) input_report: InputReport,
    pub(crate) currently_playing: bool,
    pub(crate) sim_buffered_target: Option<korangar_simulation::EntityId>,
    #[cfg(feature = "debug")]
    pub(crate) sim_entity_states: Vec<korangar_simulation::SimEntityState>,
    #[cfg(feature = "debug")]
    pub(crate) sim_performance: korangar_simulation::SimPerformanceMetrics,
    pub(crate) interface_has_focus: bool,
    pub(crate) scaling: Scaling,
}

impl Client {
    /// Collect rendering instructions and submit them to the graphics engine.
    ///
    /// This handles camera setup, shadow cameras, audio listener, particle and
    /// effect updates, point light management, render instruction collection,
    /// interface frame layout, mouse click resolution, input buffering, cursor
    /// state, and final `RenderInstruction` assembly + submission.
    pub(crate) fn render_world(&mut self, frame: wgpu::SurfaceTexture, ctx: FrameContext) {
        let FrameContext {
            client_tick,
            delta_time,
            animation_timer_ms,
            input_report,
            currently_playing,
            sim_buffered_target,
            #[cfg(feature = "debug")]
            sim_entity_states,
            #[cfg(feature = "debug")]
            sim_performance,
            interface_has_focus,
            scaling,
        } = ctx;

        #[cfg(feature = "debug")]
        let overlay_command_buffer: Option<wgpu::CommandBuffer> = if let Some(overlay) = self.debug_overlay.as_mut()
            && overlay.is_visible()
            && let Some(window) = self.window.as_ref()
        {
            let window_size = self.graphics_engine.get_window_size();
            let frame_view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

            let adapter_info = self.graphics_engine.get_adapter_info();
            let renderer_info = korangar_debug::overlay::RendererInfo {
                adapter_name: adapter_info.name.clone(),
                backend: adapter_info.backend.to_string(),
                driver: adapter_info.driver.clone(),
                driver_info: adapter_info.driver_info.clone(),
                device_type: format!("{:?}", adapter_info.device_type),
                viewport_width: window_size.x as u32,
                viewport_height: window_size.y as u32,
                surface_format: format!("{:?}", self.graphics_engine.get_surface_format().unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb)),
            };

            let map_info = self.map.as_ref().map(|map| {
                let map_data = map.get_map_data();
                korangar_debug::overlay::MapInfo {
                    resource_name: self.current_map_name.clone(),
                    ground_file: map_data.ground_file.clone(),
                    gat_file: map_data.gat_file.clone(),
                    version: format!("{}.{}", map_data.version.major, map_data.version.minor),
                    object_count: map.objects_iter().count(),
                    light_source_count: map.light_sources_iter().count(), // debug-gated
                    sound_source_count: map.sound_sources().len(),
                    effect_source_count: map.effect_sources().len(),
                    entity_count: self.client_state.follow(client_state()).entities.len(),
                    ground_item_count: self.client_state.follow(client_state()).ground_items.len(),
                    water_settings: None,
                    light_settings: korangar_debug::overlay::LightSettingsInfo {
                        light_longitude: map_data.light_settings.light_longitude,
                        light_latitude: map_data.light_settings.light_latitude,
                        diffuse_color: map_data.light_settings.diffuse_color.as_ref().map(|c| [c.red, c.green, c.blue]),
                        ambient_color: map_data.light_settings.ambient_color.as_ref().map(|c| [c.red, c.green, c.blue]),
                        shadow_map_alpha: map_data.light_settings.shadow_map_alpha,
                    },
                }
            });

            // Use the overlay's smoothed FPS (rolling average over history window).
            let current_fps = overlay.smoothed_fps();

            // Get frame time from the profiler (matches what the chart shows)
            // rather than raw delta_time, and only record when not paused.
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

            // Refresh cached data at a throttled rate (4x/sec).
            overlay.refresh_cached_data(
                || None, // TODO: AudioInfo (needs AudioEngine::debug_info())
                || {
                    fn fmt_cache(name: &str, s: korangar_container::CacheStatistics) -> korangar_debug::overlay::CacheEntry {
                        korangar_debug::overlay::CacheEntry {
                            name: name.to_owned(),
                            count: s.count,
                            max_count: s.max_count,
                            size: format!("{}", s.size),
                            max_size: format!("{}", s.max_size),
                        }
                    }
                    Some(korangar_debug::overlay::CacheInfo {
                        caches: vec![
                            fmt_cache("Texture", self.texture_loader.cache_statistics()),
                            fmt_cache("Sprite", self.sprite_loader.cache_statistics()),
                            fmt_cache("Font", self.font_loader.cache_statistics()),
                            fmt_cache("Sound", self.audio_engine.cache_statistics()),
                            fmt_cache("Action", self.action_loader.cache_statistics()),
                            fmt_cache("Animation", self.animation_loader.cache_statistics()),
                            fmt_cache("Effect", self.effect_loader.cache_statistics()),
                        ],
                    })
                },
                || {
                    self.async_loader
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
                            korangar_debug::overlay::ProfilerFrameData { thread_name: "Main", frames, longest_frame }
                        },
                        {
                            let (frames, longest_frame) = get_frame_data(threads::Enum::Loader);
                            korangar_debug::overlay::ProfilerFrameData { thread_name: "Loader", frames, longest_frame }
                        },
                    ]
                },
            );

            // Feed sim thread performance metrics to the overlay.
            overlay.set_sim_performance(korangar_debug::overlay::SimPerformanceData {
                tick_duration_us: sim_performance.tick_duration_us,
                target_tick_duration_us: sim_performance.target_tick_duration_us,
                entity_count: sim_performance.entity_count,
                commands_processed: sim_performance.commands_processed,
                network_events_processed: sim_performance.network_events_processed,
                packets_sent: sim_performance.packets_sent,
                packets_received: sim_performance.packets_received,
                bytes_sent: sim_performance.bytes_sent,
                bytes_received: sim_performance.bytes_received,
            });

            // Update hotbar debug data from raw hotkey state (all tabs).
            {
                use korangar_debug::overlay::{HotbarSlotEntry, HotbarTabData};
                use korangar_simulation::HotkeyState;

                let mut tab_ids: Vec<u16> = self.raw_hotkeys.iter().map(|(_, t, _)| *t).collect();
                tab_ids.sort();
                tab_ids.dedup();

                for tab_id in tab_ids {
                    let slots: Vec<HotbarSlotEntry> = self
                        .raw_hotkeys
                        .iter()
                        .filter(|(_, t, _)| *t == tab_id)
                        .map(|(slot, _, state)| match state {
                            HotkeyState::Bound(hk) => HotbarSlotEntry {
                                index: *slot,
                                is_bound: true,
                                hotkey_type: if hk.hotkey_type == korangar_simulation::HotkeyType::Skill {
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
                        rotate: self.hotkey_rotates.get(&tab_id).copied().unwrap_or(0),
                        slots,
                    });
                }
            }

            // Update skills debug data.
            {
                let skills = self.client_state.follow(client_state().skill_tree().skills());
                let entries: Vec<korangar_debug::overlay::SkillDebugEntry> = skills
                    .iter()
                    .map(|s| korangar_debug::overlay::SkillDebugEntry {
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

            // Update inventory debug data.
            {
                let items = self.client_state.follow(client_state().inventory().items());
                let entries: Vec<korangar_debug::overlay::InventoryDebugEntry> = items
                    .iter()
                    .map(|item| {
                        use korangar_simulation::InventoryItemDetails;

                        let (amount, equipped, equip_slot, refinement, is_equippable) = match &item.details {
                            InventoryItemDetails::Regular {
                                amount,
                                equipped_position,
                                ..
                            } => (*amount, format!("{equipped_position:?}"), String::new(), 0, false),
                            InventoryItemDetails::Equippable {
                                equipped_position,
                                equip_position,
                                refinement_level,
                                ..
                            } => (1, format!("{equipped_position:?}"), format!("{equip_position:?}"), *refinement_level, true),
                        };

                        korangar_debug::overlay::InventoryDebugEntry {
                            index: item.index.0,
                            item_id: item.item_id.0,
                            name: item.metadata.name.clone(),
                            item_type: item.item_type,
                            amount,
                            identified: item.is_identified(),
                            equipped,
                            equip_slot,
                            refinement,
                            slots: item.slot,
                            is_equippable,
                        }
                    })
                    .collect();
                overlay.set_inventory(entries);
            }

            // Collect player stats for overlay.
            if let Some(player) = self.client_state.try_follow(this_player()) {
                let common = player.get_common();
                let mut stats_data = korangar_debug::overlay::PlayerStatsData {
                    name: self.client_state.follow(client_state().player_name()).clone(),
                    job_id: common.job_id.0 as u32,
                    base_level: player.base_level as u32,
                    job_level: player.job_level as u32,
                    hair_id: player.hair_id as u32,
                    map_name: self.current_map_name.clone(),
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
                for (name, val) in &self.cached_combat_stats {
                    stats_data.combat_stats.push((name.clone(), val.clone()));
                }
                // Collect equipped items from inventory.
                let items = self.client_state.follow(client_state().inventory().items());
                for item in items.iter() {
                    let (equipped_position, refinement) = match &item.details {
                        korangar_simulation::InventoryItemDetails::Equippable {
                            equipped_position, refinement_level, ..
                        } if !equipped_position.is_empty() => (*equipped_position, *refinement_level),
                        _ => continue,
                    };
                    let slot_name = format!("{equipped_position:?}");
                    let name = item.metadata.name.clone();
                    stats_data.equipped_items.push(korangar_debug::overlay::EquippedItemEntry {
                        slot: slot_name,
                        name,
                        item_id: item.item_id.0,
                        refinement,
                        cards: item.slot,
                    });
                }
                overlay.set_player_stats(stats_data);
            }

            // Collect status effects from shared game state.
            {
                let shared_effects = self.sim_thread.lock_game_state().status_effects.read().clone();
                let now = std::time::Instant::now();
                let effects: Vec<korangar_debug::overlay::StatusEffectEntry> = shared_effects
                    .iter()
                    .map(|e| {
                        let info = self.library.try_get::<crate::world::StateIconInfo>(e.index);
                        korangar_debug::overlay::StatusEffectEntry {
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

            // Collect loaded files for file browser.
            if overlay.is_visible() {
                let files = self.game_file_loader.accessed_files_snapshot();
                overlay.set_file_tree(files);
            }

            // Build player action info from entity + sim state.
            let sim_states = &sim_entity_states;
            let player_action_info = self.client_state.try_follow(this_entity()).map(|entity| {
                let common = entity.get_common();
                let anim = common.animation_state();
                let entity_id = common.entity_id;

                let sim_state = sim_states.iter().find(|s| s.entity_id == entity_id);

                crate::interface::debug_overlay::PlayerActionInfo {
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
            let entity_infos: Vec<crate::interface::debug_overlay::EntityInfo> = self
                .client_state
                .follow(client_state())
                .entities
                .iter()
                .map(|entity| {
                    let common = entity.get_common();
                    let sim_state = sim_states.iter().find(|s| s.entity_id == common.entity_id);
                    crate::interface::debug_overlay::EntityInfo {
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

            // SAFETY: Debug-only mutable access to the map for the overlay editor.
            // The Arc may have other references (cache), but no one else mutates during rendering.
            let mut map_mut = self.map.as_mut().map(|arc| unsafe {
                &mut *(Arc::as_ptr(arc) as *mut Map)
            });
            let current_map_name = &self.current_map_name;

            let mut warp_request = None;

            let command_buffer = overlay.render(
                self.graphics_engine.device(),
                &self.queue,
                window,
                &frame_view,
                [window_size.x as u32, window_size.y as u32],
                current_fps,
                &renderer_info,
                map_info.as_ref(),
                latest_frame_time_ms,
                current_frame_measurement,
                |ui| {
                    // Render options checkboxes.
                    let mut render_options = *self.client_state.follow(client_state().render_options());
                    crate::interface::debug_overlay::render_options_section(ui, &mut render_options);
                    *self.client_state.follow_mut(client_state().render_options()) = render_options;

                    // Player actions panel.
                    if let Some(info) = &player_action_info {
                        crate::interface::debug_overlay::render_player_actions_panel(
                            ui,
                            info,
                            &mut self.action_history,
                        );
                    }

                    // Read camera commands set by the render options buttons.
                    let cmd: Option<String> = ui.ctx().data_mut(|d| d.remove_temp(korangar_debug::overlay::egui::Id::new("camera_cmd")));
                    if let Some(cmd) = cmd {
                        match cmd.as_str() {
                            "reset_to_player" => {
                                self.debug_camera.set_from_camera(
                                    self.player_camera.camera_position(),
                                    self.player_camera.view_direction(),
                                );
                            }
                            "center_on_map" => {
                                if let Some(map) = self.map.as_ref() {
                                    let (w, h) = map.map_dimensions();
                                    self.debug_camera.center_on_map(w as f32, h as f32);
                                }
                            }
                            _ => {}
                        }
                    }
                },
                |ctx, show_map_details| {
                    if let Some(map) = &mut map_mut {
                        warp_request = crate::interface::debug_overlay::render_map_details_window(
                            ctx,
                            show_map_details,
                            map,
                            current_map_name,
                            &entity_infos,
                        );
                    }
                },
            );

            // Handle warp request from map details window.
            if let Some((map_name, position)) = warp_request {
                self.sim_thread.send_game(korangar_simulation::GameCommand::WarpToMap { map_name, position });
            }

            // Process audio commands from the debug overlay.
            for cmd in overlay.audio_commands.drain(..) {
                use korangar_debug::overlay::AudioCommand;
                match cmd {
                    AudioCommand::SetMute(muted) => self.audio_engine.mute(muted),
                    AudioCommand::SetBgmVolume(v) => self.audio_engine.set_background_music_volume(v),
                    AudioCommand::SetSfxVolume(v) => self.audio_engine.set_sound_effect_volume(v),
                    AudioCommand::SetSpatialVolume(v) => self.audio_engine.set_spatial_sound_effect_volume(v),
                    AudioCommand::SetMainVolume(v) => self.audio_engine.set_main_volume(v),
                }
            }

            // Process keybinding commands from the debug overlay.
            let keybinding_cmds: Vec<_> = overlay.keybinding_commands.drain(..).collect();
            for cmd in keybinding_cmds {
                use korangar_debug::overlay::KeybindingCommand;
                match cmd {
                    KeybindingCommand::UpdateKey {
                        index,
                        new_key,
                        alt,
                        ctrl,
                        shift,
                    } => {
                        if self.keybinding_settings.update_key(index, &new_key, alt, ctrl, shift) {
                            self.keybinding_lookup = self.keybinding_settings.build_lookup();
                            overlay.set_keybindings(Self::build_keybinding_display_entries(&self.keybinding_settings));
                        }
                    }
                    KeybindingCommand::ClearKey { index } => {
                        self.keybinding_settings.clear_key(index);
                        self.keybinding_lookup = self.keybinding_settings.build_lookup();
                        overlay.set_keybindings(Self::build_keybinding_display_entries(&self.keybinding_settings));
                    }
                    KeybindingCommand::ResetKey { index } => {
                        self.keybinding_settings.reset_key(index);
                        self.keybinding_lookup = self.keybinding_settings.build_lookup();
                        overlay.set_keybindings(Self::build_keybinding_display_entries(&self.keybinding_settings));
                    }
                    KeybindingCommand::ResetToDefaults => {
                        *self.keybinding_settings = korangar_input::KeybindingSettings::default();
                        self.keybinding_lookup = self.keybinding_settings.build_lookup();
                        overlay.set_keybindings(Self::build_keybinding_display_entries(&self.keybinding_settings));
                    }
                    KeybindingCommand::Save => {
                        self.keybinding_settings.save();
                    }
                }
            }

            // Process hotbar commands from the debug overlay.
            for cmd in overlay.hotbar_commands.drain(..) {
                use korangar_debug::overlay::HotbarCommand;
                match cmd {
                    HotbarCommand::SetSlot {
                        tab,
                        slot,
                        is_skill,
                        id,
                        level_or_count,
                    } => {
                        let hotkey_type = if is_skill {
                            korangar_simulation::HotkeyType::Skill
                        } else {
                            korangar_simulation::HotkeyType::Item
                        };
                        let hotkey_data = korangar_simulation::HotkeyData {
                            hotkey_type,
                            item_or_skill_id: id,
                            quantity_or_skill_level: level_or_count,
                        };
                        self.sim_thread.send_game(korangar_simulation::GameCommand::SetHotkeyData {
                            tab: korangar_simulation::HotbarTab(tab),
                            slot: korangar_simulation::HotbarSlot(slot),
                            hotkey_data: hotkey_data.clone(),
                        });

                        // Optimistic update: apply locally since the server
                        // doesn't echo back hotbar changes.
                        if let Some(entry) = self.raw_hotkeys.iter_mut().find(|(s, t, _)| *s == slot && *t == tab) {
                            entry.2 = korangar_simulation::HotkeyState::Bound(hotkey_data);
                        }
                    }
                    HotbarCommand::UseSlot { slot, .. } => {
                        self.input_event_buffer.push(crate::input::InputEvent::Game(
                            crate::input::GameEvent::ActivateHotbarSlot {
                                slot: korangar_simulation::HotbarSlot(slot),
                            },
                        ));
                    }
                    HotbarCommand::ClearSlot { tab, slot } => {
                        self.sim_thread.send_game(korangar_simulation::GameCommand::SetHotkeyData {
                            tab: korangar_simulation::HotbarTab(tab),
                            slot: korangar_simulation::HotbarSlot(slot),
                            hotkey_data: korangar_simulation::HotkeyData {
                                hotkey_type: korangar_simulation::HotkeyType::Item,
                                item_or_skill_id: 0,
                                quantity_or_skill_level: 0,
                            },
                        });

                        // Optimistic update.
                        if let Some(entry) = self.raw_hotkeys.iter_mut().find(|(s, t, _)| *s == slot && *t == tab) {
                            entry.2 = korangar_simulation::HotkeyState::Unbound;
                        }
                    }
                    HotbarCommand::SetRowShift { tab, rotate } => {
                        self.sim_thread.send_game(korangar_simulation::GameCommand::SetHotkeyRowShift {
                            tab: korangar_simulation::HotbarTab(tab),
                            rotate,
                        });

                        // Optimistic update.
                        self.hotkey_rotates.insert(tab, rotate);
                    }
                }
            }

            // Process packet crafter commands from the debug overlay.
            for cmd in overlay.crafter_commands.drain(..) {
                use korangar_debug::overlay::PacketCrafterCommand;
                match cmd {
                    PacketCrafterCommand::SendRawToMapServer { bytes } => {
                        self.sim_thread.send_game(korangar_simulation::GameCommand::SendRawToMapServer(bytes));
                    }
                }
            }

            // Process admin commands (sent as chat messages to the server).
            let player_name = self.client_state.follow(client_state().player_name()).clone();
            for cmd in overlay.admin_commands.drain(..) {
                self.sim_thread.send_game(korangar_simulation::GameCommand::SendMessage {
                    player_name: player_name.clone(),
                    text: cmd,
                });
            }

            Some(command_buffer)
        } else {
            None
        };

        // Main map update and render loop
        if let Some(map) = self.map.as_ref() {
            #[cfg(feature = "debug")]
            let update_main_camera_measurement = Profiler::start_measurement("update main camera");

            let window_size = self.graphics_engine.get_window_size();
            let screen_size: ScreenSize = window_size.into();

            if self.client_state.try_follow(this_entity()).is_some() {
                self.player_camera.update(delta_time);
                self.player_camera.generate_view_projection(window_size);
            } else {
                self.start_camera.update(delta_time);
                self.start_camera.generate_view_projection(window_size);
            }

            #[cfg(feature = "debug")]
            let render_options = *self.client_state.follow(client_state().render_options());

            #[cfg(feature = "debug")]
            self.interface_renderer.update_render_options(&render_options);

            #[cfg(feature = "debug")]
            if render_options.use_debug_camera {
                if !self.was_debug_camera_active {
                    let currently_playing = self.client_state.try_follow(this_player()).is_some();
                    let source_camera: &(dyn Camera + Send + Sync) = if currently_playing {
                        &self.player_camera
                    } else {
                        &self.start_camera
                    };
                    self.debug_camera
                        .set_from_camera(source_camera.camera_position(), source_camera.view_direction());
                }
                self.debug_camera.generate_view_projection(window_size);
            }
            #[cfg(feature = "debug")]
            {
                self.was_debug_camera_active = render_options.use_debug_camera;
            }

            #[cfg(feature = "debug")]
            update_main_camera_measurement.stop();

            #[cfg(feature = "debug")]
            let update_videos_measurement = Profiler::start_measurement("update videos");

            map.advance_videos(&self.queue, delta_time);

            #[cfg(feature = "debug")]
            update_videos_measurement.stop();

            if currently_playing {
                // Camera reads entity position. The sim thread has already
                // updated it (or it stays at last known position during loads).
                if let Some(player_entity) = self.client_state.try_follow(this_entity()) {
                    self.player_camera
                        .set_smoothed_focus_point(player_entity.get_common().world_position);
                }
            }

            let current_camera: &(dyn Camera + Send + Sync) = match currently_playing {
                #[cfg(feature = "debug")]
                _ if render_options.use_debug_camera => &self.debug_camera,
                true => &self.player_camera,
                false => &self.start_camera,
            };

            let (view_matrix, projection_matrix) = current_camera.view_projection_matrices();
            let camera_position = current_camera.camera_position().to_homogeneous();

            #[cfg(feature = "debug")]
            let update_shadow_camera_measurement = Profiler::start_measurement("update directional shadow camera");

            let lighting_mode = *self.client_state.follow(client_state().graphics_settings().lighting_mode());
            let shadow_resolution = *self.client_state.follow(client_state().graphics_settings().shadow_resolution());
            let shadow_method = *self.client_state.follow(client_state().graphics_settings().shadow_method());
            let shadow_detail = *self.client_state.follow(client_state().graphics_settings().shadow_detail());
            let sdsm_enabled = *self.client_state.follow(client_state().graphics_settings().sdsm());

            let use_sdsm = sdsm_enabled & !self.player_camera.is_rotating_or_zooming_fast();

            let ambient_light_color = map.ambient_light_color();

            let (directional_light_direction, directional_light_color) = map.directional_light();

            match use_sdsm {
                true => {
                    self.directional_shadow_camera.update_camera_sdsm(
                        directional_light_direction,
                        &view_matrix,
                        &projection_matrix,
                        shadow_resolution.directional_shadow_resolution(),
                        self.directional_shadow_partitions.lock().unwrap().deref(),
                    );
                }
                false => {
                    self.directional_shadow_camera.update_camera_pssm(
                        directional_light_direction,
                        &view_matrix,
                        &projection_matrix,
                        shadow_resolution.directional_shadow_resolution(),
                    );
                }
            }

            let directional_light_view_projection_matrix = self.directional_shadow_camera.view_projection_matrix();

            #[cfg(feature = "debug")]
            update_shadow_camera_measurement.stop();

            #[cfg(feature = "debug")]
            let frame_measurement = Profiler::start_measurement("update audio engine");

            // We set the listener roughly at ear height.
            const EAR_HEIGHT: Vector3<f32> = Vector3::new(0.0, 5.0, 0.0);
            let listener = current_camera.focus_point() + EAR_HEIGHT;

            self.audio_engine
                .set_spatial_listener(listener, current_camera.view_direction(), current_camera.look_up_vector());
            self.audio_engine.update();

            #[cfg(feature = "debug")]
            frame_measurement.stop();

            #[cfg(feature = "debug")]
            let prepare_frame_measurement = Profiler::start_measurement("prepare frame");

            self.particle_holder.update(delta_time as f32);
            self.effect_holder
                .update(&self.client_state.follow(client_state()).entities, delta_time as f32);

            self.mouse_cursor.update(client_tick);

            let walk_indicator_color = *self.client_state.follow(client_state().world_theme().indicator().walking());

            #[cfg(feature = "debug")]
            let hovered_marker_identifier = match input_report.mouse_target {
                PickerTarget::Marker(marker_identifier) => Some(marker_identifier),
                _ => None,
            };

            #[cfg(feature = "debug")]
            let point_light_manager_measurement = Profiler::start_measurement("point light manager");

            let point_light_set = {
                self.point_light_manager.prepare();

                self.effect_holder
                    .register_point_lights(&mut self.point_light_manager, current_camera);

                map.register_point_lights(&mut self.point_light_manager, &mut self.point_light_set_buffer, current_camera);

                match lighting_mode {
                    LightingMode::Classic => self.point_light_manager.create_point_light_set(0),
                    LightingMode::Enhanced => self.point_light_manager.create_point_light_set(NUMBER_OF_POINT_LIGHTS_WITH_SHADOWS),
                }
            };

            #[cfg(feature = "debug")]
            point_light_manager_measurement.stop();

            #[cfg(feature = "debug")]
            prepare_frame_measurement.stop();

            #[cfg(feature = "debug")]
            let collect_instructions_measurement = Profiler::start_measurement("collect instructions");

            let picker_position = ScreenPosition {
                left: input_report.mouse_position.left.clamp(0.0, window_size.x as f32),
                top: input_report.mouse_position.top.clamp(0.0, window_size.y as f32),
            };
            let mut indicator_instruction = None;
            let mut water_instruction = None;

            // Marker
            {
                #[cfg(feature = "debug")]
                map.render_markers(
                    &mut self.debug_marker_renderer,
                    current_camera,
                    &render_options,
                    &self.client_state.follow(client_state()).entities,
                    &point_light_set,
                    hovered_marker_identifier,
                );

                #[cfg(feature = "debug")]
                map.render_markers(
                    &mut self.middle_interface_renderer,
                    current_camera,
                    &render_options,
                    &self.client_state.follow(client_state()).entities,
                    &point_light_set,
                    hovered_marker_identifier,
                );
            }

            // Directional Shadows
            {
                for partition_index in 0..PARTITION_COUNT {
                    let partition_camera = self.directional_shadow_camera.get_partition_camera(partition_index);

                    let object_set = map.cull_objects_with_frustum(
                        &partition_camera,
                        &mut self.directional_shadow_object_set_buffer,
                        #[cfg(feature = "debug")]
                        render_options.frustum_culling,
                    );

                    let offset = self.directional_shadow_model_instructions.len();
                    let model_batches = &mut self.directional_shadow_model_batches[partition_index];
                    let entity_instructions = &mut self.directional_shadow_entity_instructions[partition_index];

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_objects))]
                    map.render_objects(
                        &mut self.directional_shadow_model_instructions,
                        &object_set,
                        animation_timer_ms,
                        &partition_camera,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map))]
                    map.render_ground(&mut self.directional_shadow_model_instructions);

                    let count = self.directional_shadow_model_instructions.len() - offset;

                    model_batches.push(ModelBatch {
                        offset,
                        count,
                        texture_set: map.get_texture_set().clone(),
                        vertex_buffer: map.get_model_vertex_buffer().clone(),
                        index_buffer: map.get_model_index_buffer().clone(),
                    });

                    #[cfg(feature = "debug")]
                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map_tiles))]
                    map.render_overlay_tiles(
                        &mut self.directional_shadow_model_instructions,
                        model_batches,
                        &self.tile_texture_set,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_ground_items))]
                    map.render_ground_items(
                        entity_instructions,
                        &self.client_state.follow(client_state()).ground_items,
                        &partition_camera,
                        client_tick,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                    map.render_entities(
                        entity_instructions,
                        &self.client_state.follow(client_state()).entities,
                        &partition_camera,
                        client_tick,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                    map.render_dead_entities(
                        entity_instructions,
                        &self.client_state.follow(client_state()).dead_entities,
                        &partition_camera,
                        client_tick,
                    );
                }
            }

            // Point Lights and Shadows
            {
                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.enable_point_lights))]
                point_light_set.render_point_lights(&mut self.point_light_instructions);

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.enable_point_lights))]
                point_light_set.render_point_lights_with_shadows(
                    map,
                    &mut self.point_shadow_camera,
                    &mut self.point_shadow_object_set_buffer,
                    &mut self.point_shadow_model_instructions,
                    &mut self.point_light_with_shadow_instructions,
                    animation_timer_ms,
                    #[cfg(feature = "debug")]
                    &render_options,
                );
            }

            // Geometry
            {
                let object_set = map.cull_objects_with_frustum(
                    current_camera,
                    &mut self.deferred_object_set_buffer,
                    #[cfg(feature = "debug")]
                    render_options.frustum_culling,
                );

                let offset = self.model_instructions.len();

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_objects))]
                map.render_objects(&mut self.model_instructions, &object_set, animation_timer_ms, current_camera);

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map))]
                map.render_ground(&mut self.model_instructions);

                let count = self.model_instructions.len() - offset;

                self.model_batches.push(ModelBatch {
                    offset,
                    count,
                    texture_set: map.get_texture_set().clone(),
                    vertex_buffer: map.get_model_vertex_buffer().clone(),
                    index_buffer: map.get_model_index_buffer().clone(),
                });

                #[cfg(feature = "debug")]
                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map_tiles))]
                map.render_overlay_tiles(&mut self.model_instructions, &mut self.model_batches, &self.tile_texture_set);

                // Entity pathing mesh rendering removed — sim thread owns movement.

                let entity_camera = match true {
                    #[cfg(feature = "debug")]
                    _ if *self.client_state.follow(client_state().render_options().show_entities_paper()) => &self.player_camera,
                    _ => current_camera,
                };

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_ground_items))]
                map.render_ground_items(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state()).ground_items,
                    entity_camera,
                    client_tick,
                );

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                map.render_entities(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state()).entities,
                    entity_camera,
                    client_tick,
                );

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                map.render_dead_entities(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state()).dead_entities,
                    entity_camera,
                    client_tick,
                );

                #[cfg(feature = "debug")]
                if render_options.show_entities_debug {
                    map.render_entities_debug(
                        &mut self.rectangle_instructions,
                        &self.client_state.follow(client_state()).entities,
                        entity_camera,
                    );

                    map.render_entities_debug(
                        &mut self.rectangle_instructions,
                        &self.client_state.follow(client_state()).dead_entities,
                        entity_camera,
                    );
                }

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_water))]
                map.render_water(&mut water_instruction, animation_timer_ms);

                #[cfg(feature = "debug")]
                if render_options.show_bounding_boxes {
                    let culling_camera: &dyn Camera = match currently_playing {
                        true => &self.player_camera,
                        false => &self.start_camera,
                    };

                    let object_set = map.cull_objects_with_frustum(
                        culling_camera,
                        &mut self.bounding_box_object_set_buffer,
                        #[cfg(feature = "debug")]
                        render_options.frustum_culling,
                    );

                    map.render_bounding(&mut self.aabb_instructions, render_options.frustum_culling, &object_set);
                }
            }

            //  Sprites and Interface
            {
                #[cfg(feature = "debug")]
                if let Some(marker_identifier) = hovered_marker_identifier {
                    map.render_marker_overlay(
                        &mut self.aabb_instructions,
                        &mut self.circle_instructions,
                        current_camera,
                        marker_identifier,
                        &point_light_set,
                        animation_timer_ms,
                    );
                }

                self.particle_holder.render(
                    &self.bottom_interface_renderer,
                    current_camera,
                    screen_size,
                    scaling,
                    &self.client_state.follow(client_state()).entities,
                );

                self.effect_holder.render(&mut self.effect_renderer, current_camera);

                if let Some(player) = self.client_state.try_follow(this_entity()) {
                    #[cfg(feature = "debug")]
                    profile_block!("render player status");

                    player.render_status(
                        &self.middle_interface_renderer,
                        current_camera,
                        self.client_state.follow(client_state().world_theme()),
                        screen_size,
                    );
                }

                let mouse_mode = self.interface.get_mouse_mode();
                let is_mouse_mode_default = mouse_mode.is_default();
                let last_walking_destination = mouse_mode.walk_destination();

                let mut interface_frame = {
                    #[cfg(feature = "debug")]
                    profile_block!("user interface");

                    let is_rotating_camera = mouse_mode.is_rotating_camera();
                    let is_grabbing = mouse_mode.is_grabbing();
                    let is_chat_open = self.interface.is_window_with_class_open(WindowClass::Chat);

                    let mut interface_frame =
                        self.interface
                            .lay_out_windows(&self.client_state, scaling.get_factor(), input_report.mouse_position);

                    // We can only decide what to do with the user input once we know if the mouse
                    // is hovering a window, so we buffer any actions for the next frame.

                    let is_interface_hovered = interface_frame.is_interface_hovered();

                    let is_skill_targeting = self
                        .client_state
                        .follow(client_state())
                        .buffered_action
                        .is_some_and(|ba| ba.is_skill_targeting());

                    // Convert PickerTarget → ClickTarget with entity info.
                    let click_target = picker_to_click_target(
                        &input_report.mouse_target,
                        &self.client_state.follow(client_state()).ground_items,
                        &self.client_state.follow(client_state()).entities,
                    );

                    // Convert MouseClick → korangar_input::MouseClick for the click context.
                    let mouse_click = input_report.mouse_click.map(|button| match button {
                        MouseButton::Left => korangar_input::MouseClick::Left,
                        MouseButton::Right => korangar_input::MouseClick::Right,
                        MouseButton::DoubleLeft => korangar_input::MouseClick::DoubleLeft,
                        MouseButton::DoubleRight => korangar_input::MouseClick::DoubleRight,
                    });

                    // Build context and resolve all click/cursor/scroll decisions.
                    let click_ctx = korangar_input::ClickContext {
                        mouse_click,
                        mouse_target: click_target,
                        is_interface_hovered,
                        is_skill_targeting,
                        is_rotating_camera,
                        is_grabbing,
                        left_mouse_button_down: input_report.left_mouse_button_down,
                        mouse_button_released: input_report.mouse_button_released,
                        scroll: input_report.scroll,
                        last_walking_destination: last_walking_destination.map(|d| (d.x, d.y)),
                        currently_playing,
                        #[cfg(feature = "debug")]
                        use_debug_camera: render_options.use_debug_camera,
                    };

                    let click_actions = korangar_input::click::resolve_frame_input(&click_ctx);

                    // Apply each decision.
                    for action in click_actions {
                        match action {
                            korangar_input::ClickAction::SetCursor(cursor) => {
                                let cursor_state = match cursor {
                                    korangar_input::CursorState::Default => MouseCursorState::Default,
                                    korangar_input::CursorState::RotateCamera => MouseCursorState::RotateCamera,
                                    korangar_input::CursorState::GrabResource => MouseCursorState::GrabResource,
                                    korangar_input::CursorState::TargetSkill => MouseCursorState::TargetSkill,
                                    korangar_input::CursorState::HoverItem => MouseCursorState::HoverItem,
                                    korangar_input::CursorState::Dialog => MouseCursorState::Dialog,
                                    korangar_input::CursorState::Warp => MouseCursorState::Warp,
                                    korangar_input::CursorState::Attack => MouseCursorState::Attack,
                                };
                                self.mouse_cursor.set_state(cursor_state, client_tick);
                            }
                            korangar_input::ClickAction::ResolveSkillTarget(_target) => {
                                self.input_event_buffer.push(InputEvent::Game(GameEvent::ResolveSkillTarget {
                                    mouse_target: input_report.mouse_target,
                                }));
                            }
                            korangar_input::ClickAction::CancelSkillTarget => {
                                self.input_event_buffer.push(InputEvent::Game(GameEvent::CancelSkillTarget));
                            }
                            korangar_input::ClickAction::InterfaceClick(click) => {
                                let button = match click {
                                    korangar_input::MouseClick::Left => MouseButton::Left,
                                    korangar_input::MouseClick::Right => MouseButton::Right,
                                    korangar_input::MouseClick::DoubleLeft => MouseButton::DoubleLeft,
                                    korangar_input::MouseClick::DoubleRight => MouseButton::DoubleRight,
                                };
                                interface_frame.click(&self.client_state, button);
                            }
                            korangar_input::ClickAction::InterfaceUnfocus => {
                                interface_frame.unfocus();
                            }
                            korangar_input::ClickAction::InterfaceDrop => {
                                interface_frame.drop(&self.client_state);
                            }
                            korangar_input::ClickAction::InterfaceScroll(delta) => {
                                interface_frame.scroll(&self.client_state, delta);
                            }
                            korangar_input::ClickAction::PickUpItem { entity_id } => {
                                self.input_event_buffer
                                    .push(InputEvent::Game(GameEvent::PickUpItem {
                                        entity_id: korangar_simulation::EntityId(entity_id),
                                    }));
                            }
                            korangar_input::ClickAction::InteractEntity { entity_id } => {
                                self.input_event_buffer
                                    .push(InputEvent::Game(GameEvent::PlayerInteract {
                                        entity_id: korangar_simulation::EntityId(entity_id),
                                    }));
                            }
                            korangar_input::ClickAction::PlayerMove { x, y } => {
                                self.input_event_buffer
                                    .push(InputEvent::Game(GameEvent::PlayerMove { destination: TilePosition { x, y } }));
                            }
                            korangar_input::ClickAction::SetWalkMode { x, y } => {
                                interface_frame.set_mouse_mode(MouseInputMode::Walk {
                                    destination: TilePosition { x, y },
                                });
                            }
                            korangar_input::ClickAction::SetRotateCameraMode => {
                                interface_frame.set_mouse_mode(MouseInputMode::RotateCamera);
                            }
                            korangar_input::ClickAction::ResetCameraRotation => {
                                self.input_event_buffer.push(InputEvent::Camera(CameraEvent::ResetRotation));
                            }
                            korangar_input::ClickAction::CameraZoom(delta) => {
                                self.input_event_buffer
                                    .push(InputEvent::Camera(CameraEvent::Zoom { zoom_factor: delta }));
                            }
                        }
                    }

                    // Debug markers are handled separately — they carry complex
                    // identifiers that don't belong in the platform-agnostic input crate.
                    #[cfg(feature = "debug")]
                    if let Some(mouse_button) = input_report.mouse_click
                        && mouse_button == MouseButton::Left
                        && !is_interface_hovered
                        && !is_skill_targeting
                    {
                        if let PickerTarget::Marker(marker_identifier) = input_report.mouse_target {
                            self.input_event_buffer
                                .push(InputEvent::Ui(UiEvent::OpenMarkerDetails { marker_identifier }));
                        }
                    }

                    // Focus the chat if the interface is not focused, no other element is capturing
                    // the keyboard input, enter was pressed, and the chat
                    // window is open.
                    if (!interface_has_focus || !interface_frame.input_characters(&self.client_state, &input_report.characters))
                        && input_report.characters.contains(&'\x0d')
                        && is_chat_open
                    {
                        interface_frame.focus_element(ChatTextBox);
                    }

                    interface_frame
                };

                let buffered_target = sim_buffered_target;

                if let Some(target_id) = buffered_target
                    && let Some(entity) = self
                        .client_state
                        .follow(client_state())
                        .entities
                        .iter()
                        .find(|entity| entity.get_entity_id() == target_id)
                {
                    entity.render_status(
                        &self.middle_interface_renderer,
                        current_camera,
                        self.client_state.follow(client_state().world_theme()),
                        screen_size,
                    );
                }

                match input_report.mouse_target {
                    PickerTarget::Tile { x, y } => {
                        // Only show if the mouse mode is default or walking.
                        if currently_playing
                            && !interface_frame.is_interface_hovered()
                            && (is_mouse_mode_default || last_walking_destination.is_some())
                        {
                            #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_indicators))]
                            map.render_walk_indicator(&mut indicator_instruction, walk_indicator_color, TilePosition { x, y });
                        }
                    }
                    PickerTarget::Entity(entity_id) => {
                        if !interface_frame.is_interface_hovered() && is_mouse_mode_default {
                            if let Some(entity) = self
                                .client_state
                                .follow(client_state())
                                .entities
                                .iter()
                                .find(|entity| entity.get_entity_id() == entity_id)
                            {
                                // Since the buffered attack entity will render its status anyway,
                                // we make sure not to render it here again if it's the same.
                                if buffered_target != Some(entity_id) {
                                    entity.render_status(
                                        &self.middle_interface_renderer,
                                        current_camera,
                                        self.client_state.follow(client_state().world_theme()),
                                        screen_size,
                                    );
                                }

                                if let Some(name) = &entity.get_details() {
                                    let name = name.split('#').next().unwrap();
                                    self.middle_interface_renderer
                                        .render_hover_text(name, scaling, input_report.mouse_position);
                                }
                            } else if let Some(item) = self
                                .client_state
                                .follow(client_state())
                                .ground_items
                                .iter()
                                .find(|item| item.get_entity_id() == entity_id)
                            {
                                let name = self.library.get::<ItemName>(ItemNameKey {
                                    item_id: item.item_id,
                                    is_identified: item.is_identified,
                                });

                                // TODO: Don't allocate every frame
                                let text = format!("{name}: {}ea", item.quantity);
                                self.middle_interface_renderer
                                    .render_hover_text(&text, scaling, input_report.mouse_position);
                            }
                        }
                    }
                    _ => {}
                }

                let in_game_theme_path = client_state().in_game_theme().tooltip();
                let menu_theme_path = client_state().menu_theme().tooltip();
                let tooltip_theme = match currently_playing {
                    true => self.client_state.follow(in_game_theme_path),
                    false => self.client_state.follow(menu_theme_path),
                };

                interface_frame.render(
                    &self.client_state,
                    &self.interface_renderer,
                    tooltip_theme,
                    input_report.mouse_position,
                );

                drop(interface_frame);

                if let Some(delta) = input_report.drag {
                    // TODO: The scaling should be removed here.
                    self.interface.handle_drag(delta, scaling.get_factor());
                }

                #[cfg(feature = "debug")]
                if render_options.show_frames_per_second {
                    let world_theme = self.client_state.follow(client_state().world_theme());

                    self.top_interface_renderer.render_text(
                        &self.game_timer.last_frames_per_second().to_string(),
                        world_theme.overlay.text_offset,
                        world_theme.overlay.foreground_color,
                        world_theme.overlay.font_size,
                        AlignHorizontal::Left,
                    );
                }

                if self.show_interface {
                    self.mouse_cursor.render(
                        &self.top_interface_renderer,
                        input_report.mouse_position,
                        self.interface.get_mouse_mode().grabbed(),
                        *self.client_state.follow(client_state().world_theme().cursor().color()),
                        self.client_state.follow(client_state().interface_settings().scaling()).get_factor(),
                    );
                }
            }

            #[cfg(feature = "debug")]
            collect_instructions_measurement.stop();

            #[cfg(feature = "debug")]
            let render_frame_measurement = Profiler::start_measurement("prepare next frame");

            let interface_instructions = self.interface_renderer.get_instructions();
            let bottom_layer_instructions = self.bottom_interface_renderer.get_instructions();
            let middle_layer_instructions = self.middle_interface_renderer.get_instructions();
            let top_layer_instructions = self.top_interface_renderer.get_instructions();

            let render_instruction = RenderInstruction {
                show_interface: self.show_interface,
                picker_position,
                uniforms: Uniforms {
                    view_matrix,
                    projection_matrix,
                    camera_position,
                    animation_timer_ms,
                    ambient_light_color,
                    enhanced_lighting: lighting_mode == LightingMode::Enhanced,
                    shadow_method,
                    shadow_detail,
                    use_sdsm,
                    sdsm_enabled,
                },
                indicator: indicator_instruction,
                interface: interface_instructions.as_slice(),
                bottom_layer_rectangles: bottom_layer_instructions.as_slice(),
                middle_layer_rectangles: middle_layer_instructions.as_slice(),
                top_layer_rectangles: top_layer_instructions.as_slice(),
                directional_light: DirectionalLightInstruction {
                    view_projection_matrix: directional_light_view_projection_matrix,
                    direction: directional_light_direction,
                    color: directional_light_color,
                },
                directional_light_partitions: &self.directional_shadow_camera.get_partition_instructions(),
                point_light: &self.point_light_instructions,
                point_light_with_shadows: &self.point_light_with_shadow_instructions,
                model_batches: &self.model_batches,
                models: &mut self.model_instructions,
                entities: &mut self.entity_instructions,
                directional_shadow_model_batches: &self.directional_shadow_model_batches,
                directional_shadow_models: &self.directional_shadow_model_instructions,
                directional_shadow_entities: &mut self.directional_shadow_entity_instructions,
                point_shadow_models: &self.point_shadow_model_instructions,
                point_shadow_entities: &self.point_shadow_entity_instructions,
                effects: self.effect_renderer.get_instructions(),
                water: water_instruction,
                map_picker_tile_vertex_buffer: Some(map.get_tile_picker_vertex_buffer()),
                map_picker_tile_index_buffer: Some(map.get_tile_picker_index_buffer()),
                font_map_texture: Some(self.font_loader.get_font_map()),
                #[cfg(feature = "debug")]
                render_options,
                #[cfg(feature = "debug")]
                aabb: &self.aabb_instructions,
                #[cfg(feature = "debug")]
                circles: &self.circle_instructions,
                #[cfg(feature = "debug")]
                rectangles: &self.rectangle_instructions,
                #[cfg(feature = "debug")]
                marker: self.debug_marker_renderer.get_instructions(),
            };

            self.graphics_engine.render_next_frame(
                frame,
                render_instruction,
                #[cfg(feature = "debug")]
                overlay_command_buffer,
            );

            #[cfg(feature = "debug")]
            render_frame_measurement.stop();
        } else {
            #[cfg(feature = "debug")]
            let render_frame_measurement = Profiler::start_measurement("prepare next frame");

            self.graphics_engine.render_next_frame(
                frame,
                RenderInstruction::default(),
                #[cfg(feature = "debug")]
                overlay_command_buffer,
            );

            #[cfg(feature = "debug")]
            render_frame_measurement.stop();
        }
    }

    /// Build keybinding display entries for the overlay from the current settings.
    #[cfg(feature = "debug")]
    pub(crate) fn build_keybinding_display_entries(
        settings: &crate::settings::PersistentKeybindingSettings,
    ) -> Vec<korangar_debug::overlay::KeybindingDisplayEntry> {
        settings
            .bindings
            .iter()
            .map(|b| korangar_debug::overlay::KeybindingDisplayEntry {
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
    #[cfg(feature = "debug")]
    pub(crate) fn build_packet_templates() -> Vec<korangar_debug::overlay::PacketTemplate> {
        use korangar_debug::overlay::{PacketFieldDef, PacketFieldType, PacketTemplate};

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

    /// Clear all render instruction buffers for the new frame.
    pub(crate) fn clear_render_buffers(&mut self) {
        self.interface_renderer.clear();
        self.bottom_interface_renderer.clear();
        self.middle_interface_renderer.clear();
        self.top_interface_renderer.clear();
        self.effect_renderer.clear();
        #[cfg(feature = "debug")]
        self.debug_marker_renderer.clear();

        #[cfg(feature = "debug")]
        self.aabb_instructions.clear();
        #[cfg(feature = "debug")]
        self.circle_instructions.clear();
        #[cfg(feature = "debug")]
        self.rectangle_instructions.clear();
        self.model_batches.clear();
        self.model_instructions.clear();
        self.entity_instructions.clear();
        self.directional_shadow_model_batches.iter_mut().for_each(|batch| batch.clear());
        self.directional_shadow_model_instructions.clear();
        self.directional_shadow_entity_instructions
            .iter_mut()
            .for_each(|instructions| instructions.clear());
        self.point_shadow_model_batches.clear();
        self.point_shadow_model_instructions.clear();
        self.point_shadow_entity_instructions.clear();
        self.point_light_with_shadow_instructions.clear();
        self.point_light_instructions.clear();
    }

    pub(crate) fn handle_camera_action(&mut self, event: CameraEvent, _delta_time: f64) {
        match event {
            CameraEvent::Zoom { zoom_factor } => self.player_camera.soft_zoom(zoom_factor),
            CameraEvent::Rotate { rotation } => self.player_camera.soft_rotate(rotation),
            CameraEvent::ResetRotation => self.player_camera.reset_rotation(),
            #[cfg(feature = "debug")]
            CameraEvent::LookAround { offset } => self.debug_camera.look_around(offset),
            #[cfg(feature = "debug")]
            CameraEvent::MoveForward => self.debug_camera.move_forward(_delta_time as f32),
            #[cfg(feature = "debug")]
            CameraEvent::MoveBackward => self.debug_camera.move_backward(_delta_time as f32),
            #[cfg(feature = "debug")]
            CameraEvent::MoveLeft => self.debug_camera.move_left(_delta_time as f32),
            #[cfg(feature = "debug")]
            CameraEvent::MoveRight => self.debug_camera.move_right(_delta_time as f32),
            #[cfg(feature = "debug")]
            CameraEvent::MoveUp => self.debug_camera.move_up(_delta_time as f32),
            #[cfg(feature = "debug")]
            CameraEvent::Accelerate => self.debug_camera.accelerate(),
            #[cfg(feature = "debug")]
            CameraEvent::Decelerate => self.debug_camera.decelerate(),
        }
    }
}

/// Convert a [`PickerTarget`] (GPU picker result) to a [`korangar_input::ClickTarget`]
/// by resolving entity types from game state.
fn picker_to_click_target(
    target: &PickerTarget,
    ground_items: &[GroundItem],
    entities: &[Entity],
) -> korangar_input::ClickTarget {
    match *target {
        PickerTarget::Nothing => korangar_input::ClickTarget::Nothing,
        PickerTarget::Tile { x, y } => korangar_input::ClickTarget::Tile { x, y },
        PickerTarget::Entity(entity_id) => {
            let is_ground_item = ground_items.iter().any(|item| item.get_entity_id() == entity_id);
            let kind = if is_ground_item {
                korangar_input::ClickEntityKind::GroundItem
            } else {
                entities
                    .iter()
                    .find(|e| e.get_entity_id() == entity_id)
                    .map(|e| match e.get_entity_type() {
                        EntityType::Npc => korangar_input::ClickEntityKind::Npc,
                        EntityType::Warp => korangar_input::ClickEntityKind::Warp,
                        EntityType::Monster => korangar_input::ClickEntityKind::Monster,
                        EntityType::Player => korangar_input::ClickEntityKind::Player,
                        _ => korangar_input::ClickEntityKind::Unknown,
                    })
                    .unwrap_or(korangar_input::ClickEntityKind::Unknown)
            };
            korangar_input::ClickTarget::Entity(korangar_input::ClickEntity {
                entity_id: entity_id.0,
                kind,
            })
        }
        #[cfg(feature = "debug")]
        PickerTarget::Marker(_) => korangar_input::ClickTarget::Nothing,
    }
}
