#![allow(incomplete_features)]
#![allow(clippy::too_many_arguments)]
#![feature(adt_const_params)]
#![feature(allocator_api)]
#![feature(generic_const_exprs)]
#![feature(iter_next_chunk)]
#![feature(negative_impls)]
#![feature(proc_macro_hygiene)]
#![feature(random)]
#![feature(type_changing_struct_update)]
#![feature(unsized_const_params)]
#![feature(variant_count)]
#![feature(anonymous_lifetime_in_impl_trait)]
#![feature(associated_type_defaults)]
#![feature(macro_metavar_expr)]
#![feature(unsafe_cell_access)]
#![feature(impl_trait_in_assoc_type)]
#![feature(thread_local)]

// Helper macro to time and print the startup time of Korangar
macro_rules! time_phase {
    ($message:expr, { $($statements:tt)* }) => {
        #[cfg(feature = "debug")]
        let _statement_timer = korangar_debug::logging::Timer::new($message);

        $($statements)*

        #[cfg(feature = "debug")]
        _statement_timer.stop();
    }
}

mod graphics;
mod input;
mod state;
#[macro_use]
mod interface;
mod loaders;
#[cfg(feature = "debug")]
mod networking;
mod renderer;
mod settings;
mod system;
mod world;

mod async_loads;
#[cfg(feature = "debug")]
mod debug_overlay_bridge;
mod game_action;
mod game_ui;
mod lobby_ui;
mod game_settings;
mod init;
mod interface_effects;
mod lobby;
mod sim_entities;
mod rendering;
mod sim_events;
mod state_sync;
mod ui_action;
mod window_event;

use std::io::Cursor;
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use cgmath::{Point3, Vector3};
use image::{EncodableLayout, ImageFormat, ImageReader};
use input::{InputReport, MouseInputMode, MouseModeExt};
use korangar_audio::{AudioEngine, SoundEffectKey};
#[cfg(feature = "debug")]
use korangar_debug::logging::{Colorize, print_debug};
#[cfg(feature = "debug")]
use korangar_debug::profile_block;
#[cfg(feature = "debug")]
use korangar_debug::profiling::Profiler;
use korangar_interface::Interface;
use korangar_interface::layout::MouseButton;
use korangar_simulation::{
    ClientTick, HotbarSlot, HotbarTab, HotkeyData, HotkeyState, HotkeyType, ItemId, MessageColor, SellItem, SkillId, SkillLevel,
    TilePosition,
};
#[cfg(feature = "debug")]
use networking::PacketHistory;
use renderer::InterfaceRenderer;
use rust_state::{ManuallyAssertExt, State};
use settings::{
    AudioSettings, AudioSettingsPathExt, GraphicsSettingsCapabilities, GraphicsSettingsPathExt, InterfaceSettings,
    InterfaceSettingsPathExt, OutputDeviceOption, OutputDeviceOptionId,
};
use state::hotbar::{HotbarPathExt, HotbarSlotContent};
use state::inventory::InventoryPathExt;
use state::localization::Localization;
use state::skills::SkillTreePathExt;
use state::theme::{CursorThemePathExt, IndicatorThemePathExt, InterfaceThemePathExt, WorldThemePathExt};
use state::{BufferedAction, ClientState, ClientStatePathExt, client_state, this_entity, this_player};
use wgpu::util::initialize_adapter_from_env_or_default;
use wgpu::wgt::{Dx12SwapchainKind, Dx12UseFrameLatencyWaitableObject};
use wgpu::{
    BackendOptions, Backends, DeviceDescriptor, Dx12BackendOptions, Dx12Compiler, ExperimentalFeatures, ForceShaderModelToken,
    GlBackendOptions, GlDebugFns, GlFenceBehavior, Gles3MinorVersion, Instance, InstanceDescriptor, InstanceFlags, MemoryBudgetThresholds,
    MemoryHints, NoopBackendOptions, Queue, Trace,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Icon, Window, WindowId};

use crate::graphics::*;
use crate::input::{CameraEvent, GameEvent, InputEvent, InputSystem, UiEvent};
use crate::interface::cursor::{MouseCursor, MouseCursorState};
use crate::interface::effect::InterfaceEffect;
use crate::interface::resource::{ItemSource, SkillSource};
use crate::interface::windows::*;
use crate::loaders::*;
#[cfg(feature = "debug")]
use crate::renderer::{AlignHorizontal, DebugMarkerRenderer};
use crate::renderer::{EffectRenderer, GameInterfaceRenderer};
use crate::settings::{
    GameSettingsPathExt, GraphicsSettings, IN_GAME_THEMES_PATH, KeybindingLookup, LightingMode, MENU_THEMES_PATH,
    ServiceSettingsPathExt, WORLD_THEMES_PATH,
};
use crate::state::SelectedServicePath;
use crate::state::skills::{LearnedSkill, bring_skill_to_level};
use crate::state::theme::{InterfaceTheme, InterfaceThemeType, WorldTheme};
use crate::system::GameTimer;
#[cfg(feature = "debug")]
use crate::world::MarkerIdentifier;
use crate::world::*;

