use cgmath::{Point3, Vector2};
use ragnarok_packets::{ClientTick, Direction, EntityId, JobId, Sex, TilePosition};

use crate::pathing::{PathFinder, Traversable};

/// Entity type derived from job ID. Determines interaction behavior.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum EntityType {
    Hidden,
    Monster,
    Npc,
    Player,
    Warp,
}

impl From<JobId> for EntityType {
    fn from(job_id: JobId) -> Self {
        match job_id.0 {
            45 => EntityType::Warp,
            111 => EntityType::Hidden,
            0..=44 | 4000..=5999 => EntityType::Player,
            46..=999 | 10000..=19999 => EntityType::Npc,
            1000..=3999 | 20000..=29999 => EntityType::Monster,
            _ => EntityType::Npc,
        }
    }
}

/// Diagonal movement takes sqrt(2) times longer than orthogonal movement.
const DIAGONAL_MULTIPLIER: f32 = std::f32::consts::SQRT_2;

/// Lightweight entity state for the simulation thread.
///
/// Contains all gameplay-relevant data for an entity. No GPU resources.
/// The simulation thread advances these states each tick. The main thread
/// reads them from SharedGameState to render, lazily loading GPU resources
/// on first encounter.
/// Pre-computed interpolation data for the current movement step.
/// The render thread uses this to interpolate position every frame
/// without needing the full path or collision data.
#[derive(Debug, Clone)]
pub struct MovementInterpolation {
    pub from_position: Point3<f32>,
    pub to_position: Point3<f32>,
    pub from_tick: u32,
    pub to_tick: u32,
}

#[derive(Debug, Clone)]
pub struct SimEntityState {
    pub entity_id: EntityId,
    pub position: Point3<f32>,
    pub tile_position: TilePosition,
    pub direction: Direction,
    /// Active movement steps with arrival timestamps.
    pub movement: Option<SimMovement>,
    /// True if the entity has no active movement.
    pub idle: bool,
    /// Pre-computed interpolation for render-side per-frame smoothing.
    pub movement_interpolation: Option<MovementInterpolation>,
    /// Movement speed. Needed for path step timing.
    pub movement_speed: usize,
    /// Appearance data (needed for model/texture loading).
    pub job_id: JobId,
    pub head: u16,
    pub sex: Sex,
    /// Entity name (set by UpdateEntityDetails).
    pub details: Option<String>,
    /// Health state.
    pub health_points: i64,
    pub maximum_health_points: i64,
}

/// How an entity is disappearing.
#[derive(Debug, Clone)]
pub enum DisappearanceState {
    /// Entity died -- play death animation, then remove.
    Died,
    /// Entity vanished (out of sight, teleported, etc.) -- fade out.
    Vanished,
}

/// Active movement on the simulation thread.
/// Mirrors the step-based Movement struct from the korangar crate.
/// Invariant: steps is always non-empty (at least 2 entries).
#[derive(Debug, Clone)]
pub struct SimMovement {
    steps: Vec<SimStep>,
}

impl SimMovement {
    /// Create a new movement. Panics in debug if steps has fewer than 2
    /// entries.
    pub fn new(steps: Vec<SimStep>) -> Self {
        debug_assert!(steps.len() >= 2, "SimMovement requires at least 2 steps");
        Self { steps }
    }

    /// Access the movement steps.
    pub fn steps(&self) -> &[SimStep] {
        &self.steps
    }
}

/// A single step in a movement path.
#[derive(Debug, Clone, Copy)]
pub struct SimStep {
    pub arrival_position: TilePosition,
    pub arrival_timestamp: u32,
}

