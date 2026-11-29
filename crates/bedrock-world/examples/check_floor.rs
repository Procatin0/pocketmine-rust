use bedrock_world::block_id;
use bedrock_world::generator::vanilla::VanillaGenerator;

fn main() {
    let gen = VanillaGenerator::new(0);
    let chunk = gen.generate_chunk_internal(1, 0);
    println!("--- Floor Blocks under water (lx=8..15, lz=10..15) ---");
    for lz in 10..16 {
        let mut row = String::new();
        for lx in 8..16 {
            let mut solid_y = -64;
            for y in (-64..63).rev() {
                let b = chunk.get_block(lx, y, lz);
                if b != block_id::WATER && b != block_id::AIR {
                    solid_y = y;
                    break;
                }
            }
            let b = chunk.get_block(lx, solid_y, lz);
            let name = match b {
                block_id::STONE => "Stone",
                block_id::DIRT => "Dirt",
                block_id::GRAVEL => "Gravel",
                block_id::SAND => "Sand",
                block_id::CLAY => "Clay",
                _ => "Other",
            };
            row.push_str(&format!("{:7}", name));
        }
        println!("{:2}: {}", lz, row);
    }
}
