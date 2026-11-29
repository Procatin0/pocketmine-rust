use bedrock_world::generator::java_density::{DensityRoot, TerrainDensity};

fn main() {
    let density = TerrainDensity::with_root(0, DensityRoot::FinalDensity);
    let sloped = TerrainDensity::with_root(0, DensityRoot::SlopedCheese);

    // Let's sample Chunk (1, 0) grid points:
    // base_x = 16, base_z = 0
    println!("=== CHUNK (1, 0) DENSITY AT Y = 64 ===");
    for gz in 0..=4 {
        let wz = gz * 4;
        let mut row_final = Vec::new();
        let mut row_sloped = Vec::new();
        for gx in 0..=4 {
            let wx = 16 + gx * 4;
            let df = density.density(wx as f64, 64.0, wz as f64);
            let ds = sloped.density(wx as f64, 64.0, wz as f64);
            row_final.push(format!("{:+.3}", df));
            row_sloped.push(format!("{:+.3}", ds));
        }
        println!("gz={}: final  [{}]", gz, row_final.join(" "));
        println!("gz={}: sloped [{}]", gz, row_sloped.join(" "));
    }
}