const CLIENT_NAME: &str = "Korangar";
const DEFAULT_MAP: &str = "geffen";
const START_CAMERA_FOCUS_POINT: Point3<f32> = Point3::new(600.0, 0.0, 240.0);
const DEFAULT_BACKGROUND_MUSIC: Option<&str> = Some("bgm\\01.mp3");
const MAIN_MENU_CLICK_SOUND_EFFECT: &str = "버튼소리.wav";

const INITIAL_SCREEN_SIZE: ScreenSize = ScreenSize {
    width: 1920.0,
    height: 1080.0,
};

const INITIAL_SCALING_FACTOR: Scaling = Scaling::new(1.0);

static ICON_DATA: &[u8] = include_bytes!("../archive/data/icon.png");

/// CTR+C was sent, and the client is supposed to close.
pub static SHUTDOWN_SIGNAL: LazyLock<AtomicBool> = LazyLock::new(|| AtomicBool::new(false));

#[cfg(feature = "debug")]
const DEBUG_WINDOWS: &[WindowClass] = &[
    WindowClass::CacheStatistics,
    WindowClass::ClientStateInspector,
    WindowClass::PacketInspector,
    WindowClass::Profiler,
    WindowClass::RenderOptions,
];

// Create the `threads` module.
#[cfg(feature = "debug")]
korangar_debug::create_profiler_threads!(threads, {
    Main,
    Loader,
});

pub fn init_tls_rand() {
    use std::random::*;
    let mut seed = [0; 32];
    DefaultRandomSource.fill_bytes(&mut seed);
    rand_aes::tls::rand_seed(seed.into());
}

fn main() {
    // We start a frame so that functions trying to start a measurement don't panic.
    #[cfg(feature = "debug")]
    let _measurement = threads::Main::start_frame();

    initialize_shutdown_signal();

    time_phase!("create global thread pool", {
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .start_handler(|_| init_tls_rand())
            .build_global()
            .unwrap();
    });

    time_phase!("seed main random instance", {
        init_tls_rand();
    });

    // Check if korangar is in the correct working directory and if not, try to
    // correct it.
    // NOTE: This check might be temporary or feature gated in the future.
    time_phase!("adjust working directory", {
        if !std::fs::metadata("archive").is_ok_and(|metadata| metadata.is_dir()) {
            #[cfg(feature = "debug")]
            print_debug!(
                "[{}] failed to find archive directory, attempting to change working directory {}",
                "warning".yellow(),
                "korangar".magenta()
            );

            if let Err(_error) = std::env::set_current_dir("korangar") {
                #[cfg(feature = "debug")]
                print_debug!("[{}] failed to change working directory: {:?}", "error".red(), _error);
            }
        }
    });

    let args: Vec<String> = std::env::args().collect();
    let sync_cache = args.len() > 1 && &args[1] == "sync-cache";

    let Some(mut client) = Client::init(sync_cache) else {
        return;
    };

    let event_loop = EventLoop::new().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    let _ = event_loop.run_app(&mut client);
}

fn initialize_shutdown_signal() {
    ctrlc::set_handler(|| {
        println!("CTRL-C received. Shutting down");
        SHUTDOWN_SIGNAL.store(true, Ordering::SeqCst);
    })
    .expect("Error setting Ctrl-C handler");
}

use crate::rendering::{FrameContext, build_hotbar_key_labels, hotbar_slot_to_binding_action};
use crate::state_sync::SharedStateGenerations;

struct Client {
    pub(crate) game_file_loader: Arc<GameFileLoader>,
    #[cfg(feature = "debug")]
    pub(crate) action_loader: Arc<ActionLoader>,
    #[cfg(feature = "debug")]
    pub(crate) animation_loader: Arc<AnimationLoader>,
    pub(crate) async_loader: Arc<AsyncLoader>,
    pub(crate) effect_loader: Arc<EffectLoader>,
    pub(crate) font_loader: Arc<FontLoader>,
    #[cfg(feature = "debug")]
    pub(crate) map_loader: Arc<MapLoader>,
    #[cfg(feature = "debug")]
    pub(crate) sprite_loader: Arc<SpriteLoader>,
    pub(crate) texture_loader: Arc<TextureLoader>,
    pub(crate) library: Arc<Library>,

