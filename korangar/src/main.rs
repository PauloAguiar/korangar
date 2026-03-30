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

mod game_settings;
mod interface_effects;
mod async_loads;
mod sim_events;
mod sim_entities;
mod sim_state;
mod lobby;
mod game_action;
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
    HotkeyState, HotkeyType, ItemId, MessageColor, SellItem, SupportedPacketVersion,
};
#[cfg(feature = "debug")]
use networking::PacketHistory;
use korangar_simulation::{
    ClientTick, HotbarSlot,
    SkillId, SkillLevel, TilePosition, UnitId,
};
use renderer::InterfaceRenderer;
use rust_state::{ManuallyAssertExt, State};
#[cfg(feature = "debug")]
use rust_state::{VecIndexExt, VecLookupExt};
use settings::{
    AudioSettings, AudioSettingsPathExt, GraphicsSettingsCapabilities, GraphicsSettingsPathExt, InterfaceSettings, InterfaceSettingsPathExt,
    OutputDeviceOption, OutputDeviceOptionId,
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
use crate::input::{InputEvent, InputSystem};
use crate::interface::cursor::{MouseCursor, MouseCursorState};
use crate::interface::resource::{ItemSource, SkillSource};
use crate::interface::effect::InterfaceEffect;
use crate::interface::windows::*;
use crate::loaders::*;
#[cfg(feature = "debug")]
use crate::renderer::{AlignHorizontal, DebugMarkerRenderer};
use crate::renderer::{EffectRenderer, GameInterfaceRenderer};
use crate::settings::{
    GameSettingsPathExt, GraphicsSettings, IN_GAME_THEMES_PATH, KeybindingLookup, KeybindingSettings, LightingMode, MENU_THEMES_PATH,
    ServiceSettingsPathExt, WORLD_THEMES_PATH,
};
use crate::state::skills::{LearnedSkill, bring_skill_to_level};
use crate::state::theme::{InterfaceTheme, InterfaceThemeType, WorldTheme};
use crate::state::SelectedServicePath;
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
// TODO: The number of point lights that can cast shadows should be configurable
// through the graphics settings. For now I just chose an arbitrary smaller
// number that should be playable on most devices.
const NUMBER_OF_POINT_LIGHTS_WITH_SHADOWS: usize = 6;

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

/// Tracks the last-seen generation counters for shared state polling.
/// Reset on map transitions to force re-application of all state.
pub(crate) struct SharedStateGenerations {
    pub(crate) entity_states: u64,
    pub(crate) stat_costs: u64,
    pub(crate) player_stats: u64,
    pub(crate) skill_tree: u64,
    pub(crate) friend_list: u64,
    pub(crate) inventory: u64,
    pub(crate) hotbar: u64,
    pub(crate) dialog: u64,
    pub(crate) shop: u64,
    pub(crate) ground_items: u64,
    pub(crate) lobby: u64,
    pub(crate) chat_count: usize,
}

impl SharedStateGenerations {
    fn new() -> Self {
        Self {
            entity_states: 0,
            stat_costs: 0,
            player_stats: 0,
            skill_tree: 0,
            friend_list: 0,
            inventory: 0,
            hotbar: 0,
            dialog: 0,
            shop: 0,
            ground_items: 0,
            lobby: 0,
            chat_count: 0,
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }
}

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
    /// Tracks previous (job_id, head) per entity for reactive change detection.
    pub(crate) entity_appearance: HashMap<korangar_simulation::EntityId, (korangar_simulation::JobId, u16)>,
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
            let preferred_device = audio_settings.preferred_device_id.clone()
                .map(korangar_audio::DeviceId::new);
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
            sim_thread: korangar_simulation::SimThreadHandle::spawn(60, ragnarok_packets::handler::NoPacketCallback, shared_game_state, shared_lobby_state),
            #[cfg(feature = "debug")]
            sim_thread: korangar_simulation::SimThreadHandle::spawn(60, packet_history_callback, shared_game_state, shared_lobby_state),
            generations: SharedStateGenerations::new(),
            entity_appearance: HashMap::new(),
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

        self.sync_entities(&snapshot.entity_states, snapshot.entity_states_generation, snapshot.ready, client_tick, delta_time);

        // Take fields needed later in render_frame before passing snapshot to apply_persistent_state.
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
                .follow_mut(client_state()).entities
                .iter_mut()
                .find(|entity| entity.get_entity_id() == entity_id)
            && entity.are_details_unavailable()
        {
            self.sim_thread.send(korangar_simulation::SimThreadCommand::EntityDetails(entity_id));
            entity.set_details_requested();
        }

        #[cfg(feature = "debug")]
        picker_measurement.stop();

        #[cfg(feature = "debug")]
        let network_event_measurement = Profiler::start_measurement("process ui effects");

        self.apply_persistent_state(snapshot, client_tick);

        // Poll shared state for transitions AFTER SimEvents and persistent
        // state so that SetInventory, stats, skills from the same frame are
        // applied first. ChangeToMap resets generation counters, forcing
        // re-application on the next frame.
        self.poll_lobby_state(client_tick);

        self.process_interface_effects();

        #[cfg(feature = "debug")]
        network_event_measurement.stop();

        #[cfg(feature = "debug")]
        let input_event_measurement = Profiler::start_measurement("process user events");

        self.interface.process_events(&mut self.input_event_buffer);
        let interface_has_focus = self.interface.has_focus();

        if self.interface.get_mouse_mode().is_rotating_camera() {
            // TODO: Does this really need to be a InputEvent?
            let rotation = input_report.mouse_delta.width;
            self.input_event_buffer.push(InputEvent::RotateCamera { rotation });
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

        // The sim thread computes its own tick from its GameTimer
        // (synced via UpdateClientTick events). No Tick command needed.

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

        // Entity positions already applied above (before network events).

        #[cfg(feature = "debug")]
        let overlay_command_buffer: Option<wgpu::CommandBuffer> = None;

        // Main map update and render loop
        if let Some(map) = self.map.as_ref() {
            #[cfg(feature = "debug")]
            let update_main_camera_measurement = Profiler::start_measurement("update main camera");

            let window_size = self.graphics_engine.get_window_size();
            let screen_size: ScreenSize = window_size.into();

            if self.client_state.try_follow(this_entity()).is_some() {
                self.player_camera.update(delta_time);
                self.player_camera.generate_view_projection(window_size);
            } else {
                self.start_camera.update(delta_time);
                self.start_camera.generate_view_projection(window_size);
            }

            #[cfg(feature = "debug")]
            let render_options = *self.client_state.follow(client_state().render_options());

            #[cfg(feature = "debug")]
            self.interface_renderer.update_render_options(&render_options);

            #[cfg(feature = "debug")]
            if render_options.use_debug_camera {
                if !self.was_debug_camera_active {
                    let currently_playing = self.client_state.try_follow(this_player()).is_some();
                    let source_camera: &(dyn Camera + Send + Sync) = if currently_playing {
                        &self.player_camera
                    } else {
                        &self.start_camera
                    };
                    self.debug_camera.set_from_camera(
                        source_camera.camera_position(),
                        source_camera.view_direction(),
                    );
                }
                self.debug_camera.generate_view_projection(window_size);
            }
            #[cfg(feature = "debug")]
            {
                self.was_debug_camera_active = render_options.use_debug_camera;
            }

            #[cfg(feature = "debug")]
            update_main_camera_measurement.stop();

            #[cfg(feature = "debug")]
            let update_videos_measurement = Profiler::start_measurement("update videos");

            map.advance_videos(&self.queue, delta_time);

            #[cfg(feature = "debug")]
            update_videos_measurement.stop();

            if currently_playing {
                // Camera reads entity position. The sim thread has already
                // updated it (or it stays at last known position during loads).
                if let Some(player_entity) = self.client_state.try_follow(this_entity()) {
                    self.player_camera.set_smoothed_focus_point(player_entity.get_common().world_position);
                }
            }

            let current_camera: &(dyn Camera + Send + Sync) = match currently_playing {
                #[cfg(feature = "debug")]
                _ if render_options.use_debug_camera => &self.debug_camera,
                true => &self.player_camera,
                false => &self.start_camera,
            };

            let (view_matrix, projection_matrix) = current_camera.view_projection_matrices();
            let camera_position = current_camera.camera_position().to_homogeneous();

            #[cfg(feature = "debug")]
            let update_shadow_camera_measurement = Profiler::start_measurement("update directional shadow camera");

            let lighting_mode = *self.client_state.follow(client_state().graphics_settings().lighting_mode());
            let shadow_resolution = *self.client_state.follow(client_state().graphics_settings().shadow_resolution());
            let shadow_method = *self.client_state.follow(client_state().graphics_settings().shadow_method());
            let shadow_detail = *self.client_state.follow(client_state().graphics_settings().shadow_detail());
            let sdsm_enabled = *self.client_state.follow(client_state().graphics_settings().sdsm());

            let use_sdsm = sdsm_enabled & !self.player_camera.is_rotating_or_zooming_fast();

            let ambient_light_color = map.ambient_light_color();

            let (directional_light_direction, directional_light_color) = map.directional_light();

            match use_sdsm {
                true => {
                    self.directional_shadow_camera.update_camera_sdsm(
                        directional_light_direction,
                        &view_matrix,
                        &projection_matrix,
                        shadow_resolution.directional_shadow_resolution(),
                        self.directional_shadow_partitions.lock().unwrap().deref(),
                    );
                }
                false => {
                    self.directional_shadow_camera.update_camera_pssm(
                        directional_light_direction,
                        &view_matrix,
                        &projection_matrix,
                        shadow_resolution.directional_shadow_resolution(),
                    );
                }
            }

            let directional_light_view_projection_matrix = self.directional_shadow_camera.view_projection_matrix();

            #[cfg(feature = "debug")]
            update_shadow_camera_measurement.stop();

            #[cfg(feature = "debug")]
            let frame_measurement = Profiler::start_measurement("update audio engine");

            // We set the listener roughly at ear height.
            const EAR_HEIGHT: Vector3<f32> = Vector3::new(0.0, 5.0, 0.0);
            let listener = current_camera.focus_point() + EAR_HEIGHT;

            self.audio_engine
                .set_spatial_listener(listener, current_camera.view_direction(), current_camera.look_up_vector());
            self.audio_engine.update();

            #[cfg(feature = "debug")]
            frame_measurement.stop();

            #[cfg(feature = "debug")]
            let prepare_frame_measurement = Profiler::start_measurement("prepare frame");

            self.particle_holder.update(delta_time as f32);
            self.effect_holder
                .update(&self.client_state.follow(client_state()).entities, delta_time as f32);

            self.mouse_cursor.update(client_tick);

            let walk_indicator_color = *self.client_state.follow(client_state().world_theme().indicator().walking());

            #[cfg(feature = "debug")]
            let hovered_marker_identifier = match input_report.mouse_target {
                PickerTarget::Marker(marker_identifier) => Some(marker_identifier),
                _ => None,
            };

            #[cfg(feature = "debug")]
            let point_light_manager_measurement = Profiler::start_measurement("point light manager");

            let point_light_set = {
                self.point_light_manager.prepare();

                self.effect_holder
                    .register_point_lights(&mut self.point_light_manager, current_camera);

                map.register_point_lights(&mut self.point_light_manager, &mut self.point_light_set_buffer, current_camera);

                match lighting_mode {
                    LightingMode::Classic => self.point_light_manager.create_point_light_set(0),
                    LightingMode::Enhanced => self.point_light_manager.create_point_light_set(NUMBER_OF_POINT_LIGHTS_WITH_SHADOWS),
                }
            };

            #[cfg(feature = "debug")]
            point_light_manager_measurement.stop();

            #[cfg(feature = "debug")]
            prepare_frame_measurement.stop();

            #[cfg(feature = "debug")]
            let collect_instructions_measurement = Profiler::start_measurement("collect instructions");

            let picker_position = ScreenPosition {
                left: input_report.mouse_position.left.clamp(0.0, window_size.x as f32),
                top: input_report.mouse_position.top.clamp(0.0, window_size.y as f32),
            };
            let mut indicator_instruction = None;
            let mut water_instruction = None;

            // Marker
            {
                #[cfg(feature = "debug")]
                map.render_markers(
                    &mut self.debug_marker_renderer,
                    current_camera,
                    &render_options,
                    &self.client_state.follow(client_state()).entities,
                    &point_light_set,
                    hovered_marker_identifier,
                );

                #[cfg(feature = "debug")]
                map.render_markers(
                    &mut self.middle_interface_renderer,
                    current_camera,
                    &render_options,
                    &self.client_state.follow(client_state()).entities,
                    &point_light_set,
                    hovered_marker_identifier,
                );
            }

            // Directional Shadows
            {
                for partition_index in 0..PARTITION_COUNT {
                    let partition_camera = self.directional_shadow_camera.get_partition_camera(partition_index);

                    let object_set = map.cull_objects_with_frustum(
                        &partition_camera,
                        &mut self.directional_shadow_object_set_buffer,
                        #[cfg(feature = "debug")]
                        render_options.frustum_culling,
                    );

                    let offset = self.directional_shadow_model_instructions.len();
                    let model_batches = &mut self.directional_shadow_model_batches[partition_index];
                    let entity_instructions = &mut self.directional_shadow_entity_instructions[partition_index];

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_objects))]
                    map.render_objects(
                        &mut self.directional_shadow_model_instructions,
                        &object_set,
                        animation_timer_ms,
                        &partition_camera,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map))]
                    map.render_ground(&mut self.directional_shadow_model_instructions);

                    let count = self.directional_shadow_model_instructions.len() - offset;

                    model_batches.push(ModelBatch {
                        offset,
                        count,
                        texture_set: map.get_texture_set().clone(),
                        vertex_buffer: map.get_model_vertex_buffer().clone(),
                        index_buffer: map.get_model_index_buffer().clone(),
                    });

                    #[cfg(feature = "debug")]
                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map_tiles))]
                    map.render_overlay_tiles(
                        &mut self.directional_shadow_model_instructions,
                        model_batches,
                        &self.tile_texture_set,
                    );


                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_ground_items))]
                    map.render_ground_items(
                        entity_instructions,
                        &self.client_state.follow(client_state()).ground_items,
                        &partition_camera,
                        client_tick,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                    map.render_entities(
                        entity_instructions,
                        &self.client_state.follow(client_state()).entities,
                        &partition_camera,
                        client_tick,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                    map.render_dead_entities(
                        entity_instructions,
                        &self.client_state.follow(client_state()).dead_entities,
                        &partition_camera,
                        client_tick,
                    );
                }
            }

            // Point Lights and Shadows
            {
                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.enable_point_lights))]
                point_light_set.render_point_lights(&mut self.point_light_instructions);

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.enable_point_lights))]
                point_light_set.render_point_lights_with_shadows(
                    map,
                    &mut self.point_shadow_camera,
                    &mut self.point_shadow_object_set_buffer,
                    &mut self.point_shadow_model_instructions,
                    &mut self.point_light_with_shadow_instructions,
                    animation_timer_ms,
                    #[cfg(feature = "debug")]
                    &render_options,
                );
            }

            // Geometry
            {
                let object_set = map.cull_objects_with_frustum(
                    current_camera,
                    &mut self.deferred_object_set_buffer,
                    #[cfg(feature = "debug")]
                    render_options.frustum_culling,
                );

                let offset = self.model_instructions.len();

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_objects))]
                map.render_objects(&mut self.model_instructions, &object_set, animation_timer_ms, current_camera);

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map))]
                map.render_ground(&mut self.model_instructions);

                let count = self.model_instructions.len() - offset;

                self.model_batches.push(ModelBatch {
                    offset,
                    count,
                    texture_set: map.get_texture_set().clone(),
                    vertex_buffer: map.get_model_vertex_buffer().clone(),
                    index_buffer: map.get_model_index_buffer().clone(),
                });

                #[cfg(feature = "debug")]
                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_map_tiles))]
                map.render_overlay_tiles(&mut self.model_instructions, &mut self.model_batches, &self.tile_texture_set);

                // Entity pathing mesh rendering removed — sim thread owns movement.

                let entity_camera = match true {
                    #[cfg(feature = "debug")]
                    _ if *self.client_state.follow(client_state().render_options().show_entities_paper()) => &self.player_camera,
                    _ => current_camera,
                };

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_ground_items))]
                map.render_ground_items(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state()).ground_items,
                    entity_camera,
                    client_tick,
                );

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                map.render_entities(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state()).entities,
                    entity_camera,
                    client_tick,
                );

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                map.render_dead_entities(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state()).dead_entities,
                    entity_camera,
                    client_tick,
                );

                #[cfg(feature = "debug")]
                if render_options.show_entities_debug {
                    map.render_entities_debug(
                        &mut self.rectangle_instructions,
                        &self.client_state.follow(client_state()).entities,
                        entity_camera,
                    );

                    map.render_entities_debug(
                        &mut self.rectangle_instructions,
                        &self.client_state.follow(client_state()).dead_entities,
                        entity_camera,
                    );
                }

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_water))]
                map.render_water(&mut water_instruction, animation_timer_ms);

                #[cfg(feature = "debug")]
                if render_options.show_bounding_boxes {
                    let culling_camera: &dyn Camera = match currently_playing {
                        true => &self.player_camera,
                        false => &self.start_camera,
                    };

                    let object_set = map.cull_objects_with_frustum(
                        culling_camera,
                        &mut self.bounding_box_object_set_buffer,
                        #[cfg(feature = "debug")]
                        render_options.frustum_culling,
                    );

                    map.render_bounding(&mut self.aabb_instructions, render_options.frustum_culling, &object_set);
                }
            }

            //  Sprites and Interface
            {
                #[cfg(feature = "debug")]
                if let Some(marker_identifier) = hovered_marker_identifier {
                    map.render_marker_overlay(
                        &mut self.aabb_instructions,
                        &mut self.circle_instructions,
                        current_camera,
                        marker_identifier,
                        &point_light_set,
                        animation_timer_ms,
                    );
                }

                self.particle_holder.render(
                    &self.bottom_interface_renderer,
                    current_camera,
                    screen_size,
                    scaling,
                    &self.client_state.follow(client_state()).entities,
                );

                self.effect_holder.render(&mut self.effect_renderer, current_camera);

                if let Some(player) = self.client_state.try_follow(this_entity()) {
                    #[cfg(feature = "debug")]
                    profile_block!("render player status");

                    player.render_status(
                        &self.middle_interface_renderer,
                        current_camera,
                        self.client_state.follow(client_state().world_theme()),
                        screen_size,
                    );
                }

                let mouse_mode = self.interface.get_mouse_mode();
                let is_mouse_mode_default = mouse_mode.is_default();
                let last_walking_destination = mouse_mode.walk_destination();

                let mut interface_frame = {
                    #[cfg(feature = "debug")]
                    profile_block!("user interface");

                    let is_rotating_camera = mouse_mode.is_rotating_camera();
                    let is_grabbing = mouse_mode.is_grabbing();
                    let is_chat_open = self.interface.is_window_with_class_open(WindowClass::Chat);

                    let mut interface_frame =
                        self.interface
                            .lay_out_windows(&self.client_state, scaling.get_factor(), input_report.mouse_position);

                    // We can only decide what to do with the user input once we know if the mouse
                    // is hovering a window, so we buffer any actions for the next frame.

                    let is_interface_hovered = interface_frame.is_interface_hovered();

                    let is_skill_targeting = self.client_state.follow(client_state()).buffered_action
                        .is_some_and(|ba| ba.is_skill_targeting());

                    let cursor_state = match input_report.mouse_target {
                        _ if is_rotating_camera => MouseCursorState::RotateCamera,
                        _ if is_grabbing => MouseCursorState::GrabResource,
                        _ if is_skill_targeting && !is_interface_hovered => MouseCursorState::TargetSkill,
                        PickerTarget::Entity(entity_id) if !is_interface_hovered => {
                            if self
                                .client_state
                                .follow(client_state()).ground_items
                                .iter()
                                .any(|item| item.get_entity_id() == entity_id)
                            {
                                MouseCursorState::HoverItem
                            } else {
                                self.client_state
                                    .follow(client_state()).entities
                                    .iter()
                                    .find(|entity| entity.get_entity_id() == entity_id)
                                    .map(|entity| match entity.get_entity_type() {
                                        EntityType::Npc => MouseCursorState::Dialog,
                                        EntityType::Warp => MouseCursorState::Warp,
                                        EntityType::Monster => MouseCursorState::Attack,
                                        _ => MouseCursorState::Default,
                                    })
                                    .unwrap_or(MouseCursorState::Default)
                            }
                        }
                        _ => MouseCursorState::Default,
                    };
                    self.mouse_cursor.set_state(cursor_state, client_tick);

                    if let Some(mouse_button) = input_report.mouse_click {
                        if is_skill_targeting && !is_interface_hovered {
                            if mouse_button == MouseButton::Left {
                                self.input_event_buffer.push(InputEvent::ResolveSkillTarget {
                                    mouse_target: input_report.mouse_target,
                                });
                            } else if mouse_button == MouseButton::Right {
                                self.input_event_buffer.push(InputEvent::CancelSkillTarget);
                            }
                        } else if is_interface_hovered {
                            interface_frame.click(&self.client_state, mouse_button);
                        } else {
                            interface_frame.unfocus();

                            if mouse_button == MouseButton::Left {
                                match input_report.mouse_target {
                                    PickerTarget::Nothing => {}
                                    PickerTarget::Entity(entity_id) => {
                                        let is_ground_item = self
                                            .client_state
                                            .follow(client_state()).ground_items
                                            .iter()
                                            .any(|item| item.get_entity_id() == entity_id);

                                        if is_ground_item {
                                            self.input_event_buffer.push(InputEvent::PickUpItem { entity_id })
                                        } else {
                                            self.input_event_buffer.push(InputEvent::PlayerInteract { entity_id })
                                        }
                                    }
                                    PickerTarget::Tile { x, y } => {
                                        let destination = TilePosition { x, y };

                                        interface_frame.set_mouse_mode(MouseInputMode::Walk { destination });

                                        self.input_event_buffer.push(InputEvent::PlayerMove { destination });
                                    }
                                    #[cfg(feature = "debug")]
                                    PickerTarget::Marker(marker_identifier) => {
                                        self.input_event_buffer.push(InputEvent::OpenMarkerDetails { marker_identifier })
                                    }
                                }
                            } else if mouse_button == MouseButton::Right && currently_playing {
                                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(!render_options.use_debug_camera))]
                                interface_frame.set_mouse_mode(MouseInputMode::RotateCamera);
                            } else if mouse_button == MouseButton::DoubleRight && currently_playing {
                                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(!render_options.use_debug_camera))]
                                self.input_event_buffer.push(InputEvent::ResetCameraRotation);
                            }
                        }
                    } else if let Some(last_destination) = last_walking_destination
                        && let PickerTarget::Tile { x, y } = input_report.mouse_target
                        && input_report.left_mouse_button_down
                        && !is_skill_targeting
                    {
                        let destination = TilePosition { x, y };

                        if last_destination != destination {
                            interface_frame.set_mouse_mode(MouseInputMode::Walk { destination });
                            self.input_event_buffer.push(InputEvent::PlayerMove { destination });
                        }
                    }

                    if input_report.mouse_button_released {
                        interface_frame.drop(&self.client_state);
                    }

                    if let Some(delta) = input_report.scroll {
                        if is_interface_hovered {
                            interface_frame.scroll(&self.client_state, delta);
                        } else {
                            #[cfg_attr(feature = "debug", korangar_debug::debug_condition(!render_options.use_debug_camera))]
                            self.input_event_buffer.push(InputEvent::ZoomCamera { zoom_factor: delta });
                        }
                    }

                    // Focus the chat if the interface is not focused, no other element is capturing
                    // the keyboard input, enter was pressed, and the chat
                    // window is open.
                    if (!interface_has_focus || !interface_frame.input_characters(&self.client_state, &input_report.characters))
                        && input_report.characters.contains(&'\x0d')
                        && is_chat_open
                    {
                        interface_frame.focus_element(ChatTextBox);
                    }

                    interface_frame
                };

                let buffered_target = sim_buffered_target;

                if let Some(target_id) = buffered_target
                    && let Some(entity) = self
                        .client_state
                        .follow(client_state()).entities
                        .iter()
                        .find(|entity| entity.get_entity_id() == target_id)
                {
                    entity.render_status(
                        &self.middle_interface_renderer,
                        current_camera,
                        self.client_state.follow(client_state().world_theme()),
                        screen_size,
                    );
                }

                match input_report.mouse_target {
                    PickerTarget::Tile { x, y } => {
                        // Only show if the mouse mode is default or walking.
                        if currently_playing
                            && !interface_frame.is_interface_hovered()
                            && (is_mouse_mode_default || last_walking_destination.is_some())
                        {
                            #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_indicators))]
                            map.render_walk_indicator(&mut indicator_instruction, walk_indicator_color, TilePosition { x, y });
                        }
                    }
                    PickerTarget::Entity(entity_id) => {
                        if !interface_frame.is_interface_hovered() && is_mouse_mode_default {
                            if let Some(entity) = self
                                .client_state
                                .follow(client_state()).entities
                                .iter()
                                .find(|entity| entity.get_entity_id() == entity_id)
                            {
                                // Since the buffered attack entity will render its status anyway,
                                // we make sure not to render it here again if it's the same.
                                if buffered_target != Some(entity_id) {
                                    entity.render_status(
                                        &self.middle_interface_renderer,
                                        current_camera,
                                        self.client_state.follow(client_state().world_theme()),
                                        screen_size,
                                    );
                                }

                                if let Some(name) = &entity.get_details() {
                                    let name = name.split('#').next().unwrap();
                                    self.middle_interface_renderer
                                        .render_hover_text(name, scaling, input_report.mouse_position);
                                }
                            } else if let Some(item) = self
                                .client_state
                                .follow(client_state()).ground_items
                                .iter()
                                .find(|item| item.get_entity_id() == entity_id)
                            {
                                let name = self.library.get::<ItemName>(ItemNameKey {
                                    item_id: item.item_id,
                                    is_identified: item.is_identified,
                                });

                                // TODO: Don't allocate every frame
                                let text = format!("{name}: {}ea", item.quantity);
                                self.middle_interface_renderer
                                    .render_hover_text(&text, scaling, input_report.mouse_position);
                            }
                        }
                    }
                    _ => {}
                }

                let in_game_theme_path = client_state().in_game_theme().tooltip();
                let menu_theme_path = client_state().menu_theme().tooltip();
                let tooltip_theme = match currently_playing {
                    true => self.client_state.follow(in_game_theme_path),
                    false => self.client_state.follow(menu_theme_path),
                };

                interface_frame.render(
                    &self.client_state,
                    &self.interface_renderer,
                    tooltip_theme,
                    input_report.mouse_position,
                );

                drop(interface_frame);

                if let Some(delta) = input_report.drag {
                    // TODO: The scaling should be removed here.
                    self.interface.handle_drag(delta, scaling.get_factor());
                }

                #[cfg(feature = "debug")]
                if render_options.show_frames_per_second {
                    let world_theme = self.client_state.follow(client_state().world_theme());

                    self.top_interface_renderer.render_text(
                        &self.game_timer.last_frames_per_second().to_string(),
                        world_theme.overlay.text_offset,
                        world_theme.overlay.foreground_color,
                        world_theme.overlay.font_size,
                        AlignHorizontal::Left,
                    );
                }

                if self.show_interface {
                    self.mouse_cursor.render(
                        &self.top_interface_renderer,
                        input_report.mouse_position,
                        self.interface.get_mouse_mode().grabbed(),
                        *self.client_state.follow(client_state().world_theme().cursor().color()),
                        self.client_state.follow(client_state().interface_settings().scaling()).get_factor(),
                    );
                }
            }

            #[cfg(feature = "debug")]
            collect_instructions_measurement.stop();

            #[cfg(feature = "debug")]
            let render_frame_measurement = Profiler::start_measurement("prepare next frame");

            let interface_instructions = self.interface_renderer.get_instructions();
            let bottom_layer_instructions = self.bottom_interface_renderer.get_instructions();
            let middle_layer_instructions = self.middle_interface_renderer.get_instructions();
            let top_layer_instructions = self.top_interface_renderer.get_instructions();

            let render_instruction = RenderInstruction {
                show_interface: self.show_interface,
                picker_position,
                uniforms: Uniforms {
                    view_matrix,
                    projection_matrix,
                    camera_position,
                    animation_timer_ms,
                    ambient_light_color,
                    enhanced_lighting: lighting_mode == LightingMode::Enhanced,
                    shadow_method,
                    shadow_detail,
                    use_sdsm,
                    sdsm_enabled,
                },
                indicator: indicator_instruction,
                interface: interface_instructions.as_slice(),
                bottom_layer_rectangles: bottom_layer_instructions.as_slice(),
                middle_layer_rectangles: middle_layer_instructions.as_slice(),
                top_layer_rectangles: top_layer_instructions.as_slice(),
                directional_light: DirectionalLightInstruction {
                    view_projection_matrix: directional_light_view_projection_matrix,
                    direction: directional_light_direction,
                    color: directional_light_color,
                },
                directional_light_partitions: &self.directional_shadow_camera.get_partition_instructions(),
                point_light: &self.point_light_instructions,
                point_light_with_shadows: &self.point_light_with_shadow_instructions,
                model_batches: &self.model_batches,
                models: &mut self.model_instructions,
                entities: &mut self.entity_instructions,
                directional_shadow_model_batches: &self.directional_shadow_model_batches,
                directional_shadow_models: &self.directional_shadow_model_instructions,
                directional_shadow_entities: &mut self.directional_shadow_entity_instructions,
                point_shadow_models: &self.point_shadow_model_instructions,
                point_shadow_entities: &self.point_shadow_entity_instructions,
                effects: self.effect_renderer.get_instructions(),
                water: water_instruction,
                map_picker_tile_vertex_buffer: Some(map.get_tile_picker_vertex_buffer()),
                map_picker_tile_index_buffer: Some(map.get_tile_picker_index_buffer()),
                font_map_texture: Some(self.font_loader.get_font_map()),
                #[cfg(feature = "debug")]
                render_options,
                #[cfg(feature = "debug")]
                aabb: &self.aabb_instructions,
                #[cfg(feature = "debug")]
                circles: &self.circle_instructions,
                #[cfg(feature = "debug")]
                rectangles: &self.rectangle_instructions,
                #[cfg(feature = "debug")]
                marker: self.debug_marker_renderer.get_instructions(),
            };

            self.graphics_engine.render_next_frame(
                frame,
                render_instruction,
                #[cfg(feature = "debug")]
                overlay_command_buffer,
            );

            #[cfg(feature = "debug")]
            render_frame_measurement.stop();
        } else {
            #[cfg(feature = "debug")]
            let render_frame_measurement = Profiler::start_measurement("prepare next frame");

            self.graphics_engine.render_next_frame(
                frame,
                RenderInstruction::default(),
                #[cfg(feature = "debug")]
                overlay_command_buffer,
            );

            #[cfg(feature = "debug")]
            render_frame_measurement.stop();
        }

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

    /// Clear all render instruction buffers for the new frame.
    fn clear_render_buffers(&mut self) {
        self.interface_renderer.clear();
        self.bottom_interface_renderer.clear();
        self.middle_interface_renderer.clear();
        self.top_interface_renderer.clear();
        self.effect_renderer.clear();
        #[cfg(feature = "debug")]
        self.debug_marker_renderer.clear();

        #[cfg(feature = "debug")]
        self.aabb_instructions.clear();
        #[cfg(feature = "debug")]
        self.circle_instructions.clear();
        #[cfg(feature = "debug")]
        self.rectangle_instructions.clear();
        self.model_batches.clear();
        self.model_instructions.clear();
        self.entity_instructions.clear();
        self.directional_shadow_model_batches.iter_mut().for_each(|batch| batch.clear());
        self.directional_shadow_model_instructions.clear();
        self.directional_shadow_entity_instructions
            .iter_mut()
            .for_each(|instructions| instructions.clear());
        self.point_shadow_model_batches.clear();
        self.point_shadow_model_instructions.clear();
        self.point_shadow_entity_instructions.clear();
        self.point_light_with_shadow_instructions.clear();
        self.point_light_instructions.clear();
    }



    fn handle_camera_action(&mut self, event: InputEvent, _delta_time: f64) {
        match event {
            InputEvent::ZoomCamera { zoom_factor } => self.player_camera.soft_zoom(zoom_factor),
            InputEvent::RotateCamera { rotation } => self.player_camera.soft_rotate(rotation),
            InputEvent::ResetCameraRotation => self.player_camera.reset_rotation(),
            #[cfg(feature = "debug")]
            InputEvent::CameraLookAround { offset } => self.debug_camera.look_around(offset),
            #[cfg(feature = "debug")]
            InputEvent::CameraMoveForward => self.debug_camera.move_forward(_delta_time as f32),
            #[cfg(feature = "debug")]
            InputEvent::CameraMoveBackward => self.debug_camera.move_backward(_delta_time as f32),
            #[cfg(feature = "debug")]
            InputEvent::CameraMoveLeft => self.debug_camera.move_left(_delta_time as f32),
            #[cfg(feature = "debug")]
            InputEvent::CameraMoveRight => self.debug_camera.move_right(_delta_time as f32),
            #[cfg(feature = "debug")]
            InputEvent::CameraMoveUp => self.debug_camera.move_up(_delta_time as f32),
            #[cfg(feature = "debug")]
            InputEvent::CameraAccelerate => self.debug_camera.accelerate(),
            #[cfg(feature = "debug")]
            InputEvent::CameraDecelerate => self.debug_camera.decelerate(),
            _ => {}
        }
    }

    fn process_input_event(&mut self, event: InputEvent, event_loop: &ActiveEventLoop, client_tick: ClientTick, _input_report: &InputReport, delta_time: f64) {
            match event {
                // Camera actions (player)
                InputEvent::ZoomCamera { .. }
                | InputEvent::RotateCamera { .. }
                | InputEvent::ResetCameraRotation => {
                    self.handle_camera_action(event, delta_time);
                }
                // Camera actions (debug)
                #[cfg(feature = "debug")]
                InputEvent::CameraLookAround { .. }
                | InputEvent::CameraMoveForward
                | InputEvent::CameraMoveBackward
                | InputEvent::CameraMoveLeft
                | InputEvent::CameraMoveRight
                | InputEvent::CameraMoveUp
                | InputEvent::CameraAccelerate
                | InputEvent::CameraDecelerate => {
                    self.handle_camera_action(event, delta_time);
                }

                // UI actions
                InputEvent::ToggleMenuWindow
                | InputEvent::ToggleInventoryWindow
                | InputEvent::ToggleEquipmentWindow
                | InputEvent::ToggleSkillTreeWindow
                | InputEvent::ToggleStatsWindow
                | InputEvent::ToggleGameSettingsWindow
                | InputEvent::ToggleInterfaceSettingsWindow
                | InputEvent::ToggleGraphicsSettingsWindow
                | InputEvent::ToggleAudioSettingsWindow
                | InputEvent::ToggleFriendListWindow
                | InputEvent::CloseTopWindow
                | InputEvent::ToggleShowInterface
                | InputEvent::OpenCharacterCreationWindow { .. }
                | InputEvent::CancelCharacterCreation => {
                    self.handle_ui_action(event, client_tick);
                }
                #[cfg(feature = "debug")]
                InputEvent::ToggleMapsWindow
                | InputEvent::ToggleClientStateInspectorWindow
                | InputEvent::ToggleRenderOptionsWindow
                | InputEvent::ToggleProfilerWindow
                | InputEvent::ToggleCommandsWindow
                | InputEvent::ToggleThemeInspectorWindow
                | InputEvent::TogglePacketInspectorWindow
                | InputEvent::ToggleCacheStatisticsWindow
                | InputEvent::ToggleDebugOverlay
                | InputEvent::ReloadLanguage
                | InputEvent::SaveLanguage
                | InputEvent::OpenMarkerDetails { .. }
                | InputEvent::OpenMapDataWindow
                | InputEvent::InspectFrame { .. } => {
                    self.handle_ui_action(event, client_tick);
                }

                // Everything else = game action (simulation commands, login, dialog, shop, etc.)
                _ => {
                    self.handle_game_action(event, client_tick, event_loop);
                }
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


