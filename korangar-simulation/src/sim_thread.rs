use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use korangar_networking::NetworkEvent;
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::{ClientTick, EntityId};

use crate::collision::MapCollisionData;
use crate::orchestrator::SimOrchestrator;

/// Buffered actions the sim thread executes when the player stops moving.
#[derive(Debug, Clone, Copy)]
pub enum BufferedAction {
    AttackEntity { entity_id: EntityId },
    PickUpItem { entity_id: EntityId },
}

/// Commands for the lobby system (login / character selection).
pub enum LobbyCommand {
    // ── Connection ─────────────────────────────
    Login {
        address: String,
        port: u16,
        username: String,
        password: String,
        /// Raw packet version from client_info (None = use fallback).
        /// Validated by the orchestrator.
        packet_version: Option<u64>,
    },
    SelectServer {
        server: ragnarok_packets::CharacterServerInformation,
    },
    DisconnectFromLogin,
    DisconnectFromCharacter,

    // ── Character management ───────────────────
    SelectCharacter(usize),
    CreateCharacter {
        slot: usize,
        name: String,
    },
    DeleteCharacter(ragnarok_packets::CharacterId),
    SwitchCharacterSlot {
        origin_slot: usize,
        destination_slot: usize,
    },
}

/// Commands for the game simulation (in-game on a map).
pub enum GameCommand {
    // ── System commands (handled by SimulationState) ──────────
    /// Map has finished loading. Sets collision data, corrects entity
    /// positions, marks the sim as ready, and notifies the server.
    MapLoaded {
        collision_data: Arc<MapCollisionData>,
    },

    /// Update the client tick.
    Tick(ClientTick),

    /// Request to move the player to a tile position. The sim thread
    /// constructs the WorldPosition and sends the PlayerMove packet.
    PlayerMoveRequest {
        destination: ragnarok_packets::TilePosition,
    },

    /// Request to interact with an entity (NPC dialog, attack monster,
    /// walk to warp). The sim thread determines the entity type from
    /// job_id and chooses the appropriate action.
    PlayerInteractRequest {
        entity_id: EntityId,
        auto_attack: bool,
    },

    /// Request to pick up a ground item. The sim thread checks distance,
    /// pathfinds if needed, and either sends PickUpItem directly or
    /// PlayerMove + buffered pickup.
    PickUpItemRequest {
        entity_id: EntityId,
    },

    /// Shut down the simulation thread.
    Shutdown,

    // ── Network-bound user actions (dispatched to map server) ──

    // ── Chat ───────────────────────────────────
    SendMessage {
        player_name: String,
        text: String,
    },

    // ── Dialog ─────────────────────────────────
    NextDialog(EntityId),
    CloseDialog(EntityId),
    ChooseDialogOption {
        npc_id: EntityId,
        option: i8,
    },

    // ── Shop ───────────────────────────────────
    SelectBuyOrSell {
        shop_id: ragnarok_packets::ShopId,
        buy_or_sell: ragnarok_packets::BuyOrSellOption,
    },
    PurchaseItems(Vec<korangar_networking::ShopItem<u32>>),
    SellItems(Vec<ragnarok_packets::SoldItemInformation>),
    CloseShop,

    // ── Inventory ──────────────────────────────
    EquipItem {
        index: ragnarok_packets::InventoryIndex,
        position: ragnarok_packets::EquipPosition,
    },
    UnequipItem(ragnarok_packets::InventoryIndex),
    UseItem(ragnarok_packets::InventoryIndex),

    // ── Skills ─────────────────────────────────
    /// Enter skill targeting mode for a skill directly (bypasses hotbar).
    /// Used by the debug overlay's skill inspector.
    RequestSkillTargeting {
        skill_id: ragnarok_packets::SkillId,
        skill_level: ragnarok_packets::SkillLevel,
    },
    CastSkill {
        skill_id: ragnarok_packets::SkillId,
        skill_level: ragnarok_packets::SkillLevel,
        target_id: EntityId,
    },
    CastGroundSkill {
        skill_id: ragnarok_packets::SkillId,
        skill_level: ragnarok_packets::SkillLevel,
        target_position: ragnarok_packets::TilePosition,
    },
    CastChannelingSkill {
        skill_id: ragnarok_packets::SkillId,
        skill_level: ragnarok_packets::SkillLevel,
        target_id: EntityId,
    },
    StopChannelingSkill(ragnarok_packets::SkillId),
    LevelUpSkill(ragnarok_packets::SkillId),
    RequestStatUp(ragnarok_packets::StatUpType),