    pub(crate) interface_renderer: InterfaceRenderer,
    pub(crate) bottom_interface_renderer: GameInterfaceRenderer,
    pub(crate) middle_interface_renderer: GameInterfaceRenderer,
    pub(crate) top_interface_renderer: GameInterfaceRenderer,
    pub(crate) effect_renderer: EffectRenderer,
    #[cfg(feature = "debug")]
    pub(crate) debug_marker_renderer: DebugMarkerRenderer,
    #[cfg(feature = "debug")]
    pub(crate) aabb_instructions: Vec<DebugAabbInstruction>,
    #[cfg(feature = "debug")]
    pub(crate) circle_instructions: Vec<DebugCircleInstruction>,
    #[cfg(feature = "debug")]
    pub(crate) rectangle_instructions: Vec<DebugRectangleInstruction>,
    pub(crate) model_batches: Vec<ModelBatch>,
    pub(crate) model_instructions: Vec<ModelInstruction>,
    pub(crate) entity_instructions: Vec<EntityInstruction>,
    pub(crate) directional_shadow_model_batches: [Vec<ModelBatch>; PARTITION_COUNT],
    pub(crate) directional_shadow_model_instructions: Vec<ModelInstruction>,
    pub(crate) directional_shadow_entity_instructions: [Vec<EntityInstruction>; PARTITION_COUNT],
    pub(crate) point_shadow_model_batches: Vec<ModelBatch>,
    pub(crate) point_shadow_model_instructions: Vec<ModelInstruction>,
    pub(crate) point_shadow_entity_instructions: Vec<EntityInstruction>,
    pub(crate) point_light_with_shadow_instructions: Vec<PointLightWithShadowInstruction>,
    pub(crate) point_light_instructions: Vec<PointLightInstruction>,
    pub(crate) ground_effect_instructions: Vec<GroundEffectInstruction>,

    pub(crate) input_system: InputSystem,

    pub(crate) interface: Interface<'static, ClientState>,
    pub(crate) mouse_cursor: MouseCursor,
    pub(crate) show_interface: bool,
    pub(crate) game_timer: GameTimer,

    #[cfg(feature = "debug")]
    pub(crate) debug_camera: DebugCamera,
    pub(crate) start_camera: StartCamera,
    pub(crate) player_camera: PlayerCamera,
    pub(crate) directional_shadow_camera: DirectionalShadowCamera,
    pub(crate) directional_shadow_partitions: Arc<Mutex<[DirectionalShadowPartition; PARTITION_COUNT]>>,
    pub(crate) point_shadow_camera: PointShadowCamera,

    pub(crate) input_event_buffer: Vec<InputEvent>,

    pub(crate) particle_holder: ParticleHolder,
    pub(crate) point_light_manager: PointLightManager,
    pub(crate) effect_holder: EffectHolder,

    pub(crate) point_light_set_buffer: ResourceSetBuffer<LightSourceKey>,
    pub(crate) directional_shadow_object_set_buffer: ResourceSetBuffer<ObjectKey>,
    pub(crate) point_shadow_object_set_buffer: ResourceSetBuffer<ObjectKey>,
    pub(crate) deferred_object_set_buffer: ResourceSetBuffer<ObjectKey>,
    #[cfg(feature = "debug")]
    pub(crate) bounding_box_object_set_buffer: ResourceSetBuffer<ObjectKey>,

    #[cfg(feature = "debug")]
    #[allow(dead_code)]
    pub(crate) pathing_texture_set: Arc<TextureSet>,
    #[cfg(feature = "debug")]
    pub(crate) tile_texture_set: Arc<TextureSet>,

    pub(crate) main_menu_click_sound_effect: SoundEffectKey,

    pub(crate) audio_engine: Arc<AudioEngine<GameFileLoader>>,
    pub(crate) active_audio_settings: AudioSettings,
    pub(crate) active_interface_settings: InterfaceSettings,
    pub(crate) active_graphics_settings: GraphicsSettings,
    #[allow(dead_code)]
    pub(crate) keybinding_settings: crate::settings::PersistentKeybindingSettings,
    pub(crate) keybinding_lookup: KeybindingLookup,
    #[cfg(feature = "debug")]
    pub(crate) raw_hotkeys: Vec<(u16, u16, korangar_simulation::HotkeyState)>,
    #[cfg(feature = "debug")]
    pub(crate) hotkey_rotates: std::collections::HashMap<u16, u8>,
    #[cfg(feature = "debug")]
    pub(crate) cached_combat_stats: Vec<(String, String)>,
    pub(crate) graphics_engine: GraphicsEngine,
    pub(crate) queue: Queue,
    #[cfg(feature = "debug")]
    pub(crate) was_debug_camera_active: bool,
    pub(crate) window: Option<Arc<Window>>,

