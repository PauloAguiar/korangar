use super::*;

impl Client {
    pub(crate) fn process_interface_effects(&mut self) {
        let effects = std::mem::take(&mut self.interface_effects);

        for effect in effects {
            match effect {
                InterfaceEffect::CloseWindowClass(class) => {
                    self.interface.close_window_with_class(class);
                }
                InterfaceEffect::CloseAllWindows => {
                    #[cfg(not(feature = "debug"))]
                    self.interface.close_all_windows();

                    #[cfg(feature = "debug")]
                    self.interface.close_all_windows_except(DEBUG_WINDOWS);
                }
                InterfaceEffect::CloseTopWindow => {
                    self.interface.close_top_window(&self.client_state);
                }
                InterfaceEffect::ShowError(message) => {
                    self.interface.open_window(ErrorWindow::new(message));
                }
                InterfaceEffect::PlaySoundEffect(key) => {
                    self.audio_engine.play_sound_effect(key);
                }
                InterfaceEffect::OpenServerSelectionWindow => {
                    self.interface
                        .open_window(ServerSelectionWindow::new(client_state().character_servers()));
                }
                InterfaceEffect::OpenLoginWindow => {
                    self.interface.open_window(LoginWindow::new(
                        client_state().login_window(),
                        client_state().login_settings(),
                        client_state().client_info(),
                    ));
                }
                InterfaceEffect::OpenCharacterSelectionWindow => {
                    self.interface.open_window(CharacterSelectionWindow::new(
                        client_state().character_slots(),
                        client_state().switch_request(),
                    ));
                }
                InterfaceEffect::OpenCharacterOverviewWindow => {
                    self.interface.open_window(CharacterOverviewWindow::new(
                        client_state().player_name(),
                        // TODO: Check that manually asserting is fine. Technically this window should only
                        // be open while the player is selected.
                        this_player().manually_asserted().base_level(),
                        // TODO: Check that manually asserting is fine. Technically this window should only
                        // be open while the player is selected.
                        this_player().manually_asserted().job_level(),
                    ));
                }
                InterfaceEffect::OpenHotbarWindow => {
                    self.interface.open_window(HotbarWindow::new(client_state().hotbar().slots()));
                }
                InterfaceEffect::OpenRespawnWindow => {
                    self.interface.open_window(RespawnWindow);
                }
                InterfaceEffect::OpenDialogWindow => {
                    self.interface.open_window(DialogWindow::new(client_state().dialog_window()));
                }
                InterfaceEffect::OpenFriendRequestWindow(friend) => {
                    self.interface.open_window(FriendRequestWindow::new(friend));
                }
                InterfaceEffect::OpenBuyCartWindow => {
                    self.interface.open_window(BuyCartWindow::new(client_state().buy_cart()));
                }
                InterfaceEffect::OpenBuyOrSellWindow(shop_id) => {
                    self.interface.open_window(BuyOrSellWindow::new(shop_id));
                }
                InterfaceEffect::OpenSellCartWindow => {
                    self.interface.open_window(SellCartWindow::new(client_state().sell_cart()));
                }
                InterfaceEffect::OpenMenuWindow => {
                    self.interface.open_window(MenuWindow);
                }
                InterfaceEffect::OpenInventoryWindow => {
                    self.interface.open_window(InventoryWindow::new(client_state().inventory().items()));
                }
                InterfaceEffect::OpenEquipmentWindow => {
                    self.interface.open_window(EquipmentWindow::new(client_state().inventory().items()));
                }
                InterfaceEffect::OpenSkillTreeWindow => {
                    self.interface.open_window(SkillTreeWindow::new(
                        client_state().skill_tree_window(),
                        client_state().skill_tree().layout(),
                        client_state().skill_tree().skills(),
                        this_player().manually_asserted().skill_points(),
                    ));
                }
                InterfaceEffect::OpenStatsWindow => {
                    self.interface.open_window(StatsWindow::new(this_player().manually_asserted()));
                }
                InterfaceEffect::OpenFriendListWindow => {
                    self.interface.open_window(FriendListWindow::new(
                        client_state().friend_list_window(),
                        client_state().friend_list(),
                    ));
                }
                InterfaceEffect::OpenGameSettingsWindow => {
                    self.interface.open_window(GameSettingsWindow::new(client_state().game_settings()));
                }
                InterfaceEffect::OpenInterfaceSettingsWindow => {
                    self.interface.open_window(InterfaceSettingsWindow::new(
                        client_state().interface_settings(),
                        client_state().interface_settings_capabilities(),
                    ));
                }
                InterfaceEffect::OpenGraphicsSettingsWindow => {
                    self.interface.open_window(GraphicsSettingsWindow::new(
                        client_state().graphics_settings(),
                        client_state().graphics_settings_capabilities(),
                    ));
                }
                InterfaceEffect::OpenAudioSettingsWindow => {
                    self.interface
                        .open_window(AudioSettingsWindow::new(client_state().audio_settings()));
                }
                InterfaceEffect::OpenBuyWindow => {
                    self.interface
                        .open_window(BuyWindow::new(client_state().shop_items(), client_state().buy_cart()));
                }
                InterfaceEffect::OpenChatWindow => {
                    self.interface
                        .open_window(ChatWindow::new(client_state().chat_window(), client_state().chat_messages()));
                }
                InterfaceEffect::OpenSellWindow => {
                    self.interface
                        .open_window(SellWindow::new(client_state().sell_items(), client_state().sell_cart()));
                }
                InterfaceEffect::OpenCharacterCreationWindow(slot) => {
                    self.interface
                        .open_window(CharacterCreationWindow::new(client_state().create_character_name(), slot));
                }
                #[cfg(feature = "debug")]
                InterfaceEffect::OpenMapsWindow => {
                    self.interface.open_window(MapsWindow);
                }
                #[cfg(feature = "debug")]
                InterfaceEffect::OpenCommandsWindow => {
                    self.interface.open_window(CommandsWindow);
                }
                #[cfg(feature = "debug")]
                InterfaceEffect::OpenThemeInspectorWindow => {
                    self.interface.open_window(ThemeInspectorWindow::new(
                        client_state().theme_inspector_window(),
                        client_state().menu_theme(),
                        client_state().in_game_theme(),
                        client_state().world_theme(),
                    ));
                }
                #[cfg(feature = "debug")]
                InterfaceEffect::OpenProfilerWindow => {
                    self.interface.open_window(ProfilerWindow::new(client_state().profiler_window()));
                }
                #[cfg(feature = "debug")]
                InterfaceEffect::OpenFrameInspectorWindow(measurement) => {
                    self.interface.open_window(FrameInspectorWindow::new(measurement));
                }
                #[cfg(feature = "debug")]
                InterfaceEffect::OpenPacketInspectorWindow => {
                    self.interface
                        .open_window(PacketInspectorWindow::new(client_state().packet_history()));
                }
                #[cfg(feature = "debug")]
                InterfaceEffect::OpenRenderOptionsWindow => {
                    self.interface
                        .open_window(RenderOptionsWindow::new(client_state().render_options()));
                }
            }
        }
    }
}
