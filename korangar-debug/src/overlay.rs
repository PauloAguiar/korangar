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

use crate::profiling::{FrameData, FrameMeasurement, Profiler};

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

/// Audio debug information passed from the audio engine.
pub struct AudioInfo {
    /// Output device name.
    pub device_name: String,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Number of output channels.
    pub channels: u16,
    /// Background music track name and state.
    pub background_music: Option<(String, String)>,
    /// Queued music track name.
    pub queued_music: Option<String>,
    /// Active spatial ambient tracks.
    pub active_ambient_count: usize,
    /// Cycling (repeating) ambient sounds.
    pub cycling_ambient_count: usize,
    /// Total ambient sound sources.
    pub total_ambient_count: usize,
    /// Sound effects queued for playback.
    pub queued_sfx_count: usize,
    /// Sound effects currently loading.
    pub loading_sfx_count: usize,
    /// Loaded sound effect paths.
    pub loaded_sfx_count: usize,
    /// Cache count and max.
    pub cache_count: u32,
    /// Cache max count.
    pub cache_max_count: u32,
    /// Cache size display string.
    pub cache_size: String,
    /// Cache max size display string.
    pub cache_max_size: String,
    /// Active ambient sounds (key, file path, is_cycling).
    pub active_ambients: Vec<(u32, String, bool)>,
    /// Queued sound effects (file path, type).
    pub queued_sfx_details: Vec<(String, String)>,
    /// Recently played sound effects (seconds ago, file path, type).
    pub recent_sfx: Vec<(f32, String, String)>,
    /// Whether audio is muted.
    pub is_muted: bool,
}

/// Audio control commands returned from the debug overlay.
pub enum AudioCommand {
    /// Set mute state.
    SetMute(bool),
    /// Set background music volume (0.0 to 1.0).
    SetBgmVolume(f32),
    /// Set sound effect volume (0.0 to 1.0).
    SetSfxVolume(f32),
    /// Set spatial sound effect volume (0.0 to 1.0).
    SetSpatialVolume(f32),
    /// Set main volume (0.0 to 1.0).
    SetMainVolume(f32),
}

/// A captured packet entry for the egui packet inspector.
pub struct PacketEntry {
    /// Packet type name (e.g. "LoginServerLoginSuccessPacket").
    pub name: String,
    /// Whether this is an incoming or outgoing packet.
    pub direction: PacketDirection,
    /// Whether this is a ping/keepalive packet.
    pub is_ping: bool,
    /// Debug representation of the packet contents.
    pub debug_content: String,
    /// Header bytes (first 2 bytes).
    pub header: u16,
}

/// Direction of a captured packet.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PacketDirection {
    Incoming,
    Outgoing,
}

/// Per-cache statistics for the debug overlay.
pub struct CacheEntry {
    pub name: String,
    pub count: u32,
    pub max_count: u32,
    pub size: String,
    pub max_size: String,
}

/// All cache statistics.
pub struct CacheInfo {
    pub caches: Vec<CacheEntry>,
}

/// Pre-fetched profiler data for a single thread, ready for rendering.
pub struct ProfilerFrameData {
    pub thread_name: &'static str,
    pub frames: Vec<FrameData>,
    pub longest_frame: Duration,
}

/// How many seconds of frame history to keep for the graph.
const GRAPH_HISTORY_SECONDS: f64 = 10.0;
/// Minimum interval between refreshing cached audio/cache/loader data.
const DATA_REFRESH_INTERVAL: Duration = Duration::from_millis(250);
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

#[derive(Default, Clone)]
struct OverlayTiming {
    ui_build_ms: f64,
    tessellate_ms: f64,
    gpu_upload_ms: f64,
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
    pub selected_profiler_thread: usize,
    /// Frame times in ms for the last GRAPH_HISTORY_SECONDS, used for the FPS graph.
    frame_time_history: VecDeque<f64>,
    /// Full frame measurements matching frame_time_history, for click-to-inspect.
    frame_measurement_history: VecDeque<FrameMeasurement>,
    /// Running total of time in the history buffer, in ms.
    frame_time_history_total: f64,
    /// User-adjustable graph height.
    graph_height: f32,
    /// false = FPS line, true = frame time bars
    show_frame_time_bars: bool,
    /// Y-axis scale for frame time mode (ms), auto-adjusted
    frame_time_y_scale: f32,
    /// Overlay internal timing breakdown (ui build, tessellate, gpu upload, render pass).
    overlay_timing: OverlayTiming,
    /// Audio volume controls (persisted between frames).
    pub audio_muted: bool,
    pub audio_bgm_volume: f32,
    pub audio_sfx_volume: f32,
    pub audio_spatial_volume: f32,
    pub audio_main_volume: f32,
    /// Audio commands generated during the last frame.
    pub audio_commands: Vec<AudioCommand>,
    /// Frame selected for inspection (click on FPS graph).
    pub inspected_frame: Option<FrameMeasurement>,
    /// Cached audio info (refreshed at DATA_REFRESH_INTERVAL).
    cached_audio_info: Option<AudioInfo>,
    /// Cached cache info (refreshed at DATA_REFRESH_INTERVAL).
    cached_cache_info: Option<CacheInfo>,
    /// Cached loader events (refreshed at DATA_REFRESH_INTERVAL).
    cached_loader_events: Vec<LoaderEvent>,
    /// Cached profiler thread data (refreshed at DATA_REFRESH_INTERVAL).
    cached_profiler_threads: Vec<ProfilerFrameData>,
    /// Last time cached data was refreshed.
    last_data_refresh: Instant,
    /// Packet inspector: captured packets.
    packet_entries: Vec<PacketEntry>,
    /// Packet inspector: receiver for new packets.
    packet_receiver: std::sync::mpsc::Receiver<PacketEntry>,
    /// Packet inspector: whether the window is open.
    packet_window_open: bool,
    /// Packet inspector: whether we are actively capturing.
    packet_capturing: bool,
    /// Packet inspector: show incoming packets.
    packet_show_incoming: bool,
    /// Packet inspector: show outgoing packets.
    packet_show_outgoing: bool,
    /// Packet inspector: show ping packets.
    packet_show_pings: bool,
    /// Packet inspector: text filter.
    packet_filter: String,
    /// Packet inspector: whether auto-scroll is enabled.
    packet_auto_scroll: bool,
}

