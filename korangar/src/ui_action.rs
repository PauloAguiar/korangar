use super::*;

impl Client {
    /// Toggle a gameplay window. Only works when a player entity exists.
    pub(crate) fn toggle_gameplay_window(&mut self, class: WindowClass, open_effect: InterfaceEffect) {
        if self.client_state.try_follow(this_entity()).is_some() {
            if self.interface.is_window_with_class_open(class) {
                self.interface.close_window_with_class(class);
            } else {
                self.interface_effects.push(open_effect);
            }
        }
    }

    pub(crate) fn handle_ui_action(&mut self, event: InputEvent, _client_tick: ClientTick) {
        match event {
            InputEvent::ToggleMenuWindow => {
                self.toggle_gameplay_window(WindowClass::Menu, InterfaceEffect::OpenMenuWindow);
            }
            InputEvent::ToggleInventoryWindow => {
                self.toggle_gameplay_window(WindowClass::Inventory, InterfaceEffect::OpenInventoryWindow);
            }
            InputEvent::ToggleEquipmentWindow => {
                self.toggle_gameplay_window(WindowClass::Equipment, InterfaceEffect::OpenEquipmentWindow);
            }
            InputEvent::ToggleSkillTreeWindow => {
                self.toggle_gameplay_window(WindowClass::SkillTree, InterfaceEffect::OpenSkillTreeWindow);
            }
            InputEvent::ToggleStatsWindow => {
                self.toggle_gameplay_window(WindowClass::Stats, InterfaceEffect::OpenStatsWindow);
            }
            InputEvent::ToggleGameSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::GameSettings, InterfaceEffect::OpenGameSettingsWindow);
            }
            InputEvent::ToggleInterfaceSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::InterfaceSettings, InterfaceEffect::OpenInterfaceSettingsWindow);
            }
            InputEvent::ToggleGraphicsSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::GraphicsSettings, InterfaceEffect::OpenGraphicsSettingsWindow);
            }
            InputEvent::ToggleAudioSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::AudioSettings, InterfaceEffect::OpenAudioSettingsWindow);
            }
            InputEvent::ToggleFriendListWindow => {
                self.toggle_gameplay_window(WindowClass::FriendList, InterfaceEffect::OpenFriendListWindow);
            }
            InputEvent::CloseTopWindow => {
                if self.client_state.follow(client_state()).buffered_action
                    .is_some_and(|ba| ba.is_skill_targeting())
                {
                    self.client_state.follow_mut(client_state()).buffered_action = None;
                } else {
                    self.interface.close_top_window(&self.client_state);
                }
            }
            InputEvent::ToggleShowInterface => self.show_interface = !self.show_interface,
            InputEvent::OpenCharacterCreationWindow { slot } => {
                // Clear the name before opening the window.
                self.client_state.follow_mut(client_state()).create_character_name.clear();

                self.interface.close_window_with_class(WindowClass::CharacterSelection);
                self.interface_effects.push(InterfaceEffect::OpenCharacterCreationWindow(slot));
            }
            InputEvent::CancelCharacterCreation => {
                self.interface.close_window_with_class(WindowClass::CharacterCreation);

                // Reopen character selection from current lobby state.
                let state = self.sim_thread.lock_lobby_state().lobby.clone();
                if let korangar_simulation::LobbyState::CharacterServer { characters, normal_slot_count, .. } = state {
                    self.client_state.follow_mut(client_state()).character_slots
                        .set_slot_count(normal_slot_count);
                    self.client_state.follow_mut(client_state()).set_characters(characters);

                    self.interface.open_window(CharacterSelectionWindow::new(
                        client_state().character_slots(),
                        client_state().switch_request(),
                    ));
                }
            }
            #[cfg(feature = "debug")]
            InputEvent::ToggleMapsWindow => {
                if self.map.is_some() {
                    match self.interface.is_window_with_class_open(WindowClass::Maps) {
                        true => self.interface.close_window_with_class(WindowClass::Maps),
                        false => self.interface_effects.push(InterfaceEffect::OpenMapsWindow),
                    }
                }
            }
            #[cfg(feature = "debug")]
            InputEvent::ToggleClientStateInspectorWindow => {
                match self.interface.is_window_with_class_open(WindowClass::ClientStateInspector) {
                    true => self.interface.close_window_with_class(WindowClass::ClientStateInspector),
                    false => self.interface.open_state_window_mut(client_state()),
                }
            }
            #[cfg(feature = "debug")]
            InputEvent::ToggleRenderOptionsWindow => match self.interface.is_window_with_class_open(WindowClass::RenderOptions) {
                true => self.interface.close_window_with_class(WindowClass::RenderOptions),
                false => self
                    .interface
                    .open_window(RenderOptionsWindow::new(client_state().render_options())),
            },
            #[cfg(feature = "debug")]
            InputEvent::ToggleProfilerWindow => match self.interface.is_window_with_class_open(WindowClass::Profiler) {
                true => self.interface.close_window_with_class(WindowClass::Profiler),
                false => self.interface_effects.push(InterfaceEffect::OpenProfilerWindow),
            },
            #[cfg(feature = "debug")]
            InputEvent::ToggleCommandsWindow => {
                if self.map.is_some() {
                    match self.interface.is_window_with_class_open(WindowClass::Commands) {
                        true => self.interface.close_window_with_class(WindowClass::Commands),
                        false => self.interface_effects.push(InterfaceEffect::OpenCommandsWindow),
                    }
                }
            }
            #[cfg(feature = "debug")]
            InputEvent::ToggleThemeInspectorWindow => match self.interface.is_window_with_class_open(WindowClass::ThemeInspector) {
                true => self.interface.close_window_with_class(WindowClass::ThemeInspector),
                false => self.interface_effects.push(InterfaceEffect::OpenThemeInspectorWindow),
            },
            #[cfg(feature = "debug")]
            InputEvent::TogglePacketInspectorWindow => match self.interface.is_window_with_class_open(WindowClass::PacketInspector) {
                true => self.interface.close_window_with_class(WindowClass::PacketInspector),
                false => self.interface_effects.push(InterfaceEffect::OpenPacketInspectorWindow),
            },
            #[cfg(feature = "debug")]
            InputEvent::ToggleCacheStatisticsWindow => match self.interface.is_window_with_class_open(WindowClass::CacheStatistics) {
                true => self.interface.close_window_with_class(WindowClass::CacheStatistics),
                false => self.interface.open_state_window(client_state().cache_statistics()),
            },
            #[cfg(feature = "debug")]
            InputEvent::ToggleDebugOverlay => {
                // Debug overlay removed; keybinding kept as placeholder.
            }
            #[cfg(feature = "debug")]
            InputEvent::ReloadLanguage => {
                let language = *self.client_state.follow(client_state().interface_settings().language());
                *self.client_state.follow_mut(client_state().localization()) =
                    Localization::load_language(&self.game_file_loader, language);
            }
            #[cfg(feature = "debug")]
            InputEvent::SaveLanguage => {
                let language = *self.client_state.follow(client_state().interface_settings().language());
                self.client_state.follow(client_state().localization()).save_language(language);
            }
            #[cfg(feature = "debug")]
            InputEvent::OpenMarkerDetails { marker_identifier } => {
                if let Some(map) = &self.map {
                    match marker_identifier {
                        MarkerIdentifier::Object(key) => {
                            let inspecting_objects = self.client_state.follow_mut(client_state().inspecting_objects());
                            let object = map.get_object(key);
                            let object_path = state::prepare_object_inspection(inspecting_objects, object);

                            self.interface.open_state_window(object_path);
                        }
                        MarkerIdentifier::LightSource(key) => {
                            let inspecting_lights = self.client_state.follow_mut(client_state().inspecting_light_sources());
                            let light_source = map.get_light_source(key);
                            let light_source_path = state::prepare_light_source_inspection(inspecting_lights, light_source);

                            self.interface.open_state_window(light_source_path);
                        }
                        MarkerIdentifier::SoundSource(index) => {
                            let inspecting_sounds = self.client_state.follow_mut(client_state().inspecting_sound_sources());
                            let sound_source = map.get_sound_source(index);
                            let sound_source_path = state::prepare_sound_source_inspection(inspecting_sounds, sound_source);

                            self.interface.open_state_window(sound_source_path);
                        }
                        MarkerIdentifier::EffectSource(index) => {
                            let inspecting_effects = self.client_state.follow_mut(client_state().inspecting_effect_sources());
                            let effect_source = map.get_effect_source(index);
                            let effect_source_path = state::prepare_effect_source_inspection(inspecting_effects, effect_source);

                            self.interface.open_state_window(effect_source_path);
                        }
                        MarkerIdentifier::Particle(..) => {
                            // TODO:
                        }
                        MarkerIdentifier::Entity(index) => {
                            let entity_id = self
                                .client_state
                                .try_follow(client_state().entities().index(index as usize))
                                .expect("entity should exist")
                                .get_entity_id();

                            // This can technically still be `None`, violating the API but we handle this
                            // case in the state window.
                            let entity_path = client_state().entities().lookup(entity_id).manually_asserted();

                            self.interface.open_state_window(entity_path);
                        }
                        MarkerIdentifier::Shadow(..) => {
                            // TODO:
                        }
                    }
                }
            }
            #[cfg(feature = "debug")]
            InputEvent::OpenMapDataWindow => {
                if let Some(map) = self.map.as_ref() {
                    let inspecting_maps = self.client_state.follow_mut(client_state().inspecting_maps());
                    let map_data_path = state::prepare_map_inspection(inspecting_maps, map.get_map_data());

                    self.interface.open_state_window(map_data_path);
                }
            }
            #[cfg(feature = "debug")]
            InputEvent::InspectFrame { measurement } => self.interface_effects.push(InterfaceEffect::OpenFrameInspectorWindow(measurement)),
            _ => {}
        }
    }
}
