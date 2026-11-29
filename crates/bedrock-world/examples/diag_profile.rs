use bedrock_world::generator::java_density::{DensityRoot, TerrainDensity};

fn main() {
    let td = TerrainDensity::new(0);

    println!("=== DENSITY PROFILES AT wz=0, y=64 ===");
    println!("  wx  sloped_cheese(wx)  sloped_cheese(-wx)");
    for wx in 0..=32 {
        let d_pos = td.density(wx as f64, 64.0, 0.0);
        let d_neg = td.density(-(wx as f64), 64.0, 0.0);
        println!("{:4}  {:+.6}           {:+.6}", wx, d_pos, d_neg);
    }
}
