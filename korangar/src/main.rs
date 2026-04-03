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
mod game_action;
mod game_settings;
mod interface_effects;
mod lobby;
mod sim_entities;
mod rendering;
mod sim_events;
mod state_sync;
mod ui_action;

use std::collections::HashMap;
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
    ClientTick, HotbarSlot, HotkeyState, HotkeyType, ItemId, MessageColor, SellItem, SkillId, SkillLevel, SupportedPacketVersion,
    TilePosition, UnitId,
};
#[cfg(feature = "debug")]
use networking::PacketHistory;
use renderer::InterfaceRenderer;
use rust_state::{ManuallyAssertExt, State};
#[cfg(feature = "debug")]
use rust_state::{VecIndexExt, VecLookupExt};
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
    GameSettingsPathExt, GraphicsSettings, IN_GAME_THEMES_PATH, KeybindingLookup, KeybindingSettings, LightingMode, MENU_THEMES_PATH,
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
const ROLLING_CUTTER_ID: SkillId = SkillId(2036);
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

#[cfg(feature = "debug")]
struct ActiveStatusEffect {
    index: u16,
    entity_id: korangar_simulation::EntityId,
    started: std::time::Instant,
    duration_ms: u32,
    remaining_ms: u32,
    values: [u32; 3],
}

/// Saved connection/login data for reconnecting to servers.

use crate::rendering::FrameContext;
use crate::state_sync::SharedStateGenerations;

/// Snapshot of data read from SharedGameState during the lock window.
/// Passed to sub-methods to avoid a huge number of individual parameters.
pub(crate) struct SharedStateSnapshot {
    pub(crate) ready: bool,
    pub(crate) entity_states: Option<Vec<korangar_simulation::SimEntityState>>,
    pub(crate) entity_states_generation: u64,
    pub(crate) buffered_target: Option<korangar_simulation::EntityId>,
    pub(crate) sim_events: Vec<korangar_simulation::SimEvent>,
    pub(crate) return_to_lobby: bool,
    pub(crate) stat_costs: Option<Option<korangar_simulation::StatCosts>>,
    pub(crate) stat_costs_generation: u64,
    pub(crate) player_stats: Option<Vec<korangar_simulation::StatType>>,
    pub(crate) player_stats_generation: u64,
    pub(crate) skill_tree: Option<Vec<korangar_simulation::SkillInformation>>,
    pub(crate) skill_tree_generation: u64,
    pub(crate) friend_list: Option<Vec<korangar_simulation::Friend>>,
    pub(crate) friend_list_generation: u64,
    pub(crate) chat_count: usize,
    pub(crate) new_chat_messages: Vec<korangar_simulation::shared_state::ChatMessage>,
    pub(crate) inventory: Option<Vec<korangar_simulation::InventoryItem<korangar_simulation::NoMetadata>>>,
    pub(crate) inventory_generation: u64,
    pub(crate) hotbar: Option<Vec<korangar_simulation::HotkeyState>>,
    pub(crate) hotbar_generation: u64,
    pub(crate) dialog: Option<korangar_simulation::SharedDialogState>,
    pub(crate) dialog_generation: u64,
    pub(crate) shop: Option<korangar_simulation::SharedShopState>,
    pub(crate) shop_generation: u64,
    pub(crate) ground_items: Option<Vec<korangar_simulation::SharedGroundItem>>,
    pub(crate) ground_items_generation: u64,
    pub(crate) client_tick_sync: Option<(ClientTick, std::time::Instant)>,
    pub(crate) pending_map_change: Option<korangar_simulation::PendingMapChange>,
    pub(crate) player_resurrected: bool,
    pub(crate) pending_friend_request: Option<korangar_simulation::Friend>,
    pub(crate) pending_skill_targeting: Option<korangar_simulation::SkillTargetingRequest>,
    pub(crate) interface_effects: Vec<korangar_simulation::SimInterfaceEffect>,
}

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

    /// Simulation context: networking, connection state, path finder.
    /// Will move to the simulation thread in a future phase.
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
    pub(crate) pathing_texture_set: Arc<TextureSet>,
    #[cfg(feature = "debug")]
    pub(crate) tile_texture_set: Arc<TextureSet>,

    pub(crate) main_menu_click_sound_effect: SoundEffectKey,

    pub(crate) audio_engine: Arc<AudioEngine<GameFileLoader>>,
    pub(crate) active_audio_settings: AudioSettings,
    pub(crate) active_interface_settings: InterfaceSettings,
    pub(crate) active_graphics_settings: GraphicsSettings,
    #[allow(dead_code)]
    pub(crate) keybinding_settings: KeybindingSettings,
    pub(crate) keybinding_lookup: KeybindingLookup,
    #[cfg(feature = "debug")]
    pub(crate) raw_hotkeys: Vec<(u16, u16, korangar_simulation::HotkeyState)>,
    #[cfg(feature = "debug")]
    pub(crate) hotkey_rotates: std::collections::HashMap<u16, u8>,
    #[cfg(feature = "debug")]
    pub(crate) cached_combat_stats: Vec<(String, String)>,
    #[cfg(feature = "debug")]
    pub(crate) active_status_effects: Vec<ActiveStatusEffect>,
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
    /// Latest simulation snapshot. Produced each frame after entity updates.
    /// Simulation thread handle. Runs entity position updates at a fixed rate.
    pub(crate) sim_thread: korangar_simulation::SimThreadHandle,
    /// Last-seen generation counters for shared state polling.
    pub(crate) generations: SharedStateGenerations,
    pub(crate) client_state: State<ClientState>,
    /// Side effects from gameplay event processing, consumed after each event.
    pub(crate) interface_effects: Vec<crate::interface::effect::InterfaceEffect>,
}

