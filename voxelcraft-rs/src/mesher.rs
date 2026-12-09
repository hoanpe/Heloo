//! Chunk meshing: face culling + greedy meshing.
//!
//! Pass 1 (conceptually) is classic face culling: a face is emitted only if
//! the neighbouring block cannot fully hide it. Pass 2 is greedy meshing:
//! for each of the 6 face directions we walk the chunk slice by slice,
//! build a 2D mask of atlas tiles, and merge maximal rectangles of equal
//! tiles into single quads. A solid 16x64x16 chunk therefore collapses from
//! 4608 visible faces to just 6 quads.

use crate::block::Block;
use crate::chunk::{SX, SY, SZ};
use crate::world::World;
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// UV in "tile units": the shader applies fract() so merged quads tile.
    pub uv: [f32; 2],
    /// Origin of this face's tile inside the atlas (in 0..1 UV space).
    pub tile: [f32; 2],
    /// Baked directional brightness.
    pub shade: f32,
}

#[derive(Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn quad_count(&self) -> usize {
        self.indices.len() / 6
    }
    pub fn byte_size(&self) -> usize {
        self.vertices.len() * std::mem::size_of::<Vertex>() + self.indices.len() * 4
    }
}

/// Is the face of `b` visible against neighbour `n`?
#[inline]
fn face_visible(b: Block, n: Block) -> bool {
    if n == Block::Air {
        return true;
    }
    if b.is_opaque() {
        !n.is_opaque()
    } else {
        // Non-opaque blocks (glass): hide faces against opaque blocks and
        // against the same type (so a glass wall is one clean surface).
        !n.is_opaque() && n != b
    }
}

const DIRS: [(i32, i32, i32); 6] = [
    (0, 1, 0),  // FACE_TOP
    (0, -1, 0), // FACE_BOTTOM
    (1, 0, 0),  // FACE_PX
    (-1, 0, 0), // FACE_NX
    (0, 0, 1),  // FACE_PZ
    (0, 0, -1), // FACE_NZ
];