impl DebugOverlay {
    pub fn new(device: &Device, surface_format: TextureFormat, window: &Window, packet_receiver: std::sync::mpsc::Receiver<PacketEntry>) -> Self {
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
            frame_measurement_history: VecDeque::new(),
            frame_time_history_total: 0.0,
            graph_height: 80.0,
            show_frame_time_bars: false,
            frame_time_y_scale: 0.0,
            overlay_timing: OverlayTiming::default(),
            audio_muted: false,
            audio_bgm_volume: 0.1,
            audio_sfx_volume: 1.0,
            audio_spatial_volume: 1.0,
            audio_main_volume: 1.0,
            audio_commands: Vec::new(),
            inspected_frame: None,
            cached_audio_info: None,
            cached_cache_info: None,
            cached_loader_events: Vec::new(),
            cached_profiler_threads: Vec::new(),
            last_data_refresh: Instant::now(),
            packet_entries: Vec::new(),
            packet_receiver,
            packet_window_open: false,
            packet_capturing: false,
            packet_show_incoming: true,
            packet_show_outgoing: true,
            packet_show_pings: false,
            packet_filter: String::new(),
            packet_auto_scroll: true,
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
    /// Update cached audio, cache, loader, and profiler data if the refresh
    /// interval has elapsed. Call this before `render()`.
    pub fn refresh_cached_data(
        &mut self,
        audio_info_fn: impl FnOnce() -> Option<AudioInfo>,
        cache_info_fn: impl FnOnce() -> Option<CacheInfo>,
        loader_events_fn: impl FnOnce() -> Vec<LoaderEvent>,
        profiler_threads_fn: impl FnOnce() -> Vec<ProfilerFrameData>,
    ) {
        if self.last_data_refresh.elapsed() >= DATA_REFRESH_INTERVAL {
            self.cached_audio_info = audio_info_fn();
            self.cached_cache_info = cache_info_fn();
            self.cached_loader_events = loader_events_fn();
            self.cached_profiler_threads = profiler_threads_fn();
            self.last_data_refresh = Instant::now();
        }
    }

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
        latest_frame_time_ms: Option<f64>,
        current_frame_measurement: Option<FrameMeasurement>,
        mut app_sections: impl FnMut(&mut egui::Ui),
        mut app_windows: impl FnMut(&egui::Context, &mut bool),
    ) -> CommandBuffer {
        let overlay_start = Instant::now();

        // Record the latest frame time only when the profiler is not paused
        if !Profiler::get_halted() {
            if let Some(ms) = latest_frame_time_ms {
                self.frame_time_history.push_back(ms);
                self.frame_time_history_total += ms;

                // Store the frame measurement for click-to-inspect
                if let Some(measurement) = current_frame_measurement {
                    self.frame_measurement_history.push_back(measurement);
                }

                // Evict entries older than the time window
                let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
                while self.frame_time_history_total > window_ms {
                    if let Some(old) = self.frame_time_history.pop_front() {
                        self.frame_time_history_total -= old;
                        self.frame_measurement_history.pop_front();
                    } else {
                        break;
                    }
                }
            }
        }

        // Drain incoming packets from the channel.
        if self.packet_capturing {
            while let Ok(entry) = self.packet_receiver.try_recv() {
                self.packet_entries.push(entry);
            }
        } else {
            // Discard packets when not capturing.
            while self.packet_receiver.try_recv().is_ok() {}
        }

        let overlay_time_ms = self.overlay_time_ms;
        let overlay_timing = self.overlay_timing.clone();
        let selected_thread = &mut self.selected_profiler_thread;
        let frame_time_history = &self.frame_time_history;
        let graph_height = &mut self.graph_height;
        let inspected_frame = &mut self.inspected_frame;
        let frame_measurement_history = &self.frame_measurement_history;
        let show_frame_time_bars = &mut self.show_frame_time_bars;
        let frame_time_y_scale = &mut self.frame_time_y_scale;
        self.audio_commands.clear();
        let audio_commands = &mut self.audio_commands;
        let audio_muted = &mut self.audio_muted;
        let audio_bgm_volume = &mut self.audio_bgm_volume;
        let audio_sfx_volume = &mut self.audio_sfx_volume;
        let audio_spatial_volume = &mut self.audio_spatial_volume;
        let audio_main_volume = &mut self.audio_main_volume;
        let cached_audio_info = &self.cached_audio_info;
        let cached_cache_info = &self.cached_cache_info;
        let cached_loader_events = &self.cached_loader_events;
        let cached_profiler_threads = &self.cached_profiler_threads;
        let packet_entries = &mut self.packet_entries;
        let packet_window_open = &mut self.packet_window_open;
        let packet_capturing = &mut self.packet_capturing;
        let packet_show_incoming = &mut self.packet_show_incoming;
        let packet_show_outgoing = &mut self.packet_show_outgoing;
        let packet_show_pings = &mut self.packet_show_pings;
        let packet_filter = &mut self.packet_filter;
        let packet_auto_scroll = &mut self.packet_auto_scroll;

        let raw_input = self.egui_winit_state.take_egui_input(window);
        let default_height = screen_size[1] as f32 * 0.85;
        let mut show_map_details = self.show_map_details;

        let ui_build_start = Instant::now();

        #[expect(deprecated)]
        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            egui::Window::new("Debug")
                .default_width(340.0)
                .default_height(default_height)
                .resizable(true)
                .constrain(false)
                .vscroll(true)
                .show(ctx, |ui| {
                    Self::render_map_section(ui, map_info, &mut show_map_details);
                    Self::render_performance_section(ui, current_fps, overlay_time_ms, &overlay_timing, cached_profiler_threads, selected_thread, frame_time_history, graph_height, cached_loader_events, inspected_frame, frame_measurement_history, show_frame_time_bars, frame_time_y_scale);
                    Self::render_renderer_info_section(ui, renderer_info);
                    app_sections(ui);
                    Self::render_audio_section(ui, cached_audio_info.as_ref(), audio_commands, audio_muted, audio_bgm_volume, audio_sfx_volume, audio_spatial_volume, audio_main_volume);
                    Self::render_cache_section(ui, cached_cache_info.as_ref());

                    ui.separator();
                    if ui.button("Packet Inspector").clicked() {
                        *packet_window_open = !*packet_window_open;
                    }
                });

            app_windows(ctx, &mut show_map_details);

            // Packet inspector window
            if *packet_window_open {
                egui::Window::new("Packet Inspector")
                    .open(packet_window_open)
                    .default_width(500.0)
                    .default_height(400.0)
                    .resizable(true)
                    .constrain(false)
                    .show(ctx, |ui| {
                        Self::render_packet_window(ui, packet_entries, packet_capturing, packet_show_incoming, packet_show_outgoing, packet_show_pings, packet_filter, packet_auto_scroll);
                    });
            }

            // Frame inspector window
            if let Some(frame) = inspected_frame.as_ref() {
                let mut inspector_open = true;
                egui::Window::new("Frame Inspector")
                    .open(&mut inspector_open)
                    .default_width(600.0)
                    .default_height(300.0)
                    .resizable(true)
                    .constrain(false)
                    .vscroll(true)
                    .show(ctx, |ui| {
                        Self::render_frame_inspector(ui, frame);
                    });
                if !inspector_open {
                    *inspected_frame = None;
                }
            }
        });

        let ui_build_ms = ui_build_start.elapsed().as_secs_f64() * 1000.0;

        self.show_map_details = show_map_details;
        self.wants_pointer = self.egui_ctx.egui_wants_pointer_input();
        self.wants_keyboard = self.egui_ctx.egui_wants_keyboard_input();

        self.egui_winit_state.handle_platform_output(window, full_output.platform_output);

        let tessellate_start = Instant::now();
        let tris = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let tessellate_ms = tessellate_start.elapsed().as_secs_f64() * 1000.0;

        for (id, image_delta) in &full_output.textures_delta.set {
            self.egui_renderer.update_texture(device, queue, *id, image_delta);
        }

        let screen_descriptor = ScreenDescriptor {
            size_in_pixels: screen_size,
            pixels_per_point: full_output.pixels_per_point,
        };

        let gpu_start = Instant::now();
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
        let gpu_ms = gpu_start.elapsed().as_secs_f64() * 1000.0;

        self.overlay_time_ms = overlay_start.elapsed().as_secs_f64() * 1000.0;
        self.overlay_timing = OverlayTiming {
            ui_build_ms,
            tessellate_ms,
            gpu_upload_ms: gpu_ms,
        };

        command_buffer
    }

    fn render_performance_section(
        ui: &mut egui::Ui,
        current_fps: usize,
        overlay_time_ms: f64,
        overlay_timing: &OverlayTiming,
        profiler_threads: &[ProfilerFrameData],
        selected_thread: &mut usize,
        frame_time_history: &VecDeque<f64>,
        graph_height: &mut f32,
        loader_events: &[LoaderEvent],
        inspected_frame: &mut Option<FrameMeasurement>,
        frame_measurement_history: &VecDeque<FrameMeasurement>,
        show_frame_time_bars: &mut bool,
        frame_time_y_scale: &mut f32,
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
                    Self::render_main_thread_view(ui, current_fps, overlay_time_ms, overlay_timing, data, frame_time_history, graph_height, inspected_frame, frame_measurement_history, show_frame_time_bars, frame_time_y_scale);
                } else {
                    Self::render_loader_thread_view(ui, loader_events);
                }
            });
    }

    fn render_main_thread_view(
        ui: &mut egui::Ui,
        current_fps: usize,
        overlay_time_ms: f64,
        overlay_timing: &OverlayTiming,
        data: &ProfilerFrameData,
        frame_time_history: &VecDeque<f64>,
        graph_height: &mut f32,
        inspected_frame: &mut Option<FrameMeasurement>,
        frame_measurement_history: &VecDeque<FrameMeasurement>,
        show_frame_time_bars: &mut bool,
        frame_time_y_scale: &mut f32,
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

        // Mode toggle + Y-scale info
        ui.horizontal(|ui| {
            if ui.selectable_label(!*show_frame_time_bars, "FPS").clicked() {
                *show_frame_time_bars = false;
                *frame_time_y_scale = 0.0; // reset on mode switch
            }
            if ui.selectable_label(*show_frame_time_bars, "Frame Time").clicked() {
                *show_frame_time_bars = true;
                *frame_time_y_scale = 0.0;
            }
            ui.separator();
            if *frame_time_y_scale > 0.0 {
                let scale_label = if *show_frame_time_bars {
                    format!("Y: {:.0}ms", *frame_time_y_scale)
                } else {
                    format!("Y: {:.0}fps", *frame_time_y_scale)
                };
                ui.weak(&scale_label);
                if ui.small_button("Reset").clicked() {
                    *frame_time_y_scale = 0.0;
                }
            }
        });

        ui.add_space(2.0);

        if *show_frame_time_bars {
            Self::render_frame_time_bars(ui, frame_time_history, graph_height, inspected_frame, frame_measurement_history, frame_time_y_scale, overlay_time_ms);
        } else {
            Self::render_fps_graph(ui, frame_time_history, graph_height, inspected_frame, frame_measurement_history, frame_time_y_scale);
        }

        ui.add_space(2.0);

        // Measurement statistics table
        Self::render_stats_table(ui, frame_measurement_history);

        ui.add_space(2.0);
        egui::CollapsingHeader::new(format!("Overlay: {overlay_time_ms:.2}ms"))
            .id_salt("overlay_timing")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("overlay_timing_grid")
                    .num_columns(2)
                    .spacing([6.0, 2.0])
                    .show(ui, |ui| {
                        ui.label("UI build");
                        ui.label(format!("{:.2}ms", overlay_timing.ui_build_ms));
                        ui.end_row();
                        ui.label("Tessellate");
                        ui.label(format!("{:.2}ms", overlay_timing.tessellate_ms));
                        ui.end_row();
                        ui.label("GPU upload + render");
                        ui.label(format!("{:.2}ms", overlay_timing.gpu_upload_ms));
                        ui.end_row();
                    });
            });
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
    fn render_fps_graph(
        ui: &mut egui::Ui,
        history: &VecDeque<f64>,
        graph_height: &mut f32,
        inspected_frame: &mut Option<FrameMeasurement>,
        measurement_history: &VecDeque<FrameMeasurement>,
        y_scale: &mut f32,
    ) {
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), *graph_height), egui::Sense::click());
        let rect = response.rect;

        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        if history.len() < 2 {
            return;
        }

        // Dynamic Y scale: auto-fit to max visible FPS, with scroll zoom
        let data_max_fps = history.iter().map(|&ms| if ms > 0.0 { 1000.0 / ms } else { 0.0 }).fold(0.0f64, f64::max);
        if *y_scale <= 0.0 {
            *y_scale = (data_max_fps * 1.2).max(30.0) as f32;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let factor = (1.0 + scroll * 0.003).clamp(0.8, 1.25);
                *y_scale = (*y_scale * factor).clamp(10.0, 1000.0);
            }
        }
        let max_fps = *y_scale as f64;

        // Reference lines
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

        // Build points right-to-left using cumulative time
        let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
        let pixels_per_ms = rect.width() as f64 / window_ms;

        // Build FPS line points from our history
        // Build FPS line points — each point tracks its index into the history deque
        let mut cumulative_ms = 0.0;
        let mut points: Vec<(egui::Pos2, f64, usize)> = Vec::with_capacity(history.len());

        for (rev_i, &ms) in history.iter().rev().enumerate() {
            let x = rect.right() - (cumulative_ms * pixels_per_ms) as f32;
            if x < rect.left() {
                break;
            }
            let fps = if ms > 0.0 { 1000.0 / ms } else { 0.0 };
            let y = rect.bottom() - (fps / max_fps).min(1.0) as f32 * rect.height();
            let history_index = history.len() - 1 - rev_i;
            points.push((egui::pos2(x, y.clamp(rect.top(), rect.bottom())), ms, history_index));
            cumulative_ms += ms;
        }
        points.reverse();

        // Draw FPS line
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

        // Hover + click to inspect
        if let Some(hover_pos) = response.hover_pos() {
            // Crosshair
            painter.line_segment(
                [egui::pos2(hover_pos.x, rect.top()), egui::pos2(hover_pos.x, rect.bottom())],
                egui::Stroke::new(1.0, Color32::from_white_alpha(60)),
            );

            // Find closest point
            if let Some((_, ms, history_index)) = points.iter().min_by(|a, b| {
                (a.0.x - hover_pos.x).abs().partial_cmp(&(b.0.x - hover_pos.x).abs()).unwrap_or(std::cmp::Ordering::Equal)
            }) {
                let fps = if *ms > 0.0 { 1000.0 / ms } else { 0.0 };
                response.clone().on_hover_text_at_pointer(format!("{fps:.0} fps ({ms:.2}ms)\nClick to inspect frame"));

                if response.clicked() {
                    if let Some(measurement) = measurement_history.get(*history_index) {
                        *inspected_frame = Some(measurement.clone());
                    }
                }
            }
        }

        // Resize handle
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

    /// Stacked bar chart showing per-frame measurement breakdown (like the legacy profiler).
    fn render_frame_time_bars(
        ui: &mut egui::Ui,
        history: &VecDeque<f64>,
        graph_height: &mut f32,
        inspected_frame: &mut Option<FrameMeasurement>,
        measurement_history: &VecDeque<FrameMeasurement>,
        y_scale: &mut f32,
        overlay_time_ms: f64,
    ) {
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), *graph_height), egui::Sense::click());
        let rect = response.rect;
        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        if history.len() < 2 || measurement_history.is_empty() {
            return;
        }

        // Dynamic Y scale: auto-fit to max visible frame time, with scroll zoom
        let data_max_ms = history.iter().copied().fold(0.0f64, f64::max);
        if *y_scale <= 0.0 {
            *y_scale = (data_max_ms * 1.2).max(5.0) as f32;
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let factor = (1.0 - scroll * 0.003).clamp(0.8, 1.25);
                *y_scale = (*y_scale * factor).clamp(1.0, 500.0);
            }
        }
        let max_frame_ms = *y_scale as f64;

        // Reference lines
        for (target_ms, label, color) in [
            (16.667, "60fps", Color32::from_rgb(80, 180, 80)),
            (33.333, "30fps", Color32::from_rgb(200, 180, 60)),
        ] {
            let y = rect.bottom() - (target_ms / max_frame_ms) as f32 * rect.height();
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

        // Build bars right-to-left using cumulative time
        let window_ms = GRAPH_HISTORY_SECONDS * 1000.0;
        let pixels_per_ms = rect.width() as f64 / window_ms;

        struct BarInfo {
            x: f32,
            width: f32,
            history_index: usize,
        }
        let mut bars: Vec<BarInfo> = Vec::with_capacity(history.len());
        let mut cumulative_ms = 0.0;

        for (rev_i, &ms) in history.iter().rev().enumerate() {
            let bar_w = (ms * pixels_per_ms) as f32;
            let x = rect.right() - (cumulative_ms * pixels_per_ms) as f32 - bar_w;
            if x + bar_w < rect.left() {
                break;
            }
            let history_index = history.len() - 1 - rev_i;
            bars.push(BarInfo { x, width: bar_w.max(1.0), history_index });
            cumulative_ms += ms;
        }
        bars.reverse();

        // Draw stacked bars — skip per-child breakdown for thin bars (optimization)
        for bar in &bars {
            if let Some(frame) = measurement_history.get(bar.history_index) {
                let root = frame.root_measurement();
                let total_ms = root.total_time_taken().as_secs_f64() * 1000.0;

                if bar.width < 3.0 {
                    // Thin bar: draw single rect with color based on frame time
                    let h = (total_ms / max_frame_ms).min(1.0) as f32 * rect.height();
                    let color = if total_ms > 33.333 {
                        Color32::from_rgb(220, 70, 70)
                    } else if total_ms > 16.667 {
                        Color32::from_rgb(220, 200, 50)
                    } else {
                        Color32::from_rgb(60, 200, 100)
                    };
                    painter.rect_filled(
                        egui::Rect::from_min_max(egui::pos2(bar.x, rect.bottom() - h), egui::pos2(bar.x + bar.width, rect.bottom())),
                        0.0,
                        color,
                    );
                } else {
                    // Wide bar: draw per-child measurement breakdown
                    let mut y_offset = 0.0f32;

                    for &child_index in &root.indices {
                        let m = &frame[child_index];
                        let ms = m.total_time_taken().as_secs_f64() * 1000.0;
                        let h = (ms / max_frame_ms).min(1.0) as f32 * rect.height();
                        if h < 0.5 { y_offset += h; continue; }

                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(bar.x, rect.bottom() - y_offset - h),
                                egui::pos2(bar.x + bar.width, rect.bottom() - y_offset),
                            ),
                            0.0,
                            measurement_color(m.name),
                        );
                        y_offset += h;
                    }

                    // Overhead (unaccounted time)
                    let children_ms: f64 = root.indices.iter().map(|&i| frame[i].total_time_taken().as_secs_f64() * 1000.0).sum();
                    let overhead_ms = total_ms - children_ms;
                    if overhead_ms > 0.1 {
                        let h = (overhead_ms / max_frame_ms).min(1.0) as f32 * rect.height();
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(bar.x, rect.bottom() - y_offset - h),
                                egui::pos2(bar.x + bar.width, rect.bottom() - y_offset),
                            ),
                            0.0,
                            Color32::from_rgb(60, 60, 60),
                        );
                    }
                }
            }
        }

        // Overlay cost reference line
        if overlay_time_ms > 0.01 {
            let overlay_y = rect.bottom() - (overlay_time_ms / max_frame_ms) as f32 * rect.height();
            if overlay_y > rect.top() && overlay_y < rect.bottom() {
                let overlay_color = Color32::from_rgb(255, 140, 255);
                painter.line_segment(
                    [egui::pos2(rect.left(), overlay_y), egui::pos2(rect.right(), overlay_y)],
                    egui::Stroke::new(1.0, overlay_color.gamma_multiply(0.5)),
                );
                painter.text(
                    egui::pos2(rect.right() - 2.0, overlay_y - 1.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("overlay {overlay_time_ms:.1}ms"),
                    egui::FontId::proportional(8.0),
                    overlay_color.gamma_multiply(0.7),
                );
            }
        }

        // Hover + click
        if let Some(hover_pos) = response.hover_pos() {
            painter.line_segment(
                [egui::pos2(hover_pos.x, rect.top()), egui::pos2(hover_pos.x, rect.bottom())],
                egui::Stroke::new(1.0, Color32::from_white_alpha(80)),
            );

            if let Some(bar) = bars.iter().find(|b| hover_pos.x >= b.x && hover_pos.x < b.x + b.width) {
                let ms = history[bar.history_index];
                let fps = if ms > 0.0 { 1000.0 / ms } else { 0.0 };
                response.clone().on_hover_text_at_pointer(format!("{ms:.2}ms ({fps:.0} fps)\nClick to inspect"));

                painter.rect_stroke(
                    egui::Rect::from_min_size(egui::pos2(bar.x, rect.top()), egui::vec2(bar.width, rect.height())),
                    0.0,
                    egui::Stroke::new(1.0, Color32::WHITE),
                    egui::StrokeKind::Outside,
                );

                if response.clicked() {
                    if let Some(measurement) = measurement_history.get(bar.history_index) {
                        *inspected_frame = Some(measurement.clone());
                    }
                }
            }
        }

        // Resize handle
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

    /// Render a hierarchical timeline of a single frame's measurements.
    fn render_frame_inspector(ui: &mut egui::Ui, frame: &FrameMeasurement) {
        let root = frame.root_measurement();
        let total = root.total_time_taken();
        let total_ms = total.as_secs_f64() * 1000.0;

        ui.strong(format!("Frame total: {total_ms:.2}ms"));
        ui.add_space(4.0);

        let timeline_height = 200.0;
        let (response, painter) = ui.allocate_painter(egui::vec2(ui.available_width(), timeline_height), egui::Sense::click());
        let rect = response.rect;
        painter.rect_filled(rect, 2.0, Color32::from_black_alpha(180));

        if total.is_zero() { return; }

        let pixels_per_sec = rect.width() as f64 / total.as_secs_f64();
        let root_start = root.start_time;

        struct MeasurementLayout { index: usize, depth: usize }

        fn collect_layouts(frame: &FrameMeasurement, index: usize, depth: usize, layouts: &mut Vec<MeasurementLayout>) {
            layouts.push(MeasurementLayout { index, depth });
            for &child_index in &frame[index].indices {
                collect_layouts(frame, child_index, depth + 1, layouts);
            }
        }

        let mut layouts = Vec::new();
        for &child_index in &root.indices {
            collect_layouts(frame, child_index, 0, &mut layouts);
        }

        let max_depth = layouts.iter().map(|l| l.depth).max().unwrap_or(0) + 1;
        let row_height = (rect.height() / max_depth as f32).min(24.0);

        let mut clicked_info: Option<(String, f64, usize, Vec<(String, f64)>)> = None;
        let mut hovered_info: Option<(String, f64)> = None;

        for layout in &layouts {
            let measurement = &frame[layout.index];
            let start_offset = measurement.start_time.duration_since(root_start).as_secs_f64();
            let duration_ms = measurement.total_time_taken().as_secs_f64() * 1000.0;

            let x = rect.left() + (start_offset * pixels_per_sec) as f32;
            let w = (measurement.total_time_taken().as_secs_f64() * pixels_per_sec) as f32;
            let y = rect.top() + layout.depth as f32 * row_height;
            if w < 0.5 { continue; }

            let color = measurement_color(measurement.name);
            let bar_rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, row_height - 1.0));
            painter.rect_filled(bar_rect, 1.0, color);

            if w > 30.0 {
                let label = if w > 80.0 { format!("{} {duration_ms:.1}ms", measurement.name) } else { format!("{duration_ms:.1}") };
                painter.text(bar_rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(9.0), Color32::WHITE);
            }

            if let Some(hover_pos) = response.hover_pos() {
                if bar_rect.contains(hover_pos) {
                    hovered_info = Some((measurement.name.to_owned(), duration_ms));
                    painter.rect_stroke(bar_rect, 1.0, egui::Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Outside);
                    if response.clicked() {
                        let children: Vec<(String, f64)> = measurement.indices.iter().map(|&ci| {
                            let cm = &frame[ci];
                            (cm.name.to_owned(), cm.total_time_taken().as_secs_f64() * 1000.0)
                        }).collect();
                        clicked_info = Some((measurement.name.to_owned(), duration_ms, layout.depth, children));
                    }
                }
            }
        }

        if let Some((name, ms)) = &hovered_info {
            let pct = ms / total_ms * 100.0;
            response.clone().on_hover_text_at_pointer(format!("{name}: {ms:.2}ms ({pct:.1}%)\nClick for details"));
        }

        let inspector_id = ui.id().with("inspector_selected");
        if let Some(info) = clicked_info {
            ui.data_mut(|d| d.insert_temp(inspector_id, info));
        }

        if let Some((name, ms, depth, children)) = ui.data_mut(|d| d.get_temp::<(String, f64, usize, Vec<(String, f64)>)>(inspector_id).clone()) {
            ui.add_space(4.0);
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong(&name);
                ui.separator();
                ui.label(format!("{ms:.2}ms ({:.1}%)", ms / total_ms * 100.0));
                ui.separator();
                ui.weak(format!("depth {depth}"));
            });
            if !children.is_empty() {
                ui.add_space(2.0);
                egui::Grid::new("inspector_children_grid").num_columns(3).spacing([6.0, 2.0]).striped(true).show(ui, |ui| {
                    ui.strong("Child"); ui.strong("Duration"); ui.strong("% of parent"); ui.end_row();
                    let mut sorted = children;
                    sorted.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                    for (child_name, child_ms) in &sorted {
                        let pct = if ms > 0.0 { child_ms / ms * 100.0 } else { 0.0 };
                        ui.horizontal(|ui| {
                            let c = measurement_color(child_name);
                            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 1.0, c);
                            ui.label(child_name.as_str());
                        });
                        ui.label(format!("{child_ms:.2}ms"));
                        ui.label(format!("{pct:.1}%"));
                        ui.end_row();
                    }
                });
            }
        }

        ui.add_space(4.0);
        egui::CollapsingHeader::new("All measurements").id_salt("frame_all_measurements").default_open(false).show(ui, |ui| {
            fn render_measurement_tree(ui: &mut egui::Ui, frame: &FrameMeasurement, indices: &[usize], total_ms: f64, depth: usize) {
                let mut entries: Vec<(usize, &str, f64)> = indices.iter().map(|&i| {
                    let m = &frame[i];
                    (i, m.name, m.total_time_taken().as_secs_f64() * 1000.0)
                }).collect();
                entries.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

                for (index, name, ms) in entries {
                    let pct = if total_ms > 0.0 { ms / total_ms * 100.0 } else { 0.0 };
                    let m = &frame[index];
                    let has_children = !m.indices.is_empty();
                    let indent = "  ".repeat(depth);

                    if has_children {
                        egui::CollapsingHeader::new(format!("{indent}{name}  {ms:.2}ms  ({pct:.1}%)"))
                            .id_salt(format!("meas_{index}"))
                            .default_open(false)
                            .show(ui, |ui| {
                                render_measurement_tree(ui, frame, &m.indices, ms, depth + 1);
                            });
                    } else {
                        ui.horizontal(|ui| {
                            let c = measurement_color(name);
                            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 1.0, c);
                            ui.label(format!("{indent}{name}  {ms:.2}ms  ({pct:.1}%)"));
                        });
                    }
                }
            }

            render_measurement_tree(ui, frame, &root.indices, total_ms, 0);
        });
    }

    fn render_stats_table(ui: &mut egui::Ui, measurement_history: &VecDeque<FrameMeasurement>) {
        if measurement_history.is_empty() {
            return;
        }

        let last_frame = measurement_history.back().unwrap();

        // Aggregate mean/min/max per measurement name (last 128 frames for performance)
        let stats_frame_count = measurement_history.len().min(Profiler::SAVED_FRAME_COUNT);
        let stats_start = measurement_history.len().saturating_sub(stats_frame_count);
        let mut stats_map: std::collections::HashMap<&str, (f64, f64, f64, usize)> = std::collections::HashMap::new();
        for frame in measurement_history.iter().skip(stats_start) {
            for m in frame.measurements() {
                if m.name.is_empty() { continue; }
                let ms = m.total_time_taken().as_secs_f64() * 1000.0;
                let entry = stats_map.entry(m.name).or_insert((0.0, f64::INFINITY, 0.0, 0));
                entry.0 += ms;
                entry.1 = entry.1.min(ms);
                entry.2 = entry.2.max(ms);
                entry.3 += 1;
            }
        }

        // Flatten the tree into a sorted list with depth info
        struct FlatEntry<'a> {
            name: &'a str,
            depth: usize,
            mean: f64,
            min: f64,
            max: f64,
        }

        fn collect_flat<'a>(
            frame: &'a FrameMeasurement,
            indices: &[usize],
            depth: usize,
            stats_map: &std::collections::HashMap<&str, (f64, f64, f64, usize)>,
            out: &mut Vec<FlatEntry<'a>>,
        ) {
            let mut entries: Vec<(usize, &str, f64)> = indices.iter().map(|&i| {
                let m = &frame[i];
                let (sum, _, _, count) = stats_map.get(m.name).copied().unwrap_or((0.0, 0.0, 0.0, 1));
                (i, m.name, if count > 0 { sum / count as f64 } else { 0.0 })
            }).collect();
            entries.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

            for (index, name, mean) in entries {
                let (_, min, max, _) = stats_map.get(name).copied().unwrap_or((0.0, 0.0, 0.0, 1));
                out.push(FlatEntry { name, depth, mean, min, max });
                let m = &frame[index];
                if !m.indices.is_empty() {
                    collect_flat(frame, &m.indices, depth + 1, stats_map, out);
                }
            }
        }

        let root = last_frame.root_measurement();
        let mut flat: Vec<FlatEntry> = Vec::new();
        collect_flat(last_frame, &root.indices, 0, &stats_map, &mut flat);

        egui::CollapsingHeader::new("Measurements")
            .id_salt("stats_measurements")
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

                        for entry in &flat {
                            ui.horizontal(|ui| {
                                let c = measurement_color(entry.name);
                                let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, 1.0, c);
                                let indent = "  ".repeat(entry.depth);
                                let prefix = if entry.depth > 0 { "└ " } else { "" };
                                ui.label(format!("{indent}{prefix}{}", entry.name));
                            });
                            ui.label(format!("{:.2}ms", entry.mean));
                            ui.weak(format!("{:.2}", entry.min));
                            ui.weak(format!("{:.2}", entry.max));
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

    fn render_audio_section(
        ui: &mut egui::Ui,
        audio_info: Option<&AudioInfo>,
        audio_commands: &mut Vec<AudioCommand>,
        muted: &mut bool,
        bgm_volume: &mut f32,
        sfx_volume: &mut f32,
        spatial_volume: &mut f32,
        main_volume: &mut f32,
    ) {
        egui::CollapsingHeader::new("Audio")
            .id_salt("audio_section")
            .default_open(false)
            .show(ui, |ui| {
                let Some(info) = audio_info else {
                    ui.label("Audio info unavailable");
                    return;
                };

                egui::Grid::new("audio_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        // Device info
                        ui.label("Device");
                        ui.strong(&info.device_name);
                        ui.end_row();

                        ui.label("Sample rate");
                        ui.label(format!("{} Hz", info.sample_rate));
                        ui.end_row();

                        ui.label("Channels");
                        ui.label(format!("{}", info.channels));
                        ui.end_row();

                        ui.label("");
                        ui.end_row();

                        // Background music
                        ui.label("Background music");
                        if let Some((name, state)) = &info.background_music {
                            ui.label(format!("{name} ({state})"));
                        } else {
                            ui.weak("None");
                        }
                        ui.end_row();

                        if let Some(queued) = &info.queued_music {
                            ui.label("Queued music");
                            ui.label(queued);
                            ui.end_row();
                        }

                        ui.label("");
                        ui.end_row();

                        // Ambient sounds
                        ui.label("Ambient sources");
                        ui.label(format!("{}", info.total_ambient_count));
                        ui.end_row();

                        ui.label("Active spatial");
                        ui.label(format!("{}", info.active_ambient_count));
                        ui.end_row();

                        ui.label("Cycling ambient");
                        ui.label(format!("{}", info.cycling_ambient_count));
                        ui.end_row();

                        ui.label("");
                        ui.end_row();

                        // Sound effects
                        ui.label("Loaded SFX paths");
                        ui.label(format!("{}", info.loaded_sfx_count));
                        ui.end_row();

                        ui.label("Loading SFX");
                        ui.label(format!("{}", info.loading_sfx_count));
                        ui.end_row();

                        ui.label("Queued SFX");
                        ui.label(format!("{}", info.queued_sfx_count));
                        ui.end_row();

                        ui.label("");
                        ui.end_row();

                        // Cache
                        ui.label("SFX cache");
                        ui.label(format!("{} / {} items", info.cache_count, info.cache_max_count));
                        ui.end_row();

                        ui.label("Cache size");
                        ui.label(format!("{} / {}", info.cache_size, info.cache_max_size));
                        ui.end_row();
                    });

                // Volume controls
                ui.add_space(4.0);
                ui.strong("Volume Controls");

                if ui.checkbox(muted, "Mute").changed() {
                    audio_commands.push(AudioCommand::SetMute(*muted));
                }

                egui::Grid::new("audio_volume_grid")
                    .num_columns(2)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Main");
                        if ui.add(egui::Slider::new(main_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetMainVolume(*main_volume));
                        }
                        ui.end_row();

                        ui.label("BGM");
                        if ui.add(egui::Slider::new(bgm_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetBgmVolume(*bgm_volume));
                        }
                        ui.end_row();

                        ui.label("SFX");
                        if ui.add(egui::Slider::new(sfx_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetSfxVolume(*sfx_volume));
                        }
                        ui.end_row();

                        ui.label("Spatial");
                        if ui.add(egui::Slider::new(spatial_volume, 0.0..=1.0)).changed() {
                            audio_commands.push(AudioCommand::SetSpatialVolume(*spatial_volume));
                        }
                        ui.end_row();
                    });

                // Recently played SFX
                if !info.recent_sfx.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!("Recent SFX ({})", info.recent_sfx.len()))
                        .id_salt("recent_sfx")
                        .default_open(true)
                        .show(ui, |ui| {
                            for (secs_ago, path, sfx_type) in &info.recent_sfx {
                                let alpha = (1.0 - secs_ago / 5.0).clamp(0.0, 1.0);
                                let color = egui::Color32::from_rgba_unmultiplied(200, 200, 200, (alpha * 255.0) as u8);
                                ui.colored_label(color, format!("{secs_ago:.1}s ago  {sfx_type}  {path}"));
                            }
                        });
                }

                // Active ambient sounds
                if !info.active_ambients.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!("Active Ambients ({})", info.active_ambients.len()))
                        .id_salt("active_ambients")
                        .default_open(false)
                        .show(ui, |ui| {
                            for (key, path, is_cycling) in &info.active_ambients {
                                let cycling_tag = if *is_cycling { " [cycling]" } else { "" };
                                ui.label(format!("#{key} {path}{cycling_tag}"));
                            }
                        });
                }

                // Queued sound effects
                if !info.queued_sfx_details.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(format!("Queued SFX ({})", info.queued_sfx_details.len()))
                        .id_salt("queued_sfx")
                        .default_open(false)
                        .show(ui, |ui| {
                            for (path, sfx_type) in &info.queued_sfx_details {
                                ui.label(format!("{path} ({sfx_type})"));
                            }
                        });
                }
            });
    }

    fn render_cache_section(ui: &mut egui::Ui, cache_info: Option<&CacheInfo>) {
        egui::CollapsingHeader::new("Caches")
            .id_salt("cache_section")
            .default_open(false)
            .show(ui, |ui| {
                let Some(info) = cache_info else {
                    ui.label("Cache info unavailable");
                    return;
                };

                // Summary bar showing total usage
                let total_count: u32 = info.caches.iter().map(|c| c.count).sum();
                let total_max: u32 = info.caches.iter().map(|c| c.max_count).sum();
                ui.label(format!("{total_count} / {total_max} total entries"));
                ui.add_space(4.0);

                egui::Grid::new("cache_grid")
                    .num_columns(4)
                    .spacing([6.0, 3.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Cache");
                        ui.strong("Items");
                        ui.strong("Size");
                        ui.strong("Usage");
                        ui.end_row();

                        for cache in &info.caches {
                            ui.label(&cache.name);

                            ui.label(format!("{} / {}", cache.count, cache.max_count));

                            ui.label(format!("{} / {}", cache.size, cache.max_size));

                            // Usage bar
                            let pct = if cache.max_count > 0 {
                                cache.count as f32 / cache.max_count as f32
                            } else {
                                0.0
                            };
                            let bar_width = 60.0;
                            let (bar_rect, _) = ui.allocate_exact_size(egui::vec2(bar_width, 12.0), egui::Sense::hover());
                            let painter = ui.painter();
                            painter.rect_filled(bar_rect, 2.0, egui::Color32::from_rgb(40, 40, 50));
                            let fill_width = bar_rect.width() * pct;
                            let fill_color = if pct > 0.9 {
                                egui::Color32::from_rgb(220, 60, 60)
                            } else if pct > 0.7 {
                                egui::Color32::from_rgb(220, 180, 60)
                            } else {
                                egui::Color32::from_rgb(60, 180, 100)
                            };
                            painter.rect_filled(
                                egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_width, bar_rect.height())),
                                2.0,
                                fill_color,
                            );
                            painter.text(
                                bar_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                format!("{:.0}%", pct * 100.0),
                                egui::FontId::proportional(8.0),
                                egui::Color32::WHITE,
                            );

                            ui.end_row();
                        }
                    });
            });
    }

    fn render_packet_window(
        ui: &mut egui::Ui,
        entries: &mut Vec<PacketEntry>,
        capturing: &mut bool,
        show_incoming: &mut bool,
        show_outgoing: &mut bool,
        show_pings: &mut bool,
        filter: &mut String,
        auto_scroll: &mut bool,
    ) {
        // Controls bar
        ui.horizontal(|ui| {
            let capture_label = if *capturing { "Stop" } else { "Start" };
            if ui.button(capture_label).clicked() {
                *capturing = !*capturing;
            }
            if ui.button("Clear").clicked() {
                entries.clear();
            }
            ui.separator();
            ui.toggle_value(show_incoming, "In");
            ui.toggle_value(show_outgoing, "Out");
            ui.toggle_value(show_pings, "Ping");
            ui.separator();
            ui.toggle_value(auto_scroll, "Auto-scroll");
        });

        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(filter).desired_width(200.0));
            ui.label(format!("{} packets", entries.len()));
        });

        ui.separator();

        let filter_lower = filter.to_lowercase();

        egui::ScrollArea::vertical()
            .stick_to_bottom(*auto_scroll)
            .show(ui, |ui| {
                for (idx, entry) in entries.iter().enumerate() {
                    // Direction filter
                    match entry.direction {
                        PacketDirection::Incoming if !*show_incoming => continue,
                        PacketDirection::Outgoing if !*show_outgoing => continue,
                        _ => {}
                    }
                    // Ping filter
                    if entry.is_ping && !*show_pings {
                        continue;
                    }
                    // Text filter
                    if !filter_lower.is_empty() && !entry.name.to_lowercase().contains(&filter_lower) {
                        continue;
                    }

                    let dir_label = match entry.direction {
                        PacketDirection::Incoming => "IN ",
                        PacketDirection::Outgoing => "OUT",
                    };
                    let dir_color = match entry.direction {
                        PacketDirection::Incoming => Color32::from_rgb(100, 180, 255),
                        PacketDirection::Outgoing => Color32::from_rgb(255, 180, 100),
                    };

                    let header_text = format!("[{dir_label}] 0x{:04X} {}", entry.header, entry.name);

                    egui::CollapsingHeader::new(egui::RichText::new(&header_text).color(dir_color).monospace().size(11.0))
                        .id_salt(idx)
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(
                                egui::RichText::new(&entry.debug_content).monospace().size(10.0),
                            ));
                        });
                }
            });
    }

    fn render_map_section(ui: &mut egui::Ui, map_info: Option<&MapInfo>, show_map_details: &mut bool) {
        egui::CollapsingHeader::new("Map")
            .default_open(true)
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
