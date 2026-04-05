//! Non-debug game UI rendered with egui.
//!
//! Currently shows a status effect bar at the top-right of the screen.
//! Each effect is a colored square (buff=green, debuff=red, toggle=blue)
//! with a hover tooltip showing name, category, description, and time.

use egui_wgpu::RendererOptions;
use winit::window::Window;

use crate::world::StateIconCategory;

/// Data for a single active status effect, pre-resolved from the library.
pub(crate) struct StatusEffectData {
    pub name: String,
    pub category: StateIconCategory,
    pub description: Vec<String>,
    pub remaining_secs: f32,
    pub duration_secs: f32,
}

/// Non-debug game UI overlay backed by its own egui context.
pub(crate) struct GameUi {
    egui_ctx: egui::Context,
    egui_winit_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    wants_pointer: bool,
}

impl GameUi {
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
            wants_pointer: false,
        }
    }

    /// Forward a winit event to the egui input layer.
    pub fn handle_event(&mut self, window: &Window, event: &winit::event::WindowEvent) -> egui_winit::EventResponse {
        self.egui_winit_state.on_window_event(window, event)
    }

    /// Whether the game UI is currently consuming pointer input (hover/click on a tooltip).
    pub fn wants_pointer_input(&self) -> bool {
        self.wants_pointer
    }

    /// Render the game UI and return a GPU command buffer.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        window: &Window,
        frame_view: &wgpu::TextureView,
        window_size: [u32; 2],
        effects: &[StatusEffectData],
    ) -> wgpu::CommandBuffer {
        let raw_input = self.egui_winit_state.take_egui_input(window);

        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            Self::render_status_bar(ctx, effects);
        });

        self.wants_pointer = self.egui_ctx.is_using_pointer() || self.egui_ctx.wants_pointer_input();

        self.egui_winit_state
            .handle_platform_output(window, full_output.platform_output);

        let tris = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, image_delta) in &full_output.textures_delta.set {
            self.egui_renderer.update_texture(device, queue, *id, image_delta);
        }

        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: window_size,
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("game ui command encoder"),
        });

        self.egui_renderer
            .update_buffers(device, queue, &mut encoder, &tris, &screen_descriptor);

        {
            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("game ui render pass"),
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

        encoder.finish()
    }

    fn render_status_bar(ctx: &egui::Context, effects: &[StatusEffectData]) {
        if effects.is_empty() {
            return;
        }

        let frame = egui::Frame::NONE
            .fill(egui::Color32::from_black_alpha(120))
            .corner_radius(4.0)
            .inner_margin(egui::Margin::same(4));

        egui::Window::new("status_effects")
            .title_bar(false)
            .resizable(false)
            .default_pos(egui::pos2(ctx.screen_rect().right() - 200.0, 10.0))
            .frame(frame)
            .movable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for effect in effects {
                        let color = match effect.category {
                            StateIconCategory::Buff => egui::Color32::from_rgb(60, 180, 80),
                            StateIconCategory::Debuff => egui::Color32::from_rgb(200, 60, 60),
                            StateIconCategory::Toggle => egui::Color32::from_rgb(60, 120, 200),
                            StateIconCategory::Unknown => egui::Color32::from_rgb(150, 150, 150),
                        };

                        let icon_size = egui::vec2(24.0, 24.0);
                        let (rect, response) = ui.allocate_exact_size(icon_size, egui::Sense::hover());

                        // Draw the colored icon square.
                        ui.painter().rect_filled(rect, 3.0, color);

                        // Draw first letter of name as a label inside the square.
                        let initial = effect.name.chars().next().unwrap_or('?').to_string();
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            &initial,
                            egui::FontId::proportional(14.0),
                            egui::Color32::WHITE,
                        );

                        // Draw remaining time as a small progress bar under the icon.
                        if effect.duration_secs > 0.0 {
                            let fraction = (effect.remaining_secs / effect.duration_secs).clamp(0.0, 1.0);
                            let bar_rect = egui::Rect::from_min_size(
                                egui::pos2(rect.min.x, rect.max.y),
                                egui::vec2(icon_size.x * fraction, 2.0),
                            );
                            ui.painter().rect_filled(bar_rect, 0.0, egui::Color32::WHITE);
                        }

                        // Hover tooltip with full info.
                        response.on_hover_ui(|ui| {
                            ui.set_max_width(300.0);

                            let category_label = match effect.category {
                                StateIconCategory::Buff => "Buff",
                                StateIconCategory::Debuff => "Debuff",
                                StateIconCategory::Toggle => "Toggle",
                                StateIconCategory::Unknown => "Unknown",
                            };

                            ui.horizontal(|ui| {
                                ui.strong(&effect.name);
                                ui.weak(format!("({})", category_label));
                            });

                            if effect.duration_secs > 0.0 {
                                let mins = (effect.remaining_secs / 60.0) as u32;
                                let secs = (effect.remaining_secs % 60.0) as u32;
                                ui.label(format!("Time remaining: {}:{:02}", mins, secs));
                            }

                            if !effect.description.is_empty() {
                                ui.separator();
                                for line in &effect.description {
                                    ui.label(line);
                                }
                            }
                        });
                    }
                });
            });
    }
}
