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
    pub(crate) shared_status_effects: Vec<korangar_simulation::shared_state::SharedStatusEffect>,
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
            shared_status_effects,
        } = ctx;

        #[cfg(feature = "debug")]
        let debug_overlay_measurement = Profiler::start_measurement("debug overlay");

        #[cfg(feature = "debug")]
        let overlay_command_buffer: Option<wgpu::CommandBuffer> = if let Some(bridge) = self.debug_overlay_bridge.as_mut()
            && bridge.is_visible()
            && let Some(window) = self.window.as_ref()
        {
            let window_size = self.graphics_engine.get_window_size();
            let frame_view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

            let ctx = crate::debug_overlay_bridge::DebugOverlayContext {
                device: self.graphics_engine.device(),
                queue: &self.queue,
                window,
                frame_view: &frame_view,
                window_size: [window_size.x as u32, window_size.y as u32],
                adapter_info: self.graphics_engine.get_adapter_info(),
                surface_format: self.graphics_engine.get_surface_format().unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb),
                client_state: &mut self.client_state,
                sim_entity_states: &sim_entity_states,
                sim_performance: &sim_performance,
                sim_buffered_target,
                current_map_name: &self.current_map_name,
                texture_loader: &self.texture_loader,
                sprite_loader: &self.sprite_loader,
                font_loader: &self.font_loader,
                audio_engine: &self.audio_engine,
                action_loader: &self.action_loader,
                animation_loader: &self.animation_loader,
                effect_loader: &self.effect_loader,
                async_loader: &self.async_loader,
                game_file_loader: &self.game_file_loader,
                library: &self.library,
                sim_thread: &self.sim_thread,
                player_camera: &self.player_camera,
                debug_camera: &mut self.debug_camera,
                map: self.map.as_ref(),
                raw_hotkeys: &mut self.raw_hotkeys,
                hotkey_rotates: &mut self.hotkey_rotates,
                cached_combat_stats: &self.cached_combat_stats,
                keybinding_settings: &mut self.keybinding_settings,
                keybinding_lookup: &mut self.keybinding_lookup,
                input_event_buffer: &mut self.input_event_buffer,
            };

            Some(bridge.update_and_render(ctx))
        } else {
            None
        };

        // Handle library reload request from debug overlay.
        #[cfg(feature = "debug")]
        if let Some(bridge) = self.debug_overlay_bridge.as_mut()
            && bridge.library_reload_requested
        {
            bridge.library_reload_requested = false;
            let language_paths = bridge.language_settings.enabled_overlay_paths();
            korangar_debug::logging::print_debug!(
                "[{}] Library reload: {} overlay paths: {:?}",
                "info".magenta(),
                language_paths.len(),
                language_paths
            );
            match crate::world::Library::new(&self.game_file_loader, &language_paths) {
                Ok(new_library) => {
                    // Log a sample item to verify overlay is applied.
                    use korangar_simulation::ItemId;
                    let sample = new_library.get::<crate::world::ItemInfo>(ItemId(501));
                    korangar_debug::logging::print_debug!(
                        "[{}] Library reloaded — sample item 501: {}",
                        "info".magenta(),
                        sample.identified_name
                    );
                    self.library = std::sync::Arc::new(new_library);

                    // Update the async loader so future metadata loads use the new library.
                    self.async_loader.set_library(self.library.clone());

                    // Re-resolve cached inventory item names from the new library.
                    self.client_state
                        .follow_mut(client_state())
                        .inventory
                        .refresh_names(&self.library);
                }
                Err(e) => {
                    korangar_debug::logging::print_debug!("[{}] Library reload failed: {}", "error".red(), e);
                }
            }
        }

        #[cfg(feature = "debug")]
        debug_overlay_measurement.stop();

        // Render the game UI (status effects + hotbar) only while in-game.
        let game_ui_command_buffer: Option<wgpu::CommandBuffer> = if currently_playing
            && let Some(game_ui) = self.game_ui.as_mut()
            && let Some(window) = self.window.as_ref()
        {
            let client = self.client_state.follow(client_state());
            let window_size = self.graphics_engine.get_window_size();
            let frame_view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

            // Build human-readable key labels for each hotbar slot.
            let hotbar_key_labels = build_hotbar_key_labels(&self.keybinding_settings);

            let (cmd_buf, ui_actions) = game_ui.render(
                self.graphics_engine.device(),
                &self.queue,
                window,
                &frame_view,
                [window_size.x as u32, window_size.y as u32],
                &shared_status_effects,
                &client.hotbar,
                &self.extended_hotbar_tab0,
                &self.extended_hotbar_tab1,
                &self.library,
                &hotbar_key_labels,
            );

            for action in ui_actions {
                match action {
                    crate::game_ui::GameUiAction::ActivateHotbarSlot { tab: _, slot } => {
                        self.sim_thread
                            .send_game(korangar_simulation::GameCommand::ActivateHotbarSlot {
                                slot: korangar_simulation::HotbarSlot(slot),
                            });
                    }
                    crate::game_ui::GameUiAction::ClearHotbarSlot { tab, slot } => {
                        self.sim_thread
                            .send_game(korangar_simulation::GameCommand::SetHotkeyData {
                                tab: korangar_simulation::HotbarTab(tab),
                                slot: korangar_simulation::HotbarSlot(slot),
                                hotkey_data: korangar_simulation::HotkeyData::UNBOUND,
                            });
                    }
                    crate::game_ui::GameUiAction::SetHotbarSlotLevel { tab, slot, level } => {
                        // Look up the slot content from the correct data source.
                        let content = match tab {
                            0 if (slot as usize) < 10 => client.hotbar.get_slot(korangar_simulation::HotbarSlot(slot)).as_ref(),
                            0 => self.extended_hotbar_tab0.get(slot as usize - 10).and_then(|c| c.as_ref()),
                            1 => self.extended_hotbar_tab1.get(slot as usize).and_then(|c| c.as_ref()),
                            _ => None,
                        };
                        if let Some(content) = content {
                            let mut hotkey_data = content.to_hotkey_data();
                            hotkey_data.quantity_or_skill_level = level;
                            self.sim_thread
                                .send_game(korangar_simulation::GameCommand::SetHotkeyData {
                                    tab: korangar_simulation::HotbarTab(tab),
                                    slot: korangar_simulation::HotbarSlot(slot),
                                    hotkey_data,
                                });
                        }
                    }
                    crate::game_ui::GameUiAction::ChangeHotbarKeybinding {
                        slot,
                        key_name,
                        alt,
                        ctrl,
                        shift,
                    } => {
                        // Find the keybinding index for this hotbar slot and update it.
                        if let Some(action) = hotbar_slot_to_binding_action(slot) {
                            if let Some(index) = self
                                .keybinding_settings
                                .bindings
                                .iter()
                                .position(|b| b.action == action)
                            {
                                self.keybinding_settings.update_key(index, &key_name, alt, ctrl, shift);
                                self.keybinding_lookup = self.keybinding_settings.build_lookup();
                            }
                        }
                    }
                }
            }

            Some(cmd_buf)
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
                profile_block!("markers");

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
                #[cfg(feature = "debug")]
                profile_block!("directional shadows");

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
                #[cfg(feature = "debug")]
                profile_block!("point light shadows");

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
                #[cfg(feature = "debug")]
                profile_block!("geometry");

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
                profile_block!("sprites and interface");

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
                game_ui_command_buffer,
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
                game_ui_command_buffer,
                #[cfg(feature = "debug")]
                overlay_command_buffer,
            );

            #[cfg(feature = "debug")]
            render_frame_measurement.stop();
        }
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

