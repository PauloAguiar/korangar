use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use korangar_networking::{NetworkEvent, NetworkEventBuffer, NetworkingSystem};
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::{ClientTick, EntityId};

use crate::collision::MapCollisionData;
use crate::network_command::NetworkCommand;
use crate::orchestrator::SimOrchestrator;

/// Buffered actions the sim thread executes when the player stops moving.
#[derive(Debug, Clone, Copy)]
pub enum BufferedAction {
    AttackEntity { entity_id: EntityId },
    PickUpItem { entity_id: EntityId },
}

/// Commands sent from the main thread to the simulation thread.
pub enum SimThreadCommand {
    // ── System commands (handled by SimulationState) ──────────
    /// Update the collision data (when changing maps).
    SetCollisionData(Arc<MapCollisionData>),

    /// Update the client tick.
    Tick(ClientTick),

    /// Signal that the map has loaded and all entity/collision data is current.
    /// The sim thread processes this after SetCollisionData and
    /// SetPlayerEntity, guaranteeing it has fresh data before producing
    /// output.
    MapReady,

    /// Request to move the player to a tile position. The sim thread
    /// constructs the WorldPosition and sends the PlayerMove packet.
    PlayerMoveRequest { destination: ragnarok_packets::TilePosition },

    /// Request to interact with an entity (NPC dialog, attack monster,
    /// walk to warp). The sim thread determines the entity type from
    /// job_id and chooses the appropriate action.
    PlayerInteractRequest { entity_id: EntityId, auto_attack: bool },

    /// Request to pick up a ground item. The sim thread checks distance,
    /// pathfinds if needed, and either sends PickUpItem directly or
    /// PlayerMove + buffered pickup.
    PickUpItemRequest { entity_id: EntityId },

    /// Shut down the simulation thread.
    Shutdown,

    // ── Network-bound user actions (dispatched to networking) ──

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
    LogOut,
    Respawn,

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
    SetHotkeyData {
        tab: ragnarok_packets::HotbarTab,
        slot: ragnarok_packets::HotbarSlot,
        hotkey_data: ragnarok_packets::HotkeyData,
    },
    SetHotkeyRowShift {
        tab: ragnarok_packets::HotbarTab,
        rotate: u8,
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

    // ── Debug ──────────────────────────────────
    WarpToMap {
        map_name: String,
        position: ragnarok_packets::TilePosition,
    },
    #[cfg(feature = "debug")]
    SendRawToMapServer(Vec<u8>),
}

impl SimThreadCommand {
    /// Returns true if this command is handled by the simulation state
    /// (system commands + sim-processed requests), false if it should be
    /// dispatched to the network.
    pub(crate) fn is_sim_command(&self) -> bool {
        matches!(
            self,
            SimThreadCommand::SetCollisionData(_)
                | SimThreadCommand::Tick(_)
                | SimThreadCommand::MapReady
                | SimThreadCommand::PlayerMoveRequest { .. }
                | SimThreadCommand::PlayerInteractRequest { .. }
                | SimThreadCommand::PickUpItemRequest { .. }
                | SimThreadCommand::ActivateHotbarSlot { .. }
                | SimThreadCommand::ResolveSkillTarget { .. }
                | SimThreadCommand::UseItem(_)
                | SimThreadCommand::Shutdown
        )
    }
}

// SimEntityState is defined in entity_state.rs and used directly as shared output.

/// Handle to the simulation thread. Owned by the main thread.
pub struct SimThreadHandle {
    command_sender: mpsc::Sender<SimThreadCommand>,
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
    /// inspection (debug builds pass a PacketHistoryCallback, release passes `()`).
    pub fn spawn<Callback>(
        tick_rate: u32,
        callback: Callback,
        shared_game_state: crate::shared_state::SharedGameStateHandle,
        shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    ) -> Self
    where
        Callback: PacketCallback + Send + 'static,
    {
        let (networking_system, network_event_buffer) = NetworkingSystem::spawn_with_callback(callback);

        let (command_sender, command_receiver) = mpsc::channel();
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
                    command_receiver,
                    thread_shutdown,
                    tick_duration,
                    networking_system,
                    network_event_buffer,
                    thread_game,
                    thread_lobby,
                    thread_frame_output,
                );
            })
            .expect("failed to spawn simulation thread");

        Self {
            command_sender,
            shared_game_state,
            shared_lobby_state,
            frame_output,
            join_handle: Some(join_handle),
            shutdown,
        }
    }

    /// Send a command to the simulation thread.
    pub fn send(&self, command: SimThreadCommand) {
        let _ = self.command_sender.send(command);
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
        let _ = self.command_sender.send(SimThreadCommand::Shutdown);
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

/// Adapter that implements NetworkSender by dispatching commands to
/// the networking system's method-based API.
struct NetworkAdapter<'a, Callback: PacketCallback + Send>(&'a mut NetworkingSystem<Callback>);

