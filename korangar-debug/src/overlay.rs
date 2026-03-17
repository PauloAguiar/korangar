use std::time::{Duration, Instant};

pub use ::egui;

use egui::Color32;
use egui_wgpu::{RendererOptions, ScreenDescriptor};
use wgpu::{
    CommandBuffer, CommandEncoderDescriptor, Device, LoadOp, Operations, Queue, RenderPassColorAttachment, RenderPassDescriptor, StoreOp,
    TextureFormat, TextureView,
};
use winit::event::WindowEvent;
use winit::window::Window;

use crate::profiling::{FrameData, Profiler};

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

/// Pre-fetched profiler data for a single thread, ready for rendering.
pub struct ProfilerFrameData {
    pub thread_name: &'static str,
    pub frames: Vec<FrameData>,
    pub longest_frame: Duration,
}

pub struct DebugOverlay {
    egui_ctx: egui::Context,
    egui_winit_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    visible: bool,
    pub show_map_details: bool,
    wants_pointer: bool,
    wants_keyboard: bool,
    overlay_time_ms: f64,
    selected_profiler_thread: usize,
}

impl DebugOverlay {
    pub fn new(device: &Device, surface_format: TextureFormat, window: &Window) -> Self {
        let egui_ctx = egui::Context::default();
        let mut style = (*egui_ctx.global_style()).clone();
        style.interaction.selectable_labels = false;
        egui_ctx.set_global_style(style);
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
            wants_pointer: false,
            wants_keyboard: false,
            overlay_time_ms: 0.0,
            selected_profiler_thread: 0,
        }
    }

    pub fn handle_event(&mut self, window: &Window, event: &WindowEvent) -> egui_winit::EventResponse {
        self.egui_winit_state.on_window_event(window, event)
    }

    /// Render the debug overlay.
    ///
    /// `profiler_threads` provides pre-fetched frame data for each profiler thread.
    ///
    /// `app_sections` is called inside the main Debug window for
    /// application-specific sections (e.g. render options).
    ///
    /// `app_windows` is called at the top level of the egui context for
    /// additional windows (e.g. map details editor).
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
        profiler_threads: &[ProfilerFrameData],
        mut app_sections: impl FnMut(&mut egui::Ui),
        mut app_windows: impl FnMut(&egui::Context, &mut bool),
    ) -> CommandBuffer {
        let overlay_start = Instant::now();

        let overlay_time_ms = self.overlay_time_ms;
        let selected_thread = &mut self.selected_profiler_thread;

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
                    Self::render_performance_section(ui, current_fps, overlay_time_ms, profiler_threads, selected_thread);
                    Self::render_renderer_info_section(ui, renderer_info);
                    app_sections(ui);
                    Self::render_map_section(ui, map_info, &mut show_map_details);
                });

            app_windows(ctx, &mut show_map_details);
        });

        self.show_map_details = show_map_details;
        self.wants_pointer = self.egui_ctx.egui_wants_pointer_input();
        self.wants_keyboard = self.egui_ctx.egui_wants_keyboard_input();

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

        self.overlay_time_ms = overlay_start.elapsed().as_secs_f64() * 1000.0;

        command_buffer
    }

    fn render_performance_section(
        ui: &mut egui::Ui,
        current_fps: usize,
        overlay_time_ms: f64,
        profiler_threads: &[ProfilerFrameData],
        selected_thread: &mut usize,
    ) {
        egui::CollapsingHeader::new("Performance")
            .default_open(true)
            .show(ui, |ui| {
                // Use the selected thread's frame data for the summary stats
                let active = profiler_threads.get(*selected_thread);

                if let Some(data) = active {
                    let (avg_ms, min_ms, max_ms) = if data.frames.is_empty() {
                        (0.0, 0.0, 0.0)
                    } else {
                        let times: Vec<f64> = data.frames.iter().map(|f| f.total_time.as_secs_f64() * 1000.0).collect();
                        let avg = times.iter().sum::<f64>() / times.len() as f64;
                        let min = times.iter().copied().fold(f64::INFINITY, f64::min);
                        let max = times.iter().copied().fold(0.0f64, f64::max);
                        (avg, min, max)
                    };

                    ui.horizontal(|ui| {
                        ui.strong(format!("{current_fps} FPS"));
                        ui.separator();
                        ui.label(format!("avg {avg_ms:.1}ms  min {min_ms:.1}ms  max {max_ms:.1}ms"));
                    });
                } else {
                    ui.label("No profiler data");
                }

                ui.add_space(4.0);

                // Frame time graph from profiler data
                Self::render_frame_graph(ui, profiler_threads, selected_thread);

                ui.add_space(4.0);

                // Profiler controls
                ui.horizontal(|ui| {
                    ui.label("Thread:");
                    for (i, thread) in profiler_threads.iter().enumerate() {
                        if ui.selectable_label(*selected_thread == i, thread.thread_name).clicked() {
                            *selected_thread = i;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    let mut halted = Profiler::get_halted();
                    if ui.checkbox(&mut halted, "Halt profiler").changed() {
                        Profiler::set_halted(halted);
                    }
                    ui.separator();
                    ui.label(format!("Overlay: {overlay_time_ms:.2}ms"));
                });
            });
    }

    fn render_frame_graph(
        ui: &mut egui::Ui,
        profiler_threads: &[ProfilerFrameData],
        selected_thread: &mut usize,
    ) {
        let graph_height = 100.0;
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), graph_height), egui::Sense::hover());
        let rect = response.rect;

        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        let Some(data) = profiler_threads.get(*selected_thread) else {
            return;
        };

        if data.frames.is_empty() {
            return;
        }

        let max_frame_ms = data.longest_frame.as_secs_f64() * 1000.0;
        if max_frame_ms <= 0.0 {
            return;
        }

        // Target lines
        let target_lines = [
            (16.667, "60fps", Color32::from_rgb(80, 180, 80)),
            (33.333, "30fps", Color32::from_rgb(180, 180, 80)),
        ];

        for (target_ms, label, color) in target_lines {
            let y_frac = 1.0 - (target_ms / max_frame_ms).min(1.0);
            let y = rect.top() + y_frac as f32 * rect.height();
            if y > rect.top() {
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
        }

        let frame_count = data.frames.len();
        let bar_width = rect.width() / Profiler::SAVED_FRAME_COUNT as f32;

        // Draw stacked bars for each frame using measurement breakdown
        for (i, frame) in data.frames.iter().enumerate() {
            let x = rect.left() + i as f32 * bar_width;
            let mut y_offset = 0.0f32;

            for (name, duration) in &frame.frame_times {
                let ms = duration.as_secs_f64() * 1000.0;
                let height_frac = (ms / max_frame_ms) as f32;
                let bar_height = height_frac * rect.height();

                let bar_top = rect.bottom() - y_offset - bar_height;
                let bar_bottom = rect.bottom() - y_offset;

                let color = measurement_color(name);

                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(x, bar_top), egui::pos2(x + bar_width, bar_bottom)),
                    0.0,
                    color,
                );

                y_offset += bar_height;
            }
        }

        // Tooltip on hover
        if let Some(hover_pos) = response.hover_pos() {
            let rel_x = hover_pos.x - rect.left();
            let index = ((rel_x / bar_width) as usize).min(frame_count.saturating_sub(1));

            if index < frame_count {
                let frame = &data.frames[index];
                let total_ms = frame.total_time.as_secs_f64() * 1000.0;

                let mut tooltip = format!("Frame {index}: {total_ms:.2}ms total\n");
                for (name, duration) in &frame.frame_times {
                    let ms = duration.as_secs_f64() * 1000.0;
                    tooltip.push_str(&format!("  {name}: {ms:.2}ms\n"));
                }

                response.clone().on_hover_text(tooltip);
            }
        }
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
                if ui
                    .button(if *show_map_details {
                        "Close Map Details"
                    } else {
                        "Open Map Details"
                    })
                    .clicked()
                {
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

    /// Returns true if egui wanted pointer input as of the last frame.
    pub fn wants_pointer_input(&self) -> bool {
        self.wants_pointer
    }

    /// Returns true if egui wanted keyboard input as of the last frame.
    pub fn wants_keyboard_input(&self) -> bool {
        self.wants_keyboard
    }
}

/// Generate a deterministic color for a measurement name using the golden
/// ratio conjugate, matching the existing profiler window's color scheme.
fn measurement_color(name: &str) -> Color32 {
    let mut hash: u32 = 0;
    for byte in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    let hue = (hash as f32 * 0.618_033_988) % 1.0;
    let (r, g, b) = hsv_to_rgb(hue, 0.6, 0.85);
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    match i % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}