    // ── Hotbar ─────────────────────────────────
    ActivateHotbarSlot {
        slot: ragnarok_packets::HotbarSlot,
    },
    ResolveSkillTarget {
        target_entity: Option<EntityId>,
        target_position: Option<ragnarok_packets::TilePosition>,
    },
    /// Update a hotbar slot. The sim thread writes shared state immediately
    /// (so the main thread sees the change on the next poll) and also sends
    /// the packet to the server.
    SetHotkeyData {
        tab: ragnarok_packets::HotbarTab,
        slot: ragnarok_packets::HotbarSlot,
        hotkey_data: ragnarok_packets::HotkeyData,
    },
    SetHotkeyRowShift {
        tab: ragnarok_packets::HotbarTab,
        rotate: u8,
    },
    /// Stop a channeling skill if the given hotbar slot contains one
    /// (e.g. Rolling Cutter). The sim thread looks up the slot in shared
    /// state and sends StopChannelingSkill if it matches.
    StopHotbarSlot {
        slot: ragnarok_packets::HotbarSlot,
    },

    // ── Social ─────────────────────────────────
    AddFriend(String),
    RemoveFriend {
        account_id: ragnarok_packets::AccountId,
        character_id: ragnarok_packets::CharacterId,
    },
    AcceptFriendRequest {
        account_id: ragnarok_packets::AccountId,
        character_id: ragnarok_packets::CharacterId,
    },
    RejectFriendRequest {
        account_id: ragnarok_packets::AccountId,
        character_id: ragnarok_packets::CharacterId,
    },

    // ── Query ───────────────────────────────────
    EntityDetails(EntityId),

    // ── System ──────────────────────────────────
    LogOut,
    Respawn,

    // ── Debug ──────────────────────────────────
    WarpToMap {
        map_name: String,
        position: ragnarok_packets::TilePosition,
    },
    #[cfg(feature = "debug")]
    SendRawToMapServer(Vec<u8>),
    /// Dump the simulation history ring buffer to a text file.
    #[cfg(feature = "debug")]
    DumpSimHistory,
}

impl GameCommand {
    /// Returns true if this command is handled by the simulation state
    /// (system commands + sim-processed requests), false if it should be
    /// dispatched to the map server.
    pub(crate) fn is_sim_command(&self) -> bool {
        matches!(
            self,
            GameCommand::MapLoaded { .. }
                | GameCommand::Tick(_)
                | GameCommand::PlayerMoveRequest { .. }
                | GameCommand::PlayerInteractRequest { .. }
                | GameCommand::PickUpItemRequest { .. }
                | GameCommand::ActivateHotbarSlot { .. }
                | GameCommand::RequestSkillTargeting { .. }
                | GameCommand::ResolveSkillTarget { .. }
                | GameCommand::SetHotkeyData { .. }
                | GameCommand::StopHotbarSlot { .. }
                | GameCommand::UseItem(_)
                | GameCommand::Shutdown
        )
    }
}

// SimEntityState is defined in entity_state.rs and used directly as shared
// output.

/// Handle to the simulation thread. Owned by the main thread.
pub struct SimThreadHandle {
    lobby_sender: mpsc::Sender<LobbyCommand>,
    game_sender: mpsc::Sender<GameCommand>,
    shared_game_state: crate::shared_state::SharedGameStateHandle,
    shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    frame_output: crate::shared_state::SimFrameOutputHandle,
    join_handle: Option<thread::JoinHandle<()>>,
    shutdown: Arc<AtomicBool>,
}

