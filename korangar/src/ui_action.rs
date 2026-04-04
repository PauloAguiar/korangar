use super::*;

impl Client {
    /// Toggle a gameplay window. Only works when a player entity exists.
    pub(crate) fn toggle_gameplay_window(&mut self, class: WindowClass, open_effect: InterfaceEffect) {
        if self.client_state.try_follow(this_entity()).is_some() {
            if self.interface.is_window_with_class_open(class) {
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(class));
            } else {
                self.interface_effects.push(open_effect);
            }
        }
    }

    pub(crate) fn handle_ui_action(&mut self, event: UiEvent, _client_tick: ClientTick) {
        match event {
            UiEvent::ToggleMenuWindow => {
                self.toggle_gameplay_window(WindowClass::Menu, InterfaceEffect::OpenMenuWindow);
            }
            UiEvent::ToggleInventoryWindow => {
                self.toggle_gameplay_window(WindowClass::Inventory, InterfaceEffect::OpenInventoryWindow);
            }
            UiEvent::ToggleEquipmentWindow => {
                self.toggle_gameplay_window(WindowClass::Equipment, InterfaceEffect::OpenEquipmentWindow);
            }
            UiEvent::ToggleSkillTreeWindow => {
                self.toggle_gameplay_window(WindowClass::SkillTree, InterfaceEffect::OpenSkillTreeWindow);
            }
            UiEvent::ToggleStatsWindow => {
                self.toggle_gameplay_window(WindowClass::Stats, InterfaceEffect::OpenStatsWindow);
            }
            UiEvent::ToggleGameSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::GameSettings, InterfaceEffect::OpenGameSettingsWindow);
            }
            UiEvent::ToggleInterfaceSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::InterfaceSettings, InterfaceEffect::OpenInterfaceSettingsWindow);
            }
            UiEvent::ToggleGraphicsSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::GraphicsSettings, InterfaceEffect::OpenGraphicsSettingsWindow);
            }
            UiEvent::ToggleAudioSettingsWindow => {
                self.toggle_gameplay_window(WindowClass::AudioSettings, InterfaceEffect::OpenAudioSettingsWindow);
            }
            UiEvent::ToggleFriendListWindow => {
                self.toggle_gameplay_window(WindowClass::FriendList, InterfaceEffect::OpenFriendListWindow);
            }
            UiEvent::CloseTopWindow => {
                if self
                    .client_state
                    .follow(client_state())
                    .buffered_action
                    .is_some_and(|ba| ba.is_skill_targeting())
                {
                    self.client_state.follow_mut(client_state()).buffered_action = None;
                } else {
                    self.interface_effects.push(InterfaceEffect::CloseTopWindow);
                }
            }
            UiEvent::ToggleShowInterface => self.show_interface = !self.show_interface,
            UiEvent::SelectCharacter { slot } => {
                self.sim_thread
                    .send_lobby(korangar_simulation::LobbyCommand::SelectCharacter(slot));
            }
            UiEvent::OpenCharacterCreationWindow { slot } => {
                // Clear the name before opening the window.
                self.client_state.follow_mut(client_state()).create_character_name.clear();

                self.interface_effects
                    .push(InterfaceEffect::CloseWindowClass(WindowClass::CharacterSelection));
                self.interface_effects.push(InterfaceEffect::OpenCharacterCreationWindow(slot));
            }
            UiEvent::CancelCharacterCreation => {
                self.interface_effects
                    .push(InterfaceEffect::CloseWindowClass(WindowClass::CharacterCreation));

                // Reopen character selection from current lobby state.
                let state = self.sim_thread.lock_lobby_state().lobby.read().clone();
                if let korangar_simulation::LobbyState::CharacterServer {
                    characters,
                    normal_slot_count,
                    ..
                } = state
                {
                    self.client_state
                        .follow_mut(client_state())
                        .character_slots
                        .set_slot_count(normal_slot_count);
                    self.client_state.follow_mut(client_state()).set_characters(characters);

                    self.interface_effects.push(InterfaceEffect::OpenCharacterSelectionWindow);
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleMapsWindow => {
                if self.map.is_some() {
                    if self.interface.is_window_with_class_open(WindowClass::Maps) {
                        self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Maps));
                    } else {
                        self.interface_effects.push(InterfaceEffect::OpenMapsWindow);
                    }
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleClientStateInspectorWindow => {
                if self.interface.is_window_with_class_open(WindowClass::ClientStateInspector) {
                    self.interface_effects
                        .push(InterfaceEffect::CloseWindowClass(WindowClass::ClientStateInspector));
                } else {
                    // Uses StateElement auto-derive; stays as direct call.
                    self.interface.open_state_window_mut(client_state());
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleRenderOptionsWindow => {
                if self.interface.is_window_with_class_open(WindowClass::RenderOptions) {
                    self.interface_effects
                        .push(InterfaceEffect::CloseWindowClass(WindowClass::RenderOptions));
                } else {
                    self.interface_effects.push(InterfaceEffect::OpenRenderOptionsWindow);
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleProfilerWindow => {
                if self.interface.is_window_with_class_open(WindowClass::Profiler) {
                    self.interface_effects
                        .push(InterfaceEffect::CloseWindowClass(WindowClass::Profiler));
                } else {
                    self.interface_effects.push(InterfaceEffect::OpenProfilerWindow);
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleCommandsWindow => {
                if self.map.is_some() {
                    if self.interface.is_window_with_class_open(WindowClass::Commands) {
                        self.interface_effects
                            .push(InterfaceEffect::CloseWindowClass(WindowClass::Commands));
                    } else {
                        self.interface_effects.push(InterfaceEffect::OpenCommandsWindow);
                    }
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleThemeInspectorWindow => {
                if self.interface.is_window_with_class_open(WindowClass::ThemeInspector) {
                    self.interface_effects
                        .push(InterfaceEffect::CloseWindowClass(WindowClass::ThemeInspector));
                } else {
                    self.interface_effects.push(InterfaceEffect::OpenThemeInspectorWindow);
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::TogglePacketInspectorWindow => {
                if self.interface.is_window_with_class_open(WindowClass::PacketInspector) {
                    self.interface_effects
                        .push(InterfaceEffect::CloseWindowClass(WindowClass::PacketInspector));
                } else {
                    self.interface_effects.push(InterfaceEffect::OpenPacketInspectorWindow);
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleCacheStatisticsWindow => {
                if self.interface.is_window_with_class_open(WindowClass::CacheStatistics) {
                    self.interface_effects
                        .push(InterfaceEffect::CloseWindowClass(WindowClass::CacheStatistics));
                } else {
                    // Uses StateElement auto-derive; stays as direct call.
                    self.interface.open_state_window(client_state().cache_statistics());
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ToggleDebugOverlay => {
                if let Some(overlay) = self.debug_overlay.as_mut() {
                    overlay.toggle_visibility();
                } else if let Some(window) = self.window.as_ref() {
                    if let Some(surface_format) = self.graphics_engine.get_surface_format() {
                        let mut overlay = if let Some(receiver) = self.packet_receiver.take() {
                            korangar_debug::overlay::DebugOverlay::with_packet_receiver(
                                self.graphics_engine.device(),
                                surface_format,
                                window,
                                receiver,
                            )
                        } else {
                            korangar_debug::overlay::DebugOverlay::new(
                                self.graphics_engine.device(),
                                surface_format,
                                window,
                            )
                        };
                        overlay.set_keybindings(Self::build_keybinding_display_entries(&self.keybinding_settings));
                        overlay.set_packet_templates(Self::build_packet_templates());
                        self.debug_overlay = Some(overlay);
                    }
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::ReloadLanguage => {
                let language = *self.client_state.follow(client_state().interface_settings().language());
                *self.client_state.follow_mut(client_state().localization()) =
                    Localization::load_language(&self.game_file_loader, language);
            }
            #[cfg(feature = "debug")]
            UiEvent::SaveLanguage => {
                let language = *self.client_state.follow(client_state().interface_settings().language());
                self.client_state.follow(client_state().localization()).save_language(language);
            }
            #[cfg(feature = "debug")]
            UiEvent::OpenMarkerDetails { marker_identifier } => {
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
                        MarkerIdentifier::Entity(_index) => {
                            // TODO: Entity inspection via marker is currently broken
                            // because Vec<Entity> path doesn't support index()/lookup()
                            // with the current rust_state version. Needs Entity to
                            // implement the required traits or use a different inspection
                            // approach (e.g., HashMap<EntityId, Entity>).
                        }
                        MarkerIdentifier::Shadow(..) => {
                            // TODO:
                        }
                    }
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::OpenMapDataWindow => {
                if let Some(map) = self.map.as_ref() {
                    let inspecting_maps = self.client_state.follow_mut(client_state().inspecting_maps());
                    let map_data_path = state::prepare_map_inspection(inspecting_maps, map.get_map_data());

                    self.interface.open_state_window(map_data_path);
                }
            }
            #[cfg(feature = "debug")]
            UiEvent::InspectFrame { measurement } => self.interface_effects.push(InterfaceEffect::OpenFrameInspectorWindow(measurement)),
        }
    }
}
