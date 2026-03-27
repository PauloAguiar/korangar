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

use std::io::Cursor;
use std::net::{SocketAddr, ToSocketAddrs};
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
use korangar_networking::{
    DisconnectReason, HotkeyState, LoginServerLoginData, MessageColor, NetworkEvent, NetworkingSystem, SellItem, SupportedPacketVersion,
};
#[cfg(feature = "debug")]
use networking::PacketHistory;
use ragnarok_packets::{
    BuyShopItemsResult, CharacterServerInformation, ClientTick, Direction, HotbarSlot, SellItemsResult,
    SkillId, SkillLevel, SkillType, TilePosition, UnitId, WorldPosition,
};
use renderer::InterfaceRenderer;
use rust_state::{ManuallyAssertExt, State};
#[cfg(feature = "debug")]
use rust_state::{VecIndexExt, VecLookupExt};
use settings::{
    AudioSettings, AudioSettingsPathExt, GraphicsSettingsCapabilities, GraphicsSettingsPathExt, InterfaceSettings, InterfaceSettingsPathExt,
};
use state::hotbar::HotbarPathExt;
use state::inventory::InventoryPathExt;
use state::localization::Localization;
use state::skills::SkillTreePathExt;
use state::theme::{CursorThemePathExt, IndicatorThemePathExt, InterfaceThemePathExt, WorldThemePathExt};
use state::{ClientState, ClientStatePathExt, GameplayStatePathExt, client_state, this_entity, this_player};
#[cfg(feature = "debug")]
use wgpu::Device;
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
    GameSettingsPathExt, GraphicsSettings, IN_GAME_THEMES_PATH, LightingMode, MENU_THEMES_PATH, ServiceSettingsPathExt, WORLD_THEMES_PATH,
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
// ITEM_PICKUP_RANGE removed -- sim thread handles pickup distance checks.
// TODO: The number of point lights that can cast shadows should be configurable
// through the graphics settings. For now I just chose an arbitrary smaller
// number that should be playable on most devices.
const NUMBER_OF_POINT_LIGHTS_WITH_SHADOWS: usize = 6;

const INITIAL_SCREEN_SIZE: ScreenSize = ScreenSize {
    width: 1280.0,
    height: 720.0,
};

const INITIAL_SCALING_FACTOR: Scaling = Scaling::new(1.0);
const FALLBACK_PACKET_VERSION: SupportedPacketVersion = SupportedPacketVersion::_20220406;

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

/// Saved connection/login data for reconnecting to servers.
/// The networking system itself lives on the sim thread.
struct ConnectionState {
    saved_login_data: Option<LoginServerLoginData>,
    saved_character_server: Option<CharacterServerInformation>,
    saved_login_server_address: Option<SocketAddr>,
    saved_password: String,
    saved_username: String,
    saved_packet_version: SupportedPacketVersion,
}

struct Client {
    game_file_loader: Arc<GameFileLoader>,
    #[cfg(feature = "debug")]
    action_loader: Arc<ActionLoader>,
    #[cfg(feature = "debug")]
    animation_loader: Arc<AnimationLoader>,
    async_loader: Arc<AsyncLoader>,
    effect_loader: Arc<EffectLoader>,
    font_loader: Arc<FontLoader>,
    #[cfg(feature = "debug")]
    map_loader: Arc<MapLoader>,
    #[cfg(feature = "debug")]
    sprite_loader: Arc<SpriteLoader>,
    texture_loader: Arc<TextureLoader>,
    library: Arc<Library>,

    interface_renderer: InterfaceRenderer,
    bottom_interface_renderer: GameInterfaceRenderer,
    middle_interface_renderer: GameInterfaceRenderer,
    top_interface_renderer: GameInterfaceRenderer,
    effect_renderer: EffectRenderer,
    #[cfg(feature = "debug")]
    debug_marker_renderer: DebugMarkerRenderer,
    #[cfg(feature = "debug")]
    aabb_instructions: Vec<DebugAabbInstruction>,
    #[cfg(feature = "debug")]
    circle_instructions: Vec<DebugCircleInstruction>,
    #[cfg(feature = "debug")]
    rectangle_instructions: Vec<DebugRectangleInstruction>,
    model_batches: Vec<ModelBatch>,
    model_instructions: Vec<ModelInstruction>,
    entity_instructions: Vec<EntityInstruction>,
    directional_shadow_model_batches: [Vec<ModelBatch>; PARTITION_COUNT],
    directional_shadow_model_instructions: Vec<ModelInstruction>,
    directional_shadow_entity_instructions: [Vec<EntityInstruction>; PARTITION_COUNT],
    point_shadow_model_batches: Vec<ModelBatch>,
    point_shadow_model_instructions: Vec<ModelInstruction>,
    point_shadow_entity_instructions: Vec<EntityInstruction>,
    point_light_with_shadow_instructions: Vec<PointLightWithShadowInstruction>,
    point_light_instructions: Vec<PointLightInstruction>,

    input_system: InputSystem,

    interface: Interface<'static, ClientState>,
    mouse_cursor: MouseCursor,
    show_interface: bool,
    game_timer: GameTimer,

    #[cfg(feature = "debug")]
    debug_camera: DebugCamera,
    start_camera: StartCamera,
    player_camera: PlayerCamera,
    directional_shadow_camera: DirectionalShadowCamera,
    directional_shadow_partitions: Arc<Mutex<[DirectionalShadowPartition; PARTITION_COUNT]>>,
    point_shadow_camera: PointShadowCamera,

    input_event_buffer: Vec<InputEvent>,

    /// Simulation context: networking, connection state, path finder.
    /// Will move to the simulation thread in a future phase.
    connection: ConnectionState,

    particle_holder: ParticleHolder,
    point_light_manager: PointLightManager,
    effect_holder: EffectHolder,

    point_light_set_buffer: ResourceSetBuffer<LightSourceKey>,
    directional_shadow_object_set_buffer: ResourceSetBuffer<ObjectKey>,
    point_shadow_object_set_buffer: ResourceSetBuffer<ObjectKey>,
    deferred_object_set_buffer: ResourceSetBuffer<ObjectKey>,
    #[cfg(feature = "debug")]
    bounding_box_object_set_buffer: ResourceSetBuffer<ObjectKey>,

    #[cfg(feature = "debug")]
    pathing_texture_set: Arc<TextureSet>,
    #[cfg(feature = "debug")]
    tile_texture_set: Arc<TextureSet>,

    main_menu_click_sound_effect: SoundEffectKey,

    audio_engine: Arc<AudioEngine<GameFileLoader>>,
    active_interface_settings: InterfaceSettings,
    active_graphics_settings: GraphicsSettings,
    graphics_engine: GraphicsEngine,
    queue: Queue,
    #[cfg(feature = "debug")]
    device: Device,
    window: Option<Arc<Window>>,

    map: Option<Arc<Map>>,
    /// Lightweight collision data extracted from the map for simulation.
    /// Updated whenever a new map is loaded.
    map_collision_data: Option<Arc<korangar_simulation::MapCollisionData>>,
    /// Latest simulation snapshot. Produced each frame after entity updates.
    /// Shared gameplay state. The sim thread writes, the UI reads via RwLock.
    #[allow(dead_code)]
    shared_game_state: korangar_simulation::SharedGameStateHandle,
    /// Simulation thread handle. Runs entity position updates at a fixed rate.
    sim_thread: korangar_simulation::SimThreadHandle,
    client_state: State<ClientState>,
    /// Side effects from gameplay event processing, consumed after each event.
    interface_effects: Vec<crate::interface::effect::InterfaceEffect>,
}

impl Client {
    fn init(sync_cache: bool) -> Option<Self> {
        time_phase!("load graphics settings", {
            let picker_value = Arc::new(AtomicU64::new(0));
            let directional_shadow_partitions = Arc::new(Mutex::new([DirectionalShadowPartition::default(); PARTITION_COUNT]));
            let input_system = InputSystem::new(picker_value.clone());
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
            let audio_engine = Arc::new(AudioEngine::new(game_file_loader.clone()));
            audio_engine.set_background_music_volume(0.1);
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
        let saved_login_data: Option<LoginServerLoginData> = None;
        let saved_character_server: Option<CharacterServerInformation> = None;
        let saved_login_server_address = None;
        let saved_password = String::new();
        let saved_username = String::new();
        let saved_packet_version = FALLBACK_PACKET_VERSION;

        time_phase!("initialize networking", {
            #[cfg(not(feature = "debug"))]
            let (networking_system, network_event_buffer) = NetworkingSystem::spawn();

            #[cfg(feature = "debug")]
            let (packet_history, packet_history_callback) = PacketHistory::new();
            #[cfg(feature = "debug")]
            let (networking_system, network_event_buffer) = NetworkingSystem::spawn_with_callback(packet_history_callback);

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
                #[cfg(feature = "debug")]
                packet_history,
            ));
        });

        let active_interface_settings = client_state.follow(crate::client_state().interface_settings()).clone();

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
            connection: ConnectionState {
                saved_login_data,
                saved_character_server,
                saved_login_server_address,
                saved_password,
                saved_username,
                saved_packet_version,
            },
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
            active_interface_settings,
            active_graphics_settings: graphics_settings,
            graphics_engine,
            queue,
            #[cfg(feature = "debug")]
            device,
            window: None,

            map_collision_data: Some(Arc::new(map.extract_collision_data())),
            shared_game_state: shared_game_state.clone(),
            sim_thread: korangar_simulation::SimThreadHandle::spawn(60, networking_system, network_event_buffer, shared_game_state.clone(), shared_lobby_state),
            map: Some(map),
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

        // TODO: Rename
        let input_report = self.input_system.update_delta(client_tick);

        // Read output from the simulation thread (which owns the NetworkingSystem).
        let early_sim_output = self.sim_thread.read_output();

        // Reactive entity sync: read entity_states from shared state and
        // create/update/remove rendering entities as needed.
        if early_sim_output.ready && !early_sim_output.entity_states.is_empty() {
            let gameplay = self.client_state.follow_mut(client_state().gameplay());

            for sim_entity in &early_sim_output.entity_states {
                // Handle disappearing entities first.
                if let Some(disappearing) = &sim_entity.disappearing {
                    // Find the rendering entity and trigger death/fade.
                    match disappearing {
                        korangar_simulation::DisappearanceState::Died => {
                            let player_died = gameplay.handle_entity_death(sim_entity.entity_id, client_tick);
                            if player_died.is_some() {
                                self.interface_effects.push(InterfaceEffect::OpenRespawnWindow);
                            }
                        }
                        korangar_simulation::DisappearanceState::Vanished => {
                            gameplay.handle_entity_disappear(sim_entity.entity_id, ragnarok_packets::DisappearanceReason::OutOfSight, client_tick);
                        }
                    }
                    continue;
                }

                // Check if we already have a rendering entity for this ID.
                let existing = gameplay.entities.iter_mut().find(|e| e.get_entity_id() == sim_entity.entity_id);

                if let Some(entity) = existing {
                    // Update existing entity.
                    entity.apply_sim_result(sim_entity, client_tick);

                    // Update details if changed.
                    if let Some(name) = &sim_entity.details {
                        if entity.get_details() != Some(name) {
                            entity.set_details(name.clone());
                        }
                    }

                    // Update health.
                    entity.update_health(sim_entity.health_points as usize, sim_entity.maximum_health_points as usize);

                    // Handle pickup animation.
                    if let Some(item_pos) = sim_entity.picking_up_item {
                        entity.rotate_towards(item_pos);
                        entity.set_pickup(client_tick);
                    }
                } else {
                    // New entity -- create rendering entity from sim state.
                    if let Some(collision) = self.map_collision_data.as_ref() {
                        let entity_data = korangar_networking::EntityData {
                            entity_id: sim_entity.entity_id,
                            movement_speed: sim_entity.movement_speed as u16,
                            job_id: sim_entity.job_id,
                            head: sim_entity.head,
                            position: ragnarok_packets::WorldPosition {
                                x: sim_entity.tile_position.x,
                                y: sim_entity.tile_position.y,
                                direction: sim_entity.direction,
                            },
                            destination: None,
                            health_points: sim_entity.health_points as i32,
                            maximum_health_points: sim_entity.maximum_health_points as i32,
                            head_direction: 0,
                            sex: sim_entity.sex,
                        };

                        if let Some(npc) = Npc::new(
                            &self.library,
                            |pos| collision.get_world_position(pos),
                            entity_data,
                            client_tick,
                        ) {
                            let mut npc = Entity::Npc(npc);

                            let entity_id = npc.get_entity_id();
                            let entity_type = npc.get_entity_type();
                            let entity_part_files = npc.get_entity_part_files(&self.library);

                            if let Some(animation_data) =
                                self.async_loader
                                    .request_animation_data_load(entity_id, entity_type, entity_part_files)
                            {
                                npc.set_animation_data(animation_data);
                            }

                            if let Some(name) = &sim_entity.details {
                                npc.set_details(name.clone());
                            }

                            gameplay.replace_or_add_entity(npc, client_tick);
                        }
                    }
                }
            }
        }

        #[cfg(feature = "debug")]
        let picker_measurement = Profiler::start_measurement("update picker target");

        if let PickerTarget::Entity(entity_id) = input_report.mouse_target
            && let Some(entity) = self
                .client_state
                .follow_mut(client_state().gameplay()).entities
                .iter_mut()
                .find(|entity| entity.get_entity_id() == entity_id)
            && entity.are_details_unavailable()
        {
            self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(
                korangar_simulation::NetworkCommand::EntityDetails(entity_id),
            ));
            entity.set_details_requested();
        }

