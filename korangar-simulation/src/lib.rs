pub mod collision;
pub mod entity_state;
pub mod game_timer;
mod lobby_handler;
mod map_handler;
pub mod network_command;
pub mod orchestrator;
pub mod pathing;
pub mod shared_state;
pub mod sim_thread;
pub mod simulation_state;
#[cfg(test)]
mod tests;
pub mod sim_event;

// Explicit re-exports: only types used by the korangar crate.
pub use collision::MapCollisionData;
pub use entity_state::{DisappearanceState, SimEntityState};
pub use game_timer::GameTimer;
pub use network_command::{NetworkCommand, NetworkSender};
pub use orchestrator::{LobbyState, SimMode, SimOrchestrator};
pub use shared_state::{MapTransitionData, PendingMapChange, SharedDialogState, SharedGameStateHandle, SharedLobbyStateHandle, SharedShopState, StatCosts, new_shared_game_state, new_shared_lobby_state};
pub use sim_thread::{BufferedAction, SimThreadCommand, SimThreadHandle};
pub use sim_event::SimEvent;
