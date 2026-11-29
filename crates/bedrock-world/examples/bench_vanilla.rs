//! Benchmark Vanilla 3D Generator Performance (26.3 Architecture)

use bedrock_world::generator::{create_generator, VanillaGenerator, WorldGenerator};
use std::time::Instant;

fn main() {
    println!("=== Vanilla 3D Generator Benchmark (Minecraft 26.3 Architecture) ===\n");

    let gen = VanillaGenerator::new(12345);

    // Warm up
    println!("Warming up generator...");
    for i in 0..5 {
        let _ = gen.generate_base_chunk(i, 0);
    }

    // Benchmark base terrain generation (density sampling + trilinear interpolation + subchunk O(1))
    let iterations = 50;
    println!("Benchmarking base chunk generation ({} chunks)...", iterations);
    let start = Instant::now();
    for i in 0..iterations {
        let _ = gen.generate_base_chunk(i as i32, 10);
    }
    let elapsed = start.elapsed();
    let per_chunk = elapsed / iterations as u32;
    println!("  -> Total: {:.2?}", elapsed);
    println!("  -> Per chunk: {:.2?} ({:.1} chunks/sec)\n", per_chunk, iterations as f64 / elapsed.as_secs_f64());

    // Benchmark full chunk generation (including ores and populators)
    println!("Benchmarking full chunk generation with populators ({} chunks)...", iterations);
    let start = Instant::now();
    for i in 0..iterations {
        let _ = gen.generate_chunk_internal(i as i32, 20);
    }
    let elapsed = start.elapsed();
    let per_chunk = elapsed / iterations as u32;
    println!("  -> Total: {:.2?}", elapsed);
    println!("  -> Per chunk: {:.2?} ({:.1} chunks/sec)\n", per_chunk, iterations as f64 / elapsed.as_secs_f64());

    // Benchmark LevelChunk network serialization (subchunks + palette payload)
    println!("Benchmarking LevelChunk network payload serialization ({} chunks)...", iterations);
    let start = Instant::now();
    for i in 0..iterations {
        let (sc, payload) = gen.generate_chunk(i as i32, 30);
        assert!(sc > 0 && !payload.is_empty());
    }
    let elapsed = start.elapsed();
    let per_chunk = elapsed / iterations as u32;
    println!("  -> Total: {:.2?}", elapsed);
    println!("  -> Per chunk: {:.2?} ({:.1} chunks/sec)\n", per_chunk, iterations as f64 / elapsed.as_secs_f64());

    // Factory benchmark
    let factory_gen = create_generator("vanilla", 12345);
    let start = Instant::now();
    for i in 0..iterations {
        let _ = factory_gen.generate_chunk(i as i32, 40);
    }
    let elapsed = start.elapsed();
    println!("create_generator(\"vanilla\") factory: {:.2?} per chunk\n", elapsed / iterations as u32);

    println!("=== Benchmark Completed Successfully ===");
}
