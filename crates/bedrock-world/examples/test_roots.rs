use bedrock_world::generator::java_density::{DensityRoot, TerrainDensity};

fn main() {
    let td_sc = TerrainDensity::with_root(0, DensityRoot::SlopedCheese);
    let td_fd = TerrainDensity::with_root(0, DensityRoot::FinalDensity);

    println!("SlopedCheese at (0, 64, 0): {:.4}", td_sc.density(0.0, 64.0, 0.0));
    println!("FinalDensity at (0, 64, 0): {:.4}", td_fd.density(0.0, 64.0, 0.0));
}
