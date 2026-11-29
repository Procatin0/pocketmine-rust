use bedrock_world::generator::vanilla::VanillaGenerator;
use std::time::Instant;

fn main() {
    let gen = VanillaGenerator::new(0);
    let _ = gen.generate_chunk_internal(0, 0);

    let t0 = Instant::now();
    for cx in 0..10 {
        let _ = gen.generate_base_chunk(cx, 1);
    }
    let elapsed_base = t0.elapsed();
    println!("generate_base_chunk: {:?}/chunk", elapsed_base / 10);
}
