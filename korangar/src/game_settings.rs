use super::*;

impl Client {
    #[cfg_attr(feature = "debug", korangar_debug::profile)]
    pub(crate) fn update_settings(&mut self) {
        let graphics_settings = self.client_state.follow(client_state().graphics_settings());

        if self.active_graphics_settings.vsync != graphics_settings.vsync {
            self.graphics_engine.set_vsync(graphics_settings.vsync);
            self.active_graphics_settings.vsync = graphics_settings.vsync;
        }

        if self.active_graphics_settings.limit_framerate != graphics_settings.limit_framerate {
            self.graphics_engine.set_limit_framerate(graphics_settings.limit_framerate);
            self.active_graphics_settings.limit_framerate = graphics_settings.limit_framerate;
        }

        if self.active_graphics_settings.triple_buffering != graphics_settings.triple_buffering {
            self.graphics_engine.set_triple_buffering(graphics_settings.triple_buffering);
            self.active_graphics_settings.triple_buffering = graphics_settings.triple_buffering;
        }

        if self.active_graphics_settings.texture_filtering != graphics_settings.texture_filtering {
            self.graphics_engine.set_texture_sampler_type(graphics_settings.texture_filtering);
            self.active_graphics_settings.texture_filtering = graphics_settings.texture_filtering;
        }

        if self.active_graphics_settings.msaa != graphics_settings.msaa {
            self.graphics_engine.set_msaa(graphics_settings.msaa);
            self.active_graphics_settings.msaa = graphics_settings.msaa;
        }

        if self.active_graphics_settings.ssaa != graphics_settings.ssaa {
            self.graphics_engine.set_ssaa(graphics_settings.ssaa);
            self.active_graphics_settings.ssaa = graphics_settings.ssaa;
        }

        if self.active_graphics_settings.screen_space_anti_aliasing != graphics_settings.screen_space_anti_aliasing {
            self.graphics_engine
                .set_screen_space_anti_aliasing(graphics_settings.screen_space_anti_aliasing);
            self.active_graphics_settings.screen_space_anti_aliasing = graphics_settings.screen_space_anti_aliasing;
        }

        if self.active_graphics_settings.shadow_resolution != graphics_settings.shadow_resolution {
            self.graphics_engine.set_shadow_resolution(graphics_settings.shadow_resolution);
            self.active_graphics_settings.shadow_resolution = graphics_settings.shadow_resolution;
        }

        if self.active_graphics_settings.high_quality_interface != graphics_settings.high_quality_interface {
            self.interface_renderer
                .update_high_quality_interface(graphics_settings.high_quality_interface);
            self.graphics_engine
                .set_high_quality_interface(graphics_settings.high_quality_interface);
            self.active_graphics_settings.high_quality_interface = graphics_settings.high_quality_interface;
        }

        // Refresh the available device list if the backend detected a change.
        if let Some(live_devices) = self.audio_engine.take_device_list_update() {
            let audio_settings = self.client_state.follow(client_state().audio_settings());
            let current_device_id = audio_settings.selected_device_id().cloned();

            let mut device_options = vec![OutputDeviceOption {
                display_name: "System Default".to_string(),
                device_id: None,
                index: OutputDeviceOptionId(0),
            }];
            for (i, info) in live_devices.into_iter().enumerate() {
                device_options.push(OutputDeviceOption {
                    display_name: info.name.to_string(),
                    device_id: Some(info.id.as_str().to_string()),
                    index: OutputDeviceOptionId(i + 1),
                });
            }

            // Find the previously selected device in the new list.
            let new_selected = current_device_id
                .as_ref()
                .and_then(|id| {
                    device_options.iter()
                        .find(|d| d.device_id.as_ref() == Some(id))
                        .map(|d| d.index)
                })
                .unwrap_or(OutputDeviceOptionId(0));

            let audio_settings = self.client_state.follow_mut(client_state().audio_settings());
            audio_settings.available_output_devices = device_options;
            audio_settings.selected_output_device = new_selected;
            self.active_audio_settings.selected_output_device = new_selected;
        }

        // Detect audio settings changes.
        let audio_settings = self.client_state.follow(client_state().audio_settings());
        let selected_device = audio_settings.selected_output_device;
        let mute_on_focus_loss = audio_settings.mute_on_focus_loss;

        if selected_device != self.active_audio_settings.selected_output_device {
            self.active_audio_settings.selected_output_device = selected_device;
            let audio_settings = self.client_state.follow(client_state().audio_settings());
            let new_device_id = audio_settings.selected_device_id().cloned();
            self.audio_engine.set_output_device(new_device_id.as_ref().map(|id| korangar_audio::DeviceId::new(id.clone())));
            let audio_settings = self.client_state.follow_mut(client_state().audio_settings());
            audio_settings.preferred_device_id = new_device_id;
            audio_settings.save();
        }

        if mute_on_focus_loss != self.active_audio_settings.mute_on_focus_loss {
            self.active_audio_settings.mute_on_focus_loss = mute_on_focus_loss;
            self.client_state.follow(client_state().audio_settings()).save();
        }

        let language = *self.client_state.follow(client_state().interface_settings().language());

        if self.active_interface_settings.language != language {
            *self.client_state.follow_mut(client_state().localization()) = Localization::load_language(&self.game_file_loader, language);
            self.active_interface_settings.language = language;
        }

        let interface_settings = self.client_state.follow_mut(client_state().interface_settings());

        if self.active_interface_settings.menu_theme != interface_settings.menu_theme {
            let menu_theme = interface_settings.menu_theme.clone();
            let theme = InterfaceTheme::load(state::theme::InterfaceThemeType::Menu, &menu_theme);
            *self.client_state.follow_mut(client_state().menu_theme()) = theme;
            self.active_interface_settings.menu_theme = menu_theme;
        }

        let interface_settings = self.client_state.follow(client_state().interface_settings());

        if self.active_interface_settings.in_game_theme != interface_settings.in_game_theme {
            let in_game_theme = interface_settings.in_game_theme.clone();
            let theme = InterfaceTheme::load(InterfaceThemeType::InGame, &in_game_theme);
            *self.client_state.follow_mut(client_state().in_game_theme()) = theme;
            self.active_interface_settings.in_game_theme = in_game_theme;
        }

        let interface_settings = self.client_state.follow(client_state().interface_settings());

        if self.active_interface_settings.world_theme != interface_settings.world_theme {
            let world_theme = interface_settings.world_theme.clone();
            let theme = WorldTheme::load(&world_theme);
            *self.client_state.follow_mut(client_state().world_theme()) = theme;
            self.active_interface_settings.world_theme = world_theme;
        }
    }
}