    pub(crate) map: Option<Arc<Map>>,
    #[cfg(feature = "debug")]
    pub(crate) current_map_name: String,
    /// Lightweight collision data extracted from the map for simulation.
    /// Updated whenever a new map is loaded.
    pub(crate) map_collision_data: Option<Arc<korangar_simulation::MapCollisionData>>,
    /// Simulation thread handle. Runs entity position updates at a fixed rate.
    pub(crate) sim_thread: korangar_simulation::SimThreadHandle,
    /// Last-seen generation counters for shared state polling.
    pub(crate) generations: SharedStateGenerations,
    pub(crate) client_state: State<ClientState>,
    /// Side effects from gameplay event processing, consumed after each event.
    pub(crate) interface_effects: Vec<crate::interface::effect::InterfaceEffect>,

    /// Extended hotbar slots not tracked by the RustState path system.
    /// Tab 0 slots 10..37 and all of tab 1 (0..37).
    pub(crate) extended_hotbar_tab0: Vec<Option<crate::state::hotbar::HotbarSlotContent>>,
    pub(crate) extended_hotbar_tab1: Vec<Option<crate::state::hotbar::HotbarSlotContent>>,

    // ── Game UI (egui, always active) ──────────────────────
    pub(crate) game_ui: Option<crate::game_ui::GameUi>,
    pub(crate) lobby_ui: Option<crate::lobby_ui::LobbyUi>,

    // ── Debug overlay (egui) ──────────────────────────────
    #[cfg(feature = "debug")]
    pub(crate) debug_overlay_bridge: Option<crate::debug_overlay_bridge::DebugOverlayBridge>,
    #[cfg(feature = "debug")]
    pub(crate) packet_receiver: Option<std::sync::mpsc::Receiver<korangar_debug::overlay::PacketEntry>>,
}

