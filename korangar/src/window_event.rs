use super::*;

impl ApplicationHandler for Client {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // To be as portable as possible, winit recommends to initialize the window and
        // graphics backend after the first resume event is received.
        if self.window.is_none() {
            time_phase!("create window", {
                let reader = ImageReader::with_format(Cursor::new(ICON_DATA), ImageFormat::Png);
                let image_buffer = reader.decode().unwrap().to_rgba8();
                let image_data = image_buffer.as_bytes().to_vec();

                assert_eq!(image_buffer.width(), image_buffer.height(), "icon must be square");
                let icon = Icon::from_rgba(image_data, image_buffer.width(), image_buffer.height()).unwrap();

                let window_attributes = Window::default_attributes()
                    .with_inner_size(LogicalSize {
                        width: INITIAL_SCREEN_SIZE.width,
                        height: INITIAL_SCREEN_SIZE.height,
                    })
                    .with_title(CLIENT_NAME)
                    .with_window_icon(Some(icon))
                    .with_visible(false);
                let window = Arc::new(event_loop.create_window(window_attributes).unwrap());

                let backend_name = self.graphics_engine.get_backend_name();
                let git_hash = option_env!("KORANGAR_GIT_HASH").unwrap_or("unknown");
                window.set_title(&format!("{CLIENT_NAME} ({}) [{}]", str::to_uppercase(&backend_name), git_hash));
                window.set_cursor_visible(false);

                self.window = Some(window);

                #[cfg(feature = "debug")]
                print_debug!("created {}", "window".magenta());
            });
        }

