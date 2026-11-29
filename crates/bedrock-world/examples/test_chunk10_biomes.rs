use bedrock_world::generator::biome;
use bedrock_world::generator::java_biomes::JavaBiomes;

fn main() {
    let biomes = JavaBiomes::new(0);
    // Chunk (1, 0) -> base_x = 16, base_z = 0
    println!("=== RUST BIOMES FOR CHUNK (1, 0) ===");
    for qz in 0..4 {
        let mut row = Vec::new();
        for qx in 0..4 {
            let wx = 16 + qx * 4 + 2;
            let wz = 0 + qz * 4 + 2;
            let b = biomes.biome_at(wx, 64, wz);
            let name = match b {
                biome::RIVER => "river",
                biome::FOREST => "forest",
                biome::PLAINS => "plains",
                _ => "other",
            };
            row.push(format!("{:8}", name));
        }
        println!("{}", row.join(" "));
    }
}
