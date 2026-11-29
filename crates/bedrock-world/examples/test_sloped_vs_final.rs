use bedrock_world::generator::java_density::{DensityRoot, TerrainDensity};
use std::fs;

fn main() {
    let td_sloped = TerrainDensity::with_root(0, DensityRoot::SlopedCheese);
    let td_final = TerrainDensity::with_root(0, DensityRoot::FinalDensity);

    // Let's test the surface height of Chunk (1, 0) for both!
    println!("=== SURFACE HEIGHT TEST CHUNK (1, 0) ===");
    for lz in 0..16 {
        let mut row_sloped = Vec::new();
        let mut row_final = Vec::new();
        for lx in 0..16 {
            let wx = 16 + lx;
            let wz = lz;
            let mut hs = -64;
            for y in (-64..320).rev() {
                if td_sloped.density(wx as f64, y as f64, wz as f64) > 0.0 {
                    hs = y;
                    break;
                }
            }
            let mut hf = -64;
            for y in (-64..320).rev() {
                if td_final.density(wx as f64, y as f64, wz as f64) > 0.0 {
                    hf = y;
                    break;
                }
            }
            row_sloped.push(format!("{:2}", hs));
            row_final.push(format!("{:2}", hf));
        }
        println!("lz={:2}: sloped [{}] | final [{}]", lz, row_sloped.join(" "), row_final.join(" "));
    }
}
