use std::collections::VecDeque;
use std::time::Instant;

pub use ::egui;

use egui::Color32;
use egui_wgpu::{RendererOptions, ScreenDescriptor};
use wgpu::{
    CommandBuffer, CommandEncoderDescriptor, Device, LoadOp, Operations, Queue, RenderPassColorAttachment, RenderPassDescriptor, StoreOp,
    TextureFormat, TextureView,
};
use winit::event::WindowEvent;
use winit::window::Window;

const FRAME_TIME_HISTORY_SIZE: usize = 240;

pub struct RendererInfo {
    pub adapter_name: String,
    pub backend: String,
    pub driver: String,
    pub driver_info: String,
    pub device_type: String,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub surface_format: String,
}

pub struct MapInfo {
    pub ground_file: String,
    pub gat_file: String,
    pub version: String,
    pub object_count: usize,
    pub light_source_count: usize,
    pub sound_source_count: usize,
    pub effect_source_count: usize,
    pub entity_count: usize,
    pub ground_item_count: usize,
    pub water_settings: Option<WaterSettingsInfo>,
    pub light_settings: LightSettingsInfo,
}

pub struct WaterSettingsInfo {
    pub water_level: Option<f32>,
    pub water_type: Option<i32>,
    pub wave_height: Option<f32>,
    pub wave_speed: Option<f32>,
    pub wave_pitch: Option<f32>,
    pub texture_cycling_interval: Option<u32>,
}

pub struct LightSettingsInfo {
    pub light_longitude: Option<i32>,
    pub light_latitude: Option<i32>,
    pub diffuse_color: Option<[f32; 3]>,
    pub ambient_color: Option<[f32; 3]>,
    pub shadow_map_alpha: Option<f32>,
}

pub struct DebugOverlay {
    egui_ctx: egui::Context,
    egui_winit_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    visible: bool,
    pub show_map_details: bool,
    frame_times: VecDeque<f64>,
    overlay_times: VecDeque<f64>,
    last_frame_instant: Instant,
}