/// Count faces that plain face culling would emit (no merging). Used by the
/// benchmark to quantify what greedy meshing saves.
pub fn count_naive_faces(world: &World, cx: i32, cz: i32) -> u32 {
    let ox = cx * SX as i32;
    let oz = cz * SZ as i32;
    let mut count = 0u32;
    for y in 0..SY as i32 {
        for z in 0..SZ as i32 {
            for x in 0..SX as i32 {
                let b = world.get_block(ox + x, y, oz + z);
                if b == Block::Air {
                    continue;
                }
                for (dx, dy, dz) in DIRS {
                    let n = world.get_block(ox + x + dx, y + dy, oz + z + dz);
                    if face_visible(b, n) {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

/// Build the greedy-meshed geometry for one chunk. Neighbour lookups go
/// through the world, so faces on chunk borders are culled correctly.
pub fn mesh_chunk(world: &World, cx: i32, cz: i32) -> MeshData {
    let ox = cx * SX as i32;
    let oz = cz * SZ as i32;
    let dims = [SX as i32, SY as i32, SZ as i32];
    let mut mesh = MeshData::default();
    let mut mask: Vec<u16> = Vec::new();

    for axis in 0..3usize {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        let du = dims[u];
        let dv = dims[v];
        for sign in [1i32, -1i32] {
            // Face index for tile/shade lookup.
            let face = match (axis, sign) {
                (1, 1) => 0,  // TOP
                (1, -1) => 1, // BOTTOM
                (0, 1) => 2,  // PX
                (0, -1) => 3, // NX
                (2, 1) => 4,  // PZ
                _ => 5,       // NZ
            };
            let mut normal = [0.0f32; 3];
            normal[axis] = sign as f32;

            for slice in 0..dims[axis] {
                // ---- build the 2D mask for this slice -------------------
                mask.clear();
                mask.resize((du * dv) as usize, 0);
                for vi in 0..dv {
                    for ui in 0..du {
                        let mut p = [0i32; 3];
                        p[axis] = slice;
                        p[u] = ui;
                        p[v] = vi;
                        let b = world.get_block(ox + p[0], p[1], oz + p[2]);
                        if b == Block::Air {
                            continue;
                        }
                        let mut q = p;
                        q[axis] += sign;
                        let n = world.get_block(ox + q[0], q[1], oz + q[2]);
                        if face_visible(b, n) {
                            mask[(vi * du + ui) as usize] = b.tile_for_face(face) as u16 + 1;
                        }
                    }
                }

                // ---- greedily merge rectangles of equal mask value ------
                let a_coord = if sign > 0 { slice + 1 } else { slice };
                for vi in 0..dv {
                    let mut ui = 0;
                    while ui < du {
                        let val = mask[(vi * du + ui) as usize];
                        if val == 0 {
                            ui += 1;
                            continue;
                        }
                        // Grow width along u.
                        let mut w = 1;
                        while ui + w < du && mask[(vi * du + ui + w) as usize] == val {
                            w += 1;
                        }
                        // Grow height along v while the whole row matches.
                        let mut h = 1;
                        'grow: while vi + h < dv {
                            for k in 0..w {
                                if mask[((vi + h) * du + ui + k) as usize] != val {
                                    break 'grow;
                                }
                            }
                            h += 1;
                        }
                        // Clear the merged rectangle.
                        for dvv in 0..h {
                            for duu in 0..w {
                                mask[((vi + dvv) * du + ui + duu) as usize] = 0;
                            }
                        }

                        let tile = (val - 1) as u8;
                        let tile_origin = [
                            (tile % 4) as f32 * 0.25,
                            (tile / 4) as f32 * 0.25,
                        ];
                        // Shade is constant across a whole slice direction.
                        let shade = {
                            // Recover any block with this tile to ask its
                            // shade: glow is the only emissive case.
                            if tile == crate::block::tile::GLOW {
                                1.0
                            } else {
                                match face {
                                    0 => 1.0,
                                    1 => 0.52,
                                    2 | 3 => 0.8,
                                    _ => 0.64,
                                }
                            }
                        };

                        let corner = |uu: i32, vv: i32| -> [f32; 3] {
                            let mut p = [0i32; 3];
                            p[axis] = a_coord;
                            p[u] = uu;
                            p[v] = vv;
                            [
                                (ox + p[0]) as f32,
                                p[1] as f32,
                                (oz + p[2]) as f32,
                            ]
                        };
                        let p00 = corner(ui, vi);
                        let p10 = corner(ui + w, vi);
                        let p11 = corner(ui + w, vi + h);
                        let p01 = corner(ui, vi + h);
                        let uvs = [
                            [0.0, 0.0],
                            [w as f32, 0.0],
                            [w as f32, h as f32],
                            [0.0, h as f32],
                        ];
                        let base = mesh.vertices.len() as u32;
                        for (i, p) in [p00, p10, p11, p01].iter().enumerate() {
                            mesh.vertices.push(Vertex {
                                pos: *p,
                                normal,
                                uv: uvs[i],
                                tile: tile_origin,
                                shade,
                            });
                        }
                        // Pick winding so the front face points along normal.
                        let e1 = [
                            p10[0] - p00[0],
                            p10[1] - p00[1],
                            p10[2] - p00[2],
                        ];
                        let e2 = [
                            p11[0] - p00[0],
                            p11[1] - p00[1],
                            p11[2] - p00[2],
                        ];
                        let cross = [
                            e1[1] * e2[2] - e1[2] * e2[1],
                            e1[2] * e2[0] - e1[0] * e2[2],
                            e1[0] * e2[1] - e1[1] * e2[0],
                        ];
                        let dot = cross[0] * normal[0]
                            + cross[1] * normal[1]
                            + cross[2] * normal[2];
                        if dot > 0.0 {
                            mesh.indices
                                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                        } else {
                            mesh.indices
                                .extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
                        }
                        ui += w;
                    }
                }
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Chunk;

    fn world_with(chunk: Chunk) -> World {
        let mut w = World::new(1);
        w.chunks.insert((chunk.cx, chunk.cz), chunk);
        w
    }

    #[test]
    fn single_block_has_six_faces() {
        let mut c = Chunk::empty(0, 0);
        c.set(8, 32, 8, Block::Stone);
        let w = world_with(c);
        assert_eq!(count_naive_faces(&w, 0, 0), 6);
        let mesh = mesh_chunk(&w, 0, 0);
        assert_eq!(mesh.quad_count(), 6);
        assert_eq!(mesh.vertices.len(), 24);
        assert_eq!(mesh.indices.len(), 36);
    }

    #[test]
    fn solid_chunk_collapses_to_six_quads() {
        let mut c = Chunk::empty(0, 0);
        for y in 0..SY {
            for z in 0..SZ {
                for x in 0..SX {
                    c.set(x, y, z, Block::Stone);
                }
            }
        }
        let w = world_with(c);
        // Naive culling: only the outer shell is visible.
        assert_eq!(count_naive_faces(&w, 0, 0), 2 * (16 * 64 + 16 * 64 + 16 * 16));
        // Greedy meshing merges each side into a single quad.
        let mesh = mesh_chunk(&w, 0, 0);
        assert_eq!(mesh.quad_count(), 6);
    }

    #[test]
    fn flat_floor_merges_into_one_top_quad() {
        let mut c = Chunk::empty(0, 0);
        for z in 0..SZ {
            for x in 0..SX {
                c.set(x, 10, z, Block::Grass);
            }
        }
        let w = world_with(c);
        let mesh = mesh_chunk(&w, 0, 0);
        // top + bottom + 4 thin sides = 6 quads total.
        assert_eq!(mesh.quad_count(), 6);
    }

    #[test]
    fn glass_faces_between_glass_blocks_are_hidden() {
        let mut c = Chunk::empty(0, 0);
        c.set(8, 32, 8, Block::Glass);
        c.set(9, 32, 8, Block::Glass);
        let w = world_with(c);
        // Two separate glass cubes would be 12 faces; the shared face pair
        // is culled, leaving 10.
        assert_eq!(count_naive_faces(&w, 0, 0), 10);
    }
}
