use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use cgmath::Point3;
use korangar_networking::{NetworkEvent, NetworkEventBuffer, NetworkingSystem};
use ragnarok_packets::handler::PacketCallback;
use ragnarok_packets::{ClientTick, Direction, EntityId, TilePosition};

use crate::collision::MapCollisionData;
use crate::entity_state::SimEntityState;
use crate::network_command::NetworkCommand;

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
    /// Sent when the player spawns on a map (after CharacterSelected + map load).
    /// The player is always at index 0 in the entity list.
    SetPlayerEntity(SimEntityState),

    /// Update the client tick.
    Tick(ClientTick),

    /// Clear all entity state (e.g. on map change). Prevents stale positions
    /// from being applied to entities on the new map. Also marks the sim
    /// thread as not ready until a `MapReady` command is received.
    ClearEntities,

    /// Signal that the map has loaded and all entity/collision data is current.
    /// The sim thread processes this after SetCollisionData and SetPlayerEntity,
    /// guaranteeing it has fresh data before producing output.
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

/// Results produced by the simulation thread, read by the main thread.
#[derive(Debug)]
pub struct SimThreadOutput {
    /// Updated entity states after simulation tick.
    pub entity_states: Vec<SimEntityOutput>,
    /// Client tick at which this output was produced.
    pub tick: u32,
    /// True when the sim thread has processed a MapReady command and has
    /// valid collision data + entity state. False after ClearEntities
    /// until the next MapReady.
    pub ready: bool,
    /// Network events drained from the networking system this tick.
    /// The main thread processes these instead of calling get_events() directly.
    pub network_events: Vec<NetworkEvent>,
    /// Whether the map server connection is active. Used by the main thread
    /// to decide whether a character server disconnect should return to login.
    pub is_map_server_connected: bool,
    /// The entity currently targeted by a buffered action (attack/pickup).
    /// Used by the main thread for rendering the target indicator.
    pub buffered_target: Option<EntityId>,
    /// Notifications for the main thread (entity created, effects, etc.).
    /// Accumulated like network_events -- taken with mem::take on read.
    pub notifications: Vec<crate::notification::SimulationNotification>,
}

/// Per-entity output from the simulation thread.
#[derive(Debug, Clone)]
pub struct SimEntityOutput {
    pub entity_id: EntityId,
    pub position: Point3<f32>,
    pub tile_position: TilePosition,
    pub direction: Direction,
    /// True if the entity has no active movement.
    pub idle: bool,
}

impl Default for SimThreadOutput {
    fn default() -> Self {
        Self {
            entity_states: Vec::new(),
            tick: 0,
            ready: false,
            network_events: Vec::new(),
            is_map_server_connected: false,
            buffered_target: None,
            notifications: Vec::new(),
        }
    }
}

/// Handle to the simulation thread. Owned by the main thread.
pub struct SimThreadHandle {
    /// Send commands to the sim thread.
    command_sender: mpsc::Sender<SimThreadCommand>,
    /// Read the latest sim output (behind Mutex for cross-thread sharing).
    output: Arc<Mutex<SimThreadOutput>>,
    /// Thread join handle.
    join_handle: Option<thread::JoinHandle<()>>,
    /// Signal to stop the thread.
    shutdown: Arc<AtomicBool>,
}

impl SimThreadHandle {
    /// Spawn the simulation thread, taking ownership of the networking system.
    ///
    /// `tick_rate` is the target simulation frequency (e.g. 60 Hz).
    pub fn spawn<Callback>(
        tick_rate: u32,
        networking_system: NetworkingSystem<Callback>,
        network_event_buffer: NetworkEventBuffer,
    ) -> Self
    where
        Callback: PacketCallback + Send + 'static,
    {
        let (command_sender, command_receiver) = mpsc::channel();
        let output = Arc::new(Mutex::new(SimThreadOutput::default()));
        let shutdown = Arc::new(AtomicBool::new(false));

        let thread_output = output.clone();
        let thread_shutdown = shutdown.clone();
        let tick_duration = Duration::from_micros(1_000_000 / tick_rate as u64);

        let join_handle = thread::Builder::new()
            .name("simulation".into())
            .spawn(move || {
                sim_thread_main(
                    command_receiver,
                    thread_output,
                    thread_shutdown,
                    tick_duration,
                    networking_system,
                    network_event_buffer,
                );
            })
            .expect("failed to spawn simulation thread");

        Self {
            command_sender,
            output,
            join_handle: Some(join_handle),
            shutdown,
        }
    }

    /// Send a command to the simulation thread.
    pub fn send(&self, command: SimThreadCommand) {
        let _ = self.command_sender.send(command);
    }

