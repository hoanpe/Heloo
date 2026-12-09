//! Procedural texture atlas.
//!
//! Every texture in the game is generated here, in code, at startup —
//! 16x16-pixel tiles painted with a deterministic hash RNG. No image files
//! and no third-party artwork are involved.

use crate::block::tile;
use crate::chunk::hash2;

pub const TILE_PX: u32 = 16;
pub const ATLAS_COLS: u32 = 4;
pub const ATLAS_ROWS: u32 = 4;

/// Returns (RGBA pixels, width, height) of the whole atlas image.
pub fn generate_atlas() -> (Vec<u8>, u32, u32) {
    let w = TILE_PX * ATLAS_COLS;
    let h = TILE_PX * ATLAS_ROWS;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for t in 0..(ATLAS_COLS * ATLAS_ROWS) as u8 {
        let col = (t as u32 % ATLAS_COLS) * TILE_PX;
        let row = (t as u32 / ATLAS_COLS) * TILE_PX;
        for y in 0..TILE_PX {
            for x in 0..TILE_PX {
                let rgba = paint(t, x as i32, y as i32);
                let i = (((row + y) * w + (col + x)) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&rgba);
            }
        }
    }
    (pixels, w, h)
}

/// Deterministic per-pixel random value in [0, 1).
fn rnd(t: u8, x: i32, y: i32, salt: i32) -> f32 {
    let h = hash2(x + t as i32 * 57 + salt * 131, y - t as i32 * 31 - salt * 17, 0x77A5);
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Scale an RGB colour by a brightness factor.
fn shade(c: (u8, u8, u8), f: f32) -> [u8; 4] {
    [
        (c.0 as f32 * f).clamp(0.0, 255.0) as u8,
        (c.1 as f32 * f).clamp(0.0, 255.0) as u8,
        (c.2 as f32 * f).clamp(0.0, 255.0) as u8,
        255,
    ]
}

fn dirt_px(t: u8, x: i32, y: i32) -> [u8; 4] {
    let r = rnd(t, x, y, 1);
    let mut c = shade((134, 96, 67), 0.85 + r * 0.35);
    if rnd(t, x, y, 2) > 0.93 {
        c = shade((170, 140, 105), 1.0); // small pebble
    }
    c
}

fn paint(t: u8, x: i32, y: i32) -> [u8; 4] {
    match t {
        tile::GRASS_TOP => {
            let r = rnd(t, x, y, 1);
            let base = if rnd(t, x, y, 2) > 0.9 {
                (74, 140, 44)
            } else {
                (98, 174, 62)
            };
            shade(base, 0.88 + r * 0.24)
        }
        tile::DIRT => dirt_px(t, x, y),
        tile::GRASS_SIDE => {
            // y == 0 is the top row of the tile image.
            let edge = 3 + (rnd(t, x, 0, 3) * 2.0) as i32;
            if y < edge {
                shade((98, 174, 62), 0.85 + rnd(t, x, y, 1) * 0.3)
            } else {
                dirt_px(t, x, y)
            }
        }
        tile::STONE => {
            let r = rnd(t, x, y, 1);
            if rnd(t, x, y, 4) > 0.96 {
                shade((88, 88, 92), 1.0) // crack / dark speck
            } else {
                shade((130, 130, 134), 0.9 + r * 0.2)
            }
        }
        tile::SAND => shade((220, 204, 158), 0.92 + rnd(t, x, y, 1) * 0.14),
        tile::LOG_SIDE => {
            let stripe = match x % 4 {
                0 => 0.78,
                2 => 1.05,
                _ => 0.92,
            };
            shade((106, 84, 52), stripe * (0.9 + rnd(t, x, y, 1) * 0.2))
        }
        tile::LOG_TOP => {
            let dx = (x - 8).abs().max((y - 8).abs());
            let ring = if dx % 3 == 0 {
                (142, 112, 68)
            } else {
                (178, 146, 92)
            };
            shade(ring, 0.92 + rnd(t, x, y, 1) * 0.14)
        }
        tile::LEAVES => {
            let r = rnd(t, x, y, 1);
            if rnd(t, x, y, 5) > 0.92 {
                shade((32, 66, 22), 1.0) // shadow hole
            } else {
                shade((58, 124, 40), 0.8 + r * 0.45)
            }
        }
        tile::PLANKS => {
            let seam_h = y % 4 == 3;
            let seam_v = (x + (y / 4) * 5) % 8 == 7;
            if seam_h || seam_v {
                shade((110, 84, 48), 1.0)
            } else {
                shade((170, 134, 80), 0.9 + rnd(t, x, y, 1) * 0.18)
            }
        }
        tile::GLASS => {
            let border = x == 0 || y == 0 || x == 15 || y == 15;
            if border {
                [205, 232, 242, 210]
            } else if x - y == 3 || x - y == 4 || x - y == -6 {
                [220, 242, 250, 110] // diagonal shine streak
            } else {
                [185, 222, 236, 28]
            }
        }
        tile::GLOW => {
            // Warm crystal: 4px cells alternating amber tones + sparkles.
            let cell = (x / 4 + y / 4) % 2 == 0;
            let base = if cell { (255, 196, 88) } else { (232, 142, 42) };
            if rnd(t, x, y, 6) > 0.94 {
                [255, 244, 200, 255]
            } else {
                shade(base, 0.92 + rnd(t, x, y, 1) * 0.16)
            }
        }
        tile::SNOW_TOP => shade((238, 244, 248), 0.95 + rnd(t, x, y, 1) * 0.07),
        tile::SNOW_SIDE => {
            let edge = 3 + (rnd(t, x, 0, 3) * 2.0) as i32;
            if y < edge {
                shade((238, 244, 248), 0.95 + rnd(t, x, y, 1) * 0.07)
            } else {
                dirt_px(t, x, y)
            }
        }
        _ => [255, 0, 255, 255], // magenta = missing tile (should not happen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_has_expected_size_and_opaque_grass() {
        let (px, w, h) = generate_atlas();
        assert_eq!((w, h), (64, 64));
        assert_eq!(px.len(), 64 * 64 * 4);
        // Grass top tile starts at atlas (0,0) and must be fully opaque.
        assert_eq!(px[3], 255);
    }

    #[test]
    fn glass_is_mostly_transparent() {
        // Centre pixel of the glass tile: tile 9 -> col 1, row 2.
        let (px, w, _) = generate_atlas();
        let x = 1 * TILE_PX + 8;
        let y = 2 * TILE_PX + 8;
        let i = ((y * w + x) * 4) as usize;
        assert!(px[i + 3] < 80, "glass centre alpha should be low");
    }
}