/// Build a Vec of human-readable key labels for hotbar slots 0..37.
/// Only the first 10 slots have keybinding actions; the rest are empty.
fn build_hotbar_key_labels(settings: &crate::settings::PersistentKeybindingSettings) -> Vec<String> {
    use korangar_input::BindingAction;

    let slot_actions: [BindingAction; 10] = [
        BindingAction::ActivateHotbarSlot0,
        BindingAction::ActivateHotbarSlot1,
        BindingAction::ActivateHotbarSlot2,
        BindingAction::ActivateHotbarSlot3,
        BindingAction::ActivateHotbarSlot4,
        BindingAction::ActivateHotbarSlot5,
        BindingAction::ActivateHotbarSlot6,
        BindingAction::ActivateHotbarSlot7,
        BindingAction::ActivateHotbarSlot8,
        BindingAction::ActivateHotbarSlot9,
    ];

    let mut labels = Vec::with_capacity(38);
    for i in 0..38 {
        if i < 10 {
            let action = slot_actions[i];
            let label = settings
                .bindings
                .iter()
                .find(|b| b.action == action)
                .map(|b| format_key_combo(&b.combo))
                .unwrap_or_default();
            labels.push(label);
        } else {
            labels.push(String::new());
        }
    }
    labels
}

/// Format a KeyCombo into a short human-readable label (e.g., "Ctrl+1").
fn format_key_combo(combo: &korangar_input::KeyCombo) -> String {
    let mut parts = String::new();
    if combo.ctrl {
        parts.push_str("C+");
    }
    if combo.alt {
        parts.push_str("A+");
    }
    if combo.shift {
        parts.push_str("S+");
    }
    parts.push_str(short_key_name(combo.key));
    parts
}