impl Client {
    /// Send a command to the simulation thread.
    fn send_command(&self, command: korangar_simulation::SimThreadCommand) {
        self.sim_thread.send(command);
    }

    fn init(sync_cache: bool) -> Option<Self> {
        time_phase!("load graphics settings", {
            let picker_value = Arc::new(AtomicU64::new(0));
            let directional_shadow_partitions = Arc::new(Mutex::new([DirectionalShadowPartition::default(); PARTITION_COUNT]));
            let input_system = InputSystem::new();
            let graphics_settings = GraphicsSettings::new();
        });

        time_phase!("create adapter", {
            let instance = Instance::new(InstanceDescriptor {
                backends: Backends::all().with_env(),
                flags: InstanceFlags::from_build_config().with_env(),
                memory_budget_thresholds: MemoryBudgetThresholds::default(),
                backend_options: BackendOptions {
                    gl: GlBackendOptions {
                        gles_minor_version: Gles3MinorVersion::Automatic,
                        fence_behavior: GlFenceBehavior::Normal,
                        debug_fns: GlDebugFns::Auto,
                    },
                    dx12: Dx12BackendOptions {
                        shader_compiler: Dx12Compiler::StaticDxc.with_env(),
                        presentation_system: Dx12SwapchainKind::DxgiFromHwnd,
                        latency_waitable_object: Dx12UseFrameLatencyWaitableObject::Wait,
                        force_shader_model: ForceShaderModelToken::default(),
                        agility_sdk: None,
                    },
                    noop: NoopBackendOptions { enable: false },
                },
                // On Vulkan, Metal and Dx12, this is currently unused.
                display: None,
            });

            let adapter = pollster::block_on(async { initialize_adapter_from_env_or_default(&instance, None).await.unwrap() });

            #[cfg(feature = "debug")]
            {
                let adapter_info = adapter.get_info();
                print_debug!("using adapter {} ({})", adapter_info.name, adapter_info.backend);
                print_debug!("using device {} ({})", adapter_info.device, adapter_info.vendor);
                print_debug!("using driver {} ({})", adapter_info.driver, adapter_info.driver_info);
            }
        });

        time_phase!("create device", {
            let capabilities = Capabilities::from_adapter(&adapter);

            let (device, queue) = pollster::block_on(async {
                adapter
                    .request_device(&DeviceDescriptor {
                        label: None,
                        required_features: capabilities.get_required_features(),
                        required_limits: capabilities.get_required_limits(),
                        experimental_features: ExperimentalFeatures::disabled(),
                        memory_hints: MemoryHints::Performance,
                        trace: Trace::Off,
                    })
                    .await
                    .unwrap()
            });

            #[cfg(feature = "debug")]
            device.on_uncaptured_error(Arc::new(error_handler));

            #[cfg(feature = "debug")]
            print_debug!("received {} and {}", "queue".magenta(), "device".magenta());
        });

        time_phase!("create shader compiler", {
            let shader_compiler = ShaderCompiler::new(device.clone());
        });

        time_phase!("create game file loader", {
            let game_file_loader = Arc::new(GameFileLoader::default());

            game_file_loader.load_archives_from_settings();
            game_file_loader.load_patched_lua_files();
        });

        time_phase!("calculate game file hash", {
            let game_file_hash = game_file_loader.calculate_hash();
            #[cfg(feature = "debug")]
            print_debug!("game file hash: {}", game_file_hash);
        });

        time_phase!("create audio engine", {
            let mut audio_settings = AudioSettings::new();
            let preferred_device = audio_settings.preferred_device_id.clone().map(korangar_audio::DeviceId::new);
            #[cfg(feature = "debug")]
            match &preferred_device {
                Some(id) => print_debug!("preferred audio device: {}", id.as_str().magenta()),
                None => print_debug!("no preferred audio device, using system default"),
            }

            let audio_engine = Arc::new(AudioEngine::new(game_file_loader.clone(), preferred_device));
            audio_engine.set_background_music_volume(0.1);

            // Build the device list for audio settings.
            let mut device_options = vec![OutputDeviceOption {
                display_name: "System Default".to_string(),
                device_id: None,
                index: OutputDeviceOptionId(0),
            }];
            for (i, info) in audio_engine.list_output_devices().into_iter().enumerate() {
                device_options.push(OutputDeviceOption {
                    display_name: info.name.to_string(),
                    device_id: Some(info.id.as_str().to_string()),
                    index: OutputDeviceOptionId(i + 1),
                });
            }
            audio_settings.set_device_list(device_options);
        });

        time_phase!("create resource managers", {
            std::fs::create_dir_all(MENU_THEMES_PATH).unwrap();
            std::fs::create_dir_all(IN_GAME_THEMES_PATH).unwrap();
            std::fs::create_dir_all(WORLD_THEMES_PATH).unwrap();

            let model_loader = Arc::new(ModelLoader::new(game_file_loader.clone(), capabilities.bindless_support()));
            let texture_loader = Arc::new(TextureLoader::new(
                device.clone(),
                queue.clone(),
                &shader_compiler,
                &capabilities,
                game_file_loader.clone(),
            ));
            let video_loader = Arc::new(VideoLoader::new(game_file_loader.clone(), texture_loader.clone()));
            let font_loader = Arc::new(FontLoader::new(
                &["NotoSans".to_owned(), "NotoSansKR".to_owned()],
                &game_file_loader,
                &texture_loader,
            ));
            let map_loader = Arc::new(MapLoader::new(
                device.clone(),
                queue.clone(),
                game_file_loader.clone(),
                audio_engine.clone(),
                capabilities.bindless_support(),
            ));
            let sprite_loader = Arc::new(SpriteLoader::new(game_file_loader.clone(), texture_loader.clone()));
            let action_loader = Arc::new(ActionLoader::new(game_file_loader.clone(), audio_engine.clone()));
            let effect_loader = Arc::new(EffectLoader::new(game_file_loader.clone()));
            let animation_loader = Arc::new(AnimationLoader::new());

            let library = Arc::new(Library::new(&game_file_loader).unwrap_or_else(|_| {
                // The library not being created correctly means that the lua files were
                // not valid. It's possible that the archive was copied from a
                // different machine with a different architecture, so the one thing
                // we can try is generating it again.

                #[cfg(feature = "debug")]
                print_debug!(
                    "[{}] failed to execute lua files; attempting to fix it by re-patching",
                    "error".red()
                );

                game_file_loader.remove_patched_lua_files();
                game_file_loader.load_patched_lua_files();

                Library::new(&game_file_loader).unwrap()
            }));

            if sync_cache {
                sync_cache_archive(&game_file_loader, texture_loader, game_file_hash);
                return None;
            }

            game_file_loader.load_cache_archive(game_file_hash);

            let async_loader = Arc::new(AsyncLoader::new(
                action_loader.clone(),
                animation_loader.clone(),
                map_loader.clone(),
                model_loader.clone(),
                sprite_loader.clone(),
                texture_loader.clone(),
                video_loader.clone(),
                library.clone(),
            ));

            let interface_renderer = InterfaceRenderer::new(
                INITIAL_SCREEN_SIZE,
                font_loader.clone(),
                &texture_loader,
                graphics_settings.high_quality_interface,
            );
            let bottom_interface_renderer = GameInterfaceRenderer::new(
                INITIAL_SCREEN_SIZE,
                INITIAL_SCALING_FACTOR,
                font_loader.clone(),
                #[cfg(feature = "debug")]
                &texture_loader,
            );
            let middle_interface_renderer = GameInterfaceRenderer::from_renderer(&bottom_interface_renderer);
            let top_interface_renderer = GameInterfaceRenderer::from_renderer(&bottom_interface_renderer);
            let effect_renderer = EffectRenderer::new(INITIAL_SCREEN_SIZE);
            #[cfg(feature = "debug")]
            let debug_marker_renderer = DebugMarkerRenderer::new();

            #[cfg(feature = "debug")]
            let aabb_instructions = Vec::default();
            #[cfg(feature = "debug")]
            let circle_instructions = Vec::default();
            #[cfg(feature = "debug")]
            let rectangle_instructions = Vec::default();
            let model_batches = Vec::default();
            let model_instructions = Vec::default();
            let entity_instructions = Vec::default();
            let directional_shadow_model_batches = Default::default();
            let directional_shadow_model_instructions = Vec::default();
            let directional_shadow_entity_instructions = Default::default();
            let point_shadow_model_batches = Vec::default();
            let point_shadow_model_instructions = Vec::default();
            let point_shadow_entity_instructions = Vec::default();
            let point_light_with_shadow_instructions = Vec::default();
            let point_light_instructions = Vec::default();
        });

        time_phase!("create graphics engine", {
            let graphics_engine = GraphicsEngine::initialize(GraphicsEngineDescriptor {
                capabilities,
                adapter,
                instance,
                device: device.clone(),
                queue: queue.clone(),
                shader_compiler,
                texture_loader: texture_loader.clone(),
                picker_value,
                directional_shadow_partitions: directional_shadow_partitions.clone(),
            });
        });

        time_phase!("initialize interface", {
            let mut interface = Interface::new(font_loader.clone(), INITIAL_SCREEN_SIZE);
            let mouse_cursor = MouseCursor::new(&sprite_loader, &action_loader);
            let show_interface = true;
        });

        time_phase!("initialize timer", {
            let game_timer = GameTimer::new();
        });

        time_phase!("initialize camera", {
            #[cfg(feature = "debug")]
            let debug_camera = DebugCamera::new();
            let mut start_camera = StartCamera::new();
            let player_camera = PlayerCamera::new();
            let mut directional_shadow_camera = DirectionalShadowCamera::new();
            let point_shadow_camera = PointShadowCamera::new();
            start_camera.set_focus_point(START_CAMERA_FOCUS_POINT);
        });

        // TODO: Move all of these to the ClientState

        time_phase!("initialize simulation", {
            #[cfg(feature = "debug")]
            let (packet_history, packet_history_callback) = PacketHistory::new();

            let shared_game_state = korangar_simulation::new_shared_game_state();
            let shared_lobby_state = korangar_simulation::new_shared_lobby_state();
        });

        time_phase!("create resources", {
            let input_event_buffer = Vec::new();

            let particle_holder = ParticleHolder::default();
            let point_light_manager = PointLightManager::new();
            let effect_holder = EffectHolder::default();
            let point_light_set_buffer = ResourceSetBuffer::default();
            let directional_shadow_object_set_buffer = ResourceSetBuffer::default();
            let point_shadow_object_set_buffer = ResourceSetBuffer::default();
            let deferred_object_set_buffer = ResourceSetBuffer::default();
            #[cfg(feature = "debug")]
            let bounding_box_object_set_buffer = ResourceSetBuffer::default();

            #[cfg(feature = "debug")]
            let pathing_texture_set = TextureSetBuilder::build_from_group(texture_loader.clone(), video_loader.clone(), "pathing", &[
                "pathing_goal.png",
                "pathing_straight.png",
                "pathing_diagonal.png",
            ]);
            #[cfg(feature = "debug")]
            let pathing_texture_set = Arc::new(pathing_texture_set);

            #[cfg(feature = "debug")]
            let tile_texture_set = TextureSetBuilder::build_from_group(texture_loader.clone(), video_loader.clone(), "tile", &[
                "tile_0.png",
                "tile_1.png",
                "tile_2.png",
                "tile_3.png",
                "tile_4.png",
                "tile_5.png",
                "tile_6.png",
            ]);
            #[cfg(feature = "debug")]
            let tile_texture_set = Arc::new(tile_texture_set);

            let main_menu_click_sound_effect = audio_engine.load(MAIN_MENU_CLICK_SOUND_EFFECT);
        });

        time_phase!("load default map", {
            let map = map_loader
                .load(
                    DEFAULT_MAP.to_string(),
                    &model_loader,
                    texture_loader.clone(),
                    video_loader,
                    &library,
                )
                .expect("failed to load initial map");

            directional_shadow_camera.set_level_bound(map.get_level_bound());

            audio_engine.play_background_music_track(DEFAULT_BACKGROUND_MUSIC);
            map.set_ambient_sound_sources(&audio_engine);
        });

        time_phase!("create client state", {
            let client_state = State::new(ClientState::new(
                &game_file_loader,
                graphics_settings.clone(),
                audio_settings,
                #[cfg(feature = "debug")]
                packet_history,
            ));
        });

        let active_interface_settings = client_state.follow(crate::client_state().interface_settings()).clone();
        let active_audio_settings = client_state.follow(crate::client_state().audio_settings()).clone();

        let keybinding_settings = KeybindingSettings::new();
        let keybinding_lookup = keybinding_settings.build_lookup();

        interface.open_window(LoginWindow::new(
            crate::client_state().login_window(),
            crate::client_state().login_settings(),
            crate::client_state().client_info(),
        ));

        Some(Self {
            game_file_loader,
            #[cfg(feature = "debug")]
            action_loader,
            #[cfg(feature = "debug")]
            animation_loader,
            async_loader,
            effect_loader,
            font_loader,
            #[cfg(feature = "debug")]
            map_loader,
            #[cfg(feature = "debug")]
            sprite_loader,
            texture_loader,
            library,
            interface_renderer,
            bottom_interface_renderer,
            middle_interface_renderer,
            top_interface_renderer,
            effect_renderer,
            #[cfg(feature = "debug")]
            debug_marker_renderer,
            #[cfg(feature = "debug")]
            aabb_instructions,
            #[cfg(feature = "debug")]
            circle_instructions,
            #[cfg(feature = "debug")]
            rectangle_instructions,
            model_batches,
            model_instructions,
            entity_instructions,
            directional_shadow_model_batches,
            directional_shadow_model_instructions,
            directional_shadow_entity_instructions,
            point_shadow_model_batches,
            point_shadow_model_instructions,
            point_shadow_entity_instructions,
            point_light_with_shadow_instructions,
            point_light_instructions,
            input_system,
            interface,
            mouse_cursor,
            show_interface,
            game_timer,
            #[cfg(feature = "debug")]
            debug_camera,
            start_camera,
            player_camera,
            directional_shadow_camera,
            directional_shadow_partitions,
            point_shadow_camera,
            input_event_buffer,
            particle_holder,
            point_light_manager,
            effect_holder,
            point_light_set_buffer,
            directional_shadow_object_set_buffer,
            point_shadow_object_set_buffer,
            deferred_object_set_buffer,
            #[cfg(feature = "debug")]
            bounding_box_object_set_buffer,
            #[cfg(feature = "debug")]
            pathing_texture_set,
            #[cfg(feature = "debug")]
            tile_texture_set,
            main_menu_click_sound_effect,
            audio_engine,
            active_audio_settings,
            active_interface_settings,
            active_graphics_settings: graphics_settings,
            keybinding_settings,
            keybinding_lookup,
            #[cfg(feature = "debug")]
            raw_hotkeys: Vec::new(),
            #[cfg(feature = "debug")]
            hotkey_rotates: std::collections::HashMap::new(),
            #[cfg(feature = "debug")]
            cached_combat_stats: Vec::new(),
            #[cfg(feature = "debug")]
            active_status_effects: Vec::new(),
            graphics_engine,
            queue,
            #[cfg(feature = "debug")]
            was_debug_camera_active: false,
            window: None,

            map_collision_data: Some(Arc::new(map.extract_collision_data())),
            #[cfg(not(feature = "debug"))]
            sim_thread: korangar_simulation::SimThreadHandle::spawn(
                60,
                ragnarok_packets::handler::NoPacketCallback,
                shared_game_state,
                shared_lobby_state,
            ),
            #[cfg(feature = "debug")]
            sim_thread: korangar_simulation::SimThreadHandle::spawn(60, packet_history_callback, shared_game_state, shared_lobby_state),
            generations: SharedStateGenerations::new(),
            map: Some(map),
            #[cfg(feature = "debug")]
            current_map_name: DEFAULT_MAP.to_owned(),
            client_state,
            interface_effects: Vec::new(),
        })
    }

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
        self.update_settings();