        #[cfg(feature = "debug")]
        picker_measurement.stop();

        #[cfg(feature = "debug")]
        let network_event_measurement = Profiler::start_measurement("process network events");

        for event in early_sim_output.network_events {
            self.process_network_event(event, client_tick);
        }
        self.process_interface_effects();

        // Process simulation notifications (entity lifecycle, effects).
        for notification in early_sim_output.notifications {
            self.process_simulation_notification(notification, client_tick);
        }

        // Process lobby notifications (connection state changes, UI actions).
        for notification in self.sim_thread.read_lobby_notifications() {
            self.process_simulation_notification(notification, client_tick);
        }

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

        for completed in self.async_loader.take_completed() {
            match completed {
                (LoaderId::AnimationData(entity_id), LoadableResource::AnimationData(animation_data)) => {
                    if let Some(entity) = self
                        .client_state
                        .follow_mut(client_state().gameplay()).entities
                        .iter_mut()
                        .find(|entity| entity.get_entity_id() == entity_id)
                    {
                        entity.set_animation_data(animation_data);
                    } else if let Some(entity) = self
                        .client_state
                        .follow_mut(client_state().gameplay()).dead_entities
                        .iter_mut()
                        .find(|entity| entity.get_entity_id() == entity_id)
                    {
                        entity.set_animation_data(animation_data);
                    } else if let Some(item) = self
                        .client_state
                        .follow_mut(client_state().gameplay()).ground_items
                        .iter_mut()
                        .find(|item| item.get_entity_id() == entity_id)
                    {
                        item.set_animation_data(animation_data);
                    }
                }
                (LoaderId::ItemSprite(item_id), LoadableResource::ItemSprite { texture }) => {
                    self.client_state
                        .follow_mut(client_state().gameplay()).shop_items
                        .iter_mut()
                        .filter(|item| item.item_id == item_id)
                        .for_each(|item| item.metadata.texture = Some(texture.clone()));

                    self.client_state
                        .follow_mut(client_state().gameplay()).inventory
                        .update_item_sprite(item_id, texture);
                }
                (LoaderId::Map(..), LoadableResource::Map { map, position }) => {
                    match self.client_state.try_follow(this_player()).is_none() {
                        true => {
                            // Load of main menu map
                            let cd = Arc::new(map.extract_collision_data());
                            self.sim_thread.send(korangar_simulation::SimThreadCommand::SetCollisionData(cd.clone()));
                            self.map_collision_data = Some(cd);
                            let map = self.map.insert(map);

                            map.set_ambient_sound_sources(&self.audio_engine);
                            self.audio_engine.play_background_music_track(DEFAULT_BACKGROUND_MUSIC);

                            self.interface_effects.push(InterfaceEffect::OpenCharacterSelectionWindow);

                            self.start_camera.set_focus_point(START_CAMERA_FOCUS_POINT);
                            self.directional_shadow_camera.set_level_bound(map.get_level_bound());
                            self.sim_thread.send(korangar_simulation::SimThreadCommand::MapReady);
                        }
                        false => {
                            // Normal map switch
                            let cd = Arc::new(map.extract_collision_data());
                            self.sim_thread.send(korangar_simulation::SimThreadCommand::SetCollisionData(cd.clone()));
                            self.map_collision_data = Some(cd);
                            let map = self.map.insert(map);

                            map.set_ambient_sound_sources(&self.audio_engine);
                            self.audio_engine.play_background_music_track(map.background_music_track_name());

                            if let Some(position) = position {
                                // `manually_asserted` is safe because we are in the branch where `this_player`
                                // is not `None`.
                                let player = self.client_state.follow_mut(this_entity().manually_asserted());

                                player.set_position(map, position, client_tick);
                                self.player_camera.set_focus_point(player.get_position());

                                // Tell the sim thread about the player entity.
                                self.sim_thread.send(korangar_simulation::SimThreadCommand::SetPlayerEntity(
                                    player.to_sim_state(),
                                ));
                            }

                            self.directional_shadow_camera.set_level_bound(map.get_level_bound());
                            // Signal the sim thread that map data is current.
                            // This is sent AFTER SetCollisionData and SetPlayerEntity,
                            // so the sim thread processes them first (commands are sequential).
                            self.sim_thread.send(korangar_simulation::SimThreadCommand::MapReady);
                            self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::MapLoaded));
                        }
                    }
                }
                (LoaderId::SkillSprite(skill_id), LoadableResource::SkillSprite { sprite }) => {
                    self.client_state
                        .follow_mut(client_state().gameplay()).hotbar.skills_mut()
                        .iter_mut()
                        .filter_map(|slot| slot.as_mut())
                        .filter(|skill| skill.skill_id == skill_id)
                        .for_each(|skill| {
                            skill.sprite = Some(sprite.clone());
                        });

                    if let Some(skill) = self
                        .client_state
                        .follow_mut(client_state().gameplay()).skill_tree.layout_mut().tabs
                        .iter_mut()
                        .flat_map(|tab| tab.skills.values_mut())
                        .find(|skill| skill.skill_id == skill_id)
                    {
                        skill.sprite = Some(sprite);
                    }
                }
                (LoaderId::SkillActions(skill_id), LoadableResource::SkillActions { actions }) => {
                    self.client_state
                        .follow_mut(client_state().gameplay()).hotbar.skills_mut()
                        .iter_mut()
                        .filter_map(|slot| slot.as_mut())
                        .filter(|skill| skill.skill_id == skill_id)
                        .for_each(|skill| {
                            skill.actions = Some(actions.clone());
                        });

                    if let Some(skill) = self
                        .client_state
                        .follow_mut(client_state().gameplay()).skill_tree.layout_mut().tabs
                        .iter_mut()
                        .flat_map(|tab| tab.skills.values_mut())
                        .find(|skill| skill.skill_id == skill_id)
                    {
                        skill.actions = Some(actions);
                    }
                }
                _ => {}
            }
        }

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

        // TODO: Snapshot production was removed (never consumed by rendering).
        // When GameplayState moves to the sim thread, the snapshot will be
        // produced there and consumed by the main thread for UI windows.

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
                self.debug_camera.generate_view_projection(window_size);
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
                .update(&self.client_state.follow(client_state().gameplay()).entities, delta_time as f32);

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
                    &self.client_state.follow(client_state().gameplay()).entities,
                    &point_light_set,
                    hovered_marker_identifier,
                );

                #[cfg(feature = "debug")]
                map.render_markers(
                    &mut self.middle_interface_renderer,
                    current_camera,
                    &render_options,
                    &self.client_state.follow(client_state().gameplay()).entities,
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

                    #[cfg(feature = "debug")]
                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_pathing))]
                    map.render_entity_pathing(
                        &mut self.directional_shadow_model_instructions,
                        model_batches,
                        &self.client_state.follow(client_state().gameplay()).entities,
                        &self.pathing_texture_set,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_ground_items))]
                    map.render_ground_items(
                        entity_instructions,
                        &self.client_state.follow(client_state().gameplay()).ground_items,
                        &partition_camera,
                        client_tick,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                    map.render_entities(
                        entity_instructions,
                        &self.client_state.follow(client_state().gameplay()).entities,
                        &partition_camera,
                        client_tick,
                    );

                    #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                    map.render_dead_entities(
                        entity_instructions,
                        &self.client_state.follow(client_state().gameplay()).dead_entities,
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

                #[cfg(feature = "debug")]
                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_pathing))]
                map.render_entity_pathing(
                    &mut self.model_instructions,
                    &mut self.model_batches,
                    &self.client_state.follow(client_state().gameplay()).entities,
                    &self.pathing_texture_set,
                );

                let entity_camera = match true {
                    #[cfg(feature = "debug")]
                    _ if *self.client_state.follow(client_state().render_options().show_entities_paper()) => &self.player_camera,
                    _ => current_camera,
                };

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_ground_items))]
                map.render_ground_items(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state().gameplay()).ground_items,
                    entity_camera,
                    client_tick,
                );

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                map.render_entities(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state().gameplay()).entities,
                    entity_camera,
                    client_tick,
                );

                #[cfg_attr(feature = "debug", korangar_debug::debug_condition(render_options.show_entities))]
                map.render_dead_entities(
                    &mut self.entity_instructions,
                    &self.client_state.follow(client_state().gameplay()).dead_entities,
                    entity_camera,
                    client_tick,
                );

                #[cfg(feature = "debug")]
                if render_options.show_entities_debug {
                    map.render_entities_debug(
                        &mut self.rectangle_instructions,
                        &self.client_state.follow(client_state().gameplay()).entities,
                        entity_camera,
                    );

                    map.render_entities_debug(
                        &mut self.rectangle_instructions,
                        &self.client_state.follow(client_state().gameplay()).dead_entities,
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
                    &self.client_state.follow(client_state().gameplay()).entities,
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

                    let cursor_state = match input_report.mouse_target {
                        _ if is_rotating_camera => MouseCursorState::RotateCamera,
                        _ if is_grabbing => MouseCursorState::GrabResource,
                        PickerTarget::Entity(entity_id) if !is_interface_hovered => {
                            if self
                                .client_state
                                .follow(client_state().gameplay()).ground_items
                                .iter()
                                .any(|item| item.get_entity_id() == entity_id)
                            {
                                MouseCursorState::HoverItem
                            } else {
                                self.client_state
                                    .follow(client_state().gameplay()).entities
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
                        if is_interface_hovered {
                            interface_frame.click(&self.client_state, mouse_button);
                        } else {
                            interface_frame.unfocus();

                            if mouse_button == MouseButton::Left {
                                match input_report.mouse_target {
                                    PickerTarget::Nothing => {}
                                    PickerTarget::Entity(entity_id) => {
                                        let is_ground_item = self
                                            .client_state
                                            .follow(client_state().gameplay()).ground_items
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

                let buffered_target = early_sim_output.buffered_target;

                if let Some(target_id) = buffered_target
                    && let Some(entity) = self
                        .client_state
                        .follow(client_state().gameplay()).entities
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
                                .follow(client_state().gameplay()).entities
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
                                .follow(client_state().gameplay()).ground_items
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

            self.graphics_engine.render_next_frame(frame, render_instruction);

            #[cfg(feature = "debug")]
            render_frame_measurement.stop();
        } else {
            #[cfg(feature = "debug")]
            let render_frame_measurement = Profiler::start_measurement("prepare next frame");

            self.graphics_engine.render_next_frame(frame, RenderInstruction::default());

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

    #[cfg_attr(feature = "debug", korangar_debug::profile)]
    fn update_settings(&mut self) {
        let graphics_settings = self.client_state.follow(client_state().graphics_settings());

        if self.active_graphics_settings.vsync != graphics_settings.vsync {
            self.graphics_engine.set_vsync(graphics_settings.vsync);
            self.active_graphics_settings.vsync = graphics_settings.vsync;
        }

        if self.active_graphics_settings.limit_framerate != graphics_settings.limit_framerate {
            self.graphics_engine.set_limit_framerate(graphics_settings.limit_framerate);
            self.active_graphics_settings.limit_framerate = graphics_settings.limit_framerate;
        }

        if self.active_graphics_settings.triple_buffering != graphics_settings.triple_buffering {
            self.graphics_engine.set_triple_buffering(graphics_settings.triple_buffering);
            self.active_graphics_settings.triple_buffering = graphics_settings.triple_buffering;
        }

        if self.active_graphics_settings.texture_filtering != graphics_settings.texture_filtering {
            self.graphics_engine.set_texture_sampler_type(graphics_settings.texture_filtering);
            self.active_graphics_settings.texture_filtering = graphics_settings.texture_filtering;
        }

        if self.active_graphics_settings.msaa != graphics_settings.msaa {
            self.graphics_engine.set_msaa(graphics_settings.msaa);
            self.active_graphics_settings.msaa = graphics_settings.msaa;
        }

        if self.active_graphics_settings.ssaa != graphics_settings.ssaa {
            self.graphics_engine.set_ssaa(graphics_settings.ssaa);
            self.active_graphics_settings.ssaa = graphics_settings.ssaa;
        }

        if self.active_graphics_settings.screen_space_anti_aliasing != graphics_settings.screen_space_anti_aliasing {
            self.graphics_engine
                .set_screen_space_anti_aliasing(graphics_settings.screen_space_anti_aliasing);
            self.active_graphics_settings.screen_space_anti_aliasing = graphics_settings.screen_space_anti_aliasing;
        }

        if self.active_graphics_settings.shadow_resolution != graphics_settings.shadow_resolution {
            self.graphics_engine.set_shadow_resolution(graphics_settings.shadow_resolution);
            self.active_graphics_settings.shadow_resolution = graphics_settings.shadow_resolution;
        }

        if self.active_graphics_settings.high_quality_interface != graphics_settings.high_quality_interface {
            self.interface_renderer
                .update_high_quality_interface(graphics_settings.high_quality_interface);
            self.graphics_engine
                .set_high_quality_interface(graphics_settings.high_quality_interface);
            self.active_graphics_settings.high_quality_interface = graphics_settings.high_quality_interface;
        }

        let language = *self.client_state.follow(client_state().interface_settings().language());

        if self.active_interface_settings.language != language {
            *self.client_state.follow_mut(client_state().localization()) = Localization::load_language(&self.game_file_loader, language);
            self.active_interface_settings.language = language;
        }

        let interface_settings = self.client_state.follow_mut(client_state().interface_settings());

        if self.active_interface_settings.menu_theme != interface_settings.menu_theme {
            let menu_theme = interface_settings.menu_theme.clone();
            let theme = InterfaceTheme::load(state::theme::InterfaceThemeType::Menu, &menu_theme);
            *self.client_state.follow_mut(client_state().menu_theme()) = theme;
            self.active_interface_settings.menu_theme = menu_theme;
        }

        let interface_settings = self.client_state.follow(client_state().interface_settings());

        if self.active_interface_settings.in_game_theme != interface_settings.in_game_theme {
            let in_game_theme = interface_settings.in_game_theme.clone();
            let theme = InterfaceTheme::load(InterfaceThemeType::InGame, &in_game_theme);
            *self.client_state.follow_mut(client_state().in_game_theme()) = theme;
            self.active_interface_settings.in_game_theme = in_game_theme;
        }

        let interface_settings = self.client_state.follow(client_state().interface_settings());

        if self.active_interface_settings.world_theme != interface_settings.world_theme {
            let world_theme = interface_settings.world_theme.clone();
            let theme = WorldTheme::load(&world_theme);
            *self.client_state.follow_mut(client_state().world_theme()) = theme;
            self.active_interface_settings.world_theme = world_theme;
        }
    }

    fn process_simulation_notification(
        &mut self,
        notification: korangar_simulation::SimulationNotification,
        client_tick: ClientTick,
    ) {
        use korangar_simulation::SimulationNotification;

        match notification {
            // ── Lobby transitions ───────────────────────────────
            SimulationNotification::LobbyStateChanged => {
                self.interface_effects.push(InterfaceEffect::PlaySoundEffect(self.main_menu_click_sound_effect));

                // Close all windows first.
                #[cfg(not(feature = "debug"))]
                self.interface.close_all_windows();
                #[cfg(feature = "debug")]
                self.interface.close_all_windows_except(DEBUG_WINDOWS);

                // Read the current lobby state and show the appropriate window.
                match self.sim_thread.lobby_state() {
                    korangar_simulation::LobbyState::Disconnected => {
                        // Show login window.
                        self.interface_effects.push(InterfaceEffect::OpenLoginWindow);
                    }
                    korangar_simulation::LobbyState::LoginServer { login_data, character_servers } => {
                        // Strip _m/_f suffix from username after first login.
                        {
                            let selected_service_path =
                                SelectedServicePath::new(client_state().login_window(), client_state().login_settings());
                            let username_path = selected_service_path.username();
                            let username = self.client_state.follow_mut(username_path);
                            if let Some(stripped) = username.strip_suffix("_m") {
                                *username = stripped.to_owned();
                            } else if let Some(stripped) = username.strip_suffix("_f") {
                                *username = stripped.to_owned();
                            }
                        }

                        self.connection.saved_login_data = Some(login_data);
                        self.client_state.follow_mut(client_state().gameplay()).set_character_servers(character_servers);

                        self.interface
                            .open_window(ServerSelectionWindow::new(client_state().gameplay().character_servers()));
                    }
                    korangar_simulation::LobbyState::CharacterServer { characters, normal_slot_count, .. } => {
                        self.client_state.follow_mut(client_state().gameplay()).character_slots
                            .set_slot_count(normal_slot_count);
                        self.client_state.follow_mut(client_state().gameplay()).set_characters(characters);

                        self.interface.open_window(CharacterSelectionWindow::new(
                            client_state().gameplay().character_slots(),
                            client_state().gameplay().switch_request(),
                        ));
                    }
                }
            }
            SimulationNotification::ChangeToMap { login_data: _, character_information, login_server_login_data } => {
                self.interface_effects.push(InterfaceEffect::PlaySoundEffect(self.main_menu_click_sound_effect));

                // Clear the login background map immediately so it doesn't
                // render during the transition (prevents camera flying through
                // the old map to the new position).
                self.map = None;
                self.map_collision_data = None;

                // Save connection data for reconnects.
                self.connection.saved_login_data = Some(login_server_login_data);

                // Create the player entity.
                let mut player = Entity::Player(Player::new(
                    &self.library,
                    login_server_login_data.account_id,
                    &character_information,
                    client_tick,
                ));

                self.client_state.follow_mut(client_state().gameplay()).player_name = character_information.name;

                let entity_id = player.get_entity_id();
                let entity_type = player.get_entity_type();
                let entity_part_files = player.get_entity_part_files(&self.library);

                if let Some(animation_data) = self
                    .async_loader
                    .request_animation_data_load(entity_id, entity_type, entity_part_files)
                {
                    player.set_animation_data(animation_data);
                }

                let layout = self.async_loader.request_skill_tree_layout_load(player.get_job_id(), client_tick);
                *self.client_state.follow_mut(client_state().skill_tree_window().selected_tab()) = layout.tabs.len().saturating_sub(1);
                self.client_state.follow_mut(client_state().gameplay()).skill_tree.set_layout(layout);
                self.client_state
                    .follow_mut(client_state().skill_tree_window().chosen_skill_level())
                    .clear();

                self.client_state.follow_mut(client_state().gameplay()).add_entity(player);

                // Put the dialog system in a well-defined state.
                self.client_state.follow_mut(client_state().dialog_window()).end();

                // Close all lobby windows directly (not deferred -- must happen before opens).
                #[cfg(not(feature = "debug"))]
                self.interface.close_all_windows();
                #[cfg(feature = "debug")]
                self.interface.close_all_windows_except(DEBUG_WINDOWS);

                self.interface_effects.push(InterfaceEffect::OpenCharacterOverviewWindow);
                self.interface_effects.push(InterfaceEffect::OpenChatWindow);
                self.interface_effects.push(InterfaceEffect::OpenHotbarWindow);
            }
            // CharacterCreated, CharacterDeleted, CharacterSlotSwitched all
            // emit LobbyStateChanged which refreshes the character list above.
            SimulationNotification::ChangeToLobby => {
                // Close all windows immediately to prevent rendering
                // against cleared gameplay state (would crash on unwrap).
                #[cfg(not(feature = "debug"))]
                self.interface.close_all_windows();
                #[cfg(feature = "debug")]
                self.interface.close_all_windows_except(DEBUG_WINDOWS);

                // Clean up rendering state. LobbyStateChanged will
                // open the appropriate lobby window.
                self.map = None;
                self.map_collision_data = None;
                self.particle_holder.clear();
                self.effect_holder.clear();
                self.point_light_manager.clear();
                self.audio_engine.clear_ambient_sound();
                self.audio_engine.play_background_music_track(None);

                self.client_state.follow_mut(client_state().gameplay()).clear_on_disconnect();

                self.async_loader
                    .request_map_load(DEFAULT_MAP.to_string(), Some(TilePosition::new(0, 0)));
            }
            SimulationNotification::ShowError { message } => {
                self.interface_effects.push(InterfaceEffect::ShowError(message));
            }
        }
    }

    fn process_interface_effects(&mut self) {

        let effects: Vec<_> = self.interface_effects.drain(..).collect();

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
                InterfaceEffect::ShowError(message) => {
                    self.interface.open_window(ErrorWindow::new(message));
                }
                InterfaceEffect::PlaySoundEffect(key) => {
                    self.audio_engine.play_sound_effect(key);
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
                        client_state().gameplay().character_slots(),
                        client_state().gameplay().switch_request(),
                    ));
                }
                InterfaceEffect::OpenCharacterOverviewWindow => {
                    self.interface.open_window(CharacterOverviewWindow::new(
                        client_state().gameplay().player_name(),
                        // TODO: Check that manually asserting is fine. Technically this window should only
                        // be open while the player is selected.
                        this_player().manually_asserted().base_level(),
                        // TODO: Check that manually asserting is fine. Technically this window should only
                        // be open while the player is selected.
                        this_player().manually_asserted().job_level(),
                    ));
                }
                InterfaceEffect::OpenHotbarWindow => {
                    self.interface.open_window(HotbarWindow::new(
                        client_state().gameplay().hotbar().skills(),
                        client_state().gameplay().skill_tree().skills(),
                    ));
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
                    self.interface.open_window(BuyCartWindow::new(client_state().gameplay().buy_cart()));
                }
                InterfaceEffect::OpenBuyOrSellWindow(shop_id) => {
                    self.interface.open_window(BuyOrSellWindow::new(shop_id));
                }
                InterfaceEffect::OpenSellCartWindow => {
                    self.interface.open_window(SellCartWindow::new(client_state().gameplay().sell_cart()));
                }
                InterfaceEffect::OpenMenuWindow => {
                    self.interface.open_window(MenuWindow);
                }
                InterfaceEffect::OpenInventoryWindow => {
                    self.interface.open_window(InventoryWindow::new(client_state().gameplay().inventory().items()));
                }
                InterfaceEffect::OpenEquipmentWindow => {
                    self.interface.open_window(EquipmentWindow::new(client_state().gameplay().inventory().items()));
                }
                InterfaceEffect::OpenSkillTreeWindow => {
                    self.interface.open_window(SkillTreeWindow::new(
                        client_state().skill_tree_window(),
                        client_state().gameplay().skill_tree().layout(),
                        client_state().gameplay().skill_tree().skills(),
                        this_player().manually_asserted().skill_points(),
                    ));
                }
                InterfaceEffect::OpenStatsWindow => {
                    self.interface.open_window(StatsWindow::new(this_player().manually_asserted()));
                }
                InterfaceEffect::OpenFriendListWindow => {
                    self.interface.open_window(FriendListWindow::new(
                        client_state().friend_list_window(),
                        client_state().gameplay().friend_list(),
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
                        .open_window(BuyWindow::new(client_state().gameplay().shop_items(), client_state().gameplay().buy_cart()));
                }
                InterfaceEffect::OpenChatWindow => {
                    self.interface
                        .open_window(ChatWindow::new(client_state().chat_window(), client_state().gameplay().chat_messages()));
                }
                InterfaceEffect::OpenSellWindow => {
                    self.interface
                        .open_window(SellWindow::new(client_state().gameplay().sell_items(), client_state().gameplay().sell_cart()));
                }
                InterfaceEffect::OpenCharacterCreationWindow(slot) => {
                    self.interface
                        .open_window(CharacterCreationWindow::new(client_state().gameplay().create_character_name(), slot));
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
            }
        }
    }

    fn update_entities(
        &mut self,
        currently_playing: bool,
        #[cfg(feature = "debug")] render_options: &RenderOptions,
        client_tick: ClientTick,
    ) {
        let current_camera: &(dyn Camera + Send + Sync) = match currently_playing {
            #[cfg(feature = "debug")]
            _ if render_options.use_debug_camera => &self.debug_camera,
            true => &self.player_camera,
            false => &self.start_camera,
        };

        // Phase 1: Animation and fade updates (main thread only).
        // Movement interpolation is handled by the simulation thread.
        // Positions have already been applied from sim_output above.
        {
            let gameplay = self.client_state.follow_mut(client_state().gameplay());

            gameplay.entities.iter_mut().for_each(|entity| entity.update_animation_and_fade(client_tick));
            gameplay.dead_entities.iter_mut().for_each(|entity| entity.update_animation_and_fade(client_tick));
            gameplay.process_dead_entity_fades(client_tick);
            gameplay.cleanup_faded(client_tick);
        }

        // Phase 2: Interface updates (need camera + audio).
        // These stay on the main thread.
        {
            let gameplay = self.client_state.follow_mut(client_state().gameplay());

            gameplay.entities.iter_mut().for_each(|entity| {
                entity.update_interface(&self.audio_engine, current_camera, client_tick);
            });
            gameplay.dead_entities.iter_mut().for_each(|entity| {
                entity.update_interface(&self.audio_engine, current_camera, client_tick);
            });
        }

        // Buffered actions (attack/pickup after walk) are handled entirely
        // by the sim thread. It detects when the player stops moving and
        // executes the buffered action directly.
    }

    fn process_network_event(&mut self, event: NetworkEvent, client_tick: ClientTick) {
            match event {
                NetworkEvent::LoginServerConnected {
                    character_servers,
                    login_data,
                } => {
                    self.interface_effects.push(InterfaceEffect::PlaySoundEffect(self.main_menu_click_sound_effect));

                    // Remove `_m`/`_f` suffix from the username. The suffix is only for *creating*
                    // an account and thus can (and needs to) be removed after the first successful
                    // login.
                    {
                        let selected_service_path =
                            SelectedServicePath::new(client_state().login_window(), client_state().login_settings());
                        let username_path = selected_service_path.username();

                        let username = self.client_state.follow_mut(username_path);

                        if let Some(stripped) = username.strip_suffix("_m") {
                            *username = stripped.to_owned();
                        } else if let Some(stripped) = username.strip_suffix("_f") {
                            *username = stripped.to_owned();
                        }
                    }

                    self.connection.saved_login_data = Some(login_data);

                    self.client_state.follow_mut(client_state().gameplay()).set_character_servers(character_servers);

                    #[cfg(not(feature = "debug"))]
                    self.interface.close_all_windows();

                    #[cfg(feature = "debug")]
                    self.interface.close_all_windows_except(DEBUG_WINDOWS);

                    self.interface
                        .open_window(ServerSelectionWindow::new(client_state().gameplay().character_servers()));
                }
                NetworkEvent::LoginServerConnectionFailed { message, .. } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::DisconnectFromLoginServer));

                    self.interface_effects.push(InterfaceEffect::ShowError(message.to_owned()));
                }
                NetworkEvent::LoginServerDisconnected { reason } => {
                    if reason != DisconnectReason::ClosedByClient {
                        // TODO: Make this an on-screen popup.
                        #[cfg(feature = "debug")]
                        print_debug!("Disconnection from the character server with error");

                        let socket_address = self.connection.saved_login_server_address.unwrap();
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::ConnectToLoginServer {
                            address: socket_address,
                            username: self.connection.saved_username.clone(),
                            password: self.connection.saved_password.clone(),
                            version: self.connection.saved_packet_version,
                        }));
                    }
                }
                NetworkEvent::CharacterServerConnected { normal_slot_count } => {
                    self.client_state
                        .follow_mut(client_state().gameplay()).character_slots
                        .set_slot_count(normal_slot_count);

                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::RequestCharacterList));
                }
                NetworkEvent::CharacterServerConnectionFailed { message, .. } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::DisconnectFromCharacterServer));
                    self.interface_effects.push(InterfaceEffect::ShowError(message.to_owned()));
                }
                NetworkEvent::CharacterServerDisconnected { reason } => {
                    if reason != DisconnectReason::ClosedByClient {
                        // TODO: Make this an on-screen popup.
                        #[cfg(feature = "debug")]
                        print_debug!("Disconnection from the character server with error");

                        let login_data = *self.connection.saved_login_data.as_ref().unwrap();
                        let server = self.connection.saved_character_server.clone().unwrap();
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::ConnectToCharacterServer {
                            packet_version: self.connection.saved_packet_version,
                            login_data,
                            server,
                        }));
                    } else if !self.sim_thread.read_output().is_map_server_connected {
                        // ClosedByClient and NOT connected to map server: go back to login.
                        // (If map server IS connected, this disconnect is part of the
                        // character→map server transition and should be ignored.)
                        #[cfg(not(feature = "debug"))]
                        self.interface.close_all_windows();

                        #[cfg(feature = "debug")]
                        self.interface.close_all_windows_except(DEBUG_WINDOWS);

                        self.interface.open_window(LoginWindow::new(
                            client_state().login_window(),
                            client_state().login_settings(),
                            client_state().client_info(),
                        ));
                    }
                }
                // MapServerDisconnected is fully handled by the sim thread.
                // ChangeToLobby notification handles UI cleanup.
                NetworkEvent::MapServerDisconnected { .. } => {}
                // LoggedOut is fully handled by the sim thread.
                NetworkEvent::LoggedOut => {}
                NetworkEvent::InitialStats {
                    strength_stat_points_cost,
                    agility_stat_points_cost,
                    vitality_stat_points_cost,
                    intelligence_stat_points_cost,
                    dexterity_stat_points_cost,
                    luck_stat_points_cost,
                } => {
                    self.client_state.follow_mut(client_state().gameplay()).set_stat_costs(
                        strength_stat_points_cost,
                        agility_stat_points_cost,
                        vitality_stat_points_cost,
                        intelligence_stat_points_cost,
                        dexterity_stat_points_cost,
                        luck_stat_points_cost,
                    );
                }
                NetworkEvent::ResurrectPlayer { entity_id } => {
                    // If the resurrected player is us, close the resurrect window.
                    if self
                        .client_state
                        .try_follow(this_entity())
                        .is_some_and(|player| player.get_entity_id() == entity_id)
                    {
                        self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Respawn));
                    }
                }
                NetworkEvent::AccountId { .. } => {}
                NetworkEvent::CharacterList { characters } => {
                    self.interface_effects.push(InterfaceEffect::PlaySoundEffect(self.main_menu_click_sound_effect));

                    self.client_state.follow_mut(client_state().gameplay()).set_characters(characters);

                    if !self.interface.is_window_with_class_open(WindowClass::CharacterSelection) {
                        // TODO: this will do one unnecessary restore_focus. check
                        // if that will be problematic

                        #[cfg(not(feature = "debug"))]
                        self.interface.close_all_windows();

                        #[cfg(feature = "debug")]
                        self.interface.close_all_windows_except(DEBUG_WINDOWS);

                        self.interface.open_window(CharacterSelectionWindow::new(
                            client_state().gameplay().character_slots(),
                            client_state().gameplay().switch_request(),
                        ));
                    }
                }
                NetworkEvent::CharacterSelectionFailed { message, .. } => self.interface_effects.push(InterfaceEffect::ShowError(message.to_owned())),
                NetworkEvent::CharacterDeleted => {
                    self.client_state.follow_mut(client_state().gameplay()).confirm_character_deleted();
                }
                NetworkEvent::CharacterDeletionFailed { message, .. } => {
                    self.client_state.follow_mut(client_state().gameplay()).cancel_character_deletion();
                    self.interface_effects.push(InterfaceEffect::ShowError(message.to_owned()))
                }
                NetworkEvent::CharacterSelected { login_data, .. } => {
                    self.interface_effects.push(InterfaceEffect::PlaySoundEffect(self.main_menu_click_sound_effect));

                    let saved_login_data = *self.connection.saved_login_data.as_ref().unwrap();
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::DisconnectFromCharacterServer));
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::ConnectToMapServer {
                        packet_version: self.connection.saved_packet_version,
                        login_server_login_data: saved_login_data,
                        character_server_login_data: login_data,
                    }));
                    // Ask for the client tick right away, so that the player isn't de-synced when
                    // they spawn on the map.
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::RequestClientTick));

                    let character_information = self
                        .client_state
                        .follow(client_state().gameplay()).character_slots
                        .with_id(login_data.character_id)
                        .cloned()
                        .unwrap();

                    let mut player = Entity::Player(Player::new(
                        &self.library,
                        saved_login_data.account_id,
                        &character_information,
                        client_tick,
                    ));

                    self.client_state.follow_mut(client_state().gameplay()).player_name = character_information.name;

                    let entity_id = player.get_entity_id();
                    let entity_type = player.get_entity_type();
                    let entity_part_files = player.get_entity_part_files(&self.library);

                    if let Some(animation_data) = self
                        .async_loader
                        .request_animation_data_load(entity_id, entity_type, entity_part_files)
                    {
                        player.set_animation_data(animation_data);
                    }

                    let layout = self.async_loader.request_skill_tree_layout_load(player.get_job_id(), client_tick);
                    *self.client_state.follow_mut(client_state().skill_tree_window().selected_tab()) = layout.tabs.len().saturating_sub(1);
                    self.client_state.follow_mut(client_state().gameplay()).skill_tree.set_layout(layout);
                    self.client_state
                        .follow_mut(client_state().skill_tree_window().chosen_skill_level())
                        .clear();

                    self.client_state.follow_mut(client_state().gameplay()).add_entity(player);

                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::CharacterSelection));
                    self.interface.open_window(CharacterOverviewWindow::new(
                        client_state().gameplay().player_name(),
                        // TODO: Check that manually asserting is fine. Technically this window should only
                        // be open while the player is selected.
                        this_player().manually_asserted().base_level(),
                        // TODO: Check that manually asserting is fine. Technically this window should only
                        // be open while the player is selected.
                        this_player().manually_asserted().job_level(),
                    ));
                    self.interface
                        .open_window(ChatWindow::new(client_state().chat_window(), client_state().gameplay().chat_messages()));
                    self.interface.open_window(HotbarWindow::new(
                        client_state().gameplay().hotbar().skills(),
                        client_state().gameplay().skill_tree().skills(),
                    ));

                    // Put the dialog system in a well-defined state.
                    self.client_state.follow_mut(client_state().dialog_window()).end();

                    self.map = None;
                    self.map_collision_data = None;

                    self.sim_thread.send(korangar_simulation::SimThreadCommand::ClearEntities);

                    self.particle_holder.clear();
                    self.effect_holder.clear();
                    self.point_light_manager.clear();
                    self.audio_engine.clear_ambient_sound();
                }
                NetworkEvent::CharacterCreated { character_information } => {
                    self.client_state.follow_mut(client_state().gameplay()).add_character(character_information);
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::CharacterCreation));
                }
                NetworkEvent::CharacterCreationFailed { message, .. } => {
                    self.interface_effects.push(InterfaceEffect::ShowError(message.to_owned()));
                }
                NetworkEvent::CharacterSlotSwitched => {
                    self.client_state.follow_mut(client_state().gameplay()).confirm_character_slot_switched();
                }
                NetworkEvent::CharacterSlotSwitchFailed => {
                    self.interface
                        .open_window(ErrorWindow::new("Failed to switch character slots".to_owned()));
                }
                // These are consumed by the sim thread and never forwarded.
                // These events are consumed by the sim thread and never forwarded.
                // The main thread receives notifications instead.
                NetworkEvent::AddEntity { .. }
                | NetworkEvent::RemoveEntity { .. }
                | NetworkEvent::EntityMove { .. }
                | NetworkEvent::PlayerMove { .. }
                | NetworkEvent::PlayerStandUp { .. }
                | NetworkEvent::UpdateEntityDetails { .. }
                | NetworkEvent::UpdateEntityHealth { .. }
                | NetworkEvent::EntityPickUpItem { .. } => {
                    // Handled by sim thread in Map phase. Can arrive during
                    // phase transitions (login phase forwards everything).
                }
                NetworkEvent::AddGroundItem {
                    entity_id,
                    item_id,
                    is_identified,
                    quantity,
                    position,
                    x_offset,
                    y_offset,
                } => {
                    if let Some(collision) = self.map_collision_data.as_ref()
                        && let Some(mut ground_item) = GroundItem::new(
                            |pos| collision.get_world_position(pos),
                            item_id,
                            entity_id,
                            is_identified,
                            quantity,
                            position,
                            x_offset,
                            y_offset,
                            client_tick,
                        )
                    {
                        let gameplay = self.client_state.follow_mut(client_state().gameplay()); let ground_items = &mut gameplay.ground_items;
                        let entity_part_files = ground_item.get_entity_part_files(&self.library);

                        if let Some(animation_data) = self
                            .async_loader
                            // TODO: Technically Npc is not correct here. We could add an item
                            // variant or refactor this fuction to take an optional entity
                            // type.
                            .request_animation_data_load(entity_id, EntityType::Npc, entity_part_files)
                        {
                            ground_item.set_animation_data(animation_data);
                        }

                        ground_items.push(ground_item);
                    } else {
                        #[cfg(feature = "debug")]
                        print_debug!("[{}] failed to spawn item", "error".red());
                    }
                }
                NetworkEvent::RemoveGroundItem { entity_id } => {
                    self.client_state
                        .follow_mut(client_state().gameplay())
                        .remove_ground_item(entity_id, client_tick);
                }
                NetworkEvent::ChangeMap { map_name, position } => {
                    // Sim thread already cleared its entities when it saw this event.
                    self.map = None;
                    self.map_collision_data = None;

                    self.particle_holder.clear();
                    self.effect_holder.clear();
                    self.point_light_manager.clear();
                    self.audio_engine.clear_ambient_sound();

                    // Only the player must stay alive between map changes.
                    self.client_state.follow_mut(client_state().gameplay()).clear_for_map_change();

                    // Close any remaining dialogs.
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Dialog));

                    self.async_loader.request_map_load(map_name, Some(position));
                }
                NetworkEvent::UpdateClientTick { client_tick, received_at } => {
                    self.game_timer.set_client_tick(client_tick, received_at);
                }
                NetworkEvent::ChatMessage { text, color } => {
                    self.client_state.follow_mut(client_state().gameplay()).add_chat_message(text, color);
                }
                NetworkEvent::DamageEffect {
                    source_entity_id,
                    destination_entity_id,
                    damage_amount,
                    attack_duration,
                    is_critical,
                } => {
                    // Gameplay: rotate source entity and set attack animation.
                    let target_world_position = self
                        .client_state
                        .follow_mut(client_state().gameplay())
                        .handle_damage_effect(
                            source_entity_id,
                            destination_entity_id,
                            attack_duration,
                            is_critical,
                            client_tick,
                        );

                    // Interface: spawn damage/miss particle at target position.
                    let particle_position = target_world_position.or_else(|| {
                        self.client_state
                            .try_follow(this_entity())
                            .map(|e| e.get_position())
                    });

                    if let Some(position) = particle_position {
                        let particle: Box<dyn Particle + Send + Sync> = match damage_amount {
                            Some(amount) => Box::new(DamageNumber::new(position, amount.to_string(), is_critical)),
                            None => Box::new(Miss::new(position)),
                        };

                        self.particle_holder.spawn_particle(particle);
                    }
                }
                NetworkEvent::HealEffect { entity_id, heal_amount } => {
                    if let Some(position) = self
                        .client_state
                        .follow(client_state().gameplay())
                        .get_entity_position(entity_id)
                    {
                        self.particle_holder
                            .spawn_particle(Box::new(HealNumber::new(position, heal_amount.to_string())));
                    }
                }
                NetworkEvent::UpdateStat { stat_type } => {
                    self.client_state.follow_mut(client_state().gameplay()).update_player_stat(stat_type);
                }
                NetworkEvent::OpenDialog { text, npc_id } => {
                    self.client_state
                        .follow_mut(client_state().dialog_window())
                        .initialize(npc_id)
                        .add_text(text);

                    self.interface_effects.push(InterfaceEffect::OpenDialogWindow);
                }
                NetworkEvent::AddNextButton { npc_id } => {
                    self.client_state
                        .follow_mut(client_state().dialog_window())
                        // An NPCs could start the dialog with this packet so we want to make sure it's initialized.
                        .initialize(npc_id)
                        .add_next_button();

                    self.interface_effects.push(InterfaceEffect::OpenDialogWindow);
                }
                NetworkEvent::AddCloseButton { npc_id } => {
                    // Some NPCs send the `CloseButtonPacket` after the dialog
                    // has been closed. We want to filter these out because otherwise we get a
                    // close button at the start of the next dialog.
                    if self.interface.is_window_with_class_open(WindowClass::Dialog) {
                        self.client_state
                            .follow_mut(client_state().dialog_window())
                            // Technically this call is redundant since the window is already open
                            // but we keep it for consistency.
                            .initialize(npc_id)
                            .add_close_button();
                    }
                }
                NetworkEvent::AddChoiceButtons { choices, npc_id } => {
                    self.client_state
                        .follow_mut(client_state().dialog_window())
                        // Some NPCs start the dialog with this packet so we need to make sure it's initialized.
                        .initialize(npc_id)
                        .add_choice_buttons(choices);

                    self.interface_effects.push(InterfaceEffect::OpenDialogWindow);
                }
                NetworkEvent::AddQuestEffect { quest_effect } => {
                    if let Some(collision) = self.map_collision_data.as_ref() {
                        let collision = collision.clone();
                        self.particle_holder
                            .add_quest_icon(&self.texture_loader, move |pos| collision.get_world_position(pos), quest_effect);
                    }
                }
                NetworkEvent::RemoveQuestEffect { entity_id } => self.particle_holder.remove_quest_icon(entity_id),
                NetworkEvent::SetInventory { items } => {
                    self.client_state
                        .follow_mut(client_state().gameplay()).inventory
                        .fill(&self.async_loader, items);
                }
                NetworkEvent::IventoryItemAdded { item } => {
                    self.client_state
                        .follow_mut(client_state().gameplay()).inventory
                        .add_item(&self.async_loader, item);

                    // TODO: Update the selling items. If you pick up an item
                    // that you already have the sell window
                    // should allow you to sell the new
                    // amount of items.
                }
                NetworkEvent::ItemObtained {
                    item_id,
                    quantity,
                    is_identified,
                } => {
                    let name = self.library.get::<ItemName>(ItemNameKey { item_id, is_identified }).to_string();
                    let message = format!("You got {name} ({quantity}).");
                    self.client_state
                        .follow_mut(client_state().gameplay())
                        .add_chat_message(message, MessageColor::Information);
                }
                NetworkEvent::InventoryItemRemoved { index, amount, .. } => {
                    self.client_state.follow_mut(client_state().gameplay()).remove_inventory_item(index, amount);
                }
                NetworkEvent::SkillTree { skill_information } => {
                    self.client_state
                        .follow_mut(client_state().gameplay())
                        .skill_tree
                        .set_skills(skill_information.into_iter().map(LearnedSkill::new).collect());
                }
                NetworkEvent::UpdateEquippedPosition { index, equipped_position } => {
                    self.client_state
                        .follow_mut(client_state().gameplay())
                        .update_equipped_position(index, equipped_position);
                }
                NetworkEvent::ChangeJob { account_id, job_id } => {
                    let layout = self.async_loader.request_skill_tree_layout_load(job_id, client_tick);
                    *self.client_state.follow_mut(client_state().skill_tree_window().selected_tab()) = layout.tabs.len().saturating_sub(1);
                    self.client_state.follow_mut(client_state().gameplay()).skill_tree.set_layout(layout);
                    self.client_state
                        .follow_mut(client_state().skill_tree_window().chosen_skill_level())
                        .clear();

                    let entity = self
                        .client_state
                        .follow_mut(client_state().gameplay()).entities
                        .iter_mut()
                        .find(|entity| entity.get_entity_id().0 == account_id.0)
                        .unwrap();

                    // FIX: A job change does not automatically send packets for the
                    // inventory and for unequipping items. We should probably manually
                    // request a full list of items and the hotbar.

                    entity.set_job(&self.library, job_id);

                    if let Some(animation_data) = self.async_loader.request_animation_data_load(
                        entity.get_entity_id(),
                        entity.get_entity_type(),
                        entity.get_entity_part_files(&self.library),
                    ) {
                        entity.set_animation_data(animation_data);
                    }
                }
                NetworkEvent::ChangeHair { account_id, hair_id } => {
                    let entity = self
                        .client_state
                        .follow_mut(client_state().gameplay()).entities
                        .iter_mut()
                        .find(|entity| entity.get_entity_id().0 == account_id.0)
                        .unwrap();

                    entity.set_hair(hair_id as usize);

                    if let Some(animation_data) = self.async_loader.request_animation_data_load(
                        entity.get_entity_id(),
                        entity.get_entity_type(),
                        entity.get_entity_part_files(&self.library),
                    ) {
                        entity.set_animation_data(animation_data);
                    }
                }
                NetworkEvent::FriendRequest { requestee } => {
                    self.interface_effects.push(InterfaceEffect::OpenFriendRequestWindow(requestee));
                }
                NetworkEvent::FriendRemoved { account_id, character_id } => {
                    self.client_state
                        .follow_mut(client_state().gameplay())
                        .remove_friend(account_id, character_id);
                }
                NetworkEvent::FriendAdded { friend } => {
                    self.client_state.follow_mut(client_state().gameplay()).add_friend(friend);
                }
                NetworkEvent::VisualEffect { effect_path, entity_id } => {
                    let effect = self.effect_loader.get_or_load(effect_path, &self.texture_loader).unwrap();
                    let frame_timer = effect.new_frame_timer();

                    self.effect_holder.add_effect(Box::new(EffectWithLight::new(
                        effect,
                        frame_timer,
                        EffectCenter::Entity(entity_id, Point3::new(0.0, 0.0, 0.0)),
                        Vector3::new(0.0, 9.0, 0.0),
                        // FIX: The point light id needs to be unique.
                        // The point light manager uses the id to decide which point light
                        // renders with a shadow. Having duplicate ids might cause some
                        // visual artifacts, such as flickering, as the point lights switch
                        // between shadows and no shadows.
                        PointLightId::new(entity_id.0),
                        Vector3::new(0.0, 12.0, 0.0),
                        Color::WHITE,
                        50.0,
                        false,
                    )));
                }
                NetworkEvent::AddSkillUnit {
                    entity_id,
                    unit_id,
                    position,
                } => {
                    let Some(collision) = self.map_collision_data.as_ref() else {
                        return;
                    };

                    match unit_id {
                        UnitId::Firewall => {
                            let Some(position) = collision.get_world_position(position) else {
                                #[cfg(feature = "debug")]
                                print_debug!("[{}] entity with id {:?} is out of map bounds", "error".red(), entity_id);
                                return;
                            };

                            let effect = self.effect_loader.get_or_load("firewall.str", &self.texture_loader).unwrap();
                            let frame_timer = effect.new_frame_timer();

                            self.effect_holder.add_unit(
                                Box::new(EffectWithLight::new(
                                    effect,
                                    frame_timer,
                                    EffectCenter::Position(position),
                                    Vector3::new(0.0, 0.0, 0.0),
                                    PointLightId::new(unit_id as u32),
                                    Vector3::new(0.0, 6.0, 0.0),
                                    Color::rgb_u8(255, 30, 0),
                                    60.0,
                                    true,
                                )),
                                entity_id,
                            );
                        }
                        UnitId::Pneuma => {
                            let Some(position) = collision.get_world_position(position) else {
                                #[cfg(feature = "debug")]
                                print_debug!("[{}] entity with id {:?} is out of map bounds", "error".red(), entity_id);
                                return;
                            };

                            let effect = self.effect_loader.get_or_load("pneuma1.str", &self.texture_loader).unwrap();
                            let frame_timer = effect.new_frame_timer();

                            self.effect_holder.add_unit(
                                Box::new(EffectWithLight::new(
                                    effect,
                                    frame_timer,
                                    EffectCenter::Position(position),
                                    Vector3::new(0.0, 0.0, 0.0),
                                    PointLightId::new(unit_id as u32),
                                    Vector3::new(0.0, 6.0, 0.0),
                                    Color::rgb_u8(83, 220, 108),
                                    40.0,
                                    false,
                                )),
                                entity_id,
                            );
                        }
                        _ => {}
                    }
                }
                NetworkEvent::RemoveSkillUnit { entity_id } => {
                    self.effect_holder.remove_unit(entity_id);
                }
                NetworkEvent::SetFriendList { friend_list } => {
                    self.client_state.follow_mut(client_state().gameplay()).set_friend_list(friend_list);
                }
                NetworkEvent::SetHotkeyData { tab, hotkeys } => {
                    // FIX: Since we only have one hotbar at the moment, we ignore
                    // everything but 0.
                    if tab.0 != 0 {
                        return;
                    }

                    if let Some(job_id) = self.client_state.try_follow(this_entity()).map(Entity::get_job_id) {
                        for (index, hotkey) in hotkeys.into_iter().take(10).enumerate() {
                            match hotkey {
                                HotkeyState::Bound(hotkey) => {
                                    // TODO: Properly distinguish between skill and item.
                                    let skill_id = SkillId(hotkey.item_or_skill_id as u16);

                                    let mut skill = self.async_loader.request_learnable_skill_load(job_id, skill_id, client_tick);
                                    skill.maximum_level.0 = hotkey.quantity_or_skill_level;

                                    self.client_state
                                        .follow_mut(client_state().gameplay()).hotbar
                                        .set_slot(HotbarSlot(index as u16), skill);
                                }
                                HotkeyState::Unbound => self
                                    .client_state
                                    .follow_mut(client_state().gameplay()).hotbar
                                    .unset_slot(HotbarSlot(index as u16)),
                            }
                        }
                    }
                }
                NetworkEvent::OpenShop { items } => {
                    // Close the dialog. Some NPCs don't use the `BuyOrSellPacket` and instead use
                    // the regular `DialogMenuPacket`. When opening the shop that dialog should be
                    // closed.
                    self.client_state.follow_mut(client_state().dialog_window()).end();
                    self.interface.close_window_with_class(WindowClass::Dialog);

                    self.client_state.follow_mut(client_state().gameplay()).shop_items = items
                        .into_iter()
                        .map(|item| self.async_loader.request_shop_item_metadata_load(item))
                        .collect();

                    self.interface_effects.push(InterfaceEffect::OpenBuyWindow);
                    self.interface_effects.push(InterfaceEffect::OpenBuyCartWindow);
                }
                NetworkEvent::AskBuyOrSell { shop_id } => {
                    self.interface_effects.push(InterfaceEffect::OpenBuyOrSellWindow(shop_id));
                }
                NetworkEvent::BuyingCompleted { result } => match result {
                    BuyShopItemsResult::Success => {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CloseShop));

                        // Clear the cart.
                        self.client_state.follow_mut(client_state().gameplay()).clear_buy_cart();

                        self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Buy));
                        self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::BuyCart));
                    }
                    BuyShopItemsResult::Error => {
                        self.client_state
                            .follow_mut(client_state().gameplay())
                            .add_chat_message("Failed to buy items".to_owned(), MessageColor::Error);
                    }
                },
                NetworkEvent::SellItemList { items } => {
                    // Close the dialog. Some NPCs don't use the `BuyOrSellPacket` and instead use
                    // the regular `DialogMenuPacket`. When opening the shop that dialog should be
                    // closed.
                    self.client_state.follow_mut(client_state().dialog_window()).end();
                    self.interface.close_window_with_class(WindowClass::Dialog);

                    let inventory_items = self.client_state.follow(client_state().gameplay().inventory().items());
                    let sell_items = items
                        .into_iter()
                        .map(|item| {
                            let inventory_item = inventory_items
                                .iter()
                                .find(|inventory_item| inventory_item.index == item.inventory_index)
                                .expect("item not in inventory");

                            let name = inventory_item.metadata.name.clone();
                            let texture = inventory_item.metadata.texture.clone();
                            let quantity = match &inventory_item.details {
                                korangar_networking::InventoryItemDetails::Regular { amount, .. } => *amount,
                                korangar_networking::InventoryItemDetails::Equippable { .. } => 1,
                            };

                            SellItem {
                                metadata: (ResourceMetadata { name, texture }, quantity),
                                inventory_index: item.inventory_index,
                                price: item.price,
                                overcharge_price: item.overcharge_price,
                            }
                        })
                        .collect();

                    self.client_state.follow_mut(client_state().gameplay()).sell_items = sell_items;

                    self.interface_effects.push(InterfaceEffect::OpenSellWindow);
                    self.interface_effects.push(InterfaceEffect::OpenSellCartWindow);
                }
                NetworkEvent::SellingCompleted { result } => match result {
                    SellItemsResult::Success => {
                        // Clear the cart.
                        self.client_state.follow_mut(client_state().gameplay()).clear_buy_cart();

                        self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Sell));
                        self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::SellCart));
                    }
                    SellItemsResult::Error => {
                        self.client_state
                            .follow_mut(client_state().gameplay())
                            .add_chat_message("Failed to sell items".to_owned(), MessageColor::Error);
                    }
                },
                // AttackFailed is handled by the sim thread (pathfinding + buffered action).
                NetworkEvent::AttackFailed { .. } => {
                    // Handled by sim thread in Map phase.
                }
                NetworkEvent::UpdateSkill {
                    skill_id,
                    skill_level,
                    spell_point_cost,
                    attack_range,
                    upgradable,
                } => {
                    self.client_state
                        .follow_mut(client_state().gameplay())
                        .update_skill(skill_id, skill_level, spell_point_cost, attack_range, upgradable);
                }
                NetworkEvent::RemoveSkill { skill_id } => {
                    self.client_state.follow_mut(client_state().gameplay()).skill_tree.remove_skill(skill_id);
                    self.client_state
                        .follow_mut(client_state().skill_tree_window().chosen_skill_level())
                        .remove(&skill_id);
                }
            }
    }

    #[allow(unused_variables)]
    fn process_input_event(&mut self, event: InputEvent, event_loop: &ActiveEventLoop, client_tick: ClientTick, input_report: &InputReport, delta_time: f64) {
            match event {
                InputEvent::LogIn {
                    service_id,
                    username,
                    password,
                } => {
                    let service = self
                        .client_state
                        .follow(client_state().client_info().services())
                        .iter()
                        .find(|service| service.service_id() == service_id)
                        .unwrap();
                    let address = format!("{}:{}", service.address, service.port);
                    let socket_address = address
                        .to_socket_addrs()
                        .expect("Failed to resolve IP")
                        .next()
                        .expect("ill formatted service IP");

                    let packet_version = match service.packet_version {
                        Some(packet_version) => match packet_version {
                            PacketVersion::_20220406 => SupportedPacketVersion::_20220406,
                            PacketVersion::Unsupported(packet_version) => {
                                self.interface_effects.push(InterfaceEffect::ShowError(format!(
                                    "Selected server has an unsupported package version: {packet_version}"
                                )));
                                return;
                            }
                        },
                        None => FALLBACK_PACKET_VERSION,
                    };

                    self.connection.saved_login_server_address = Some(socket_address);
                    self.connection.saved_username = username.clone();
                    self.connection.saved_password = password.clone();
                    self.connection.saved_packet_version = packet_version;

                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::ConnectToLoginServer {
                        address: socket_address,
                        username,
                        password,
                        version: packet_version,
                    }));
                }
                InputEvent::SelectServer {
                    character_server_information,
                } => {
                    self.connection.saved_character_server = Some(character_server_information.clone());

                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::DisconnectFromLoginServer));

                    // Korangar should never attempt to connect to the character
                    // server before it logged in to the login server, so it's fine to
                    // unwrap here.
                    let login_data = *self.connection.saved_login_data.as_ref().unwrap();
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::ConnectToCharacterServer {
                        packet_version: self.connection.saved_packet_version,
                        login_data,
                        server: character_server_information,
                    }));
                }
                InputEvent::Respawn => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::Respawn));
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Respawn));
                }
                InputEvent::LogOut => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::LogOut));
                }
                InputEvent::LogOutCharacter => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::DisconnectFromCharacterServer));
                }
                InputEvent::Exit => event_loop.exit(),
                InputEvent::ZoomCamera { zoom_factor } => self.player_camera.soft_zoom(zoom_factor),
                InputEvent::RotateCamera { rotation } => self.player_camera.soft_rotate(rotation),
                InputEvent::ResetCameraRotation => self.player_camera.reset_rotation(),
                InputEvent::ToggleMenuWindow => {
                    if self.client_state.try_follow(this_entity()).is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::Menu) {
                            true => self.interface.close_window_with_class(WindowClass::Menu),
                            false => self.interface_effects.push(InterfaceEffect::OpenMenuWindow),
                        }
                    }
                }
                InputEvent::ToggleInventoryWindow => {
                    if self.client_state.try_follow(this_entity()).is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::Inventory) {
                            true => self.interface.close_window_with_class(WindowClass::Inventory),
                            false => self.interface_effects.push(InterfaceEffect::OpenInventoryWindow),
                        }
                    }
                }
                InputEvent::ToggleEquipmentWindow => {
                    if self.client_state.try_follow(this_entity()).is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::Equipment) {
                            true => self.interface.close_window_with_class(WindowClass::Equipment),
                            false => self.interface_effects.push(InterfaceEffect::OpenEquipmentWindow),
                        }
                    }
                }
                InputEvent::ToggleSkillTreeWindow => {
                    if self.client_state.try_follow(this_entity()).is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::SkillTree) {
                            true => self.interface.close_window_with_class(WindowClass::SkillTree),
                            false => self.interface_effects.push(InterfaceEffect::OpenSkillTreeWindow),
                        }
                    }
                }
                InputEvent::ToggleStatsWindow => {
                    if self.client_state.try_follow(this_entity()).is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::Stats) {
                            true => self.interface.close_window_with_class(WindowClass::Stats),
                            false => self.interface_effects.push(InterfaceEffect::OpenStatsWindow),
                        }
                    }
                }
                InputEvent::ToggleGameSettingsWindow => match self.interface.is_window_with_class_open(WindowClass::GameSettings) {
                    true => self.interface.close_window_with_class(WindowClass::GameSettings),
                    false => self.interface_effects.push(InterfaceEffect::OpenGameSettingsWindow),
                },
                InputEvent::ToggleInterfaceSettingsWindow => match self.interface.is_window_with_class_open(WindowClass::InterfaceSettings)
                {
                    true => self.interface.close_window_with_class(WindowClass::InterfaceSettings),
                    false => self.interface_effects.push(InterfaceEffect::OpenInterfaceSettingsWindow),
                },
                InputEvent::ToggleGraphicsSettingsWindow => match self.interface.is_window_with_class_open(WindowClass::GraphicsSettings) {
                    true => self.interface.close_window_with_class(WindowClass::GraphicsSettings),
                    false => self.interface_effects.push(InterfaceEffect::OpenGraphicsSettingsWindow),
                },
                InputEvent::ToggleAudioSettingsWindow => match self.interface.is_window_with_class_open(WindowClass::AudioSettings) {
                    true => self.interface.close_window_with_class(WindowClass::AudioSettings),
                    false => self.interface_effects.push(InterfaceEffect::OpenAudioSettingsWindow),
                },
                InputEvent::ToggleFriendListWindow => {
                    if self.client_state.try_follow(this_entity()).is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::FriendList) {
                            true => self.interface.close_window_with_class(WindowClass::FriendList),
                            false => self.interface_effects.push(InterfaceEffect::OpenFriendListWindow),
                        }
                    }
                }
                InputEvent::CloseTopWindow => self.interface.close_top_window(&self.client_state),
                InputEvent::ToggleShowInterface => self.show_interface = !self.show_interface,
                InputEvent::SelectCharacter { slot } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::SelectCharacter(slot)));
                }
                InputEvent::OpenCharacterCreationWindow { slot } => {
                    // Clear the name before opening the window.
                    self.client_state.follow_mut(client_state().gameplay()).create_character_name.clear();

                    self.interface.close_window_with_class(WindowClass::CharacterSelection);
                    self.interface_effects.push(InterfaceEffect::OpenCharacterCreationWindow(slot));
                }
                InputEvent::CancelCharacterCreation => {
                    self.interface.close_window_with_class(WindowClass::CharacterCreation);

                    // Reopen character selection from current lobby state.
                    let state = self.sim_thread.lobby_state();
                    if let korangar_simulation::LobbyState::CharacterServer { characters, normal_slot_count, .. } = state {
                        self.client_state.follow_mut(client_state().gameplay()).character_slots
                            .set_slot_count(normal_slot_count);
                        self.client_state.follow_mut(client_state().gameplay()).set_characters(characters);

                        self.interface.open_window(CharacterSelectionWindow::new(
                            client_state().gameplay().character_slots(),
                            client_state().gameplay().switch_request(),
                        ));
                    }
                }
                InputEvent::CreateCharacter { slot, name } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CreateCharacter { slot, name }));
                }
                InputEvent::DeleteCharacter { character_id } => {
                    let gameplay = self.client_state.follow_mut(client_state().gameplay());
                    if !gameplay.is_deletion_in_progress() {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::DeleteCharacter(character_id)));
                        gameplay.start_character_deletion(character_id);
                    }
                }
                InputEvent::SwitchCharacterSlot {
                    origin_slot,
                    destination_slot,
                } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::SwitchCharacterSlot { origin_slot, destination_slot }));
                }
                InputEvent::PlayerMove { destination } => {
                    if self.client_state.try_follow(this_entity()).is_some() {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::PlayerMove(WorldPosition {
                            x: destination.x,
                            y: destination.y,
                            direction: Direction::North,
                        })));
                    }

                    // Unbuffer any buffered action.
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::ClearBufferedAction);
                }
                InputEvent::PlayerInteract { entity_id } => {
                    let entity = self
                        .client_state
                        .follow_mut(client_state().gameplay()).entities
                        .iter_mut()
                        .find(|entity| entity.get_entity_id() == entity_id);

                    if let Some(entity) = entity {
                        match entity.get_entity_type() {
                            EntityType::Npc => {
                                self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::StartDialog(entity_id)));
                            }
                            EntityType::Monster => {
                                let auto_attack = *self.client_state.follow(client_state().game_settings().auto_attack());

                                // Send continuous attack if auto-attack is on.
                                // The server handles the attack loop natively with action type 7.
                                if auto_attack {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::SetAutoAttack(true));
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::SetBufferedAction(
                                        korangar_simulation::BufferedAction::AttackEntity { entity_id },
                                    ));
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::PlayerContinuousAttack(entity_id)));
                                } else {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::PlayerAttack(entity_id)));
                                }
                            }
                            EntityType::Warp => {
                                let position = entity.get_tile_position();
                                self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::PlayerMove(WorldPosition {
                                    x: position.x,
                                    y: position.y,
                                    direction: Direction::North,
                                })));
                            }
                            _ => {}
                        }
                    }
                }
                InputEvent::PickUpItem { entity_id } => {
                    self.mouse_cursor.set_state(MouseCursorState::PickUpItem, client_tick);
                    // Sim thread handles distance check, pathfinding, and pickup.
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::PickUpItemRequest { entity_id });
                }
                #[cfg(feature = "debug")]
                InputEvent::WarpToMap { map_name, position } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::WarpToMap { map_name, position }));
                }
                InputEvent::SendMessage { text } => {
                    // Handle special client commands.
                    if text.as_str() == "/nc" {
                        let auto_attack = self.client_state.follow_mut(client_state().game_settings().auto_attack());
                        *auto_attack = !*auto_attack;
                        return;
                    }

                    let player_name = self.client_state.follow(client_state().gameplay()).player_name.clone();
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::SendChatMessage {
                        player_name,
                        text,
                    }));
                }
                InputEvent::NextDialog { npc_id } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::NextDialog(npc_id)));
                }
                InputEvent::CloseDialog { npc_id } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CloseDialog(npc_id)));
                    self.client_state.follow_mut(client_state().dialog_window()).end();
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Dialog));
                }
                InputEvent::ChooseDialogOption { npc_id, option } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::ChooseDialogOption { npc_id, option }));

                    if option == -1 {
                        self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Dialog));
                    }
                }
                InputEvent::MoveItem { source, destination, item } => match (source, destination) {
                    (ItemSource::Inventory, ItemSource::Equipment { position }) => {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::RequestItemEquip { item_index: item.index, equip_position: position }));
                    }
                    (ItemSource::Equipment { .. }, ItemSource::Inventory) => {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::RequestItemUnequip(item.index)));
                    }
                    _ => {}
                },
                InputEvent::MoveSkill {
                    source,
                    destination,
                    skill,
                } => {
                    let send_hotkey = |tab, slot, hotkey_data| {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::SetHotkeyData {
                            tab, slot, hotkey_data,
                        }));
                    };
                    match (source, destination) {
                        (SkillSource::SkillTree, SkillSource::Hotbar { slot }) => {
                            self.client_state
                                .follow_mut(client_state().gameplay()).hotbar
                                .update_slot(&send_hotkey, slot, skill);
                        }
                        (SkillSource::Hotbar { slot }, SkillSource::SkillTree) => {
                            self.client_state
                                .follow_mut(client_state().gameplay()).hotbar
                                .clear_slot(&send_hotkey, slot);
                        }
                        (SkillSource::Hotbar { slot: source_slot }, SkillSource::Hotbar { slot: destination_slot }) => {
                            self.client_state.follow_mut(client_state().gameplay()).hotbar.swap_slot(
                                &send_hotkey,
                                source_slot,
                                destination_slot,
                            );
                        }
                        _ => {}
                    }
                }
                InputEvent::CastSkill { slot } => {
                    if let Some(learnable_skill) = self.client_state.follow(client_state().gameplay()).hotbar.get_skill_in_slot(slot).as_ref()
                        && let Some(learned_skill) =
                            self.client_state
                                .follow(client_state().gameplay()).skill_tree.skills()
                                .iter()
                                .find(|learned_skill| {
                                    learned_skill.skill_id == learnable_skill.skill_id
                                        && learned_skill.skill_level.0 >= learnable_skill.maximum_level.0
                                })
                    {
                        match learned_skill.skill_type {
                            SkillType::Passive => {}
                            SkillType::Attack => {
                                if let PickerTarget::Entity(entity_id) = input_report.mouse_target {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CastSkill {
                                        skill_id: learnable_skill.skill_id,
                                        skill_level: learnable_skill.maximum_level,
                                        target_id: entity_id,
                                    }));
                                }
                            }
                            SkillType::Ground | SkillType::Trap => {
                                if let PickerTarget::Tile { x, y } = input_report.mouse_target {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CastGroundSkill {
                                        skill_id: learnable_skill.skill_id,
                                        skill_level: learnable_skill.maximum_level,
                                        target_position: TilePosition { x, y },
                                    }));
                                }
                            }
                            SkillType::SelfCast => match learnable_skill.skill_id == ROLLING_CUTTER_ID {
                                true => {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CastChannelingSkill {
                                        skill_id: learnable_skill.skill_id,
                                        skill_level: learnable_skill.maximum_level,
                                        target_id: self.client_state.follow(this_entity().manually_asserted()).get_entity_id(),
                                    }));
                                }
                                false => {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CastSkill {
                                        skill_id: learnable_skill.skill_id,
                                        skill_level: learnable_skill.maximum_level,
                                        target_id: self.client_state.follow(this_entity().manually_asserted()).get_entity_id(),
                                    }));
                                }
                            },
                            SkillType::Support => {
                                if let PickerTarget::Entity(entity_id) = input_report.mouse_target {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CastSkill {
                                        skill_id: learnable_skill.skill_id,
                                        skill_level: learnable_skill.maximum_level,
                                        target_id: entity_id,
                                    }));
                                } else {
                                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CastSkill {
                                        skill_id: learnable_skill.skill_id,
                                        skill_level: learnable_skill.maximum_level,
                                        target_id: self.client_state.follow(this_entity().manually_asserted()).get_entity_id(),
                                    }));
                                }
                            }
                        }
                    }
                }
                InputEvent::StopSkill { slot } => {
                    if let Some(skill) = self.client_state.follow(client_state().gameplay()).hotbar.get_skill_in_slot(slot).as_ref()
                        && skill.skill_id == ROLLING_CUTTER_ID
                    {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::StopChannelingSkill(skill.skill_id)));
                    }
                }
                InputEvent::AddFriend { character_name } => {
                    if character_name.len() > 24 {
                        #[cfg(feature = "debug")]
                        print_debug!("[{}] friend name {} is too long", "error".red(), character_name.magenta());
                    } else {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::AddFriend(character_name)));
                    }
                }
                InputEvent::RemoveFriend { account_id, character_id } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::RemoveFriend { account_id, character_id }));
                }
                InputEvent::RejectFriendRequest { account_id, character_id } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::RejectFriendRequest { account_id, character_id }));
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::FriendRequest));
                }
                InputEvent::AcceptFriendRequest { account_id, character_id } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::AcceptFriendRequest { account_id, character_id }));
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::FriendRequest));
                }
                InputEvent::BuyItems { items } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::PurchaseItems(items)));
                }
                InputEvent::CloseShop => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::CloseShop));

                    self.client_state.follow_mut(client_state().gameplay()).clear_shop_carts();

                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Buy));
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::BuyCart));
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Sell));
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::SellCart));
                }
                InputEvent::BuyOrSell { shop_id, buy_or_sell } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::SelectBuyOrSell { shop_id, buy_or_sell }));
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::BuyOrSell));
                }
                InputEvent::SellItems { items } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::SellItems(items)));
                }
                InputEvent::StatUp { stat_type } => {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::RequestStatUp(stat_type)));
                }
                InputEvent::DistributePointsForSkill { skill_id } => {
                    if let Some(available_skill_points) = self.client_state.try_follow(this_player().skill_points()).copied() {
                        let job_id = self.client_state.follow(this_entity().manually_asserted()).get_job_id();
                        let pending_skill_points = self
                            .client_state
                            .follow(client_state().skill_tree_window().pending_skill_points())
                            .len();
                        let available_skill_points = (available_skill_points as usize).saturating_sub(pending_skill_points);

                        let skill_information = self.library.get::<SkillListInformation>(skill_id);
                        let learned_skills = self.client_state.follow(client_state().gameplay()).skill_tree.skills();

                        let mut new_skill_points = self
                            .client_state
                            .follow(client_state().skill_tree_window().pending_skill_points())
                            .clone();

                        let current_skill_level = learned_skills
                            .iter()
                            .find(|skill| skill.skill_id == skill_id)
                            .map(|skill| skill.skill_level.0)
                            .unwrap_or_default()
                            + new_skill_points
                                .iter()
                                .filter(|pending_skill_level| **pending_skill_level == skill_id)
                                .count() as u16;

                        // If the skill is already at max level we don't do anything
                        if current_skill_level < skill_information.maximum_level.0 {
                            let target_skill_level = SkillLevel(current_skill_level + 1);

                            bring_skill_to_level(
                                &mut new_skill_points,
                                &self.library,
                                learned_skills,
                                job_id,
                                skill_id,
                                target_skill_level,
                                available_skill_points,
                            );

                            *self
                                .client_state
                                .follow_mut(client_state().skill_tree_window().pending_skill_points()) = new_skill_points;
                        }
                    }
                }
                InputEvent::LevelUpSkills { skill_ids } => {
                    for skill_id in skill_ids {
                        self.sim_thread.send(korangar_simulation::SimThreadCommand::Network(korangar_simulation::NetworkCommand::LevelUpSkill(skill_id)));
                    }
                }
                #[cfg(feature = "debug")]
                InputEvent::ReloadLanguage => {
                    let language = *self.client_state.follow(client_state().interface_settings().language());
                    *self.client_state.follow_mut(client_state().localization()) =
                        Localization::load_language(&self.game_file_loader, language);
                }
                #[cfg(feature = "debug")]
                InputEvent::SaveLanguage => {
                    let language = *self.client_state.follow(client_state().interface_settings().language());
                    self.client_state.follow(client_state().localization()).save_language(language);
                }
                #[cfg(feature = "debug")]
                InputEvent::OpenMarkerDetails { marker_identifier } => {
                    if let Some(map) = &self.map {
                        match marker_identifier {
                            MarkerIdentifier::Object(key) => {
                                let inspecting_objects = self.client_state.follow_mut(client_state().inspecting_objects());
                                let object = map.get_object(key);
                                let object_path = state::prepare_object_inspection(inspecting_objects, object);

                                self.interface.open_state_window(object_path);
                            }
                            MarkerIdentifier::LightSource(key) => {
                                let inspecting_lights = self.client_state.follow_mut(client_state().inspecting_light_sources());
                                let light_source = map.get_light_source(key);
                                let light_source_path = state::prepare_light_source_inspection(inspecting_lights, light_source);

                                self.interface.open_state_window(light_source_path);
                            }
                            MarkerIdentifier::SoundSource(index) => {
                                let inspecting_sounds = self.client_state.follow_mut(client_state().inspecting_sound_sources());
                                let sound_source = map.get_sound_source(index);
                                let sound_source_path = state::prepare_sound_source_inspection(inspecting_sounds, sound_source);

                                self.interface.open_state_window(sound_source_path);
                            }
                            MarkerIdentifier::EffectSource(index) => {
                                let inspecting_effects = self.client_state.follow_mut(client_state().inspecting_effect_sources());
                                let effect_source = map.get_effect_source(index);
                                let effect_source_path = state::prepare_effect_source_inspection(inspecting_effects, effect_source);

                                self.interface.open_state_window(effect_source_path);
                            }
                            MarkerIdentifier::Particle(..) => {
                                // TODO:
                            }
                            MarkerIdentifier::Entity(index) => {
                                let entity_id = self
                                    .client_state
                                    .try_follow(client_state().gameplay().entities().index(index as usize))
                                    .expect("entity should exist")
                                    .get_entity_id();

                                // This can technically still be `None`, violating the API but we handle this
                                // case in the state window.
                                let entity_path = client_state().gameplay().entities().lookup(entity_id).manually_asserted();

                                self.interface.open_state_window(entity_path);
                            }
                            MarkerIdentifier::Shadow(..) => {
                                // TODO:
                            }
                        }
                    }
                }
                #[cfg(feature = "debug")]
                InputEvent::ToggleRenderOptionsWindow => match self.interface.is_window_with_class_open(WindowClass::RenderOptions) {
                    true => self.interface.close_window_with_class(WindowClass::RenderOptions),
                    false => self
                        .interface
                        .open_window(RenderOptionsWindow::new(client_state().render_options())),
                },
                #[cfg(feature = "debug")]
                InputEvent::OpenMapDataWindow => {
                    if let Some(map) = self.map.as_ref() {
                        let inspecting_maps = self.client_state.follow_mut(client_state().inspecting_maps());
                        let map_data_path = state::prepare_map_inspection(inspecting_maps, map.get_map_data());

                        self.interface.open_state_window(map_data_path);
                    }
                }
                #[cfg(feature = "debug")]
                InputEvent::ToggleClientStateInspectorWindow => {
                    match self.interface.is_window_with_class_open(WindowClass::ClientStateInspector) {
                        true => self.interface.close_window_with_class(WindowClass::ClientStateInspector),
                        false => self.interface.open_state_window_mut(client_state()),
                    }
                }
                #[cfg(feature = "debug")]
                InputEvent::ToggleMapsWindow => {
                    if self.map.is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::Maps) {
                            true => self.interface.close_window_with_class(WindowClass::Maps),
                            false => self.interface_effects.push(InterfaceEffect::OpenMapsWindow),
                        }
                    }
                }
                #[cfg(feature = "debug")]
                InputEvent::ToggleCommandsWindow => {
                    if self.map.is_some() {
                        match self.interface.is_window_with_class_open(WindowClass::Commands) {
                            true => self.interface.close_window_with_class(WindowClass::Commands),
                            false => self.interface_effects.push(InterfaceEffect::OpenCommandsWindow),
                        }
                    }
                }
                #[cfg(feature = "debug")]
                InputEvent::ToggleThemeInspectorWindow => match self.interface.is_window_with_class_open(WindowClass::ThemeInspector) {
                    true => self.interface.close_window_with_class(WindowClass::ThemeInspector),
                    false => self.interface_effects.push(InterfaceEffect::OpenThemeInspectorWindow),
                },
                #[cfg(feature = "debug")]
                InputEvent::ToggleProfilerWindow => match self.interface.is_window_with_class_open(WindowClass::Profiler) {
                    true => self.interface.close_window_with_class(WindowClass::Profiler),
                    false => self.interface_effects.push(InterfaceEffect::OpenProfilerWindow),
                },
                #[cfg(feature = "debug")]
                InputEvent::TogglePacketInspectorWindow => match self.interface.is_window_with_class_open(WindowClass::PacketInspector) {
                    true => self.interface.close_window_with_class(WindowClass::PacketInspector),
                    false => self.interface_effects.push(InterfaceEffect::OpenPacketInspectorWindow),
                },
                #[cfg(feature = "debug")]
                InputEvent::ToggleCacheStatisticsWindow => match self.interface.is_window_with_class_open(WindowClass::CacheStatistics) {
                    true => self.interface.close_window_with_class(WindowClass::CacheStatistics),
                    false => self.interface.open_state_window(client_state().cache_statistics()),
                },
                #[cfg(feature = "debug")]
                InputEvent::CameraLookAround { offset } => self.debug_camera.look_around(offset),
                #[cfg(feature = "debug")]
                InputEvent::CameraMoveForward => self.debug_camera.move_forward(delta_time as f32),
                #[cfg(feature = "debug")]
                InputEvent::CameraMoveBackward => self.debug_camera.move_backward(delta_time as f32),
                #[cfg(feature = "debug")]
                InputEvent::CameraMoveLeft => self.debug_camera.move_left(delta_time as f32),
                #[cfg(feature = "debug")]
                InputEvent::CameraMoveRight => self.debug_camera.move_right(delta_time as f32),
                #[cfg(feature = "debug")]
                InputEvent::CameraMoveUp => self.debug_camera.move_up(delta_time as f32),
                #[cfg(feature = "debug")]
                InputEvent::CameraAccelerate => self.debug_camera.accelerate(),
                #[cfg(feature = "debug")]
                InputEvent::CameraDecelerate => self.debug_camera.decelerate(),
                #[cfg(feature = "debug")]
                InputEvent::InspectFrame { measurement } => self.interface_effects.push(InterfaceEffect::OpenFrameInspectorWindow(measurement)),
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
                    self.audio_engine.mute(!focused);
                }
            }
            WindowEvent::CursorLeft { .. } => self.mouse_cursor.hide(),
            WindowEvent::CursorEntered { .. } => self.mouse_cursor.show(),
            WindowEvent::CursorMoved { position, .. } => self.input_system.update_mouse_position(position),
            WindowEvent::MouseInput { button, state, .. } => self.input_system.update_mouse_buttons(button, state),
            WindowEvent::MouseWheel { delta, .. } => self.input_system.update_mouse_wheel(delta),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(keycode) = event.physical_key {
                    self.input_system.update_keyboard(keycode, event.state);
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
