use bedrock_world::block_id;
use bedrock_world::generator::vanilla::VanillaGenerator;

fn main() {
    let gen = VanillaGenerator::new(0);

    // Collect chunks (-2, -2), (-2, -1), (-1, -2), (-1, -1)
    let c_m2_m2 = gen.generate_chunk_internal(-2, -2);
    let c_m2_m1 = gen.generate_chunk_internal(-2, -1);
    let c_m1_m2 = gen.generate_chunk_internal(-1, -2);
    let c_m1_m1 = gen.generate_chunk_internal(-1, -1);

    let get_block = |wx: i32, wy: i32, wz: i32| -> u32 {
        let cx = wx >> 4;
        let cz = wz >> 4;
        let lx = (wx & 15) as usize;
        let lz = (wz & 15) as usize;
        let chunk = match (cx, cz) {
            (-2, -2) => &c_m2_m2,
            (-2, -1) => &c_m2_m1,
            (-1, -2) => &c_m1_m2,
            (-1, -1) => &c_m1_m1,
            _ => return block_id::AIR,
        };
        chunk.get_block(lx, wy, lz)
    };

    println!("Rust River Floor from X = -28 to -16, Z = -26 to -14:");
    for wz in -26..=-14 {
        let mut row = String::new();
        for wx in -28..=-16 {
            let mut floor_b = block_id::AIR;
            for y in (45..=62).rev() {
                let b = get_block(wx, y, wz);
                if b != block_id::AIR && b != block_id::WATER && !block_id::is_water_plant(b) {
                    floor_b = b;
                    break;
                }
            }
            let ch = match floor_b {
                block_id::DIRT => 'D',
                block_id::SAND => '.',
                block_id::CLAY => 'C',
                block_id::GRAVEL => 'g',
                block_id::GRASS_BLOCK => 'G',
                _ => '?',
            };
            row.push(ch);
        }
        println!("Z={:3}: {}", wz, row);
    }
}