impl DebugOverlay {
    pub fn new(device: &Device, surface_format: TextureFormat, window: &Window) -> Self {
        let egui_ctx = egui::Context::default();
        let egui_winit_state = egui_winit::State::new(egui_ctx.clone(), egui_ctx.viewport_id(), window, None, None, None);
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
            visible: false,
            show_map_details: false,
            frame_times: VecDeque::with_capacity(FRAME_TIME_HISTORY_SIZE),
            overlay_times: VecDeque::with_capacity(FRAME_TIME_HISTORY_SIZE),
            last_frame_instant: Instant::now(),
        }
    }

    pub fn handle_event(&mut self, window: &Window, event: &WindowEvent) -> egui_winit::EventResponse {
        self.egui_winit_state.on_window_event(window, event)
    }

    fn record_frame_time(&mut self) {
        let now = Instant::now();
        let delta = now.duration_since(self.last_frame_instant).as_secs_f64();
        self.last_frame_instant = now;

        if self.frame_times.len() >= FRAME_TIME_HISTORY_SIZE {
            self.frame_times.pop_front();
        }
        self.frame_times.push_back(delta);
    }

    fn record_overlay_time(&mut self, duration: f64) {
        if self.overlay_times.len() >= FRAME_TIME_HISTORY_SIZE {
            self.overlay_times.pop_front();
        }
        self.overlay_times.push_back(duration);
    }

    /// Render the debug overlay.
    ///
    /// `app_sections` is called inside the main Debug window for
    /// application-specific sections (e.g. render options).
    ///
    /// `app_windows` is called at the top level of the egui context for
    /// additional windows (e.g. map details editor). The bool reference
    /// `show_map_details` is provided so the caller can create the window
    /// conditionally.
    pub fn render(
        &mut self,
        device: &Device,
        queue: &Queue,
        window: &Window,
        frame_view: &TextureView,
        screen_size: [u32; 2],
        current_fps: usize,
        renderer_info: &RendererInfo,
        map_info: Option<&MapInfo>,
        mut app_sections: impl FnMut(&mut egui::Ui),
        mut app_windows: impl FnMut(&egui::Context, &mut bool),
    ) -> CommandBuffer {
        self.record_frame_time();

        let overlay_start = Instant::now();

        let frame_times = &self.frame_times;
        let overlay_avg_ms = if self.overlay_times.is_empty() {
            0.0
        } else {
            let sum: f64 = self.overlay_times.iter().sum();
            sum / self.overlay_times.len() as f64 * 1000.0
        };

        let raw_input = self.egui_winit_state.take_egui_input(window);
        let default_height = screen_size[1] as f32 * 0.85;
        let mut show_map_details = self.show_map_details;

        #[expect(deprecated)]
        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            egui::Window::new("Debug")
                .default_width(340.0)
                .default_height(default_height)
                .resizable(true)
                .constrain(false)
                .vscroll(true)
                .show(ctx, |ui| {
                    Self::render_performance_section(ui, frame_times, current_fps, overlay_avg_ms);
                    Self::render_renderer_info_section(ui, renderer_info);
                    app_sections(ui);
                    Self::render_map_section(ui, map_info, &mut show_map_details);
                });

            app_windows(ctx, &mut show_map_details);
        });

        self.show_map_details = show_map_details;

        self.egui_winit_state.handle_platform_output(window, full_output.platform_output);

        let tris = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, image_delta) in &full_output.textures_delta.set {
            self.egui_renderer.update_texture(device, queue, *id, image_delta);
        }

        let screen_descriptor = ScreenDescriptor {
            size_in_pixels: screen_size,
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("egui command encoder"),
        });

        self.egui_renderer.update_buffers(device, queue, &mut encoder, &tris, &screen_descriptor);

        {
            let render_pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("egui render pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: frame_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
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

        let command_buffer = encoder.finish();

        let overlay_duration = overlay_start.elapsed().as_secs_f64();
        self.record_overlay_time(overlay_duration);

        command_buffer
    }

    fn render_performance_section(ui: &mut egui::Ui, frame_times: &VecDeque<f64>, current_fps: usize, overlay_avg_ms: f64) {
        egui::CollapsingHeader::new("Performance")
            .default_open(true)
            .show(ui, |ui| {
                let (avg_ms, min_ms, max_ms) = if frame_times.is_empty() {
                    (0.0, 0.0, 0.0)
                } else {
                    let sum: f64 = frame_times.iter().sum();
                    let avg = sum / frame_times.len() as f64;
                    let min = frame_times.iter().copied().fold(f64::INFINITY, f64::min);
                    let max = frame_times.iter().copied().fold(0.0f64, f64::max);
                    (avg * 1000.0, min * 1000.0, max * 1000.0)
                };

                ui.horizontal(|ui| {
                    ui.strong(format!("{current_fps} FPS"));
                    ui.separator();
                    ui.label(format!("avg {avg_ms:.1}ms  min {min_ms:.1}ms  max {max_ms:.1}ms"));
                });

                ui.add_space(4.0);

                let graph_height = 80.0;
                let (response, painter) =
                    ui.allocate_painter(egui::vec2(ui.available_width(), graph_height), egui::Sense::hover());
                let rect = response.rect;

                painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

                if frame_times.len() >= 2 {
                    let max_graph_ms = 40.0f64;
                    let target_lines = [
                        (16.667, "60", Color32::from_rgb(80, 180, 80)),
                        (33.333, "30", Color32::from_rgb(180, 180, 80)),
                    ];

                    for (target_ms, label, color) in target_lines {
                        let y_frac = 1.0 - (target_ms / max_graph_ms).min(1.0);
                        let y = rect.top() + y_frac as f32 * rect.height();
                        painter.line_segment(
                            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                            egui::Stroke::new(1.0, color.gamma_multiply(0.4)),
                        );
                        painter.text(
                            egui::pos2(rect.right() - 2.0, y - 2.0),
                            egui::Align2::RIGHT_BOTTOM,
                            label,
                            egui::FontId::proportional(9.0),
                            color.gamma_multiply(0.6),
                        );
                    }

                    let bar_count = frame_times.len();
                    let bar_width = rect.width() / FRAME_TIME_HISTORY_SIZE as f32;

                    for (i, &frame_time) in frame_times.iter().enumerate() {
                        let ms = frame_time * 1000.0;
                        let height_frac = (ms / max_graph_ms).min(1.0) as f32;

                        let x = rect.left() + i as f32 * bar_width;
                        let bar_top = rect.bottom() - height_frac * rect.height();

                        let color = if ms < 16.667 {
                            Color32::from_rgb(100, 200, 100)
                        } else if ms < 33.333 {
                            Color32::from_rgb(200, 200, 60)
                        } else {
                            Color32::from_rgb(220, 80, 80)
                        };

                        painter.rect_filled(
                            egui::Rect::from_min_max(egui::pos2(x, bar_top), egui::pos2(x + bar_width, rect.bottom())),
                            0.0,
                            color,
                        );
                    }

                    if let Some(hover_pos) = response.hover_pos() {
                        let rel_x = hover_pos.x - rect.left();
                        let index = ((rel_x / bar_width) as usize).min(bar_count.saturating_sub(1));

                        if index < bar_count {
                            let ms = frame_times[index] * 1000.0;
                            let fps = if frame_times[index] > 0.0 {
                                1.0 / frame_times[index]
                            } else {
                                0.0
                            };
                            response.clone().on_hover_text(format!("{ms:.2}ms ({fps:.0} fps)"));
                        }
                    }
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Overlay cost:");
                    ui.strong(format!("{overlay_avg_ms:.2}ms"));
                });
            });
    }

    fn render_renderer_info_section(ui: &mut egui::Ui, info: &RendererInfo) {
        egui::CollapsingHeader::new("Renderer")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("renderer_info_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Adapter");
                        ui.strong(&info.adapter_name);
                        ui.end_row();

                        ui.label("Backend");
                        ui.strong(&info.backend);
                        ui.end_row();

                        ui.label("Device type");
                        ui.strong(&info.device_type);
                        ui.end_row();

                        ui.label("Driver");
                        ui.strong(&info.driver);
                        ui.end_row();

                        if !info.driver_info.is_empty() {
                            ui.label("Driver info");
                            ui.strong(&info.driver_info);
                            ui.end_row();
                        }

                        ui.label("Surface format");
                        ui.strong(&info.surface_format);
                        ui.end_row();

                        ui.label("Viewport");
                        ui.strong(format!("{}x{}", info.viewport_width, info.viewport_height));
                        ui.end_row();
                    });
            });
    }

    fn render_map_section(ui: &mut egui::Ui, map_info: Option<&MapInfo>, show_map_details: &mut bool) {
        egui::CollapsingHeader::new("Map")
            .default_open(false)
            .show(ui, |ui| {
                let Some(info) = map_info else {
                    ui.label("No map loaded");
                    return;
                };

                egui::Grid::new("map_info_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Ground file");
                        ui.strong(&info.ground_file);
                        ui.end_row();

                        ui.label("GAT file");
                        ui.strong(&info.gat_file);
                        ui.end_row();

                        ui.label("Version");
                        ui.strong(&info.version);
                        ui.end_row();

                        ui.label("Resources");
                        ui.strong(format!(
                            "{} obj, {} lights, {} snd, {} fx",
                            info.object_count, info.light_source_count, info.sound_source_count, info.effect_source_count
                        ));
                        ui.end_row();

                        ui.label("Entities");
                        ui.strong(format!("{} entities, {} items", info.entity_count, info.ground_item_count));
                        ui.end_row();
                    });

                ui.add_space(4.0);
                if ui.button(if *show_map_details { "Close Map Details" } else { "Open Map Details" }).clicked() {
                    *show_map_details = !*show_map_details;
                }
            });
    }

    pub fn toggle_visibility(&mut self) {
        self.visible = !self.visible;
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }
}
