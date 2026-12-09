//! First-person player: AABB-vs-voxel collision, gravity and jumping.
//!
//! Movement is resolved one axis at a time (move X, resolve; move Y,
//! resolve; move Z, resolve), which is the standard cheap and robust way
//! to collide an AABB against a voxel grid.

use crate::world::World;
use glam::Vec3;

pub const HALF_WIDTH: f32 = 0.3;
pub const HEIGHT: f32 = 1.8;
pub const EYE: f32 = 1.62;
pub const GRAVITY: f32 = -28.0;
pub const JUMP_VELOCITY: f32 = 9.2;
pub const WALK_SPEED: f32 = 5.2;
pub const TERMINAL_VELOCITY: f32 = -50.0;

pub struct Player {
    /// Feet position (bottom centre of the AABB).
    pub pos: Vec3,
    pub vel: Vec3,
    pub on_ground: bool,
    pub yaw: f32,   // radians, around Y
    pub pitch: f32, // radians, clamped to ±~89°
}

impl Player {
    pub fn new(pos: Vec3) -> Player {
        Player {
            pos,
            vel: Vec3::ZERO,
            on_ground: false,
            yaw: 0.0,
            pitch: -0.1,
        }
    }

    pub fn eye_pos(&self) -> Vec3 {
        self.pos + Vec3::new(0.0, EYE, 0.0)
    }

    /// Unit look direction from yaw/pitch.
    pub fn look_dir(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(-sy * cp, sp, -cy * cp).normalize()
    }

    pub fn aabb(&self) -> (Vec3, Vec3) {
        (
            Vec3::new(self.pos.x - HALF_WIDTH, self.pos.y, self.pos.z - HALF_WIDTH),
            Vec3::new(
                self.pos.x + HALF_WIDTH,
                self.pos.y + HEIGHT,
                self.pos.z + HALF_WIDTH,
            ),
        )
    }