        // Android devices need to drop the surface on suspend, so we might need to
        // re-create it.
        if let Some(window) = self.window.as_ref() {
            let path = client_state().graphics_settings();
            let graphics_settings = self.client_state.follow(path);

            self.graphics_engine.on_resume(
                window.clone(),
                graphics_settings.triple_buffering,
                graphics_settings.vsync,
                graphics_settings.limit_framerate,
                graphics_settings.shadow_resolution,
                graphics_settings.texture_filtering,
                graphics_settings.msaa,
                graphics_settings.ssaa,
                graphics_settings.screen_space_anti_aliasing,
                graphics_settings.high_quality_interface,
            );

            // Update graphics settings capabilities based on the new surface.
            // We don't expect the capabilities to change on consecutive calls but we
            // can't get the present mode info when initializing the client, so
            // we do it here instead.
            self.client_state
                .follow_mut(client_state().graphics_settings_capabilities())
                .update(
                    self.graphics_engine.get_supported_msaa(),
                    self.graphics_engine.get_present_mode_info(),
                );

            window.set_visible(true);

            // Lazily construct the game UI and lobby UI on first resume.
            let surface_format = self
                .graphics_engine
                .get_surface_format()
                .unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb);
            if self.game_ui.is_none() {
                self.game_ui = Some(crate::game_ui::GameUi::new(
                    self.graphics_engine.device(),
                    surface_format,
                    window,
                ));
            }
            if self.lobby_ui.is_none() {
                let mut lobby_ui = crate::lobby_ui::LobbyUi::new(
                    self.graphics_engine.device(),
                    surface_format,
                    window,
                );
                // Load saved login form state on first creation.
                let login_settings = self.client_state.follow(client_state().login_settings());
                let services = self.client_state.follow(client_state().client_info().services());
                let service_index = login_settings.recent_service_id
                    .and_then(|id| services.iter().position(|s| s.service_id() == id))
                    .unwrap_or(0);
                let (username, password, remember_username, remember_password) = services
                    .get(service_index)
                    .and_then(|s| login_settings.service_settings.get(&s.service_id()))
                    .map(|ss| (ss.username.clone(), ss.password.clone(), ss.remember_username, ss.remember_password))
                    .unwrap_or_default();
                lobby_ui.set_login_form(username, password, remember_username, remember_password, service_index);
                self.lobby_ui = Some(lobby_ui);
            }
        }

        if *self.client_state.follow(client_state().audio_settings().mute_on_focus_loss()) {
            self.audio_engine.mute(false);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        // Forward events to the game UI and lobby UI.
        let game_ui_wants_pointer = if let Some(game_ui) = self.game_ui.as_mut()
            && let Some(window) = self.window.as_ref()
        {
            let _ = game_ui.handle_event(window, &event);
            game_ui.wants_pointer_input()
        } else {
            false
        };
        // Only forward events to lobby UI when not playing (to avoid consuming game input).
        let currently_playing = self.client_state.try_follow(this_player()).is_some();
        let lobby_ui_wants_pointer = if !currently_playing
            && let Some(lobby_ui) = self.lobby_ui.as_mut()
            && let Some(window) = self.window.as_ref()
        {
            let _ = lobby_ui.handle_event(window, &event);
            lobby_ui.wants_pointer_input()
        } else {
            false
        };
        let game_ui_wants_pointer = game_ui_wants_pointer || lobby_ui_wants_pointer;

        // Forward events to the debug overlay and check if egui wants input.
        #[cfg(feature = "debug")]
        let (egui_wants_pointer, egui_wants_keyboard) = if let Some(bridge) = self.debug_overlay_bridge.as_mut()
            && bridge.is_visible()
            && let Some(window) = self.window.as_ref()
        {
            let _ = bridge.handle_event(window, &event);
            (bridge.wants_pointer_input(), bridge.wants_keyboard_input())
        } else {
            (false, false)
        };

        match event {
            WindowEvent::CloseRequested => {
                if let Some(game_ui) = self.game_ui.as_ref() {
                    game_ui.save_state();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(screen_size) => {
                let screen_size = screen_size.max(PhysicalSize::new(1, 1)).into();
                *self.client_state.follow_mut(client_state().window_size()) = screen_size;
                self.graphics_engine.on_resize(screen_size);
                self.interface.update_window_size(screen_size);
                self.interface_renderer.update_window_size(screen_size);
                self.bottom_interface_renderer.update_window_size(screen_size);
                self.middle_interface_renderer.update_window_size(screen_size);
                self.top_interface_renderer.update_window_size(screen_size);
                self.effect_renderer.update_window_size(screen_size);

                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.input_system.reset();
                }

                if *self.client_state.follow(client_state().audio_settings().mute_on_focus_loss()) {
                    if !focused {
                        self.audio_engine.mute(true);
                    } else {
                        self.audio_engine.mute(false);
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => self.mouse_cursor.hide(),
            WindowEvent::CursorEntered { .. } => self.mouse_cursor.show(),
            WindowEvent::CursorMoved { position, .. } => {
                self.input_system.update_mouse_position(position);
            }
            WindowEvent::MouseInput { button, state, .. } => {
                // Always update button state so press/release tracking
                // stays consistent. Blocking releases causes stuck buttons.
                self.input_system.update_mouse_buttons(button, state);

                // But reset the input system when egui takes focus so the
                // game doesn't act on clicks meant for the overlay.
                if game_ui_wants_pointer {
                    self.input_system.reset();
                    return;
                }
                #[cfg(feature = "debug")]
                if egui_wants_pointer {
                    self.input_system.reset();
                    return;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if game_ui_wants_pointer {
                    return;
                }
                #[cfg(feature = "debug")]
                if egui_wants_pointer {
                    return;
                }
                self.input_system.update_mouse_wheel(delta);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                // Always update key state so the state machine stays
                // consistent (no stuck keys from blocked releases).
                if let PhysicalKey::Code(keycode) = event.physical_key {
                    self.input_system.update_keyboard(keycode, event.state);
                }

                #[cfg(feature = "debug")]
                if egui_wants_keyboard {
                    self.input_system.reset();
                    return;
                }

                // TODO: NHA We should also support IME in the long term (winit::event::Ime)
                if let Some(text) = event.text
                    && event.state.is_pressed()
                {
                    for char in text.chars() {
                        self.input_system.buffer_character(char);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);

                if let Some(window) = self.window.as_mut() {
                    window.request_redraw();
                }
            }
            _ignored => {}
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.graphics_engine.on_suspended();

        if let Some(window) = self.window.as_ref() {
            window.set_visible(false);
        }

        if *self.client_state.follow(client_state().audio_settings().mute_on_focus_loss()) {
            self.audio_engine.mute(true);
        }
    }
}
