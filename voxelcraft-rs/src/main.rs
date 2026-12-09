use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--bench") {
        let n = args
            .iter()
            .position(|a| a == "--bench")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(512);
        voxelcraft_rs::bench::run_bench(n);
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("VoxelCraft RS — original voxel engine in Rust");
        println!("Usage:");
        println!("  voxelcraft-rs            start the game (window)");
        println!("  voxelcraft-rs --bench N  headless benchmark with N chunks (default 512)");
        return ExitCode::SUCCESS;
    }
    voxelcraft_rs::game::run();
    ExitCode::SUCCESS
}
