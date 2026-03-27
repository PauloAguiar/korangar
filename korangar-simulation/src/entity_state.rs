use cgmath::{EuclideanSpace, Point3, Vector2, VectorSpace};
use ragnarok_packets::{ClientTick, Direction, EntityId, TilePosition};

/// Lightweight entity state for the simulation thread.
///
/// This mirrors the movement/position data from `Common` in the korangar crate
/// but contains no GPU resources (textures, animation data, meshes).
/// The simulation thread advances these states each tick, then the main thread
/// syncs the results back to the full Entity objects.
#[derive(Debug, Clone)]
pub struct SimEntityState {
    pub entity_id: EntityId,
    pub position: Point3<f32>,
    pub tile_position: TilePosition,
    pub direction: Direction,
    /// Active movement steps with arrival timestamps (mirrors Common::active_movement).
    pub movement: Option<SimMovement>,
    /// True if the entity has no active movement.
    pub idle: bool,
    /// True if the entity just finished moving this tick (triggers buffered actions).
    pub stopped_moving: bool,
}

/// Active movement on the simulation thread.
/// Mirrors the step-based Movement struct from the korangar crate.
#[derive(Debug, Clone)]
pub struct SimMovement {
    /// Steps with tile positions and arrival timestamps.
    pub steps: Vec<SimStep>,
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
    /// This replicates `Common::update_movement_with` from the korangar crate.
    pub fn update(&mut self, get_world_position: &impl Fn(TilePosition) -> Point3<f32>, client_tick: ClientTick) {
        self.stopped_moving = false;

        if let Some(movement) = self.movement.take() {
            let last_step = movement.steps.last().unwrap();

            if client_tick.0 > last_step.arrival_timestamp {
                // Movement complete - snap to final position.
                self.position = get_world_position(last_step.arrival_position);
                self.tile_position = last_step.arrival_position;
                self.idle = true;
                self.stopped_moving = true;
                // movement is already taken (None)
            } else {
                // Find current step pair.
                let mut last_step_index = 0;
                while movement.steps[last_step_index + 1].arrival_timestamp < client_tick.0 {
                    last_step_index += 1;
                }

                let from_step = &movement.steps[last_step_index];
                let to_step = &movement.steps[last_step_index + 1];

                self.tile_position = to_step.arrival_position;

                // Update direction based on movement direction.
                let from_pos = Vector2::new(from_step.arrival_position.x as isize, from_step.arrival_position.y as isize);
                let to_pos = Vector2::new(to_step.arrival_position.x as isize, to_step.arrival_position.y as isize);
                let diff = from_pos - to_pos;
                let array: &[isize; 2] = diff.as_ref();
                if let Ok(dir) = (*array).try_into() {
                    self.direction = dir;
                }

                let from_world = get_world_position(from_step.arrival_position);
                let to_world = get_world_position(to_step.arrival_position);

                let clamped_tick = u32::max(from_step.arrival_timestamp, client_tick.0);
                let total = to_step.arrival_timestamp - from_step.arrival_timestamp;
                let offset = clamped_tick - from_step.arrival_timestamp;

                let t = (1.0 / total as f32) * offset as f32;
                let position = from_world.to_vec().lerp(to_world.to_vec(), t);
                self.position = Point3::from_vec(position);

                // Put movement back.
                self.movement = Some(movement);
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
            stopped_moving: false,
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
            movement: Some(SimMovement {
                steps: vec![
                    SimStep { arrival_position: TilePosition { x: 0, y: 0 }, arrival_timestamp: 100 },
                    SimStep { arrival_position: TilePosition { x: 1, y: 0 }, arrival_timestamp: 300 },
                ],
            }),
            idle: false,
            direction: Direction::South,
            stopped_moving: false,
        };

        // Halfway through step (tick 200 = halfway between 100 and 300)
        entity.update(&mock_get_pos, ClientTick(200));
        assert!((entity.position.x - 5.0).abs() < 0.01); // midpoint between 2.5 and 7.5
        assert!(entity.movement.is_some());
    }

    #[test]
    fn entity_reaches_destination() {
        let mut entity = SimEntityState {
            entity_id: EntityId(1),
            position: Point3::new(2.5, 0.0, 2.5),
            tile_position: TilePosition { x: 0, y: 0 },
            movement: Some(SimMovement {
                steps: vec![
                    SimStep { arrival_position: TilePosition { x: 0, y: 0 }, arrival_timestamp: 100 },
                    SimStep { arrival_position: TilePosition { x: 1, y: 0 }, arrival_timestamp: 300 },
                ],
            }),
            idle: false,
            direction: Direction::South,
            stopped_moving: false,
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
            movement: Some(SimMovement {
                steps: vec![
                    SimStep { arrival_position: TilePosition { x: 0, y: 0 }, arrival_timestamp: 100 },
                    SimStep { arrival_position: TilePosition { x: 1, y: 0 }, arrival_timestamp: 300 },
                    SimStep { arrival_position: TilePosition { x: 2, y: 0 }, arrival_timestamp: 500 },
                ],
            }),
            idle: false,
            direction: Direction::South,
            stopped_moving: false,
        };

        // Past first step, during second step
        entity.update(&mock_get_pos, ClientTick(400));
        assert!(entity.movement.is_some());
        // Should be interpolating between tile 1 and tile 2
        assert!((entity.position.x - 10.0).abs() < 0.01); // midpoint between 7.5 and 12.5
    }
}
