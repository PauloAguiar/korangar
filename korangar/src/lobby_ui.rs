//! Lobby UI rendered with egui (login, server selection, character
//! selection, character creation).

use egui_wgpu::RendererOptions;
use winit::window::Window;

use crate::interface::cursor::MouseCursor;

// ── Public types ────────────────────────────────────────────────

/// Which lobby screen to display.
#[derive(Clone, Debug)]
pub(crate) enum LobbyScreen {
    Login,
    ServerSelection,
    CharacterSelection,
    CharacterCreation { slot: usize },
}

/// Data for the server selection screen.
#[derive(Clone, Default)]
pub(crate) struct ServerListEntry {
    pub name: String,
    pub user_count: u16,
}

/// Data for a single character slot.
#[derive(Clone)]
pub(crate) struct CharacterSlotEntry {
    pub character_id: u32,
    pub name: String,
    pub base_level: i16,
    pub job_level: i32,
    pub map_name: String,
}

/// Data passed into `update()` each frame.
pub(crate) struct LobbyData<'a> {
    pub services: &'a [(String, u32)], // (display_name, service_id)
    pub servers: &'a [ServerListEntry],
    pub character_slots: &'a [Option<CharacterSlotEntry>],
}

/// Actions produced by the lobby UI.
pub(crate) enum LobbyUiAction {
    LogIn {
        service_index: usize,
        username: String,
        password: String,
        remember_username: bool,
        remember_password: bool,
    },
    SelectServer {
        index: usize,
    },
    SelectCharacter {
        slot: usize,
    },
    CreateCharacter {
        slot: usize,
        name: String,
    },
    DeleteCharacter {
        character_id: u32,
    },
    SwitchCharacterSlot {
        origin: usize,
        destination: usize,
    },
    OpenCharacterCreation {
        slot: usize,
    },
    CancelCharacterCreation,
    LogOut,
}

// ── LobbyUi ─────────────────────────────────────────────────────

pub(crate) struct LobbyUi {
    egui_ctx: egui::Context,
    egui_winit_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    pending_output: Option<egui::FullOutput>,

    screen: LobbyScreen,

    // Login form state.
    username: String,
    password: String,
    remember_username: bool,
    remember_password: bool,
    selected_service: usize,

    // Character creation state.
    create_character_name: String,

    // Switch slot state.
    switch_origin: Option<usize>,

    // Cursor.
    cursor_texture_cache: hashbrown::HashMap<u64, egui::TextureId>,
}