    /// Read the latest simulation output.
    /// Network events are taken (moved out), entity states are cloned.
    pub fn read_output(&self) -> SimThreadOutput {
        let mut locked = self.output.lock().unwrap();
        SimThreadOutput {
            entity_states: locked.entity_states.clone(),
            tick: locked.tick,
            ready: locked.ready,
            // Take network events and notifications so they're only processed once.
            network_events: std::mem::take(&mut locked.network_events),
            is_map_server_connected: locked.is_map_server_connected,
            buffered_target: locked.buffered_target,
            notifications: std::mem::take(&mut locked.notifications),
        }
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
    output: Arc<Mutex<SimThreadOutput>>,
    shutdown: Arc<AtomicBool>,
    tick_duration: Duration,
    mut networking_system: NetworkingSystem<Callback>,
    mut network_event_buffer: NetworkEventBuffer,
) where
    Callback: PacketCallback + Send,
{
    let mut state = crate::simulation_state::SimulationState::new();

    loop {
        let tick_start = Instant::now();

        if shutdown.load(Ordering::Relaxed) {
            break;
        }

        // Drain network events from the networking system.
        networking_system.get_events(&mut network_event_buffer);
        let network_events: Vec<NetworkEvent> = network_event_buffer.drain().collect();

        // Drain commands. Network commands go directly to the networking system;
        // everything else goes to SimulationState.
        let mut sim_commands = Vec::new();
        while let Ok(command) = commands.try_recv() {
            match command {
                SimThreadCommand::Network(net_cmd) => {
                    execute_network_command(&mut networking_system, net_cmd);
                }
                SimThreadCommand::Shutdown => return,
                other => sim_commands.push(other),
            }
        }

        // Run one simulation tick.
        let result = state.tick(sim_commands, network_events);

        // Execute outgoing network commands (e.g. buffered action fires).
        for cmd in result.outgoing_commands {
            execute_network_command(&mut networking_system, cmd);
        }

        // Publish to shared output.
        {
            let mut out = output.lock().unwrap();
            if result.ready || !result.entity_states.is_empty() {
                out.entity_states = result.entity_states;
            } else {
                out.entity_states = Vec::new();
            }
            out.tick = state.current_tick.0;
            out.ready = result.ready;
            out.network_events.extend(result.forwarded_events);
            out.is_map_server_connected = networking_system.is_map_server_connected();
            out.buffered_target = result.buffered_target;
            out.notifications.extend(result.notifications);
        }

        // Sleep for remaining tick time.
        let elapsed = tick_start.elapsed();
        if elapsed < tick_duration {
            thread::sleep(tick_duration - elapsed);
        }
    }
}

/// Execute a network command on the networking system.
fn execute_network_command<Callback>(
    net: &mut NetworkingSystem<Callback>,
    command: NetworkCommand,
) where
    Callback: PacketCallback + Send,
{
    match command {
        NetworkCommand::PlayerMove(position) => { let _ = net.player_move(position); }
        NetworkCommand::PlayerAttack(entity_id) => { let _ = net.player_attack(entity_id); }
        NetworkCommand::PlayerContinuousAttack(entity_id) => { let _ = net.player_continuous_attack(entity_id); }
        NetworkCommand::PickUpItem(entity_id) => { let _ = net.pick_up_item(entity_id); }
        NetworkCommand::CastSkill { skill_id, skill_level, target_id } => {
            let _ = net.cast_skill(skill_id, skill_level, target_id);
        }
        NetworkCommand::CastGroundSkill { skill_id, skill_level, target_position } => {
            let _ = net.cast_ground_skill(skill_id, skill_level, target_position);
        }
        NetworkCommand::CastChannelingSkill { skill_id, skill_level, target_id } => {
            let _ = net.cast_channeling_skill(skill_id, skill_level, target_id);
        }
        NetworkCommand::StopChannelingSkill(skill_id) => { let _ = net.stop_channeling_skill(skill_id); }
        NetworkCommand::RequestItemEquip { item_index, equip_position } => {
            let _ = net.request_item_equip(item_index, equip_position);
        }
        NetworkCommand::RequestItemUnequip(item_index) => { let _ = net.request_item_unequip(item_index); }
        NetworkCommand::RequestStatUp(stat_type) => { let _ = net.request_stat_up(stat_type); }
        NetworkCommand::LevelUpSkill(skill_id) => { let _ = net.level_up_skill(skill_id); }
        NetworkCommand::StartDialog(npc_id) => { let _ = net.start_dialog(npc_id); }
        NetworkCommand::NextDialog(npc_id) => { let _ = net.next_dialog(npc_id); }
        NetworkCommand::CloseDialog(npc_id) => { let _ = net.close_dialog(npc_id); }
        NetworkCommand::ChooseDialogOption { npc_id, option } => {
            let _ = net.choose_dialog_option(npc_id, option);
        }
        NetworkCommand::SelectBuyOrSell { shop_id, buy_or_sell } => {
            let _ = net.select_buy_or_sell(shop_id, buy_or_sell);
        }
        NetworkCommand::PurchaseItems(items) => { let _ = net.purchase_items(items); }
        NetworkCommand::SellItems(items) => { let _ = net.sell_items(items); }
        NetworkCommand::CloseShop => { let _ = net.close_shop(); }
        NetworkCommand::AddFriend(name) => { let _ = net.add_friend(name); }
        NetworkCommand::RemoveFriend { account_id, character_id } => {
            let _ = net.remove_friend(account_id, character_id);
        }
        NetworkCommand::AcceptFriendRequest { account_id, character_id } => {
            let _ = net.accept_friend_request(account_id, character_id);
        }
        NetworkCommand::RejectFriendRequest { account_id, character_id } => {
            let _ = net.reject_friend_request(account_id, character_id);
        }
        NetworkCommand::RequestCharacterList => { let _ = net.request_character_list(); }
        NetworkCommand::SelectCharacter(slot) => { let _ = net.select_character(slot); }
        NetworkCommand::CreateCharacter { slot, name } => {
            let _ = net.create_character(slot, name);
        }
        NetworkCommand::DeleteCharacter(character_id) => { let _ = net.delete_character(character_id); }
        NetworkCommand::SwitchCharacterSlot { origin_slot, destination_slot } => {
            let _ = net.switch_character_slot(origin_slot, destination_slot);
        }
        NetworkCommand::ConnectToLoginServer { address, username, password, version } => {
            net.connect_to_login_server(version, address, username, password);
        }
        NetworkCommand::DisconnectFromLoginServer => { net.disconnect_from_login_server(); }
        NetworkCommand::DisconnectFromCharacterServer => { net.disconnect_from_character_server(); }
        NetworkCommand::DisconnectFromMapServer => { net.disconnect_from_map_server(); }
        NetworkCommand::MapLoaded => { let _ = net.map_loaded(); }
        NetworkCommand::RequestClientTick => { let _ = net.request_client_tick(); }
        NetworkCommand::EntityDetails(entity_id) => { let _ = net.entity_details(entity_id); }
        NetworkCommand::Respawn => { let _ = net.respawn(); }
        NetworkCommand::LogOut => { let _ = net.log_out(); }
        NetworkCommand::WarpToMap { map_name, position } => {
            let _ = net.warp_to_map(map_name, position);
        }
        NetworkCommand::ConnectToCharacterServer { packet_version, login_data, server } => {
            net.connect_to_character_server(packet_version, &login_data, server);
        }
        NetworkCommand::ConnectToMapServer { packet_version, login_server_login_data, character_server_login_data } => {
            net.connect_to_map_server(packet_version, &login_server_login_data, character_server_login_data);
        }
        NetworkCommand::SendChatMessage { player_name, text } => {
            let _ = net.send_chat_message(&player_name, &text);
        }
        NetworkCommand::SetHotkeyData { tab, slot, hotkey_data } => {
            let _ = net.set_hotkey_data(tab, slot, hotkey_data);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ragnarok_packets::handler::NoPacketCallback;

    #[test]
    fn sim_thread_starts_and_shuts_down() {
        let (networking_system, network_event_buffer) = NetworkingSystem::spawn();
        let mut handle = SimThreadHandle::spawn(60, networking_system, network_event_buffer);
        assert!(handle.join_handle.is_some());
        handle.shutdown();
        assert!(handle.join_handle.is_none());
    }

    #[test]
    fn sim_thread_processes_entities() {
        let (networking_system, network_event_buffer) = NetworkingSystem::spawn();
        let handle = SimThreadHandle::spawn(60, networking_system, network_event_buffer);

        // Set up collision data with a simple grid.
        let width = 10usize;
        let height = 10usize;
        let walkable = vec![true; width * height];
        let heights = vec![[0.0f32; 4]; width * height];
        let collision = Arc::new(MapCollisionData {
            width,
            height,
            walkable,
            heights,
        });

        handle.send(SimThreadCommand::SetCollisionData(collision));

        let entity = SimEntityState {
            entity_id: EntityId(42),
            position: Point3::new(0.0, 0.0, 0.0),
            tile_position: TilePosition { x: 0, y: 0 },
            direction: Direction::South,
            movement: None,
            idle: true,
            movement_speed: 150,
        };
        handle.send(SimThreadCommand::SetPlayerEntity(entity));
        handle.send(SimThreadCommand::MapReady);
        handle.send(SimThreadCommand::Tick(ClientTick(1000)));

        // Give the thread time to process.
        thread::sleep(Duration::from_millis(200));

        let output = handle.read_output();
        assert!(output.ready);
        assert_eq!(output.entity_states.len(), 1);
        assert_eq!(output.entity_states[0].entity_id, EntityId(42));
    }
}
