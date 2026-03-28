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
    /// Spawn the simulation thread, taking ownership of the networking system.
    pub fn spawn<Callback>(
        tick_rate: u32,
        networking_system: NetworkingSystem<Callback>,
        network_event_buffer: NetworkEventBuffer,
        shared_game_state: crate::shared_state::SharedGameStateHandle,
        shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
    ) -> Self
    where
        Callback: PacketCallback + Send + 'static,
    {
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

fn sim_thread_main<Callback>(
    commands: mpsc::Receiver<SimThreadCommand>,
    shutdown: Arc<AtomicBool>,
    tick_duration: Duration,
    mut networking_system: NetworkingSystem<Callback>,
    mut network_event_buffer: NetworkEventBuffer,
    shared_game_state: crate::shared_state::SharedGameStateHandle,
    shared_lobby_state: crate::shared_state::SharedLobbyStateHandle,
) where
    Callback: PacketCallback + Send,
{
    struct RealNetworkSender<'a, C: PacketCallback + Send> {
        networking_system: &'a mut NetworkingSystem<C>,
    }

    impl<C: PacketCallback + Send> crate::network_command::NetworkSender for RealNetworkSender<'_, C> {
        fn send(&mut self, command: crate::network_command::NetworkCommand) {
            execute_network_command(self.networking_system, command);
        }
    }

    let mut orchestrator = SimOrchestrator::new(shared_game_state, shared_lobby_state);

    loop {
        let tick_start = Instant::now();

        if shutdown.load(Ordering::Relaxed) {
            break;
        }

        // Drain network events from the networking system.
        networking_system.get_events(&mut network_event_buffer);
        let network_events: Vec<NetworkEvent> = network_event_buffer.drain().collect();

        // Drain all commands.
        let mut all_commands = Vec::new();
        while let Ok(command) = commands.try_recv() {
            if matches!(command, SimThreadCommand::Shutdown) {
                return;
            }
            all_commands.push(command);
        }

        let mut sender = RealNetworkSender { networking_system: &mut networking_system };
        orchestrator.pump(all_commands, network_events, &mut sender);

        // Update connection status in shared state.
        {
            let mut shared = orchestrator.shared_game_state().write().unwrap();
            shared.is_map_server_connected = networking_system.is_map_server_connected();
        }

        // Sleep for remaining tick time.
        let elapsed = tick_start.elapsed();
        if elapsed < tick_duration {
            thread::sleep(tick_duration - elapsed);
        }
    }
}

/// Execute a network command on the networking system.
fn execute_network_command<Callback>(net: &mut NetworkingSystem<Callback>, command: NetworkCommand)
where
    Callback: PacketCallback + Send,
{
    match command {
        NetworkCommand::PlayerMove(position) => {
            let _ = net.player_move(position);
        }
        NetworkCommand::PlayerAttack(entity_id) => {
            let _ = net.player_attack(entity_id);
        }
        NetworkCommand::PlayerContinuousAttack(entity_id) => {
            let _ = net.player_continuous_attack(entity_id);
        }
        NetworkCommand::PickUpItem(entity_id) => {
            let _ = net.pick_up_item(entity_id);
        }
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
        NetworkCommand::RequestItemEquip {
            item_index,
            equip_position,
        } => {
            let _ = net.request_item_equip(item_index, equip_position);
        }
        NetworkCommand::RequestItemUnequip(item_index) => {
            let _ = net.request_item_unequip(item_index);
        }
        NetworkCommand::RequestStatUp(stat_type) => {
            let _ = net.request_stat_up(stat_type);
        }
        NetworkCommand::LevelUpSkill(skill_id) => {
            let _ = net.level_up_skill(skill_id);
        }
        NetworkCommand::StartDialog(npc_id) => {
            let _ = net.start_dialog(npc_id);
        }
        NetworkCommand::NextDialog(npc_id) => {
            let _ = net.next_dialog(npc_id);
        }
        NetworkCommand::CloseDialog(npc_id) => {
            let _ = net.close_dialog(npc_id);
        }
        NetworkCommand::ChooseDialogOption { npc_id, option } => {
            let _ = net.choose_dialog_option(npc_id, option);
        }
        NetworkCommand::SelectBuyOrSell { shop_id, buy_or_sell } => {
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
        NetworkCommand::AddFriend(name) => {
            let _ = net.add_friend(name);
        }
        NetworkCommand::RemoveFriend { account_id, character_id } => {
            let _ = net.remove_friend(account_id, character_id);
        }
        NetworkCommand::AcceptFriendRequest { account_id, character_id } => {
            let _ = net.accept_friend_request(account_id, character_id);
        }
        NetworkCommand::RejectFriendRequest { account_id, character_id } => {
            let _ = net.reject_friend_request(account_id, character_id);
        }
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
        NetworkCommand::ConnectToLoginServer {
            address,
            username,
            password,
            version,
        } => {
            net.connect_to_login_server(version, address, username, password);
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
        NetworkCommand::SendChatMessage { player_name, text } => {
            let _ = net.send_chat_message(&player_name, &text);
        }
        NetworkCommand::SetHotkeyData { tab, slot, hotkey_data } => {
            let _ = net.set_hotkey_data(tab, slot, hotkey_data);
        }
        NetworkCommand::UseItem { index, account_id } => {
            let _ = net.use_item(index, account_id);
        }
        NetworkCommand::SetHotkeyRowShift { tab, rotate } => {
            let _ = net.set_hotkey_row_shift(tab, rotate);
        }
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
        let (networking_system, network_event_buffer) = NetworkingSystem::spawn();
        let mut handle = SimThreadHandle::spawn(
            60,
            networking_system,
            network_event_buffer,
            crate::new_shared_game_state(),
            crate::new_shared_lobby_state(),
        );
        assert!(handle.join_handle.is_some());
        handle.shutdown();
        assert!(handle.join_handle.is_none());
    }

    // Entity processing is covered by SimulationState unit tests.
    // The thread wrapper just calls state.tick() in Map mode.
}
