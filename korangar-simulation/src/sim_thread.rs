use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use korangar_networking::{NetworkEvent, NetworkEventBuffer, NetworkingSystem};
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::{ClientTick, EntityId};

use crate::collision::MapCollisionData;
use crate::entity_state::SimEntityState;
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
    /// Update the collision data (when changing maps).
    SetCollisionData(Arc<MapCollisionData>),

    /// Add or update the player entity on the sim thread.
    /// Sent when the player spawns on a map (after CharacterSelected + map
    /// load). The player is always at index 0 in the entity list.
    SetPlayerEntity(SimEntityState),

    /// Update the client tick.
    Tick(ClientTick),

    /// Clear all entity state (e.g. on map change). Prevents stale positions
    /// from being applied to entities on the new map. Also marks the sim
    /// thread as not ready until a `MapReady` command is received.
    ClearEntities,

    /// Signal that the map has loaded and all entity/collision data is current.
    /// The sim thread processes this after SetCollisionData and
    /// SetPlayerEntity, guaranteeing it has fresh data before producing
    /// output.
    MapReady,

    /// Request to pick up a ground item. The sim thread checks distance,
    /// pathfinds if needed, and either sends PickUpItem directly or
    /// PlayerMove + buffered pickup.
    PickUpItemRequest { entity_id: EntityId },

    /// Execute a network operation through the sim thread's NetworkingSystem.
    Network(NetworkCommand),

    /// Buffer an action to execute when the player stops moving.
    SetBufferedAction(BufferedAction),

    /// Clear the buffered action (e.g. target died, item picked up).
    ClearBufferedAction,

    /// Update the auto-attack setting.
    SetAutoAttack(bool),

    /// Shut down the simulation thread.
    Shutdown,
}

// SimEntityState is defined in entity_state.rs and used directly as shared output.

/// Handle to the simulation thread. Owned by the main thread.
pub struct SimThreadHandle {
    command_sender: mpsc::Sender<SimThreadCommand>,
    shared_game_state: crate::shared_state::SharedGameStateHandle,
    shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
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

        let thread_shutdown = shutdown.clone();
        let thread_game = shared_game_state.clone();
        let thread_lobby = shared_lobby_state.clone();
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
                );
            })
            .expect("failed to spawn simulation thread");

        Self {
            command_sender,
            shared_game_state,
            shared_lobby_state,
            join_handle: Some(join_handle),
            shutdown,
        }
    }

    /// Send a command to the simulation thread.
    pub fn send(&self, command: SimThreadCommand) {
        let _ = self.command_sender.send(command);
    }

    /// Lock shared game state for reading. Takes a write lock to allow
    /// draining one-shot fields (sim_events, etc.).
    /// The caller reads what it needs and the lock is released on drop.
    pub fn lock_game_state(&self) -> std::sync::RwLockWriteGuard<'_, crate::shared_state::SharedGameState> {
        self.shared_game_state.write().unwrap()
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
) {
    let mut orchestrator = SimOrchestrator::new(shared_game_state, shared_lobby_state);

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
            username,
            password,
            version,
        } => {
            net.connect_to_login_server(version, address, &username, &password);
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
