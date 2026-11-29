use bedrock_world::block_id;
use bedrock_world::generator::vanilla::VanillaGenerator;
use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    let cx: i32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let cz: i32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);

    let gen = VanillaGenerator::new(0);
    let chunk = gen.generate_chunk_internal(cx, cz);

    println!("=== RUST GENERATOR (Seed 0, Chunk {}, {}) ===", cx, cz);
    println!("\n--- Surface Height Matrix ---");
    let header = (0..16).map(|x| format!("{:3}", x)).collect::<Vec<_>>().join("");
    println!("   {}", header);

    let mut heights = [[-64i32; 16]; 16];
    let mut surface_blocks = [[0u32; 16]; 16];

    for lz in 0..16 {
        for lx in 0..16 {
            let mut h = -64;
            let mut sb = block_id::AIR;
            for y in (-64..320).rev() {
                let b = chunk.get_block(lx, y, lz);
                if b != block_id::AIR {
                    h = y;
                    sb = b;
                    break;
                }
            }
            heights[lz][lx] = h;
            surface_blocks[lz][lx] = sb;
        }
        let row = (0..16).map(|lx| format!("{:3}", heights[lz][lx])).collect::<Vec<_>>().join("");
        println!("{:2} {}", lz, row);
    }

    println!("\n--- Surface Block Matrix ---");
    for lz in 0..16 {
        let mut row = String::new();
        for lx in 0..16 {
            let b = surface_blocks[lz][lx];
            let ch = match b {
                block_id::WATER => '~',
                block_id::GRASS_BLOCK => 'G',
                block_id::SAND => '.',
                block_id::GRAVEL => 'g',
                block_id::DIRT => 'D',
                block_id::OAK_LEAVES | block_id::BIRCH_LEAVES => 'L',
                block_id::OAK_LOG | block_id::BIRCH_LOG => 'T',
                _ => '#',
            };
            row.push(ch);
        }
        println!("{:2} {}", lz, row);
    }

    println!("\n--- Solid Terrain Height (Ignoring water/leaves) ---");
    println!("   {}", header);
    for lz in 0..16 {
        let mut row = String::new();
        for lx in 0..16 {
            let mut h = -64;
            for y in (-64..320).rev() {
                let b = chunk.get_block(lx, y, lz);
                if b != block_id::AIR && b != block_id::WATER && b != block_id::OAK_LEAVES && b != block_id::BIRCH_LEAVES && b != block_id::OAK_LOG && b != block_id::BIRCH_LOG {
                    h = y;
                    break;
                }
            }
            row.push_str(&format!("{:3}", h));
        }
        println!("{:2} {}", lz, row);
    }

    let mut cave_air_count = 0;
    let mut water_count = 0;
    let mut tree_count = 0;
    for lz in 0..16 {
        for lx in 0..16 {
            for y in -64..320 {
                let b = chunk.get_block(lx, y, lz);
                if y >= -60 && y < 55 && b == block_id::AIR {
                    cave_air_count += 1;
                }
                if b == block_id::WATER {
                    water_count += 1;
                }
                if b == block_id::OAK_LEAVES || b == block_id::BIRCH_LEAVES || b == block_id::OAK_LOG || b == block_id::BIRCH_LOG {
                    tree_count += 1;
                }
            }
        }
    }
    println!("\nCave Air Voxels (-60..55): {}", cave_air_count);
    println!("Water Voxels: {}", water_count);
    println!("Tree Voxels: {}", tree_count);
}