impl SimEntityState {
    /// Advance this entity's simulation by one tick.
    ///
    /// The `get_world_position` closure converts tile positions to 3D world
    /// coordinates using MapCollisionData (no GPU dependency).
    ///
    /// Advance movement state by one tick. Detects completion, updates
    /// tile position/direction, and computes MovementInterpolation for
    /// the render thread. No world position interpolation — the render
    /// thread does that per-frame using MovementInterpolation.
    /// Returns true if the entity just stopped moving.
    pub fn update(&mut self, get_world_position: &impl Fn(TilePosition) -> Point3<f32>, client_tick: ClientTick) -> bool {
        let mut just_stopped = false;

        if let Some(movement) = self.movement.take() {
            let last_step = movement.steps().last().unwrap();

            if client_tick.0 > last_step.arrival_timestamp {
                // Movement complete — snap to final position.
                self.position = get_world_position(last_step.arrival_position);
                self.tile_position = last_step.arrival_position;
                self.idle = true;
                self.movement_interpolation = None;
                just_stopped = true;
            } else {
                // Find current step pair.
                let mut last_step_index = 0;
                while movement.steps()[last_step_index + 1].arrival_timestamp < client_tick.0 {
                    last_step_index += 1;
                }

                let from_step = &movement.steps()[last_step_index];
                let to_step = &movement.steps()[last_step_index + 1];

                self.tile_position = to_step.arrival_position;

                // Direction from current step pair.
                let from_pos = Vector2::new(from_step.arrival_position.x as isize, from_step.arrival_position.y as isize);
                let to_pos = Vector2::new(to_step.arrival_position.x as isize, to_step.arrival_position.y as isize);
                let diff = from_pos - to_pos;
                let array: &[isize; 2] = diff.as_ref();
                if let Ok(dir) = (*array).try_into() {
                    self.direction = dir;
                }

                // Pre-compute interpolation endpoints for the render thread.
                let from_world = get_world_position(from_step.arrival_position);
                let to_world = get_world_position(to_step.arrival_position);
                self.movement_interpolation = Some(MovementInterpolation {
                    from_position: from_world,
                    to_position: to_world,
                    from_tick: from_step.arrival_timestamp,
                    to_tick: to_step.arrival_timestamp,
                });

                self.movement = Some(movement);
            }
        }

        just_stopped
    }

