//! Chunk storage and procedural terrain generation.
//!
//! A chunk is a 16 x 64 x 16 column of blocks stored in one flat boxed array
//! (16 KiB). Terrain is generated from a hand-rolled value-noise fBm — no
//! external noise crate — so generation is fast, allocation-light and fully
//! deterministic for a given seed.

use crate::block::Block;

pub const SX: usize = 16;
pub const SY: usize = 64;
pub const SZ: usize = 16;
pub const BLOCKS_PER_CHUNK: usize = SX * SY * SZ;
pub const SEA_LEVEL: i32 = 24;

#[inline]
pub fn idx(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

pub struct Chunk {
    pub cx: i32,
    pub cz: i32,
    pub blocks: Box<[u8; BLOCKS_PER_CHUNK]>,
}

impl Chunk {
    pub fn empty(cx: i32, cz: i32) -> Chunk {
        Chunk {
            cx,
            cz,
            blocks: Box::new([0; BLOCKS_PER_CHUNK]),
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> Block {
        Block::from_u8(self.blocks[idx(x, y, z)])
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, b: Block) {
        let i = idx(x, y, z);
        self.blocks[i] = b.to_u8();
    }

    /// Generate a chunk of terrain at chunk coordinates (cx, cz).
    pub fn generate(cx: i32, cz: i32, seed: u64) -> Chunk {
        let mut chunk = Chunk::empty(cx, cz);
        let mut heights = [[0i32; SZ]; SX];

        for lx in 0..SX {
            for lz in 0..SZ {
                let wx = cx * SX as i32 + lx as i32;
                let wz = cz * SZ as i32 + lz as i32;
                let h = terrain_height(wx, wz, seed);
                heights[lx][lz] = h;

                let snow = h >= 44;
                let beach = h <= SEA_LEVEL + 1;
                for y in 0..=h {
                    let b = if y == h {
                        if snow {
                            Block::Snow
                        } else if beach {
                            Block::Sand
                        } else {
                            Block::Grass
                        }
                    } else if y >= h - 3 {
                        if beach {
                            Block::Sand
                        } else {
                            Block::Dirt
                        }
                    } else {
                        Block::Stone
                    };
                    chunk.set(lx, y as usize, lz, b);
                }
            }
        }

        // Trees: deterministic per-column hash, kept 2 blocks away from the
        // chunk border so a whole tree always lives inside one chunk.
        for lx in 2..SX - 2 {
            for lz in 2..SZ - 2 {
                let h = heights[lx][lz];
                if h < SEA_LEVEL + 1 || h >= 44 {
                    continue;
                }
                let wx = cx * SX as i32 + lx as i32;
                let wz = cz * SZ as i32 + lz as i32;
                if hash2(wx, wz, seed ^ 0x7EEE_5) % 1000 >= 9 {
                    continue; // ~0.9% of grass columns grow a tree
                }
                if chunk.get(lx, h as usize, lz) != Block::Grass {
                    continue;
                }
                let trunk = 4 + (hash2(wx, wz, seed ^ 0xB10C) % 2) as i32; // 4..=5
                let top = h + trunk;
                if top + 2 >= SY as i32 {
                    continue;
                }
                // Leaf canopy: two wide layers + one narrow layer.
                for dy in [trunk - 2, trunk - 1] {
                    for dx in -2i32..=2 {
                        for dz in -2i32..=2 {
                            if dx.abs() == 2 && dz.abs() == 2 {
                                continue; // rounded corners
                            }
                            chunk.set(
                                (lx as i32 + dx) as usize,
                                (h + dy) as usize,
                                (lz as i32 + dz) as usize,
                                Block::Leaves,
                            );
                        }
                    }
                }
                for dx in -1i32..=1 {
                    for dz in -1i32..=1 {
                        if dx.abs() == 1 && dz.abs() == 1 {
                            continue;
                        }
                        chunk.set(
                            (lx as i32 + dx) as usize,
                            (top + 1) as usize,
                            (lz as i32 + dz) as usize,
                            Block::Leaves,
                        );
                    }
                }
                for y in h + 1..=top {
                    chunk.set(lx, y as usize, lz, Block::Log);
                }
                chunk.set(lx, (top + 2) as usize, lz, Block::Leaves);
            }
        }

        chunk
    }
}

/// Deterministic 2D integer hash -> [0, 2^64). SplitMix-style finaliser.
pub fn hash2(x: i32, z: i32, seed: u64) -> u64 {
    let mut h = seed
        ^ (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (z as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

#[inline]
fn hash01(x: i32, z: i32, seed: u64) -> f32 {
    (hash2(x, z, seed) >> 40) as f32 / (1u64 << 24) as f32
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Bilinear value noise with smoothstep interpolation.
pub fn value_noise(x: f32, z: f32, seed: u64) -> f32 {
    let xi = x.floor() as i32;
    let zi = z.floor() as i32;
    let xf = x - xi as f32;
    let zf = z - zi as f32;
    let u = smooth(xf);
    let v = smooth(zf);
    let a = hash01(xi, zi, seed);
    let b = hash01(xi + 1, zi, seed);
    let c = hash01(xi, zi + 1, seed);
    let d = hash01(xi + 1, zi + 1, seed);
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

/// Fractal Brownian motion: a few octaves of value noise.
pub fn fbm(x: f32, z: f32, seed: u64, octaves: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut freq = 1.0f32;
    let mut norm = 0.0f32;
    for o in 0..octaves {
        sum += amp * value_noise(x * freq, z * freq, seed + o as u64 * 0x2545);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

/// Surface height (in blocks) for a world column.
pub fn terrain_height(wx: i32, wz: i32, seed: u64) -> i32 {
    let n = fbm(wx as f32 * 0.011, wz as f32 * 0.011, seed, 4);
    let hills = fbm(wx as f32 * 0.045 + 100.0, wz as f32 * 0.045 + 100.0, seed ^ 0x4111, 2);
    let h = 14.0 + n * 30.0 + (hills - 0.5) * 7.0;
    (h as i32).clamp(3, SY as i32 - 14)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generation_is_deterministic() {
        let a = Chunk::generate(3, -2, 42);
        let b = Chunk::generate(3, -2, 42);
        assert_eq!(a.blocks, b.blocks);
    }

    #[test]
    fn surface_block_matches_height() {
        let c = Chunk::generate(0, 0, 7);
        for lx in 0..SX {
            for lz in 0..SZ {
                let h = terrain_height(lx as i32, lz as i32, 7);
                assert_ne!(c.get(lx, h as usize, lz), Block::Air);
                if h + 1 < SY as i32 {
                    // May be a leaf/log of a tree, but never deep terrain.
                    let above = c.get(lx, (h + 1) as usize, lz);
                    assert!(matches!(
                        above,
                        Block::Air | Block::Log | Block::Leaves
                    ));
                }
            }
        }
    }
}