impl<Callback: PacketCallback + Send> crate::network_command::NetworkSender for NetworkAdapter<'_, Callback> {
    fn send(&mut self, command: NetworkCommand) {
        dispatch_network_command(self.0, command);
    }
}

fn sim_thread_main<Callback: PacketCallback + Send>(
    command_receiver: mpsc::Receiver<SimThreadCommand>,
    shutdown: Arc<AtomicBool>,
    tick_duration: Duration,
    mut networking_system: NetworkingSystem<Callback>,
    mut network_event_buffer: NetworkEventBuffer,
    shared_game_state: crate::shared_state::SharedGameStateHandle,
    shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    frame_output: crate::shared_state::SimFrameOutputHandle,
) {
    let mut orchestrator = SimOrchestrator::new(shared_game_state, shared_lobby_state, frame_output);

    loop {
        let tick_start = Instant::now();

        if shutdown.load(Ordering::SeqCst) {
            break;
        }

        // Drain commands.
        let commands: Vec<SimThreadCommand> = command_receiver.try_iter().collect();

        // Pump network events from the networking system into the buffer, then drain.
        networking_system.get_events(&mut network_event_buffer);
        let network_events: Vec<NetworkEvent> = network_event_buffer.drain().collect();

        // Run orchestrator: processes commands, events, updates state.
        // Wrap networking system in a dispatch adapter that implements NetworkSender.
        let mut net_adapter = NetworkAdapter(&mut networking_system);
        orchestrator.pump(commands, network_events, &mut net_adapter);

        let elapsed = tick_start.elapsed();
        if elapsed < tick_duration {
            thread::sleep(tick_duration - elapsed);
        }
    }
}

