use bedrock_world::block_id;
use bedrock_world::generator::vanilla::VanillaGenerator;

fn main() {
    let gen = VanillaGenerator::new(0);

    // Image 1 is at (-86, 63, -11).
    // Let's inspect chunks (-6, -1), (-5, -1), (-6, 0), (-5, 0).
    for cz in [-1, 0] {
        for cx in [-6, -5] {
            let chunk = gen.generate_chunk_internal(cx, cz);
            println!("=== CHUNK ({}, {}) [X: {}..{}, Z: {}..{}] ===",
                cx, cz, cx * 16, cx * 16 + 15, cz * 16, cz * 16 + 15);
            
            // Print heights along the border between cx=-6 and cx=-5 (lx=15 of -6 vs lx=0 of -5)
            let mut water_count = 0;
            for lz in 0..16 {
                for lx in 0..16 {
                    if chunk.get_block(lx, 62, lz) == block_id::WATER {
                        water_count += 1;
                    }
                }
            }
            println!("Water at Y=62 count: {}/256", water_count);
        }
    }
}
