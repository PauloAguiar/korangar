use crate::connection_snapshot::ConnectionSnapshot;
use crate::map_snapshot::MapSnapshot;

/// Top-level simulation snapshot. The interface layer reads one of these each
/// frame via `ArcSwap`.
///
/// The enum variant tells the interface which phase the game is in:
/// - `Connection`: Login / server selection / character selection. Simple state,
///   no entity interpolation needed.
/// - `Map`: Playing on a map. Complex state with entities that need
///   interpolation between simulation ticks for smooth rendering.
pub enum SimulationSnapshot {
    /// Login / server selection / character selection phase.
    Connection(ConnectionSnapshot),

    /// Playing on a map. Entities need interpolation between ticks.
    Map(MapSnapshot),
}
