//! Diagnostic: per-Y air/water/solid counts for one chunk, for Java parity diffing.
use bedrock_world::block_id;
use bedrock_world::generator::vanilla::VanillaGenerator;
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    let cx: i32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let cz: i32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let chunk = VanillaGenerator::new(0).generate_chunk_internal(cx, cz);
    for y in -64..320 {
        let (mut air, mut water, mut solid, mut lava) = (0, 0, 0, 0);
        for z in 0..16 {
            for x in 0..16 {
                match chunk.get_block(x, y, z) {
                    block_id::AIR => air += 1,
                    block_id::WATER => water += 1,
                    block_id::LAVA => lava += 1,
                    _ => solid += 1,
                }
            }
        }
        if air + water + lava > 0 {
            println!("{y} {air} {water} {lava}");
        }
    }
}