        // TODO: Shouldn't this happen later? After the scaling has been potentially
        // changed by the UI.
        let scaling = *self.client_state.follow(client_state().interface_settings().scaling());
        self.bottom_interface_renderer.update_scaling(scaling);
        self.middle_interface_renderer.update_scaling(scaling);
        self.top_interface_renderer.update_scaling(scaling);

        let frame = self.graphics_engine.wait_for_next_frame();

        #[cfg(feature = "debug")]
        let timer_measurement = Profiler::start_measurement("update timers");

        let delta_time = self.game_timer.update();
        let animation_timer_ms = self.game_timer.get_animation_timer_ms();
        let client_tick = self.game_timer.get_client_tick();

        #[cfg(feature = "debug")]
        timer_measurement.stop();

        let mut input_report = self.input_system.update_delta(client_tick);
        input_report.mouse_target = PickerTarget::from(self.graphics_engine.get_picker_value());

        let mut snapshot = self.consume_shared_state();

        self.sync_entities(
            &snapshot.entity_states,
            snapshot.entity_states_generation,
            snapshot.ready,
            client_tick,
            delta_time,
        );

        // Take fields needed later in render_frame before passing snapshot to
        // apply_persistent_state.
        #[cfg(feature = "debug")]
        let sim_entity_states = snapshot.entity_states.clone();
        #[cfg(not(feature = "debug"))]
        let _ = &snapshot.entity_states; // Only used by debug overlay.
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
                .send(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::EntityDetails(entity_id),
                ));
            entity.set_details_requested();
        }

        #[cfg(feature = "debug")]
        picker_measurement.stop();

        #[cfg(feature = "debug")]
        let network_event_measurement = Profiler::start_measurement("process ui effects");

        // Apply persistent state (skills, inventory, hotbar, dialog, etc.)
        // and process one-shot sim events (damage particles, entity
        // animations) and interface effects (window open/close) from the
        // simulation thread's frame output.
        self.apply_persistent_state(snapshot, client_tick);

        // Poll shared state for transitions AFTER SimEvents and persistent
        // state so that SetInventory, stats, skills from the same frame are
        // applied first. ChangeToMap resets generation counters, forcing
        // re-application on the next frame.
        self.poll_lobby_state(client_tick);

        // Drain accumulated interface effects (window open/close, sound
        // effects, error dialogs) produced by sim event processing, lobby
        // polling, and persistent state application above.
        self.process_interface_effects();

        #[cfg(feature = "debug")]
        network_event_measurement.stop();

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
                interface_has_focus,
                scaling,
            },
        );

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