impl SimThreadHandle {
    /// Spawn the simulation thread. Creates the networking system internally
    /// so the main thread never touches it directly.
    ///
    /// The optional `callback` is passed to the networking system for packet
    /// inspection (debug builds pass a PacketHistoryCallback, release passes
    /// `()`).
    pub fn spawn<Callback>(
        tick_rate: u32,
        callback: Callback,
        shared_game_state: crate::shared_state::SharedGameStateHandle,
        shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    ) -> Self
    where
        Callback: PacketCallback + Send + Clone + 'static,
    {
        let (mut login, mut character, mut map) = korangar_networking::spawn_connections(callback);

        let (lobby_sender, lobby_receiver) = mpsc::channel();
        let (game_sender, game_receiver) = mpsc::channel();
        let shutdown = Arc::new(AtomicBool::new(false));
        let frame_output = crate::shared_state::new_sim_frame_output();

        let thread_shutdown = shutdown.clone();
        let thread_game = shared_game_state.clone();
        let thread_lobby = shared_lobby_state.clone();
        let thread_frame_output = frame_output.clone();
        let tick_duration = Duration::from_micros(1_000_000 / tick_rate as u64);

        let join_handle = thread::Builder::new()
            .name("simulation".into())
            .spawn(move || {
                sim_thread_main(
                    lobby_receiver,
                    game_receiver,
                    thread_shutdown,
                    tick_duration,
                    &mut login,
                    &mut character,
                    &mut map,
                    thread_game,
                    thread_lobby,
                    thread_frame_output,
                );
            })
            .expect("failed to spawn simulation thread");

        Self {
            lobby_sender,
            game_sender,
            shared_game_state,
            shared_lobby_state,
            frame_output,
            join_handle: Some(join_handle),
            shutdown,
        }
    }

    /// Send a lobby command to the simulation thread.
    pub fn send_lobby(&self, command: LobbyCommand) {
        let _ = self.lobby_sender.send(command);
    }

    /// Send a game command to the simulation thread.
    pub fn send_game(&self, command: GameCommand) {
        let _ = self.game_sender.send(command);
    }

