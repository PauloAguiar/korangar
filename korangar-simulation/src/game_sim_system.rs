use korangar_networking::{MapConnectionSender, MapServerPacket, NetworkEvent};

use crate::shared_state::{SharedGameStateHandle, SimFrameOutputHandle};
use crate::sim_thread::GameCommand;
use crate::simulation_state::SimulationState;

/// Result of a single game simulation pump iteration.
pub struct GamePumpResult {
    /// Whether the sim thread should return to the lobby.
    pub return_to_lobby: bool,
}

/// Self-contained game simulation system handling in-game map play.
///
/// Owns the simulation state, shared game state, and frame output.
/// The orchestrator delegates to this in map mode.
pub struct GameSimSystem {
    pub(crate) state: SimulationState,
    shared_game_state: SharedGameStateHandle,
    frame_output: SimFrameOutputHandle,
}

impl GameSimSystem {
    pub fn new(
        state: SimulationState,
        shared_game_state: SharedGameStateHandle,
        frame_output: SimFrameOutputHandle,
    ) -> Self {
        Self {
            state,
            shared_game_state,
            frame_output,
        }
    }

    /// Process one iteration of game commands and network events.
    pub fn pump(
        &mut self,
        commands: Vec<GameCommand>,
        network_events: Vec<NetworkEvent>,
        map: &mut impl MapConnectionSender,
    ) -> GamePumpResult {
        // Route commands: sim commands go to SimulationState, the
        // rest are network-bound user actions dispatched to map server.
        let mut sim_commands = Vec::new();
        for cmd in commands {
            if cmd.is_sim_command() {
                sim_commands.push(cmd);
            } else {
                dispatch_map_command(map, cmd);
            }
        }

        let result = self.state.tick(sim_commands, network_events, map);

        let return_to_lobby = self.state.logged_out || result.return_to_lobby;
        // Write persistent state to shared game state (read-only from main).
        {
            let mut shared = self.shared_game_state.write().unwrap();
            shared.entity_states.replace(result.entity_states);
            shared.ground_items.replace(self.state.ground_items.values().cloned().collect());
            shared.ready = result.ready;
            shared.tick = self.state.current_tick.0;
            shared.buffered_target = result.buffered_target;
        }
        // Write one-shot fields to frame output (drained by main each frame).
        {
            let mut frame = self.frame_output.lock().unwrap();
            frame.sim_events.extend(result.sim_events);
            if return_to_lobby {
                frame.return_to_lobby = true;
            }
        }

        GamePumpResult { return_to_lobby }
    }
}

/// Dispatch a game command to the map server.
/// Called for commands that aren't handled by SimulationState.
fn dispatch_map_command(map: &mut impl MapConnectionSender, cmd: GameCommand) {
    let packet = match cmd {
        // Dialog
        GameCommand::NextDialog(npc_id) => MapServerPacket::NextDialog(npc_id),
        GameCommand::CloseDialog(npc_id) => MapServerPacket::CloseDialog(npc_id),
        GameCommand::ChooseDialogOption { npc_id, option } => MapServerPacket::ChooseDialogOption { npc_id, option },

        // Shop
        GameCommand::SelectBuyOrSell { shop_id, buy_or_sell } => MapServerPacket::SelectBuyOrSell { shop_id, buy_or_sell },
        GameCommand::PurchaseItems(items) => MapServerPacket::PurchaseItems(items),
        GameCommand::SellItems(items) => MapServerPacket::SellItems(items),
        GameCommand::CloseShop => MapServerPacket::CloseShop,

        // Inventory
        GameCommand::EquipItem { index, position } => MapServerPacket::EquipItem {
            item_index: index,
            equip_position: position,
        },
        GameCommand::UnequipItem(index) => MapServerPacket::UnequipItem(index),

        // Skills
        GameCommand::CastSkill {
            skill_id,
            skill_level,
            target_id,
        } => MapServerPacket::CastSkill {
            skill_id,
            skill_level,
            target_id,
        },
        GameCommand::CastGroundSkill {
            skill_id,
            skill_level,
            target_position,
        } => MapServerPacket::CastGroundSkill {
            skill_id,
            skill_level,
            target_position,
        },
        GameCommand::CastChannelingSkill {
            skill_id,
            skill_level,
            target_id,
        } => MapServerPacket::CastChannelingSkill {
            skill_id,
            skill_level,
            target_id,
        },
        GameCommand::StopChannelingSkill(skill_id) => MapServerPacket::StopChannelingSkill(skill_id),
        GameCommand::LevelUpSkill(skill_id) => MapServerPacket::LevelUpSkill(skill_id),
        GameCommand::RequestStatUp(stat_type) => MapServerPacket::StatUp(stat_type),

        // Hotbar
        GameCommand::SetHotkeyData { tab, slot, hotkey_data } => MapServerPacket::SetHotkeyData { tab, slot, hotkey_data },
        GameCommand::SetHotkeyRowShift { tab, rotate } => MapServerPacket::SetHotkeyRowShift { tab, rotate },

        // Social
        GameCommand::AddFriend(name) => MapServerPacket::AddFriend(name),
        GameCommand::RemoveFriend { account_id, character_id } => MapServerPacket::RemoveFriend { account_id, character_id },
        GameCommand::AcceptFriendRequest { account_id, character_id } => {
            MapServerPacket::AcceptFriendRequest { account_id, character_id }
        }
        GameCommand::RejectFriendRequest { account_id, character_id } => {
            MapServerPacket::RejectFriendRequest { account_id, character_id }
        }

        // Chat
        GameCommand::SendMessage { player_name, text } => MapServerPacket::SendChatMessage { player_name, text },

        // Query
        GameCommand::EntityDetails(entity_id) => MapServerPacket::EntityDetails(entity_id),

        // System
        GameCommand::LogOut => MapServerPacket::LogOut,
        GameCommand::Respawn => MapServerPacket::Respawn,

        // Debug
        GameCommand::WarpToMap { map_name, position } => MapServerPacket::WarpToMap { map_name, position },
        #[cfg(feature = "debug")]
        GameCommand::SendRawToMapServer(bytes) => MapServerPacket::RawBytes(bytes),

        // Sim commands should never reach here.
        _ => return,
    };
    map.send(packet);
}