impl ApplicationHandler for Client {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // To be as portable as possible, winit recommends to initialize the window and
        // graphics backend after the first resume event is received.
        if self.window.is_none() {
            time_phase!("create window", {
                let reader = ImageReader::with_format(Cursor::new(ICON_DATA), ImageFormat::Png);
                let image_buffer = reader.decode().unwrap().to_rgba8();
                let image_data = image_buffer.as_bytes().to_vec();

                assert_eq!(image_buffer.width(), image_buffer.height(), "icon must be square");
                let icon = Icon::from_rgba(image_data, image_buffer.width(), image_buffer.height()).unwrap();

                let window_attributes = Window::default_attributes()
                    .with_inner_size(LogicalSize {
                        width: INITIAL_SCREEN_SIZE.width,
                        height: INITIAL_SCREEN_SIZE.height,
                    })
                    .with_title(CLIENT_NAME)
                    .with_window_icon(Some(icon))
                    .with_visible(false);
                let window = Arc::new(event_loop.create_window(window_attributes).unwrap());

                let backend_name = self.graphics_engine.get_backend_name();
                let git_hash = option_env!("KORANGAR_GIT_HASH").unwrap_or("unknown");
                window.set_title(&format!("{CLIENT_NAME} ({}) [{}]", str::to_uppercase(&backend_name), git_hash));
                window.set_cursor_visible(false);

                self.window = Some(window);

                #[cfg(feature = "debug")]
                print_debug!("created {}", "window".magenta());
            });
        }