    /// Lock shared game state for reading (persistent state only).
    /// One-shot fields are now in SimFrameOutput; use `take_frame_output()`.
    pub fn lock_game_state(&self) -> std::sync::RwLockReadGuard<'_, crate::shared_state::SharedGameState> {
        self.shared_game_state.read().unwrap()
    }

    /// Drain the one-shot frame output written by the sim thread.
    /// Returns the accumulated output and resets it to default.
    pub fn take_frame_output(&self) -> crate::shared_state::SimFrameOutput {
        std::mem::take(&mut *self.frame_output.lock().unwrap())
    }

    /// Lock shared lobby state. The main thread polls generation counters
    /// and reads lobby state, errors, and map transition data.
    pub fn lock_lobby_state(&self) -> std::sync::RwLockWriteGuard<'_, crate::shared_state::SharedLobbyState> {
        self.shared_lobby_state.write().unwrap()
    }

    /// Shut down the simulation thread and wait for it to finish.
    pub fn shutdown(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = self.game_sender.send(GameCommand::Shutdown);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SimThreadHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn sim_thread_main<C: PacketCallback>(
    lobby_receiver: mpsc::Receiver<LobbyCommand>,
    game_receiver: mpsc::Receiver<GameCommand>,
    shutdown: Arc<AtomicBool>,
    tick_duration: Duration,
    login: &mut korangar_networking::LoginConnection<C>,
    character: &mut korangar_networking::CharacterConnection<C>,
    map: &mut korangar_networking::MapConnection<C>,
    shared_game_state: crate::shared_state::SharedGameStateHandle,
    shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    frame_output: crate::shared_state::SimFrameOutputHandle,
) {
    let shared_game_state_for_metrics = shared_game_state.clone();
    #[cfg(feature = "debug")]
    let shared_game_state_for_history = shared_game_state.clone();
    #[cfg(feature = "debug")]
    let frame_output_for_history = frame_output.clone();
    let mut orchestrator = SimOrchestrator::new(shared_game_state, shared_lobby_state, frame_output.clone());

    // Debug: ring buffer recording the last 30 seconds of sim ticks.
    #[cfg(feature = "debug")]
    let mut history_recorder = crate::history::SimHistoryRecorder::new(
        (Duration::from_secs(1).as_micros() / tick_duration.as_micros()) as u32,
        30,
    );

    loop {
        let tick_start = Instant::now();

        if shutdown.load(Ordering::SeqCst) {
            break;
        }

        // Drain commands from both channels.
        let lobby_commands: Vec<LobbyCommand> = lobby_receiver.try_iter().collect();
        let game_commands: Vec<GameCommand> = game_receiver.try_iter().collect();

        // Debug: intercept DumpSimHistory command before it reaches the orchestrator.
        #[cfg(feature = "debug")]
        let dump_requested = game_commands.iter().any(|c| matches!(c, GameCommand::DumpSimHistory));
        #[cfg(feature = "debug")]
        let game_commands: Vec<GameCommand> = game_commands
            .into_iter()
            .filter(|c| !matches!(c, GameCommand::DumpSimHistory))
            .collect();

        let commands_count = (lobby_commands.len() + game_commands.len()) as u16;

        // Debug: capture command summaries before they're consumed by pump.
        #[cfg(feature = "debug")]
        let command_summaries: Vec<String> = game_commands.iter().map(crate::history::summarize_game_command).collect();

        // Pump network events from all three connections.
        let mut network_events: Vec<NetworkEvent> = Vec::new();
        login.get_events(&mut network_events);
        character.get_events(&mut network_events);
        map.get_events(&mut network_events);
        let events_count = network_events.len() as u16;

        // Debug: capture network event summaries before they're consumed by pump.
        #[cfg(feature = "debug")]
        let network_event_summaries: Vec<String> = network_events.iter().map(|e| format!("{:?}", e)).collect();

        // Run orchestrator: processes commands, events, updates state.
        orchestrator.pump(lobby_commands, game_commands, network_events, login, character, map);

        let elapsed = tick_start.elapsed();

        // Write performance metrics to shared game state (persistent, not drained).
        {
            let mut shared = shared_game_state_for_metrics.write().unwrap();
            shared.sim_performance.tick_duration_us = elapsed.as_micros() as u32;
            shared.sim_performance.target_tick_duration_us = tick_duration.as_micros() as u32;
            shared.sim_performance.commands_processed = commands_count;
            shared.sim_performance.network_events_processed = events_count;
        }

        // Debug: record tick snapshot into ring buffer.
        #[cfg(feature = "debug")]
        {
            let shared = shared_game_state_for_history.read().unwrap();
            let frame = frame_output_for_history.lock().unwrap();

            let snapshot = crate::history::SimTickSnapshot {
                tick_index: history_recorder.tick_counter(),
                client_tick: shared.tick,
                elapsed_secs: history_recorder.elapsed_secs(),
                commands: command_summaries,
                network_events: network_event_summaries,
                sim_events: frame.sim_events.iter().map(|e| format!("{:?}", e)).collect(),
                entity_states: shared.entity_states.read().clone(),
                sim_ready: shared.ready,
                pending_map_change: frame.pending_map_change.clone(),
                tick_duration_us: elapsed.as_micros() as u32,
            };
            drop(frame);
            drop(shared);

            history_recorder.record(snapshot);

            if dump_requested {
                match history_recorder.dump_to_file() {
                    Ok(path) => eprintln!("[SimHistory] Dumped {} ticks to: {}", history_recorder.tick_counter().min(1800), path),
                    Err(e) => eprintln!("[SimHistory] Failed to dump: {}", e),
                }
            }
        }

        if elapsed < tick_duration {
            thread::sleep(tick_duration - elapsed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_thread_starts_and_shuts_down() {
        let mut handle = SimThreadHandle::spawn(
            60,
            ragnarok_packets::handler::NoPacketCallback,
            crate::shared_state::new_shared_game_state(),
            crate::shared_state::new_shared_lobby_state(),
        );
        // Give the thread a moment to start.
        std::thread::sleep(Duration::from_millis(50));
        handle.shutdown();
    }
}
