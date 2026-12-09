//! Headless benchmark (`--bench [chunks]`).
//!
//! Generates and greedy-meshes a square region of chunks in parallel with
//! rayon and reports throughput, the face-count reduction from greedy
//! meshing, and approximate memory per chunk. Runs with no window and no
//! GPU, so it works on servers and CI machines.

use crate::chunk::Chunk;
use crate::mesher;
use crate::world::World;
use rayon::prelude::*;
use std::time::Instant;

pub fn run_bench(n_chunks: usize) {
    let seed = 1337u64;
    let side = (n_chunks as f64).sqrt().ceil() as i32;
    let coords: Vec<(i32, i32)> = (0..side)
        .flat_map(|x| (0..side).map(move |z| (x, z)))
        .take(n_chunks)
        .collect();
    let n = coords.len();

    println!("VoxelCraft RS — headless benchmark");
    println!("chunks: {n} (region {side}x{side})");

    // ---- terrain generation (parallel) ----------------------------------
    let t0 = Instant::now();
    let chunks: Vec<Chunk> = coords
        .par_iter()
        .map(|&(cx, cz)| Chunk::generate(cx, cz, seed))
        .collect();
    let gen_time = t0.elapsed();

    let mut world = World::new(seed);
    for c in chunks {
        world.chunks.insert((c.cx, c.cz), c);
    }

    // ---- meshing (parallel) ---------------------------------------------
    let t1 = Instant::now();
    let results: Vec<(u32, mesher::MeshData)> = coords
        .par_iter()
        .map(|&(cx, cz)| {
            (
                mesher::count_naive_faces(&world, cx, cz),
                mesher::mesh_chunk(&world, cx, cz),
            )
        })
        .collect();
    let mesh_time = t1.elapsed();

    let naive_faces: u64 = results.iter().map(|r| r.0 as u64).sum();
    let greedy_quads: u64 = results.iter().map(|r| r.1.quad_count() as u64).sum();
    let mesh_bytes: u64 = results.iter().map(|r| r.1.byte_size() as u64).sum();
    let block_bytes = crate::chunk::BLOCKS_PER_CHUNK as u64;
    let mem_per_chunk = block_bytes + mesh_bytes / n as u64;

    let total = gen_time + mesh_time;
    let chunks_per_sec = n as f64 / total.as_secs_f64();
    let reduction = if naive_faces > 0 {
        100.0 * (1.0 - greedy_quads as f64 / naive_faces as f64)
    } else {
        0.0
    };

    println!("terrain generation: {:.3} s", gen_time.as_secs_f64());
    println!("greedy meshing:     {:.3} s", mesh_time.as_secs_f64());
    println!("total:              {:.3} s", total.as_secs_f64());
    println!("throughput:         {chunks_per_sec:.1} chunks/sec (gen+mesh)");
    println!("faces after culling (naive): {naive_faces}");
    println!("quads after greedy meshing:  {greedy_quads}");
    println!("greedy reduction:   {reduction:.1}% fewer faces");
    println!(
        "approx memory/chunk: {} bytes ({} block data + {} mesh)",
        mem_per_chunk,
        block_bytes,
        mesh_bytes / n as u64
    );
}