        // Android devices need to drop the surface on suspend, so we might need to
        // re-create it.
        if let Some(window) = self.window.as_ref() {
            let path = client_state().graphics_settings();
            let graphics_settings = self.client_state.follow(path);

            self.graphics_engine.on_resume(
                window.clone(),
                graphics_settings.triple_buffering,
                graphics_settings.vsync,
                graphics_settings.limit_framerate,
                graphics_settings.shadow_resolution,
                graphics_settings.texture_filtering,
                graphics_settings.msaa,
                graphics_settings.ssaa,
                graphics_settings.screen_space_anti_aliasing,
                graphics_settings.high_quality_interface,
            );

            // Update graphics settings capabilities based on the new surface.
            // We don't expect the capabilities to change on consecutive calls but we
            // can't get the present mode info when initializing the client, so
            // we do it here instead.
            self.client_state
                .follow_mut(client_state().graphics_settings_capabilities())
                .update(
                    self.graphics_engine.get_supported_msaa(),
                    self.graphics_engine.get_present_mode_info(),
                );

            window.set_visible(true);
        }

        if *self.client_state.follow(client_state().audio_settings().mute_on_focus_loss()) {
            self.audio_engine.mute(false);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        #[cfg(feature = "debug")]
        let egui_wants_pointer = false;
        #[cfg(feature = "debug")]
        let egui_wants_keyboard = false;

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(screen_size) => {
                let screen_size = screen_size.max(PhysicalSize::new(1, 1)).into();
                *self.client_state.follow_mut(client_state().window_size()) = screen_size;
                self.graphics_engine.on_resize(screen_size);
                self.interface.update_window_size(screen_size);
                self.interface_renderer.update_window_size(screen_size);
                self.bottom_interface_renderer.update_window_size(screen_size);
                self.middle_interface_renderer.update_window_size(screen_size);
                self.top_interface_renderer.update_window_size(screen_size);
                self.effect_renderer.update_window_size(screen_size);

                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    self.input_system.reset();
                }

                if *self.client_state.follow(client_state().audio_settings().mute_on_focus_loss()) {
                    if !focused {
                        self.audio_engine.mute(true);
                    } else {
                        self.audio_engine.mute(false);
                    }
                }
            }
            WindowEvent::CursorLeft { .. } => self.mouse_cursor.hide(),
            WindowEvent::CursorEntered { .. } => self.mouse_cursor.show(),
            WindowEvent::CursorMoved { position, .. } => {
                self.input_system.update_mouse_position(position);
            }
            WindowEvent::MouseInput { button, state, .. } => {
                // Always update button state so press/release tracking
                // stays consistent. Blocking releases causes stuck buttons.
                self.input_system.update_mouse_buttons(button, state);

                // But reset the input system when egui takes focus so the
                // game doesn't act on clicks meant for the overlay.
                #[cfg(feature = "debug")]
                if egui_wants_pointer {
                    self.input_system.reset();
                    return;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                #[cfg(feature = "debug")]
                if egui_wants_pointer {
                    return;
                }
                self.input_system.update_mouse_wheel(delta);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                // Always update key state so the state machine stays
                // consistent (no stuck keys from blocked releases).
                if let PhysicalKey::Code(keycode) = event.physical_key {
                    self.input_system.update_keyboard(keycode, event.state);
                }

                #[cfg(feature = "debug")]
                if egui_wants_keyboard {
                    self.input_system.reset();
                    return;
                }

                // TODO: NHA We should also support IME in the long term (winit::event::Ime)
                if let Some(text) = event.text
                    && event.state.is_pressed()
                {
                    for char in text.chars() {
                        self.input_system.buffer_character(char);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);

                if let Some(window) = self.window.as_mut() {
                    window.request_redraw();
                }
            }
            _ignored => {}
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.graphics_engine.on_suspended();

        if let Some(window) = self.window.as_ref() {
            window.set_visible(false);
        }

        if *self.client_state.follow(client_state().audio_settings().mute_on_focus_loss()) {
            self.audio_engine.mute(true);
        }
    }
}
