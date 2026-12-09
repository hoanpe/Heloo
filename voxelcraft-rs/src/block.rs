//! Block types. Every block here is an original type of this engine; the
//! texture for each one is generated procedurally in `texture.rs`.

/// Face direction indices used across the mesher.
pub const FACE_TOP: usize = 0; // +Y
pub const FACE_BOTTOM: usize = 1; // -Y
pub const FACE_PX: usize = 2; // +X
pub const FACE_NX: usize = 3; // -X
pub const FACE_PZ: usize = 4; // +Z
pub const FACE_NZ: usize = 5; // -Z

// Texture-atlas tile indices (see texture.rs for the painters).
pub mod tile {
    pub const GRASS_TOP: u8 = 0;
    pub const GRASS_SIDE: u8 = 1;
    pub const DIRT: u8 = 2;
    pub const STONE: u8 = 3;
    pub const SAND: u8 = 4;
    pub const LOG_SIDE: u8 = 5;
    pub const LOG_TOP: u8 = 6;
    pub const LEAVES: u8 = 7;
    pub const PLANKS: u8 = 8;
    pub const GLASS: u8 = 9;
    pub const GLOW: u8 = 10;
    pub const SNOW_TOP: u8 = 11;
    pub const SNOW_SIDE: u8 = 12;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Block {
    Air = 0,
    Grass = 1,
    Dirt = 2,
    Stone = 3,
    Sand = 4,
    Log = 5,
    Leaves = 6,
    Planks = 7,
    Glass = 8,
    Glow = 9,
    Snow = 10,
}

impl Block {
    pub fn from_u8(v: u8) -> Block {
        match v {
            1 => Block::Grass,
            2 => Block::Dirt,
            3 => Block::Stone,
            4 => Block::Sand,
            5 => Block::Log,
            6 => Block::Leaves,
            7 => Block::Planks,
            8 => Block::Glass,
            9 => Block::Glow,
            10 => Block::Snow,
            _ => Block::Air,
        }
    }

    pub fn to_u8(self) -> u8 {
        self as u8
    }

    /// Opaque blocks fully hide the touching face of a neighbour.
    /// Leaves are treated as opaque (like "fast" graphics in voxel games):
    /// it keeps mesh sizes tiny and looks fine with a noisy leaf texture.
    pub fn is_opaque(self) -> bool {
        !matches!(self, Block::Air | Block::Glass)
    }

    /// Solid blocks participate in AABB collision.
    pub fn is_solid(self) -> bool {
        self != Block::Air
    }

    /// Atlas tile used for the given face of this block.
    pub fn tile_for_face(self, face: usize) -> u8 {
        use tile::*;
        match self {
            Block::Grass => match face {
                FACE_TOP => GRASS_TOP,
                FACE_BOTTOM => DIRT,
                _ => GRASS_SIDE,
            },
            Block::Dirt => DIRT,
            Block::Stone => STONE,
            Block::Sand => SAND,
            Block::Log => match face {
                FACE_TOP | FACE_BOTTOM => LOG_TOP,
                _ => LOG_SIDE,
            },
            Block::Leaves => LEAVES,
            Block::Planks => PLANKS,
            Block::Glass => GLASS,
            Block::Glow => GLOW,
            Block::Snow => match face {
                FACE_TOP => SNOW_TOP,
                FACE_BOTTOM => DIRT,
                _ => SNOW_SIDE,
            },
            Block::Air => 0,
        }
    }

    /// Fixed per-face brightness baked into the vertices (cheap directional
    /// shading, no dynamic lighting cost). Glow blocks ignore it (emissive).
    pub fn face_shade(self, face: usize) -> f32 {
        if self == Block::Glow {
            return 1.0;
        }
        match face {
            FACE_TOP => 1.0,
            FACE_BOTTOM => 0.52,
            FACE_PX | FACE_NX => 0.8,
            _ => 0.64, // ±Z
        }
    }
}

/// The hotbar: the placeable block types, in slot order (keys 1..=9, 0).
pub const HOTBAR: [Block; 10] = [
    Block::Grass,
    Block::Dirt,
    Block::Stone,
    Block::Sand,
    Block::Log,
    Block::Leaves,
    Block::Planks,
    Block::Glass,
    Block::Glow,
    Block::Snow,
];
