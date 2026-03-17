use std::collections::VecDeque;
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
    pub resource_name: String,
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

/// How many seconds of frame history to keep for the graph.
const GRAPH_HISTORY_SECONDS: f64 = 10.0;
/// A load event passed from the async loader for display in the overlay.
pub struct LoaderEvent {
    /// When the load started, as seconds since some epoch.
    pub start_time_secs: f64,
    /// Duration of the load in milliseconds.
    pub duration_ms: f64,
    /// Category (e.g. "Map", "Animation", "ItemSprite").
    pub category: String,
    /// GRF file path or resource description.
    pub resource: String,
    /// Whether the load succeeded.
    pub success: bool,
    /// Whether the load has completed.
    pub completed: bool,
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
    /// Frame times in ms for the last GRAPH_HISTORY_SECONDS, used for the FPS graph.
    frame_time_history: VecDeque<f64>,
    /// Running total of time in the history buffer, in ms.
    frame_time_history_total: f64,
    /// User-adjustable graph height.
    graph_height: f32,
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
            frame_time_history: VecDeque::new(),
            frame_time_history_total: 0.0,
            graph_height: 80.0,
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
        loader_events: &[LoaderEvent],
        mut app_sections: impl FnMut(&mut egui::Ui),
        mut app_windows: impl FnMut(&egui::Context, &mut bool),
    ) -> CommandBuffer {
        let overlay_start = Instant::now();

        // Record the latest frame time only when the profiler is not paused
        if !Profiler::get_halted() {
            if let Some(main_thread) = profiler_threads.first() {
                if let Some(last_frame) = main_thread.frames.last() {
                    let ms = last_frame.total_time.as_secs_f64() * 1000.0;
                    self.frame_time_history.push_back(ms);
                    self.frame_time_history_total += ms;

                    // Evict entries older than the time window
                    let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
                    while self.frame_time_history_total > window_ms {
                        if let Some(old) = self.frame_time_history.pop_front() {
                            self.frame_time_history_total -= old;
                        } else {
                            break;
                        }
                    }
                }
            }
        }

        let overlay_time_ms = self.overlay_time_ms;
        let selected_thread = &mut self.selected_profiler_thread;
        let frame_time_history = &self.frame_time_history;
        let graph_height = &mut self.graph_height;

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
                    Self::render_performance_section(ui, current_fps, overlay_time_ms, profiler_threads, selected_thread, frame_time_history, graph_height, loader_events);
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
        frame_time_history: &VecDeque<f64>,
        graph_height: &mut f32,
        loader_events: &[LoaderEvent],
    ) {
        egui::CollapsingHeader::new("Performance")
            .default_open(true)
            .show(ui, |ui| {
                // Controls bar
                ui.horizontal(|ui| {
                    for (i, thread) in profiler_threads.iter().enumerate() {
                        if ui.selectable_label(*selected_thread == i, thread.thread_name).clicked() {
                            *selected_thread = i;
                        }
                    }
                    ui.separator();
                    let halted = Profiler::get_halted();
                    let label = if halted { "Resume" } else { "Pause" };
                    if ui.button(label).clicked() {
                        Profiler::set_halted(!halted);
                    }
                });

                let Some(data) = profiler_threads.get(*selected_thread) else {
                    ui.label("No profiler data");
                    return;
                };

                let is_main_thread = *selected_thread == 0;

                if is_main_thread {
                    Self::render_main_thread_view(ui, current_fps, overlay_time_ms, data, frame_time_history, graph_height);
                } else {
                    Self::render_loader_thread_view(ui, loader_events);
                }
            });
    }

    fn render_main_thread_view(
        ui: &mut egui::Ui,
        current_fps: usize,
        overlay_time_ms: f64,
        data: &ProfilerFrameData,
        frame_time_history: &VecDeque<f64>,
        graph_height: &mut f32,
    ) {
        if data.frames.is_empty() {
            ui.label("Waiting for frames...");
            return;
        }

        // Headline stats
        let (avg, min, max, p99) = if frame_time_history.is_empty() {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            let n = frame_time_history.len() as f64;
            let avg = frame_time_history.iter().sum::<f64>() / n;
            let min = frame_time_history.iter().copied().fold(f64::INFINITY, f64::min);
            let max = frame_time_history.iter().copied().fold(0.0f64, f64::max);

            let mut sorted: Vec<f64> = frame_time_history.iter().copied().collect();
            sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
            let p99 = sorted.get(sorted.len() / 100).copied().unwrap_or(max);
            (avg, min, max, p99)
        };

        ui.horizontal(|ui| {
            ui.strong(format!("{current_fps} FPS"));
            ui.separator();
            ui.label(format!("{avg:.1}ms avg"));
            ui.separator();
            ui.label(format!("{min:.1} / {max:.1}ms"));
            ui.separator();
            ui.weak(format!("1%: {p99:.1}ms"));
        });

        ui.add_space(2.0);

        // FPS line graph
        Self::render_fps_graph(ui, frame_time_history, graph_height);

        ui.add_space(4.0);

        // Frame breakdown bar
        Self::render_frame_breakdown(ui, &data.frames);

        ui.add_space(2.0);

        // Measurement statistics table
        Self::render_stats_table(ui, data);

        ui.add_space(2.0);
        ui.weak(format!("Overlay: {overlay_time_ms:.2}ms"));
    }

    fn render_loader_thread_view(ui: &mut egui::Ui, events: &[LoaderEvent]) {
        if events.is_empty() {
            ui.label("No load events recorded");
            return;
        }

        ui.label(format!("{} events", events.len()));
        ui.add_space(2.0);

        egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
            egui::Grid::new("loader_events_grid")
                .num_columns(4)
                .spacing([6.0, 2.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("Time");
                    ui.strong("Duration");
                    ui.strong("Type");
                    ui.strong("Resource");
                    ui.end_row();

                    for event in events.iter().rev() {
                        // Timestamp as mm:ss.mmm
                        let mins = (event.start_time_secs / 60.0) as u32;
                        let secs = (event.start_time_secs % 60.0).floor() as u32;
                        let millis = ((event.start_time_secs % 1.0) * 1000.0) as u32;
                        ui.label(format!("{mins:02}:{secs:02}.{millis:03}"));

                        // Duration, color-coded
                        let dur_color = if !event.success {
                            Color32::from_rgb(255, 60, 60)
                        } else if event.duration_ms > 500.0 {
                            Color32::from_rgb(255, 100, 100)
                        } else if event.duration_ms > 100.0 {
                            Color32::from_rgb(255, 220, 60)
                        } else {
                            Color32::from_rgb(180, 180, 180)
                        };
                        let status = if event.success { "" } else { " FAIL" };
                        ui.colored_label(dur_color, format!("{:.1}ms{status}", event.duration_ms));

                        // Category
                        ui.label(&event.category);

                        // Resource name (truncated by chars, full on hover)
                        let char_count = event.resource.chars().count();
                        let display_name = if char_count > 30 {
                            let suffix: String = event.resource.chars().skip(char_count - 27).collect();
                            format!("...{suffix}")
                        } else {
                            event.resource.clone()
                        };
                        let response = ui.label(display_name);
                        if char_count > 30 {
                            response.on_hover_text(&event.resource);
                        }

                        ui.end_row();
                    }
                });
        });
    }

    /// FPS line graph with a fixed time window on the x-axis.
    /// Y-axis shows FPS (higher = better = higher on chart).
    /// Bottom edge is draggable to resize.
    fn render_fps_graph(ui: &mut egui::Ui, history: &VecDeque<f64>, graph_height: &mut f32) {
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), *graph_height), egui::Sense::hover());
        let rect = response.rect;

        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        if history.len() < 2 {
            return;
        }

        // Y-axis: FPS, capped at 240 for readability
        let max_fps = 240.0f64;

        // Reference lines at common targets
        for (target_fps, label, color) in [
            (30.0, "30", Color32::from_rgb(200, 180, 60)),
            (60.0, "60", Color32::from_rgb(80, 180, 80)),
            (120.0, "120", Color32::from_rgb(80, 140, 180)),
        ] {
            let y = rect.bottom() - (target_fps / max_fps) as f32 * rect.height();
            if y > rect.top() + 5.0 {
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    egui::Stroke::new(1.0, color.gamma_multiply(0.3)),
                );
                painter.text(
                    egui::pos2(rect.left() + 2.0, y - 1.0),
                    egui::Align2::LEFT_BOTTOM,
                    label,
                    egui::FontId::proportional(8.0),
                    color.gamma_multiply(0.5),
                );
            }
        }

        // Build points right-to-left using cumulative time.
        let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
        let pixels_per_ms = rect.width() as f64 / window_ms;

        let mut cumulative_ms = 0.0;
        let mut points: Vec<(egui::Pos2, f64)> = Vec::with_capacity(history.len());

        for &ms in history.iter().rev() {
            let x = rect.right() - (cumulative_ms * pixels_per_ms) as f32;
            if x < rect.left() {
                break;
            }
            let fps = if ms > 0.0 { 1000.0 / ms } else { 0.0 };
            let y = rect.bottom() - (fps / max_fps).min(1.0) as f32 * rect.height();
            points.push((egui::pos2(x, y.clamp(rect.top(), rect.bottom())), ms));
            cumulative_ms += ms;
        }

        points.reverse();

        // Draw line segments
        for window in points.windows(2) {
            let ms = window[1].1;
            let color = if ms > 33.333 {
                Color32::from_rgb(255, 80, 80)
            } else if ms > 16.667 {
                Color32::from_rgb(255, 220, 60)
            } else {
                Color32::from_rgb(60, 255, 130)
            };
            painter.line_segment([window[0].0, window[1].0], egui::Stroke::new(2.0, color));
        }

        // Hover: find closest point
        if let Some(hover_pos) = response.hover_pos() {
            if let Some((pos, ms)) = points.iter().min_by(|a, b| {
                (a.0.x - hover_pos.x)
                    .abs()
                    .partial_cmp(&(b.0.x - hover_pos.x).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            }) {
                let fps = if *ms > 0.0 { 1000.0 / ms } else { 0.0 };
                response.clone().on_hover_text(format!("{fps:.0} fps ({ms:.2}ms)"));

                painter.line_segment(
                    [egui::pos2(pos.x, rect.top()), egui::pos2(pos.x, rect.bottom())],
                    egui::Stroke::new(1.0, Color32::from_white_alpha(80)),
                );
            }
        }

        // Resize handle at bottom edge
        let handle_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.bottom() - 3.0),
            egui::vec2(rect.width(), 6.0),
        );
        let handle_response = ui.interact(handle_rect, response.id.with("resize"), egui::Sense::drag());
        if handle_response.dragged() {
            *graph_height = (*graph_height + handle_response.drag_delta().y).clamp(40.0, 300.0);
        }
        if handle_response.hovered() || handle_response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            painter.line_segment(
                [egui::pos2(rect.left(), rect.bottom()), egui::pos2(rect.right(), rect.bottom())],
                egui::Stroke::new(2.0, Color32::from_white_alpha(120)),
            );
        }
    }

    /// Horizontal stacked bar showing averaged time breakdown across all
    /// frames. Uses averages so the bar stays stable and readable.
    fn render_frame_breakdown(ui: &mut egui::Ui, frames: &[FrameData]) {
        if frames.is_empty() {
            return;
        }

        // Average each measurement across all frames
        let mut totals: Vec<(&str, f64)> = Vec::new();
        let mut name_sums: std::collections::HashMap<&str, (f64, usize)> = std::collections::HashMap::new();

        for frame in frames {
            for (name, duration) in &frame.frame_times {
                let entry = name_sums.entry(name).or_insert((0.0, 0));
                entry.0 += duration.as_secs_f64() * 1000.0;
                entry.1 += 1;
            }
        }

        for (name, (sum, count)) in &name_sums {
            totals.push((name, *sum / *count as f64));
        }

        // Sort by average descending for consistent ordering
        totals.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let total_ms: f64 = totals.iter().map(|(_, ms)| ms).sum();
        if total_ms <= 0.0 {
            return;
        }

        let bar_height = 20.0;
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), bar_height), egui::Sense::hover());
        let rect = response.rect;

        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(140));

        let mut x = rect.left();
        for (name, avg_ms) in &totals {
            let width = (*avg_ms / total_ms) as f32 * rect.width();

            if width > 0.5 {
                let color = measurement_color(name);
                let segment = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(x + width, rect.bottom()));
                painter.rect_filled(segment, 0.0, color);

                if width > 30.0 {
                    painter.text(
                        segment.center(),
                        egui::Align2::CENTER_CENTER,
                        if width > 70.0 {
                            format!("{name} {avg_ms:.1}")
                        } else {
                            format!("{avg_ms:.1}")
                        },
                        egui::FontId::proportional(9.0),
                        Color32::WHITE,
                    );
                }
            }
            x += width;
        }

        if response.hovered() {
            let mut tooltip = format!("Average frame: {total_ms:.2}ms\n");
            for (name, avg_ms) in &totals {
                let pct = avg_ms / total_ms * 100.0;
                tooltip.push_str(&format!("  {name}: {avg_ms:.2}ms ({pct:.0}%)\n"));
            }
            response.on_hover_text(tooltip);
        }
    }

    /// Statistics table with per-measurement mean — like Tracy's statistics view.
    fn render_stats_table(ui: &mut egui::Ui, data: &ProfilerFrameData) {
        // Aggregate stats across all frames
        let mut stats: Vec<(&str, f64, f64, f64)> = Vec::new(); // (name, mean, min, max)
        let frame_count = data.frames.len() as f64;

        if frame_count == 0.0 {
            return;
        }

        // Collect all measurement names and their timings
        let mut name_totals: std::collections::HashMap<&str, Vec<f64>> = std::collections::HashMap::new();
        for frame in &data.frames {
            for (name, duration) in &frame.frame_times {
                name_totals.entry(name).or_default().push(duration.as_secs_f64() * 1000.0);
            }
        }

        for (name, times) in &name_totals {
            let mean = times.iter().sum::<f64>() / times.len() as f64;
            let min = times.iter().copied().fold(f64::INFINITY, f64::min);
            let max = times.iter().copied().fold(0.0f64, f64::max);
            stats.push((name, mean, min, max));
        }

        // Sort by mean descending (biggest cost first)
        stats.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        egui::CollapsingHeader::new("Measurements")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("stats_grid")
                    .num_columns(4)
                    .spacing([6.0, 2.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Name");
                        ui.strong("Mean");
                        ui.strong("Min");
                        ui.strong("Max");
                        ui.end_row();

                        for (name, mean, min, max) in &stats {
                            ui.horizontal(|ui| {
                                let (r, g, b) = {
                                    let c = measurement_color(name);
                                    (c.r(), c.g(), c.b())
                                };
                                let color_size = egui::vec2(8.0, 8.0);
                                let (rect, _) = ui.allocate_exact_size(color_size, egui::Sense::hover());
                                ui.painter().rect_filled(rect, 1.0, Color32::from_rgb(r, g, b));
                                ui.label(*name);
                            });
                            ui.label(format!("{mean:.2}ms"));
                            ui.weak(format!("{min:.2}"));
                            ui.weak(format!("{max:.2}"));
                            ui.end_row();
                        }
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

    /// Clear map editor selection and cached tile texture (call on map change).
    pub fn on_map_changed(&mut self) {
        // Clear selection and tile texture cache, but keep the map editor open
        let id = egui::Id::new("map_editor_state");
        self.egui_ctx.data_mut(|d| {
            d.remove_temp::<(String, u32)>(id.with("selected"));
            d.remove_temp::<(u16, u16)>(id.with("tile_texture").with("dims"));
        });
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
