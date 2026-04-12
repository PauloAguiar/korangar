pub mod collision;
pub mod entity_state;
pub mod game_sim_system;
pub mod game_timer;
#[cfg(feature = "debug")]
pub mod history;
mod lobby_handler;
pub mod lobby_system;
mod map_handler;
pub mod orchestrator;
pub mod pathing;
pub mod shared_state;
pub mod sim_event;
pub mod tracked;
pub mod sim_thread;
pub mod simulation_state;
#[cfg(test)]
mod tests;

// Explicit re-exports: only types used by the korangar crate.
pub use collision::MapCollisionData;
pub use entity_state::{DisappearanceState, EntityType, MovementInterpolation, SimEntityState, SimMovement, SimStep};
pub use game_timer::GameTimer;
// Re-export networking and packet data types so the UI crate imports
// from here instead of depending on korangar-networking or
// ragnarok-packets directly. The UI sees these as simulation types.
pub use korangar_networking::{
    CharacterServerLoginData, EntityData, HotkeyState, InventoryItem, InventoryItemDetails, ItemQuantity, LoginServerLoginData,
    MessageColor, NoMetadata, SellItem, ShopItem, SupportedPacketVersion,
};
pub use orchestrator::{LobbyState, SimMode, SimOrchestrator};
pub use ragnarok_packets::{
    AccountId, AttackRange, BuyOrSellOption, BuyShopItemsResult, CharacterId, CharacterInformation, CharacterInformationPathExt,
    CharacterServerInformation, CharacterServerInformationPathExt, ClientTick, Direction, DisappearanceReason, EntityId, EquipPosition,
    Friend, FriendPathExt, HotbarSlot, HotbarTab, HotkeyData, HotkeyType, InventoryIndex, ItemId, JobId, QuestColor, QuestEffectPacket,
    SellItemsResult, Sex, ShopId, SkillId, SkillInformation, SkillLevel, SkillType, SoldItemInformation, StatType, StatUpType,
    TilePosition, UnitId, WorldPosition,
};
pub use shared_state::{
    ConnectionInfo, ConnectionState, MapTransitionData, PendingMapChange, ServerConnectionInfo, SharedDialogState,
    SharedGameStateHandle, SharedGroundItem, SharedLobbyStateHandle, SharedShopState, SimFrameOutput, SimFrameOutputHandle,
    SimPerformanceMetrics, SkillTargetingRequest, StatCosts, new_shared_game_state, new_shared_lobby_state, new_sim_frame_output,
};
pub use sim_event::SimEvent;
pub use sim_thread::{BufferedAction, GameCommand, LobbyCommand, SimThreadHandle};
pub use tracked::Generational;
