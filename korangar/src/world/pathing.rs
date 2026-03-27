//! Re-exports pathfinding from korangar-simulation.
//!
//! PathFinder and Traversable now live in the simulation crate so that
//! the simulation thread can compute paths without GPU dependencies.
pub use korangar_simulation::pathing::*;
