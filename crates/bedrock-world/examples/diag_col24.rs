use bedrock_world::generator::java_biomes::JavaBiomes;
use bedrock_world::generator::java_density::{DensityRoot, TerrainDensity};

fn main() {
    let td = TerrainDensity::new(0);
    let biomes = JavaBiomes::new(0);

    let (x, y, z) = (24.0, 64.0, 0.0);
    let b = biomes.biome_at(24, 64, 0);
    println!("Biome at (24, 64, 0): id={}", b);

    // Let's test Y from 50 to 75 at (24, 0)
    println!("=== DENSITY COLUMN AT (x=24, z=0) ===");
    for test_y in 50..=75 {
        let d = td.density(x, test_y as f64, z);
        println!("y={:2}: density = {:+.6}", test_y, d);
    }
}
