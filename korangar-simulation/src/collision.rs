use cgmath::Point3;
use ragnarok_packets::TilePosition;

use crate::pathing::Traversable;

/// Size of a single GAT tile in world units. Must match the rendering engine.
pub const GAT_TILE_SIZE: f32 = 5.0;

/// Lightweight map collision data shared with the simulation thread for
/// pathfinding and position lookups.
///
/// This is extracted from the full `Map` struct (which contains GPU buffers
/// and rendering data that can't cross thread boundaries). Only the data
/// needed for simulation is included.
pub struct MapCollisionData {
    /// Map dimensions in tiles.
    pub width: usize,
    pub height: usize,

    /// Walkability flags per tile. `true` = walkable.
    /// Indexed as `walkable[y * width + x]`.
    pub walkable: Vec<bool>,

    /// Height of each tile corner for world-position conversion.
    /// Indexed as `heights[y * width + x]` with 4 corner heights per tile.
    pub heights: Vec<[f32; 4]>,
}

impl MapCollisionData {
    /// Check if a tile position is walkable.
    pub fn is_walkable(&self, position: TilePosition) -> bool {
        let x = position.x as usize;
        let y = position.y as usize;

        if x >= self.width || y >= self.height {
            return false;
        }

        self.walkable[y * self.width + x]
    }

    /// Get the 4 corner heights for a tile. Returns `[sw, se, nw, ne]`.
    /// Returns `None` if the position is out of bounds.
    pub fn get_tile_corners(&self, position: TilePosition) -> Option<[f32; 4]> {
        let x = position.x as usize;
        let y = position.y as usize;

        if x >= self.width || y >= self.height {
            return None;
        }

        Some(self.heights[y * self.width + x])
    }

    /// Convert a tile position to a 3D world position.
    /// Returns `None` if the position is out of bounds.
    ///
    /// This uses the average height of the tile's four corners for the Y
    /// coordinate, matching the rendering engine's tile height calculation.
    pub fn get_world_position(&self, position: TilePosition) -> Option<Point3<f32>> {
        let x = position.x as usize;
        let y = position.y as usize;

        if x >= self.width || y >= self.height {
            return None;
        }

        let corners = &self.heights[y * self.width + x];
        let height = (corners[0] + corners[1] + corners[2] + corners[3]) / 4.0;

        Some(Point3::new(
            x as f32 * GAT_TILE_SIZE + (GAT_TILE_SIZE / 2.0),
            height,
            y as f32 * GAT_TILE_SIZE + (GAT_TILE_SIZE / 2.0),
        ))
    }
}

impl Traversable for MapCollisionData {
    fn is_walkable(&self, position: TilePosition) -> bool {
        self.is_walkable(position)
    }

    fn is_snipeable(&self, _position: TilePosition) -> bool {
        // MapCollisionData doesn't track snipeable flags yet.
        true
    }
}