/// Translate a network-bound SimThreadCommand into a NetworkCommand and send it.
/// Panics if called with a system command (use `is_sim_command()` to filter).
pub(crate) fn dispatch_to_network(net: &mut impl crate::network_command::NetworkSender, cmd: SimThreadCommand) {
    let command = match cmd {
        // ── Connection ─────────────────────────────
        // Login is handled by the orchestrator (needs version validation).
        SimThreadCommand::Login { .. } => {
            unreachable!("Login must be handled by the orchestrator, not dispatch_to_network")
        }
        // SelectServer is handled by the orchestrator (needs login_data + packet_version from state).
        SimThreadCommand::SelectServer { .. } => {
            unreachable!("SelectServer must be handled by the orchestrator, not dispatch_to_network")
        }
        // ActivateHotbarSlot and ResolveSkillTarget are sim commands, not network-dispatched.
        SimThreadCommand::ActivateHotbarSlot { .. } | SimThreadCommand::ResolveSkillTarget { .. } => {
            unreachable!("Hotbar commands must be handled by SimulationState, not dispatch_to_network")
        }
        SimThreadCommand::DisconnectFromLogin => NetworkCommand::DisconnectFromLoginServer,
        SimThreadCommand::DisconnectFromCharacter => NetworkCommand::DisconnectFromCharacterServer,
        SimThreadCommand::LogOut => NetworkCommand::LogOut,
        SimThreadCommand::Respawn => NetworkCommand::Respawn,

        // ── Character management ───────────────────
        SimThreadCommand::SelectCharacter(slot) => NetworkCommand::SelectCharacter(slot),
        SimThreadCommand::CreateCharacter { slot, name } => NetworkCommand::CreateCharacter { slot, name },
        SimThreadCommand::DeleteCharacter(id) => NetworkCommand::DeleteCharacter(id),
        SimThreadCommand::SwitchCharacterSlot { origin_slot, destination_slot } => {
            NetworkCommand::SwitchCharacterSlot { origin_slot, destination_slot }
        }

        // ── Chat ───────────────────────────────────
        SimThreadCommand::SendMessage { player_name, text } => {
            NetworkCommand::SendChatMessage { player_name, text }
        }

        // ── Dialog ─────────────────────────────────
        SimThreadCommand::NextDialog(npc_id) => NetworkCommand::NextDialog(npc_id),
        SimThreadCommand::CloseDialog(npc_id) => NetworkCommand::CloseDialog(npc_id),
        SimThreadCommand::ChooseDialogOption { npc_id, option } => {
            NetworkCommand::ChooseDialogOption { npc_id, option }
        }

        // ── Shop ───────────────────────────────────
        SimThreadCommand::SelectBuyOrSell { shop_id, buy_or_sell } => {
            NetworkCommand::SelectBuyOrSell { shop_id, buy_or_sell }
        }
        SimThreadCommand::PurchaseItems(items) => NetworkCommand::PurchaseItems(items),
        SimThreadCommand::SellItems(items) => NetworkCommand::SellItems(items),
        SimThreadCommand::CloseShop => NetworkCommand::CloseShop,

        // ── Inventory ──────────────────────────────
        SimThreadCommand::EquipItem { index, position } => {
            NetworkCommand::RequestItemEquip { item_index: index, equip_position: position }
        }
        SimThreadCommand::UnequipItem(index) => NetworkCommand::RequestItemUnequip(index),
        // UseItem is handled by SimulationState (needs account_id from player entity).
        SimThreadCommand::UseItem(_) => {
            unreachable!("UseItem must be handled by SimulationState, not dispatch_to_network")
        }

        // ── Skills ─────────────────────────────────
        SimThreadCommand::CastSkill { skill_id, skill_level, target_id } => {
            NetworkCommand::CastSkill { skill_id, skill_level, target_id }
        }
        SimThreadCommand::CastGroundSkill { skill_id, skill_level, target_position } => {
            NetworkCommand::CastGroundSkill { skill_id, skill_level, target_position }
        }
        SimThreadCommand::CastChannelingSkill { skill_id, skill_level, target_id } => {
            NetworkCommand::CastChannelingSkill { skill_id, skill_level, target_id }
        }
        SimThreadCommand::StopChannelingSkill(skill_id) => NetworkCommand::StopChannelingSkill(skill_id),
        SimThreadCommand::LevelUpSkill(skill_id) => NetworkCommand::LevelUpSkill(skill_id),
        SimThreadCommand::RequestStatUp(stat_type) => NetworkCommand::RequestStatUp(stat_type),

        // ── Hotbar ─────────────────────────────────
        SimThreadCommand::SetHotkeyData { tab, slot, hotkey_data } => {
            NetworkCommand::SetHotkeyData { tab, slot, hotkey_data }
        }
        SimThreadCommand::SetHotkeyRowShift { tab, rotate } => {
            NetworkCommand::SetHotkeyRowShift { tab, rotate }
        }

        // ── Social ─────────────────────────────────
        SimThreadCommand::AddFriend(name) => NetworkCommand::AddFriend(name),
        SimThreadCommand::RemoveFriend { account_id, character_id } => {
            NetworkCommand::RemoveFriend { account_id, character_id }
        }
        SimThreadCommand::AcceptFriendRequest { account_id, character_id } => {
            NetworkCommand::AcceptFriendRequest { account_id, character_id }
        }
        SimThreadCommand::RejectFriendRequest { account_id, character_id } => {
            NetworkCommand::RejectFriendRequest { account_id, character_id }
        }

        // ── Query ───────────────────────────────────
        SimThreadCommand::EntityDetails(entity_id) => NetworkCommand::EntityDetails(entity_id),

        // ── Debug ──────────────────────────────────
        SimThreadCommand::WarpToMap { map_name, position } => {
            NetworkCommand::WarpToMap { map_name, position }
        }
        #[cfg(feature = "debug")]
        SimThreadCommand::SendRawToMapServer(bytes) => NetworkCommand::SendRawToMapServer(bytes),

        // System commands should never reach here.
        SimThreadCommand::SetCollisionData(_)
        | SimThreadCommand::Tick(_)
        | SimThreadCommand::MapReady
        | SimThreadCommand::PlayerMoveRequest { .. }
        | SimThreadCommand::PlayerInteractRequest { .. }
        | SimThreadCommand::PickUpItemRequest { .. }
        | SimThreadCommand::Shutdown => {
            unreachable!("system commands must not be dispatched to network")
        }
    };
    net.send(command);
}