#[allow(deprecated)]
impl LobbyUi {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat, window: &Window) -> Self {
        let egui_ctx = egui::Context::default();
        let egui_winit_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui_ctx.viewport_id(),
            window,
            None,
            None,
            None,
        );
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
            pending_output: None,
            screen: LobbyScreen::Login,
            username: String::new(),
            password: String::new(),
            remember_username: false,
            remember_password: false,
            selected_service: 0,
            create_character_name: String::new(),
            switch_origin: None,
            cursor_texture_cache: hashbrown::HashMap::new(),
        }
    }

    pub fn set_screen(&mut self, screen: LobbyScreen) {
        self.switch_origin = None;
        self.screen = screen;
    }

    pub fn set_login_form(&mut self, username: String, password: String, remember_username: bool, remember_password: bool, service_index: usize) {
        self.username = username;
        self.password = password;
        self.remember_username = remember_username;
        self.remember_password = remember_password;
        self.selected_service = service_index;
    }

    pub fn handle_event(&mut self, window: &Window, event: &winit::event::WindowEvent) -> egui_winit::EventResponse {
        self.egui_winit_state.on_window_event(window, event)
    }

    pub fn wants_pointer_input(&self) -> bool {
        self.egui_ctx.egui_is_using_pointer() || self.egui_ctx.egui_wants_pointer_input()
    }

    // ── Update ──────────────────────────────────────────────────

    pub fn update(
        &mut self,
        window: &Window,
        data: &LobbyData<'_>,
        cursor: &MouseCursor,
        cursor_scaling: f32,
        device: &wgpu::Device,
    ) -> Vec<LobbyUiAction> {
        let raw_input = self.egui_winit_state.take_egui_input(window);
        let mut actions = Vec::new();
        let screen = self.screen.clone();
        let mut username = std::mem::take(&mut self.username);
        let mut password = std::mem::take(&mut self.password);
        let mut remember_username = self.remember_username;
        let mut remember_password = self.remember_password;
        let mut selected_service = self.selected_service;
        let mut create_name = std::mem::take(&mut self.create_character_name);
        let mut switch_origin = self.switch_origin;

        let mut full_output = self.egui_ctx.run_ui(raw_input, |ctx| {
            ctx.set_visuals(egui::Visuals::dark());

            match &screen {
                LobbyScreen::Login => {
                    Self::render_login(ctx, &mut username, &mut password,
                        &mut remember_username, &mut remember_password,
                        &mut selected_service, data.services, &mut actions);
                }
                LobbyScreen::ServerSelection => {
                    Self::render_server_selection(ctx, data.servers, &mut actions);
                }
                LobbyScreen::CharacterSelection => {
                    Self::render_character_selection(ctx, data.character_slots, &mut switch_origin, &mut actions);
                }
                LobbyScreen::CharacterCreation { slot } => {
                    let slot = *slot;
                    Self::render_character_creation(ctx, slot, &mut create_name, &mut actions);
                }
            }

            // Render cursor.
            let sprites = cursor.get_cursor_sprites(cursor_scaling, None);
            if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                for (texture, off_x, off_y, w, h) in &sprites {
                    let tex_key = std::sync::Arc::as_ptr(texture) as u64;
                    let egui_tex = self.cursor_texture_cache.entry(tex_key).or_insert_with(|| {
                        self.egui_renderer.register_native_texture(
                            device,
                            texture.get_texture_view(),
                            wgpu::FilterMode::Linear,
                        )
                    });
                    let cursor_rect = egui::Rect::from_min_size(
                        egui::pos2(pos.x + off_x, pos.y + off_y),
                        egui::vec2(*w, *h),
                    );
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::new("lobby_cursor"),
                    ));
                    painter.image(
                        *egui_tex,
                        cursor_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
            }
        });

        // Write back form state.
        self.username = username;
        self.password = password;
        self.remember_username = remember_username;
        self.remember_password = remember_password;
        self.selected_service = selected_service;
        self.create_character_name = create_name;
        self.switch_origin = switch_origin;

        let platform_output = std::mem::take(&mut full_output.platform_output);
        self.egui_winit_state
            .handle_platform_output(window, platform_output);
        // Always hide the system cursor — we render our own game cursor via egui.
        window.set_cursor_visible(false);

        self.pending_output = Some(full_output);

        actions
    }

    // ── Draw ────────────────────────────────────────────────────

    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame_view: &wgpu::TextureView,
        window_size: [u32; 2],
    ) -> Option<wgpu::CommandBuffer> {
        let full_output = self.pending_output.take()?;
        let tris = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, image_delta) in &full_output.textures_delta.set {
            self.egui_renderer.update_texture(device, queue, *id, image_delta);
        }

        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: window_size,
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("lobby ui encoder"),
        });

        self.egui_renderer.update_buffers(device, queue, &mut encoder, &tris, &screen_descriptor);

        {
            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("lobby ui render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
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

        Some(encoder.finish())
    }

    // ── Screen renderers ────────────────────────────────────────

    fn render_login(
        ctx: &egui::Context,
        username: &mut String,
        password: &mut String,
        remember_username: &mut bool,
        remember_password: &mut bool,
        selected_service: &mut usize,
        services: &[(String, u32)],
        actions: &mut Vec<LobbyUiAction>,
    ) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ctx.content_rect().height() * 0.3);

                    egui::Frame::NONE
                        .fill(egui::Color32::from_black_alpha(200))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(20))
                        .show(ui, |ui| {
                            ui.set_width(350.0);

                            ui.label(egui::RichText::new("Login").size(20.0).color(egui::Color32::WHITE));
                            ui.add_space(12.0);

                            // Service selector.
                            if !services.is_empty() {
                                ui.label("Service");
                                let current_name = services.get(*selected_service)
                                    .map(|(n, _)| n.as_str())
                                    .unwrap_or("Select...");
                                egui::ComboBox::from_id_salt("service_select")
                                    .selected_text(current_name)
                                    .width(310.0)
                                    .show_ui(ui, |ui| {
                                        for (i, (name, _)) in services.iter().enumerate() {
                                            ui.selectable_value(selected_service, i, name);
                                        }
                                    });
                                ui.add_space(8.0);
                            }

                            // Username.
                            ui.label("Username");
                            let username_response = ui.add(
                                egui::TextEdit::singleline(username)
                                    .desired_width(310.0)
                                    .hint_text("Username"),
                            );

                            ui.add_space(4.0);

                            // Password.
                            ui.label("Password");
                            let password_response = ui.add(
                                egui::TextEdit::singleline(password)
                                    .desired_width(310.0)
                                    .hint_text("Password")
                                    .password(true),
                            );

                            ui.add_space(8.0);

                            // Remember checkboxes.
                            ui.horizontal(|ui| {
                                ui.checkbox(remember_username, "Remember username");
                                ui.checkbox(remember_password, "Remember password");
                            });

                            ui.add_space(12.0);

                            // Login button.
                            let can_login = !username.trim().is_empty() && !password.trim().is_empty();
                            let login_clicked = ui
                                .add_enabled(can_login, egui::Button::new("Log In").min_size(egui::vec2(310.0, 32.0)))
                                .clicked();

                            // Enter key handling.
                            let enter_pressed = username_response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                || password_response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                            if (login_clicked || enter_pressed) && can_login {
                                actions.push(LobbyUiAction::LogIn {
                                    service_index: *selected_service,
                                    username: username.clone(),
                                    password: password.clone(),
                                    remember_username: *remember_username,
                                    remember_password: *remember_password,
                                });
                            }
                        });
                });
            });
    }

    fn render_server_selection(
        ctx: &egui::Context,
        servers: &[ServerListEntry],
        actions: &mut Vec<LobbyUiAction>,
    ) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ctx.content_rect().height() * 0.3);

                    egui::Frame::NONE
                        .fill(egui::Color32::from_black_alpha(200))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(20))
                        .show(ui, |ui| {
                            ui.set_width(350.0);

                            ui.label(egui::RichText::new("Select Server").size(20.0).color(egui::Color32::WHITE));
                            ui.add_space(12.0);

                            for (i, server) in servers.iter().enumerate() {
                                let text = format!("{} ({} online)", server.name, server.user_count);
                                if ui.add(egui::Button::new(&text).min_size(egui::vec2(310.0, 28.0))).clicked() {
                                    actions.push(LobbyUiAction::SelectServer { index: i });
                                }
                                ui.add_space(4.0);
                            }

                            if servers.is_empty() {
                                ui.label(egui::RichText::new("No servers available.").italics());
                            }
                        });
                });
            });
    }

    fn render_character_selection(
        ctx: &egui::Context,
        slots: &[Option<CharacterSlotEntry>],
        switch_origin: &mut Option<usize>,
        actions: &mut Vec<LobbyUiAction>,
    ) {
        let card_width = 170.0;
        let card_height = 140.0;
        let spacing = 8.0;
        let cols = 5.min(slots.len().max(1));
        let grid_width = cols as f32 * card_width + (cols.saturating_sub(1)) as f32 * spacing;

        egui::Window::new("Select Character")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(grid_width + 40.0, 0.0)) // auto-height
            .frame(
                egui::Frame::NONE
                    .fill(egui::Color32::from_black_alpha(200))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    egui::Grid::new("char_grid")
                        .spacing(egui::vec2(spacing, spacing))
                        .show(ui, |ui| {
                            for (i, slot) in slots.iter().enumerate() {
                                if i > 0 && i % cols == 0 {
                                    ui.end_row();
                                }

                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(card_width, card_height),
                                    egui::Sense::click(),
                                );

                                let is_switch_origin = switch_origin.is_some_and(|o| o == i);
                                let hover_t = ctx.animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.15);

                                // Card background.
                                let bg = if is_switch_origin {
                                    egui::Color32::from_rgba_unmultiplied(80, 80, 200, 180)
                                } else {
                                    let base = 40 + (hover_t * 20.0) as u8;
                                    egui::Color32::from_rgba_unmultiplied(base, base, base, 200)
                                };
                                ui.painter().rect_filled(rect, 6.0, bg);
                                ui.painter().rect_stroke(rect, 6.0, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(40 + (hover_t * 40.0) as u8)), egui::StrokeKind::Inside);

                                if let Some(character) = slot {
                                    // Character info.
                                    ui.painter().text(egui::pos2(rect.center().x, rect.min.y + 15.0), egui::Align2::CENTER_TOP, &character.name,
                                        egui::FontId::proportional(15.0), egui::Color32::from_rgb(255, 200, 100));

                                    let info = format!("Base Lv {} / Job Lv {}", character.base_level, character.job_level);
                                    ui.painter().text(egui::pos2(rect.center().x, rect.min.y + 38.0), egui::Align2::CENTER_TOP,
                                        &info, egui::FontId::proportional(12.0), egui::Color32::from_white_alpha(200));

                                    let map_display = character.map_name.strip_suffix(".gat").unwrap_or(&character.map_name);
                                    ui.painter().text(egui::pos2(rect.center().x, rect.min.y + 58.0), egui::Align2::CENTER_TOP,
                                        map_display, egui::FontId::proportional(11.0), egui::Color32::from_white_alpha(140));

                                    if response.clicked() {
                                        if let Some(origin) = *switch_origin {
                                            if origin != i {
                                                actions.push(LobbyUiAction::SwitchCharacterSlot { origin, destination: i });
                                            }
                                            *switch_origin = None;
                                        } else {
                                            actions.push(LobbyUiAction::SelectCharacter { slot: i });
                                        }
                                    }

                                    response.context_menu(|ui| {
                                        if ui.button("Delete").clicked() {
                                            actions.push(LobbyUiAction::DeleteCharacter { character_id: character.character_id });
                                            ui.close();
                                        }
                                        if ui.button("Switch Slot").clicked() {
                                            *switch_origin = Some(i);
                                            ui.close();
                                        }
                                    });
                                } else {
                                    if is_switch_origin {
                                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Cancel Switch",
                                            egui::FontId::proportional(12.0), egui::Color32::from_white_alpha(180));
                                        if response.clicked() {
                                            *switch_origin = None;
                                        }
                                    } else if switch_origin.is_some() {
                                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Switch Here",
                                            egui::FontId::proportional(12.0), egui::Color32::from_white_alpha(160));
                                        if response.clicked() {
                                            let origin = switch_origin.unwrap();
                                            actions.push(LobbyUiAction::SwitchCharacterSlot { origin, destination: i });
                                            *switch_origin = None;
                                        }
                                    } else {
                                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Create Character",
                                            egui::FontId::proportional(12.0), egui::Color32::from_white_alpha(120));
                                        if response.clicked() {
                                            actions.push(LobbyUiAction::OpenCharacterCreation { slot: i });
                                        }
                                    }
                                }
                            }
                        });

                    ui.add_space(12.0);

                    if ui.add(egui::Button::new("Log Out").min_size(egui::vec2(120.0, 28.0))).clicked() {
                        actions.push(LobbyUiAction::LogOut);
                    }
                });
            });
    }

    fn render_character_creation(
        ctx: &egui::Context,
        slot: usize,
        name: &mut String,
        actions: &mut Vec<LobbyUiAction>,
    ) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ctx.content_rect().height() * 0.3);

                    egui::Frame::NONE
                        .fill(egui::Color32::from_black_alpha(200))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::same(20))
                        .show(ui, |ui| {
                            ui.set_width(350.0);

                            ui.label(egui::RichText::new("Create Character").size(20.0).color(egui::Color32::WHITE));
                            ui.add_space(12.0);

                            ui.label("Character Name");
                            let name_response = ui.add(
                                egui::TextEdit::singleline(name)
                                    .desired_width(310.0)
                                    .hint_text("4-24 characters")
                                    .char_limit(24),
                            );

                            ui.add_space(12.0);

                            let name_valid = name.trim().len() >= 4;

                            ui.horizontal(|ui| {
                                let create_clicked = ui
                                    .add_enabled(name_valid, egui::Button::new("Create").min_size(egui::vec2(150.0, 28.0)))
                                    .clicked();

                                let enter_pressed = name_response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                                if create_clicked || (enter_pressed && name_valid) {
                                    actions.push(LobbyUiAction::CreateCharacter {
                                        slot,
                                        name: name.trim().to_owned(),
                                    });
                                }

                                if ui.add(egui::Button::new("Cancel").min_size(egui::vec2(150.0, 28.0))).clicked() {
                                    actions.push(LobbyUiAction::CancelCharacterCreation);
                                }
                            });
                        });
                });
            });
    }
}