    /// Does the player AABB overlap any solid block?
    fn collides(&self, world: &World) -> bool {
        let (min, max) = self.aabb();
        let x0 = min.x.floor() as i32;
        let y0 = min.y.floor() as i32;
        let z0 = min.z.floor() as i32;
        let x1 = max.x.floor() as i32;
        let y1 = max.y.floor() as i32;
        let z1 = max.z.floor() as i32;
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    if world.is_solid(x, y, z) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Advance physics by `dt`. `wish_dir` is the desired horizontal move
    /// direction in world space (already rotated by yaw), length <= 1.
    pub fn step(&mut self, world: &World, wish_dir: Vec3, jump: bool, dt: f32) {
        // Horizontal velocity is set directly (snappy, arcade-style).
        self.vel.x = wish_dir.x * WALK_SPEED;
        self.vel.z = wish_dir.z * WALK_SPEED;

        if jump && self.on_ground {
            self.vel.y = JUMP_VELOCITY;
            self.on_ground = false;
        }
        self.vel.y = (self.vel.y + GRAVITY * dt).max(TERMINAL_VELOCITY);

        // Move and resolve per axis.
        self.pos.x += self.vel.x * dt;
        if self.collides(world) {
            self.pos.x = resolve_axis(world, self, 0);
            self.vel.x = 0.0;
        }
        self.pos.z += self.vel.z * dt;
        if self.collides(world) {
            self.pos.z = resolve_axis(world, self, 2);
            self.vel.z = 0.0;
        }
        self.on_ground = false;
        self.pos.y += self.vel.y * dt;
        if self.collides(world) {
            let falling = self.vel.y < 0.0;
            self.pos.y = resolve_axis(world, self, 1);
            if falling {
                self.on_ground = true;
            }
            self.vel.y = 0.0;
        }
    }
}

/// After an axis move caused an overlap, push the player back to the
/// nearest non-overlapping position along that axis (binary refinement on
/// the penetration using single-block steps is overkill; we scan the AABB
/// boundary against the grid instead).
fn resolve_axis(world: &World, player: &Player, axis: usize) -> f32 {
    // Work on a copy of the position, nudging in small increments toward
    // the pre-move side is not available, so instead we compute the exact
    // boundary: scan blocks overlapped and clamp to the closest face.
    let (min, max) = player.aabb();
    let mut result = match axis {
        0 => player.pos.x,
        1 => player.pos.y,
        _ => player.pos.z,
    };
    let vel = match axis {
        0 => player.vel.x,
        1 => player.vel.y,
        _ => player.vel.z,
    };
    let x0 = min.x.floor() as i32;
    let y0 = min.y.floor() as i32;
    let z0 = min.z.floor() as i32;
    let x1 = max.x.floor() as i32;
    let y1 = max.y.floor() as i32;
    let z1 = max.z.floor() as i32;
    for by in y0..=y1 {
        for bz in z0..=z1 {
            for bx in x0..=x1 {
                if !world.is_solid(bx, by, bz) {
                    continue;
                }
                // Only clamp against blocks that actually overlap the AABB
                // (floor() ranges can include touching-but-not-overlapping).
                let bmin = Vec3::new(bx as f32, by as f32, bz as f32);
                let bmax = bmin + Vec3::ONE;
                if max.x <= bmin.x || min.x >= bmax.x || max.y <= bmin.y
                    || min.y >= bmax.y || max.z <= bmin.z || min.z >= bmax.z
                {
                    continue;
                }
                match axis {
                    0 => {
                        if vel > 0.0 {
                            result = result.min(bmin.x - HALF_WIDTH - 0.001);
                        } else if vel < 0.0 {
                            result = result.max(bmax.x + HALF_WIDTH + 0.001);
                        }
                    }
                    1 => {
                        if vel > 0.0 {
                            result = result.min(bmin.y - HEIGHT - 0.001);
                        } else if vel < 0.0 {
                            result = result.max(bmax.y + 0.001);
                        }
                    }
                    _ => {
                        if vel > 0.0 {
                            result = result.min(bmin.z - HALF_WIDTH - 0.001);
                        } else if vel < 0.0 {
                            result = result.max(bmax.z + HALF_WIDTH + 0.001);
                        }
                    }
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::Block;
    use crate::chunk::Chunk;

    fn floor_world() -> World {
        let mut w = World::new(1);
        let mut c = Chunk::empty(0, 0);
        for y in 0..32 {
            for z in 0..16 {
                for x in 0..16 {
                    c.set(x, y, z, Block::Stone);
                }
            }
        }
        w.chunks.insert((0, 0), c);
        w
    }

    #[test]
    fn player_falls_and_lands_on_floor() {
        let w = floor_world();
        let mut p = Player::new(Vec3::new(8.0, 40.0, 8.0));
        let dt = 1.0 / 60.0;
        for _ in 0..600 {
            p.step(&w, Vec3::ZERO, false, dt);
            if p.on_ground {
                break;
            }
        }
        assert!(p.on_ground, "player should land on the floor");
        assert!((p.pos.y - 32.0).abs() < 0.01, "feet should rest at y=32, got {}", p.pos.y);
    }

    #[test]
    fn player_is_blocked_by_wall() {
        let mut w = floor_world();
        // Wall at x = 12, two blocks tall, spanning z.
        for z in 0..16 {
            for y in 32..34 {
                w.set_block(12, y, z, Block::Stone);
            }
        }
        let mut p = Player::new(Vec3::new(8.0, 32.0, 8.0));
        let dt = 1.0 / 60.0;
        for _ in 0..300 {
            p.step(&w, Vec3::new(1.0, 0.0, 0.0), false, dt);
        }
        assert!(
            p.pos.x + HALF_WIDTH <= 12.001,
            "player should stop at the wall, got x={}",
            p.pos.x
        );
        assert!(p.pos.x > 10.0, "player should have moved toward the wall");
    }
}