impl Client {
    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            return;
        }

        if SHUTDOWN_SIGNAL.load(Ordering::SeqCst) {
            event_loop.exit();
            return;
        }

        #[cfg(feature = "debug")]
        let _measurement = threads::Main::start_frame();

        #[cfg(feature = "debug")]
        let clear_measurement = Profiler::start_measurement("clear instructions");

        self.clear_render_buffers();

        #[cfg(feature = "debug")]
        clear_measurement.stop();

        // We can only apply the graphic changes and reconfigure the surface once the
        // previous image was presented. Moving this function to the end of the
        // function results in surface configuration errors under DX12.
        #[cfg(feature = "debug")]
        let settings_measurement = Profiler::start_measurement("update settings");
        self.update_settings();
        #[cfg(feature = "debug")]
        settings_measurement.stop();

        // TODO: Shouldn't this happen later? After the scaling has been potentially
        // changed by the UI.
        #[cfg(feature = "debug")]
        let scaling_measurement = Profiler::start_measurement("update scaling");

        let scaling = *self.client_state.follow(client_state().interface_settings().scaling());
        self.bottom_interface_renderer.update_scaling(scaling);
        self.middle_interface_renderer.update_scaling(scaling);
        self.top_interface_renderer.update_scaling(scaling);

        #[cfg(feature = "debug")]
        scaling_measurement.stop();

        #[cfg(feature = "debug")]
        let wait_frame_measurement = Profiler::start_measurement("wait for next frame");
        let frame = self.graphics_engine.wait_for_next_frame();
        #[cfg(feature = "debug")]
        wait_frame_measurement.stop();

        #[cfg(feature = "debug")]
        let timer_measurement = Profiler::start_measurement("update timers");

        let delta_time = self.game_timer.update();
        let animation_timer_ms = self.game_timer.get_animation_timer_ms();
        let client_tick = self.game_timer.get_client_tick();

        #[cfg(feature = "debug")]
        timer_measurement.stop();

        let mut input_report = self.input_system.update_delta(client_tick);
        input_report.mouse_target = PickerTarget::from(self.graphics_engine.get_picker_value());

        #[cfg(feature = "debug")]
        let consume_state_measurement = Profiler::start_measurement("consume shared state");

        let mut snapshot = self.consume_shared_state();

        #[cfg(feature = "debug")]
        consume_state_measurement.stop();

        #[cfg(feature = "debug")]
        let sync_entities_measurement = Profiler::start_measurement("sync entities");

        self.sync_entities(
            &snapshot.entity_states,
            snapshot.entity_states_generation,
            snapshot.ready,
            client_tick,
            delta_time,
        );

        #[cfg(feature = "debug")]
        sync_entities_measurement.stop();

        // For the debug overlay, always read the latest sim entity states
        // directly from shared state (the snapshot only contains them on
        // generation changes, which would cause flickering).
        #[cfg(feature = "debug")]
        let sim_entity_states = self.sim_thread.lock_game_state().entity_states.read().clone();
        #[cfg(feature = "debug")]
        let sim_performance = snapshot.sim_performance.clone();
        let shared_status_effects = std::mem::take(&mut snapshot.status_effects);
        let sim_buffered_target = snapshot.buffered_target.take();

        #[cfg(feature = "debug")]
        let picker_measurement = Profiler::start_measurement("update picker target");

        if let PickerTarget::Entity(entity_id) = input_report.mouse_target
            && let Some(entity) = self
                .client_state
                .follow_mut(client_state())
                .entities
                .iter_mut()
                .find(|entity| entity.get_entity_id() == entity_id)
            && entity.are_details_unavailable()
        {
            self.sim_thread
                .send_game(korangar_simulation::GameCommand::EntityDetails(entity_id));
            entity.set_details_requested();
        }

        #[cfg(feature = "debug")]
        picker_measurement.stop();

        #[cfg(feature = "debug")]
        let ui_effects_measurement = Profiler::start_measurement("process ui effects");

        {
            #[cfg(feature = "debug")]
            profile_block!("apply persistent state");

            // Apply persistent state (skills, inventory, hotbar, dialog, etc.)
            // and process one-shot sim events (damage particles, entity
            // animations) and interface effects (window open/close) from the
            // simulation thread's frame output.
            self.apply_persistent_state(snapshot, client_tick);
        }

        {
            #[cfg(feature = "debug")]
            profile_block!("poll lobby state");

            // Poll shared state for transitions AFTER SimEvents and persistent
            // state so that SetInventory, stats, skills from the same frame are
            // applied first. ChangeToMap resets generation counters, forcing
            // re-application on the next frame.
            self.poll_lobby_state(client_tick);
        }

        {
            #[cfg(feature = "debug")]
            profile_block!("process interface effects");

            // Drain accumulated interface effects (window open/close, sound
            // effects, error dialogs) produced by sim event processing, lobby
            // polling, and persistent state application above.
            self.process_interface_effects();
        }

        #[cfg(feature = "debug")]
        ui_effects_measurement.stop();

        #[cfg(feature = "debug")]
        let input_event_measurement = Profiler::start_measurement("process user events");

        // Drain UI framework events (button clicks, focus changes, window
        // interactions) and collect application-level events into
        // input_event_buffer for game logic to process below.
        self.interface.process_events(&mut self.input_event_buffer);
        let interface_has_focus = self.interface.has_focus();

        if self.interface.get_mouse_mode().is_rotating_camera() {
            // TODO: Does this really need to be a InputEvent?
            let rotation = input_report.mouse_delta.width;
            self.input_event_buffer.push(InputEvent::Camera(CameraEvent::Rotate { rotation }));
        }

        if !interface_has_focus {
            self.input_system.handle_keyboard_input(
                &mut self.input_event_buffer,
                &self.keybinding_lookup,
                #[cfg(feature = "debug")]
                self.interface.get_mouse_mode().is_default(),
                #[cfg(feature = "debug")]
                *self.client_state.follow(client_state().render_options().use_debug_camera()),
            );
        }

        // Debug overlay toggle always works, even when interface has focus.
        // The input system skips keyboard processing when a UI element has
        // focus, but we still want F12 to reach the overlay toggle handler.
        #[cfg(feature = "debug")]
        if interface_has_focus && self.input_system.is_key_pressed(korangar_input::InputKeyCode::F12) {
            self.input_event_buffer.push(InputEvent::Ui(UiEvent::ToggleDebugOverlay));
        }

        let input_events: Vec<_> = self.input_event_buffer.drain(..).collect();

        for event in input_events {
            self.process_input_event(event, event_loop, client_tick, &input_report, delta_time);
        }
        self.process_interface_effects();

        #[cfg(feature = "debug")]
        input_event_measurement.stop();

        #[cfg(feature = "debug")]
        let loads_measurement = Profiler::start_measurement("complete async loads");

        self.process_async_loads(client_tick);

        #[cfg(feature = "debug")]
        loads_measurement.stop();

        // Update the packet history callback.
        #[cfg(feature = "debug")]
        {
            profile_block!("update packet history");

            let is_packet_inspector_open = self.interface.is_window_with_class_open(WindowClass::PacketInspector);
            self.client_state
                .follow_mut(client_state().packet_history())
                .update(is_packet_inspector_open);
        }

        #[cfg(feature = "debug")]
        {
            profile_block!("update cache statistics");

            self.client_state.follow_mut(client_state().cache_statistics()).update(
                delta_time,
                &self.map_loader,
                &self.texture_loader,
                &self.sprite_loader,
                &self.font_loader,
                &self.audio_engine,
                &self.action_loader,
                &self.animation_loader,
                &self.effect_loader,
            );
        }

        let currently_playing = self.client_state.try_follow(this_player()).is_some();

        // Run the game UI logic (egui layout + input) and process the
        // resulting actions. Only the GPU draw step is deferred to
        // render_world.
        #[cfg(feature = "debug")]
        let game_ui_measurement = Profiler::start_measurement("game ui update");
        if currently_playing
            && let Some(game_ui) = self.game_ui.as_mut()
            && let Some(window) = self.window.as_ref()
        {
            let client = self.client_state.follow(client_state());
            let hotbar_key_labels = build_hotbar_key_labels(&self.keybinding_settings);

            // Build a zero-copy skill tree snapshot for the egui skills window.
            let skill_tree_layout = self.client_state.follow(client_state().skill_tree().layout());
            let available_skill_points = self.client_state.try_follow(this_player().skill_points()).copied().unwrap_or(0);
            let skill_tree_snapshot = crate::game_ui::SkillTreeSnapshot {
                layout: skill_tree_layout,
                learned_skills: client.skill_tree.skills(),
                available_skill_points,
            };

            // Build cursor info for egui cursor rendering.
            // Use the grab cursor when dragging a skill from the skill window.
            let cursor_override = if game_ui.is_dragging() {
                Some(crate::interface::cursor::MouseCursorState::Grab)
            } else {
                None
            };
            let scaling = *self.client_state.follow(client_state().interface_settings().scaling());
            let cursor_info = crate::game_ui::CursorInfo {
                sprites: self.mouse_cursor.get_cursor_sprites(scaling.get_factor(), cursor_override),
            };

            let ui_actions = game_ui.update(
                window,
                &shared_status_effects,
                &client.hotbar,
                &self.extended_hotbar_tab0,
                &self.extended_hotbar_tab1,
                &self.library,
                &hotbar_key_labels,
                &skill_tree_snapshot,
                self.graphics_engine.device(),
                Some(&cursor_info),
            );

            for action in ui_actions {
                match action {
                    crate::game_ui::GameUiAction::ActivateHotbarSlot { tab: _, slot } => {
                        self.sim_thread
                            .send_game(korangar_simulation::GameCommand::ActivateHotbarSlot {
                                slot: korangar_simulation::HotbarSlot(slot),
                            });
                    }
                    crate::game_ui::GameUiAction::ClearHotbarSlot { tab, slot } => {
                        self.sim_thread
                            .send_game(korangar_simulation::GameCommand::SetHotkeyData {
                                tab: korangar_simulation::HotbarTab(tab),
                                slot: korangar_simulation::HotbarSlot(slot),
                                hotkey_data: korangar_simulation::HotkeyData::UNBOUND,
                            });
                    }
                    crate::game_ui::GameUiAction::SetHotbarSlotLevel { tab, slot, level } => {
                        let content = match tab {
                            0 if (slot as usize) < 10 => client.hotbar.get_slot(korangar_simulation::HotbarSlot(slot)).as_ref(),
                            0 => self.extended_hotbar_tab0.get(slot as usize - 10).and_then(|c| c.as_ref()),
                            1 => self.extended_hotbar_tab1.get(slot as usize).and_then(|c| c.as_ref()),
                            _ => None,
                        };
                        if let Some(content) = content {
                            let mut hotkey_data = content.to_hotkey_data();
                            hotkey_data.quantity_or_skill_level = level;
                            self.sim_thread
                                .send_game(korangar_simulation::GameCommand::SetHotkeyData {
                                    tab: korangar_simulation::HotbarTab(tab),
                                    slot: korangar_simulation::HotbarSlot(slot),
                                    hotkey_data,
                                });
                        }
                    }
                    crate::game_ui::GameUiAction::SwapHotbarSlots {
                        from_tab,
                        from_slot,
                        to_tab,
                        to_slot,
                    } => {
                        // Read both slot contents, then send SetHotkeyData for each.
                        let get_hotkey = |tab: u16, slot: u16| -> korangar_simulation::HotkeyData {
                            let content = match tab {
                                0 if (slot as usize) < 10 => {
                                    client.hotbar.get_slot(korangar_simulation::HotbarSlot(slot)).as_ref()
                                }
                                0 => self.extended_hotbar_tab0.get(slot as usize - 10).and_then(|c| c.as_ref()),
                                1 => self.extended_hotbar_tab1.get(slot as usize).and_then(|c| c.as_ref()),
                                _ => None,
                            };
                            content
                                .map(|c| c.to_hotkey_data())
                                .unwrap_or(korangar_simulation::HotkeyData::UNBOUND)
                        };
                        let from_data = get_hotkey(from_tab, from_slot);
                        let to_data = get_hotkey(to_tab, to_slot);

                        self.sim_thread
                            .send_game(korangar_simulation::GameCommand::SetHotkeyData {
                                tab: korangar_simulation::HotbarTab(from_tab),
                                slot: korangar_simulation::HotbarSlot(from_slot),
                                hotkey_data: to_data,
                            });
                        self.sim_thread
                            .send_game(korangar_simulation::GameCommand::SetHotkeyData {
                                tab: korangar_simulation::HotbarTab(to_tab),
                                slot: korangar_simulation::HotbarSlot(to_slot),
                                hotkey_data: from_data,
                            });
                    }
                    crate::game_ui::GameUiAction::ChangeHotbarKeybinding {
                        tab,
                        slot,
                        key_name,
                        alt,
                        ctrl,
                        shift,
                    } => {
                        if let Some(action) = hotbar_slot_to_binding_action(tab, slot) {
                            if let Some(index) = self
                                .keybinding_settings
                                .bindings
                                .iter()
                                .position(|b| b.action == action)
                            {
                                self.keybinding_settings.update_key(index, &key_name, alt, ctrl, shift);
                            } else if let Some(key_code) = korangar_input::InputKeyCode::from_name(&key_name) {
                                // No existing binding — add a new one.
                                self.keybinding_settings.inner.bindings.push(korangar_input::Keybinding {
                                    combo: korangar_input::KeyCombo { key: key_code, alt, ctrl, shift },
                                    action,
                                    trigger: korangar_input::TriggerMode::PressAndRelease,
                                });
                            }
                            self.keybinding_lookup = self.keybinding_settings.build_lookup();
                        }
                    }
                    crate::game_ui::GameUiAction::LevelUpSkills { skill_ids } => {
                        for skill_id in skill_ids {
                            self.sim_thread
                                .send_game(korangar_simulation::GameCommand::LevelUpSkill(
                                    ragnarok_packets::SkillId(skill_id as u16),
                                ));
                        }
                    }
                    crate::game_ui::GameUiAction::AssignSkillToSlot {
                        skill_id,
                        skill_level,
                        target_tab,
                        target_slot,
                    } => {
                        self.sim_thread
                            .send_game(korangar_simulation::GameCommand::SetHotkeyData {
                                tab: korangar_simulation::HotbarTab(target_tab),
                                slot: korangar_simulation::HotbarSlot(target_slot),
                                hotkey_data: korangar_simulation::HotkeyData {
                                    hotkey_type: korangar_simulation::HotkeyType::Skill,
                                    item_or_skill_id: skill_id,
                                    quantity_or_skill_level: skill_level,
                                },
                            });
                    }
                }
            }
        }
        #[cfg(feature = "debug")]
        game_ui_measurement.stop();

        // Run the lobby UI when not playing.
        if !currently_playing
            && let Some(lobby_ui) = self.lobby_ui.as_mut()
            && let Some(window) = self.window.as_ref()
        {
            let client = self.client_state.follow(client_state());

            // Build service list from client_info.
            let client_info = self.client_state.follow(client_state().client_info());
            let services: Vec<(String, u32)> = client_info.services.iter().enumerate().map(|(i, s)| {
                let name = s.display_name.clone().unwrap_or_else(|| format!("Server {}", i + 1));
                (name, i as u32)
            }).collect();

            // Build server list.
            let servers: Vec<crate::lobby_ui::ServerListEntry> = client.character_servers.iter().map(|s| {
                crate::lobby_ui::ServerListEntry {
                    name: s.server_name.clone(),
                    user_count: s.user_count,
                }
            }).collect();

            // Build character slot list.
            let char_slots: Vec<Option<crate::lobby_ui::CharacterSlotEntry>> = client.character_slots.slots().iter().map(|slot| {
                slot.as_ref().map(|c| crate::lobby_ui::CharacterSlotEntry {
                    character_id: c.character_id.0,
                    name: c.name.clone(),
                    base_level: c.base_level,
                    job_level: c.job_level,
                    map_name: c.map_name.clone(),
                })
            }).collect();

            let scaling = *self.client_state.follow(client_state().interface_settings().scaling());
            let lobby_data = crate::lobby_ui::LobbyData {
                services: &services,
                servers: &servers,
                character_slots: &char_slots,
            };

            let lobby_actions = lobby_ui.update(
                window,
                &lobby_data,
                &self.mouse_cursor,
                scaling.get_factor(),
                self.graphics_engine.device(),
            );

            for action in lobby_actions {
                match action {
                    crate::lobby_ui::LobbyUiAction::LogIn { service_index, username, password, remember_username, remember_password } => {
                        use crate::loaders::PacketVersion;

                        // Read service data (immutable borrow ends with this block).
                        let service_data = {
                            let services = self.client_state.follow(client_state().client_info().services());
                            services.get(service_index).map(|s| {
                                let pv = s.packet_version.as_ref().map(|pv| match pv {
                                    PacketVersion::_20220406 => 20220406u64,
                                    PacketVersion::Unsupported(v) => *v,
                                });
                                (s.service_id(), s.address.clone(), s.port, pv)
                            })
                        };

                        if let Some((sid, address, port, packet_version)) = service_data {
                            // Save login settings.
                            let login_settings = self.client_state.follow_mut(client_state().login_settings());
                            login_settings.recent_service_id = Some(sid);
                            let entry = login_settings.service_settings.entry(sid).or_default();
                            entry.username = username.clone();
                            entry.password = password.clone();
                            entry.remember_username = remember_username;
                            entry.remember_password = remember_password;

                            self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::Login {
                                address,
                                port,
                                username,
                                password,
                                packet_version,
                            });
                        }
                    }
                    crate::lobby_ui::LobbyUiAction::SelectServer { index } => {
                        let client = self.client_state.follow(client_state());
                        if let Some(server) = client.character_servers.get(index) {
                            let server = server.clone();
                            self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::DisconnectFromLogin);
                            self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::SelectServer { server });
                        }
                    }
                    crate::lobby_ui::LobbyUiAction::SelectCharacter { slot } => {
                        self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::SelectCharacter(slot));
                    }
                    crate::lobby_ui::LobbyUiAction::CreateCharacter { slot, name } => {
                        self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::CreateCharacter { slot, name });
                    }
                    crate::lobby_ui::LobbyUiAction::DeleteCharacter { character_id } => {
                        self.client_state.follow_mut(client_state()).currently_deleting = Some(korangar_simulation::CharacterId(character_id));
                        self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::DeleteCharacter(korangar_simulation::CharacterId(character_id)));
                    }
                    crate::lobby_ui::LobbyUiAction::SwitchCharacterSlot { origin, destination } => {
                        self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::SwitchCharacterSlot {
                            origin_slot: origin,
                            destination_slot: destination,
                        });
                    }
                    crate::lobby_ui::LobbyUiAction::OpenCharacterCreation { slot } => {
                        lobby_ui.set_screen(crate::lobby_ui::LobbyScreen::CharacterCreation { slot });
                    }
                    crate::lobby_ui::LobbyUiAction::CancelCharacterCreation => {
                        lobby_ui.set_screen(crate::lobby_ui::LobbyScreen::CharacterSelection);
                    }
                    crate::lobby_ui::LobbyUiAction::LogOut => {
                        self.sim_thread.send_lobby(korangar_simulation::LobbyCommand::DisconnectFromCharacter);
                    }
                }
            }
        }

        // Update entities (before borrowing map for rendering).
        if self.map.is_some() {
            #[cfg(feature = "debug")]
            let update_entities_measurement = Profiler::start_measurement("update entities");

            #[cfg(feature = "debug")]
            let render_options = *self.client_state.follow(client_state().render_options());

            self.update_entities(
                currently_playing,
                #[cfg(feature = "debug")]
                &render_options,
                client_tick,
            );

            #[cfg(feature = "debug")]
            update_entities_measurement.stop();
        }

        self.render_world(
            frame,
            FrameContext {
                client_tick,
                delta_time,
                animation_timer_ms,
                input_report,
                currently_playing,
                sim_buffered_target,
                #[cfg(feature = "debug")]
                sim_entity_states,
                #[cfg(feature = "debug")]
                sim_performance,
                interface_has_focus,
                scaling,
            },
        );

        #[cfg(feature = "debug")]
        let apply_state_measurement = Profiler::start_measurement("apply state");

        // Unset the highlighted skill just before applying. That way, if the skill is
        // still hovered the value will be the same as before, if not it will clear the
        // highlighted.
        *self.client_state.follow_mut(client_state().skill_tree_window().highlighted_skill()) = None;

        // Apply the game state after all the UI work + rendering is done.
        if let Err(_errors) = self.client_state.apply() {
            #[cfg(feature = "debug")]
            {
                print_debug!("[{}] failed to apply {} updates: ", "error".red(), _errors.len());
                _errors.into_iter().for_each(|error| print_debug!("path: {}", error.type_name));
            }
        }

        #[cfg(feature = "debug")]
        apply_state_measurement.stop();
    }

    fn process_input_event(
        &mut self,
        event: InputEvent,
        event_loop: &ActiveEventLoop,
        client_tick: ClientTick,
        _input_report: &InputReport,
        delta_time: f64,
    ) {
        match event {
            InputEvent::Camera(e) => self.handle_camera_action(e, delta_time),
            InputEvent::Ui(e) => self.handle_ui_action(e, client_tick),
            InputEvent::Game(e) => self.handle_game_action(e, client_tick, event_loop),
        }
    }
}
