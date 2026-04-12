use super::*;

impl Client {
    /// Poll shared lobby state for changes. Detects lobby state transitions,
    /// map transitions, and error messages via generation counters and flags
    /// instead of notification queues.
    pub(crate) fn poll_lobby_state(&mut self, client_tick: ClientTick) {
        let mut lobby = self.sim_thread.lock_lobby_state();

        // Drain error messages.
        for error in std::mem::take(&mut lobby.errors) {
            self.interface_effects.push(InterfaceEffect::ShowError(error));
        }

        // Check for map transition (CharacterSelected -> enter game).
        if let Some(transition) = lobby.map_transition.take() {
            drop(lobby); // Release lock before heavy work.
            self.handle_map_transition(transition, client_tick);
            return;
        }

        // Check for lobby state change (login, server select, character list, etc.).
        let lobby_gen = lobby.lobby.generation();
        if lobby_gen != self.generations.lobby {
            let lobby_state = lobby.lobby.read().clone();
            drop(lobby); // Release lock before UI work.
            self.generations.lobby = lobby_gen;
            self.handle_lobby_state_changed(lobby_state);
        }
    }

    fn handle_lobby_state_changed(&mut self, lobby_state: korangar_simulation::LobbyState) {
        self.interface_effects
            .push(InterfaceEffect::PlaySoundEffect(self.main_menu_click_sound_effect));

        self.interface_effects.push(InterfaceEffect::CloseAllWindows);

        match lobby_state {
            korangar_simulation::LobbyState::Disconnected => {
                if let Some(lobby_ui) = self.lobby_ui.as_mut() {
                    // Load saved login form state.
                    let login_settings = self.client_state.follow(client_state().login_settings());
                    let service_index = login_settings.recent_service_id
                        .and_then(|id| {
                            let services = self.client_state.follow(client_state().client_info().services());
                            services.iter().position(|s| s.service_id() == id)
                        })
                        .unwrap_or(0);
                    let login_settings = self.client_state.follow(client_state().login_settings());
                    let services = self.client_state.follow(client_state().client_info().services());
                    let service_id = services.get(service_index).map(|s| s.service_id());
                    let (username, password, remember_username, remember_password) = if let Some(sid) = service_id {
                        login_settings.service_settings.get(&sid).map(|ss| {
                            (ss.username.clone(), ss.password.clone(), ss.remember_username, ss.remember_password)
                        }).unwrap_or_default()
                    } else {
                        Default::default()
                    };
                    lobby_ui.set_login_form(username, password, remember_username, remember_password, service_index);
                    lobby_ui.set_screen(crate::lobby_ui::LobbyScreen::Login);
                }
            }
            korangar_simulation::LobbyState::LoginServer {
                login_data: _,
                character_servers,
            } => {
                // Strip _m/_f suffix from username after first login.
                {
                    let selected_service_path = SelectedServicePath::new(client_state().login_window(), client_state().login_settings());
                    let username_path = selected_service_path.username();
                    let username = self.client_state.follow_mut(username_path);
                    if let Some(stripped) = username.strip_suffix("_m") {
                        *username = stripped.to_owned();
                    } else if let Some(stripped) = username.strip_suffix("_f") {
                        *username = stripped.to_owned();
                    }
                }

                self.client_state
                    .follow_mut(client_state())
                    .set_character_servers(character_servers);

                if let Some(lobby_ui) = self.lobby_ui.as_mut() {
                    lobby_ui.set_screen(crate::lobby_ui::LobbyScreen::ServerSelection);
                }
            }
            korangar_simulation::LobbyState::CharacterServer {
                characters,
                normal_slot_count,
                ..
            } => {
                self.client_state
                    .follow_mut(client_state())
                    .character_slots
                    .set_slot_count(normal_slot_count);
                self.client_state.follow_mut(client_state()).set_characters(characters);

                if let Some(lobby_ui) = self.lobby_ui.as_mut() {
                    lobby_ui.set_screen(crate::lobby_ui::LobbyScreen::CharacterSelection);
                }
            }
        }
    }

    fn handle_map_transition(&mut self, transition: korangar_simulation::MapTransitionData, client_tick: ClientTick) {
        self.interface_effects
            .push(InterfaceEffect::PlaySoundEffect(self.main_menu_click_sound_effect));

        // Clear the login background map immediately.
        self.map = None;
        self.map_collision_data = None;

        // Save connection data for reconnects.

        // Create the player entity.
        let mut player = Entity::Player(Player::new(
            &self.library,
            transition.login_server_login_data.account_id,
            &transition.character_information,
            client_tick,
        ));

        self.client_state.follow_mut(client_state()).player_name = transition.character_information.name;

        let entity_id = player.get_entity_id();
        let entity_type = player.get_entity_type();
        let entity_part_files = player.get_entity_part_files(&self.library);

        if let Some(animation_data) = self
            .async_loader
            .request_animation_data_load(entity_id, entity_type, entity_part_files)
        {
            player.set_animation_data(animation_data);
        }

        let layout = self.async_loader.request_skill_tree_layout_load(player.get_job_id(), client_tick);
        *self.client_state.follow_mut(client_state().skill_tree_window().selected_tab()) = layout.tabs.len().saturating_sub(1);
        self.client_state.follow_mut(client_state()).skill_tree.set_layout(layout);
        self.client_state
            .follow_mut(client_state().skill_tree_window().chosen_skill_level())
            .clear();

        self.client_state.follow_mut(client_state()).add_entity(player);

        // Reset generation counters so persistent state (stats, skills,
        // friends) is re-applied on the next frame after map transition.
        // Preserve lobby generation to prevent handle_lobby_state_changed
        // from re-firing and reopening the character selection window.
        let lobby_gen = self.generations.lobby;
        self.generations.reset();
        self.generations.lobby = lobby_gen;

        // Put the dialog system in a well-defined state.
        self.client_state.follow_mut(client_state().dialog_window()).end();

        // Close all lobby windows before opening gameplay windows.
        self.interface_effects.push(InterfaceEffect::CloseAllWindows);

        self.interface_effects.push(InterfaceEffect::OpenCharacterOverviewWindow);
        self.interface_effects.push(InterfaceEffect::OpenChatWindow);
        self.interface_effects.push(InterfaceEffect::OpenHotbarWindow);
    }

    pub(crate) fn handle_return_to_lobby(&mut self, _client_tick: ClientTick) {
        // Close all windows to prevent rendering against cleared gameplay state.
        self.interface_effects.push(InterfaceEffect::CloseAllWindows);

        // Clean up rendering state.
        self.map = None;
        self.map_collision_data = None;
        self.particle_holder.clear();
        self.effect_holder.clear();
        self.point_light_manager.clear();
        self.audio_engine.clear_ambient_sound();
        self.audio_engine.play_background_music_track(None);

        self.client_state.follow_mut(client_state()).clear_on_disconnect();

        self.async_loader
            .request_map_load(DEFAULT_MAP.to_string(), Some(TilePosition::new(0, 0)));
    }
}