    /// Compute a path and set movement. Called by the sim thread when it
    /// receives EntityMove/PlayerMove events from the server.
    pub fn move_from_to(
        &mut self,
        map: &impl Traversable,
        path_finder: &mut PathFinder,
        start: TilePosition,
        goal: TilePosition,
        starting_timestamp: ClientTick,
    ) {
        if let Some(path) = path_finder.find_walkable_path(map, start, goal) {
            if path.len() <= 1 {
                return;
            }

            let mut last_timestamp = starting_timestamp.0;
            let mut last_position: Option<TilePosition> = None;

            let steps: Vec<SimStep> = path
                .iter()
                .map(|&step| {
                    if let Some(position) = last_position {
                        let speed = match position.x == step.x || position.y == step.y {
                            true => self.movement_speed as u32,
                            false => (self.movement_speed as f32 * DIAGONAL_MULTIPLIER) as u32,
                        };

                        let arrival_timestamp = last_timestamp + speed;
                        last_timestamp = arrival_timestamp;
                        last_position = Some(step);

                        SimStep {
                            arrival_position: step,
                            arrival_timestamp,
                        }
                    } else {
                        last_position = Some(start);

                        SimStep {
                            arrival_position: start,
                            arrival_timestamp: last_timestamp,
                        }
                    }
                })
                .collect();

            if steps.len() > 1 {
                self.movement = Some(SimMovement::new(steps));
                self.idle = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_get_pos(tile: TilePosition) -> Point3<f32> {
        Point3::new(tile.x as f32 * 5.0 + 2.5, 0.0, tile.y as f32 * 5.0 + 2.5)
    }

    #[test]
    fn stationary_entity_stays_put() {
        let mut entity = SimEntityState {
            entity_id: EntityId(1),
            position: Point3::new(10.0, 0.0, 20.0),
            tile_position: TilePosition { x: 2, y: 4 },
            direction: Direction::South,
            movement: None,
            idle: true,
            movement_interpolation: None,
            movement_speed: 150,
            job_id: JobId(0),
            head: 0,
            sex: Sex::Male,
            details: None,
            health_points: 0,
            maximum_health_points: 0,
        };

        entity.update(&mock_get_pos, ClientTick(1000));
        assert_eq!(entity.position, Point3::new(10.0, 0.0, 20.0));
    }

    #[test]
    fn entity_interpolates_during_movement() {
        let mut entity = SimEntityState {
            entity_id: EntityId(1),
            position: Point3::new(2.5, 0.0, 2.5),
            tile_position: TilePosition { x: 0, y: 0 },
            movement: Some(SimMovement::new(vec![
                SimStep {
                    arrival_position: TilePosition { x: 0, y: 0 },
                    arrival_timestamp: 100,
                },
                SimStep {
                    arrival_position: TilePosition { x: 1, y: 0 },
                    arrival_timestamp: 300,
                },
            ])),
            idle: false,
            movement_interpolation: None,
            movement_speed: 150,
            direction: Direction::South,
            job_id: JobId(0),
            head: 0,
            sex: Sex::Male,
            details: None,
            health_points: 0,
            maximum_health_points: 0,
        };

        // Halfway through step (tick 200 = halfway between 100 and 300)
        entity.update(&mock_get_pos, ClientTick(200));
        assert!(entity.movement.is_some());
        assert_eq!(entity.tile_position, TilePosition { x: 1, y: 0 });
        // MovementInterpolation should have the step endpoints for render.
        let interp = entity.movement_interpolation.as_ref().unwrap();
        assert!((interp.from_position.x - 2.5).abs() < 0.01); // tile (0,0) world pos
        assert!((interp.to_position.x - 7.5).abs() < 0.01); // tile (1,0) world pos
        assert_eq!(interp.from_tick, 100);
        assert_eq!(interp.to_tick, 300);
    }

    #[test]
    fn entity_reaches_destination() {
        let mut entity = SimEntityState {
            entity_id: EntityId(1),
            position: Point3::new(2.5, 0.0, 2.5),
            tile_position: TilePosition { x: 0, y: 0 },
            movement: Some(SimMovement::new(vec![
                SimStep {
                    arrival_position: TilePosition { x: 0, y: 0 },
                    arrival_timestamp: 100,
                },
                SimStep {
                    arrival_position: TilePosition { x: 1, y: 0 },
                    arrival_timestamp: 300,
                },
            ])),
            idle: false,
            movement_interpolation: None,
            movement_speed: 150,
            direction: Direction::South,
            job_id: JobId(0),
            head: 0,
            sex: Sex::Male,
            details: None,
            health_points: 0,
            maximum_health_points: 0,
        };

        // Past end of movement
        entity.update(&mock_get_pos, ClientTick(400));
        assert!(entity.movement.is_none());
        assert!(entity.idle);
        assert_eq!(entity.tile_position, TilePosition { x: 1, y: 0 });
        // Should be at tile (1,0) world position
        assert!((entity.position.x - 7.5).abs() < 0.01);
    }

    #[test]
    fn entity_advances_through_multi_step_path() {
        let mut entity = SimEntityState {
            entity_id: EntityId(1),
            position: Point3::new(2.5, 0.0, 2.5),
            tile_position: TilePosition { x: 0, y: 0 },
            movement: Some(SimMovement::new(vec![
                SimStep {
                    arrival_position: TilePosition { x: 0, y: 0 },
                    arrival_timestamp: 100,
                },
                SimStep {
                    arrival_position: TilePosition { x: 1, y: 0 },
                    arrival_timestamp: 300,
                },
                SimStep {
                    arrival_position: TilePosition { x: 2, y: 0 },
                    arrival_timestamp: 500,
                },
            ])),
            idle: false,
            movement_interpolation: None,
            movement_speed: 150,
            direction: Direction::South,
            job_id: JobId(0),
            head: 0,
            sex: Sex::Male,
            details: None,
            health_points: 0,
            maximum_health_points: 0,
        };

        // Past first step, during second step
        entity.update(&mock_get_pos, ClientTick(400));
        assert!(entity.movement.is_some());
        assert_eq!(entity.tile_position, TilePosition { x: 2, y: 0 });
        // Interpolation should be for step 1→2 (tile 1→tile 2).
        let interp = entity.movement_interpolation.as_ref().unwrap();
        assert!((interp.from_position.x - 7.5).abs() < 0.01); // tile (1,0)
        assert!((interp.to_position.x - 12.5).abs() < 0.01); // tile (2,0)
        assert_eq!(interp.from_tick, 300);
        assert_eq!(interp.to_tick, 500);
    }
}
