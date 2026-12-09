//! The world: a hash map of chunks plus world-space block access and a
//! DDA (Amanatides & Woo) voxel raycast used for block breaking/placing.

use crate::block::Block;
use crate::chunk::{Chunk, SX, SY, SZ};
use glam::{IVec3, Vec3};
use std::collections::HashMap;

pub struct World {
    pub chunks: HashMap<(i32, i32), Chunk>,
    pub seed: u64,
}

impl World {
    pub fn new(seed: u64) -> World {
        World {
            chunks: HashMap::new(),
            seed,
        }
    }

    #[inline]
    pub fn get_block(&self, wx: i32, wy: i32, wz: i32) -> Block {
        if wy < 0 || wy >= SY as i32 {
            return Block::Air;
        }
        let cx = wx.div_euclid(SX as i32);
        let cz = wz.div_euclid(SZ as i32);
        match self.chunks.get(&(cx, cz)) {
            Some(chunk) => chunk.get(
                wx.rem_euclid(SX as i32) as usize,
                wy as usize,
                wz.rem_euclid(SZ as i32) as usize,
            ),
            None => Block::Air,
        }
    }

    pub fn set_block(&mut self, wx: i32, wy: i32, wz: i32, b: Block) {
        if wy < 0 || wy >= SY as i32 {
            return;
        }
        let cx = wx.div_euclid(SX as i32);
        let cz = wz.div_euclid(SZ as i32);
        if let Some(chunk) = self.chunks.get_mut(&(cx, cz)) {
            chunk.set(
                wx.rem_euclid(SX as i32) as usize,
                wy as usize,
                wz.rem_euclid(SZ as i32) as usize,
                b,
            );
        }
    }

    pub fn is_solid(&self, wx: i32, wy: i32, wz: i32) -> bool {
        self.get_block(wx, wy, wz).is_solid()
    }

    /// Cast a ray through the voxel grid. Returns the hit block position and
    /// the face normal (the empty cell adjacent to the hit face), or `None`.
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<(IVec3, IVec3)> {
        let dir = dir.normalize();
        let mut cell = IVec3::new(
            origin.x.floor() as i32,
            origin.y.floor() as i32,
            origin.z.floor() as i32,
        );
        if self.get_block(cell.x, cell.y, cell.z).is_solid() {
            return Some((cell, IVec3::ZERO));
        }
        let step = IVec3::new(
            if dir.x > 0.0 { 1 } else { -1 },
            if dir.y > 0.0 { 1 } else { -1 },
            if dir.z > 0.0 { 1 } else { -1 },
        );
        // Distance along the ray to the first boundary on each axis.
        let mut t_max = Vec3::new(
            axis_t_max(origin.x, dir.x),
            axis_t_max(origin.y, dir.y),
            axis_t_max(origin.z, dir.z),
        );
        // Distance between successive boundaries on each axis.
        let t_delta = Vec3::new(
            if dir.x != 0.0 { (1.0 / dir.x).abs() } else { f32::INFINITY },
            if dir.y != 0.0 { (1.0 / dir.y).abs() } else { f32::INFINITY },
            if dir.z != 0.0 { (1.0 / dir.z).abs() } else { f32::INFINITY },
        );
        let mut normal = IVec3::ZERO;
        let mut t = 0.0f32;
        loop {
            if t_max.x < t_max.y && t_max.x < t_max.z {
                cell.x += step.x;
                t = t_max.x;
                t_max.x += t_delta.x;
                normal = IVec3::new(-step.x, 0, 0);
            } else if t_max.y < t_max.z {
                cell.y += step.y;
                t = t_max.y;
                t_max.y += t_delta.y;
                normal = IVec3::new(0, -step.y, 0);
            } else {
                cell.z += step.z;
                t = t_max.z;
                t_max.z += t_delta.z;
                normal = IVec3::new(0, 0, -step.z);
            }
            if t > max_dist {
                return None;
            }
            if self.get_block(cell.x, cell.y, cell.z).is_solid() {
                return Some((cell, normal));
            }
        }
    }
}

#[inline]
fn axis_t_max(o: f32, d: f32) -> f32 {
    if d > 0.0 {
        (o.floor() + 1.0 - o) / d
    } else if d < 0.0 {
        (o - o.floor()) / -d
    } else {
        f32::INFINITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Chunk;

    fn world_with_block() -> World {
        let mut w = World::new(1);
        let mut c = Chunk::empty(0, 0);
        c.set(8, 32, 8, Block::Stone);
        w.chunks.insert((0, 0), c);
        w
    }

    #[test]
    fn raycast_hits_top_face() {
        let w = world_with_block();
        let hit = w.raycast(Vec3::new(8.5, 40.0, 8.5), Vec3::new(0.0, -1.0, 0.0), 20.0);
        assert_eq!(hit, Some((IVec3::new(8, 32, 8), IVec3::new(0, 1, 0))));
    }

    #[test]
    fn raycast_misses_in_empty_direction() {
        let w = world_with_block();
        let hit = w.raycast(Vec3::new(8.5, 40.0, 8.5), Vec3::new(0.0, 1.0, 0.0), 20.0);
        assert_eq!(hit, None);
    }

    #[test]
    fn get_set_roundtrip_across_chunk_border() {
        let mut w = World::new(1);
        w.chunks.insert((-1, 0), Chunk::empty(-1, 0));
        w.set_block(-1, 10, 3, Block::Glow);
        assert_eq!(w.get_block(-1, 10, 3), Block::Glow);
        assert_eq!(w.get_block(-2, 10, 3), Block::Air);
    }
}