/// Dispatch a NetworkCommand to the networking system.
/// This is the translation layer between the sim crate's command enum
/// and the networking crate's method-based API.
pub(crate) fn dispatch_network_command<Callback: PacketCallback + Send>(
    net: &mut NetworkingSystem<Callback>,
    command: NetworkCommand,
) {
    match command {
        // -- Movement --
        NetworkCommand::PlayerMove(position) => {
            let _ = net.player_move(position);
        }
        NetworkCommand::PickUpItem(entity_id) => {
            let _ = net.pick_up_item(entity_id);
        }

        // -- Combat --
        NetworkCommand::PlayerAttack(entity_id) => {
            let _ = net.player_attack(entity_id);
        }
        NetworkCommand::PlayerContinuousAttack(entity_id) => {
            let _ = net.player_continuous_attack(entity_id);
        }

        // -- Items --
        NetworkCommand::RequestItemEquip {
            item_index,
            equip_position,
        } => {
            let _ = net.request_item_equip(item_index, equip_position);
        }
        NetworkCommand::RequestItemUnequip(index) => {
            let _ = net.request_item_unequip(index);
        }
        NetworkCommand::UseItem { index, account_id } => {
            let _ = net.use_item(index, account_id);
        }

        // -- Skills --
        NetworkCommand::CastSkill {
            skill_id,
            skill_level,
            target_id,
        } => {
            let _ = net.cast_skill(skill_id, skill_level, target_id);
        }
        NetworkCommand::CastGroundSkill {
            skill_id,
            skill_level,
            target_position,
        } => {
            let _ = net.cast_ground_skill(skill_id, skill_level, target_position);
        }
        NetworkCommand::CastChannelingSkill {
            skill_id,
            skill_level,
            target_id,
        } => {
            let _ = net.cast_channeling_skill(skill_id, skill_level, target_id);
        }
        NetworkCommand::StopChannelingSkill(skill_id) => {
            let _ = net.stop_channeling_skill(skill_id);
        }

        // -- Stats & Skills --
        NetworkCommand::RequestStatUp(stat_type) => {
            let _ = net.request_stat_up(stat_type);
        }
        NetworkCommand::LevelUpSkill(skill_id) => {
            let _ = net.level_up_skill(skill_id);
        }

        // -- NPC Dialog --
        NetworkCommand::StartDialog(entity_id) => {
            let _ = net.start_dialog(entity_id);
        }
        NetworkCommand::NextDialog(entity_id) => {
            let _ = net.next_dialog(entity_id);
        }
        NetworkCommand::CloseDialog(entity_id) => {
            let _ = net.close_dialog(entity_id);
        }
        NetworkCommand::ChooseDialogOption { npc_id, option } => {
            let _ = net.choose_dialog_option(npc_id, option);
        }

        // -- Shop --
        NetworkCommand::SelectBuyOrSell {
            shop_id,
            buy_or_sell,
        } => {
            let _ = net.select_buy_or_sell(shop_id, buy_or_sell);
        }
        NetworkCommand::PurchaseItems(items) => {
            let _ = net.purchase_items(items);
        }
        NetworkCommand::SellItems(items) => {
            let _ = net.sell_items(items);
        }
        NetworkCommand::CloseShop => {
            let _ = net.close_shop();
        }

        // -- Social --
        NetworkCommand::AddFriend(name) => {
            let _ = net.add_friend(name);
        }
        NetworkCommand::RemoveFriend {
            account_id,
            character_id,
        } => {
            let _ = net.remove_friend(account_id, character_id);
        }
        NetworkCommand::AcceptFriendRequest {
            account_id,
            character_id,
        } => {
            let _ = net.accept_friend_request(account_id, character_id);
        }
        NetworkCommand::RejectFriendRequest {
            account_id,
            character_id,
        } => {
            let _ = net.reject_friend_request(account_id, character_id);
        }

        // -- Character management --
        NetworkCommand::RequestCharacterList => {
            let _ = net.request_character_list();
        }
        NetworkCommand::SelectCharacter(slot) => {
            let _ = net.select_character(slot);
        }
        NetworkCommand::CreateCharacter { slot, name } => {
            let _ = net.create_character(slot, name);
        }
        NetworkCommand::DeleteCharacter(character_id) => {
            let _ = net.delete_character(character_id);
        }
        NetworkCommand::SwitchCharacterSlot {
            origin_slot,
            destination_slot,
        } => {
            let _ = net.switch_character_slot(origin_slot, destination_slot);
        }

        // -- Connection --
        NetworkCommand::ConnectToLoginServer {
            address,
            port,
            username,
            password,
            version,
        } => {
            net.connect_to_login_server(version, address, port, &username, &password);
        }
        NetworkCommand::DisconnectFromLoginServer => {
            net.disconnect_from_login_server();
        }
        NetworkCommand::DisconnectFromCharacterServer => {
            net.disconnect_from_character_server();
        }
        NetworkCommand::DisconnectFromMapServer => {
            net.disconnect_from_map_server();
        }
        NetworkCommand::ConnectToCharacterServer {
            packet_version,
            login_data,
            server,
        } => {
            net.connect_to_character_server(packet_version, &login_data, server);
        }
        NetworkCommand::ConnectToMapServer {
            packet_version,
            login_server_login_data,
            character_server_login_data,
        } => {
            net.connect_to_map_server(packet_version, &login_server_login_data, character_server_login_data);
        }

        // -- Chat --
        NetworkCommand::SendChatMessage { player_name, text } => {
            let _ = net.send_chat_message(&player_name, &text);
        }

        // -- Hotbar --
        NetworkCommand::SetHotkeyData {
            tab,
            slot,
            hotkey_data,
        } => {
            let _ = net.set_hotkey_data(tab, slot, hotkey_data);
        }
        NetworkCommand::SetHotkeyRowShift { tab, rotate } => {
            let _ = net.set_hotkey_row_shift(tab, rotate);
        }

        // -- System --
        NetworkCommand::MapLoaded => {
            let _ = net.map_loaded();
        }
        NetworkCommand::RequestClientTick => {
            let _ = net.request_client_tick();
        }
        NetworkCommand::EntityDetails(entity_id) => {
            let _ = net.entity_details(entity_id);
        }
        NetworkCommand::Respawn => {
            let _ = net.respawn();
        }
        NetworkCommand::LogOut => {
            let _ = net.log_out();
        }
        NetworkCommand::WarpToMap { map_name, position } => {
            let _ = net.warp_to_map(map_name, position);
        }

        // -- Debug --
        #[cfg(feature = "debug")]
        NetworkCommand::SendRawToMapServer(bytes) => {
            let _ = net.send_raw_to_map_server(bytes);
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