/// Short display name for a key code.
fn short_key_name(key: korangar_input::InputKeyCode) -> &'static str {
    use korangar_input::InputKeyCode::*;
    match key {
        Digit0 => "0",
        Digit1 => "1",
        Digit2 => "2",
        Digit3 => "3",
        Digit4 => "4",
        Digit5 => "5",
        Digit6 => "6",
        Digit7 => "7",
        Digit8 => "8",
        Digit9 => "9",
        KeyA => "A",
        KeyB => "B",
        KeyC => "C",
        KeyD => "D",
        KeyE => "E",
        KeyF => "F",
        KeyG => "G",
        KeyH => "H",
        KeyI => "I",
        KeyJ => "J",
        KeyK => "K",
        KeyL => "L",
        KeyM => "M",
        KeyN => "N",
        KeyO => "O",
        KeyP => "P",
        KeyQ => "Q",
        KeyR => "R",
        KeyS => "S",
        KeyT => "T",
        KeyU => "U",
        KeyV => "V",
        KeyW => "W",
        KeyX => "X",
        KeyY => "Y",
        KeyZ => "Z",
        Space => "Spc",
        Tab => "Tab",
        Enter => "Ent",
        Escape => "Esc",
        _ => key.name(),
    }
}

/// Map a hotbar slot index (0..9) to the corresponding BindingAction.
fn hotbar_slot_to_binding_action(slot: u16) -> Option<korangar_input::BindingAction> {
    use korangar_input::BindingAction;
    match slot {
        0 => Some(BindingAction::ActivateHotbarSlot0),
        1 => Some(BindingAction::ActivateHotbarSlot1),
        2 => Some(BindingAction::ActivateHotbarSlot2),
        3 => Some(BindingAction::ActivateHotbarSlot3),
        4 => Some(BindingAction::ActivateHotbarSlot4),
        5 => Some(BindingAction::ActivateHotbarSlot5),
        6 => Some(BindingAction::ActivateHotbarSlot6),
        7 => Some(BindingAction::ActivateHotbarSlot7),
        8 => Some(BindingAction::ActivateHotbarSlot8),
        9 => Some(BindingAction::ActivateHotbarSlot9),
        _ => None,
    }
}
