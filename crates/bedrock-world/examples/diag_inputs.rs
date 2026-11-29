use bedrock_world::generator::java_density::{DensityRoot, TerrainDensity};

fn main() {
    let d_offset = TerrainDensity::with_root(0, DensityRoot::Offset);
    let d_factor = TerrainDensity::with_root(0, DensityRoot::Factor);
    let d_jagged = TerrainDensity::with_root(0, DensityRoot::Jaggedness);
    let d_continents = TerrainDensity::with_root(0, DensityRoot::Continents);
    let d_erosion = TerrainDensity::with_root(0, DensityRoot::Erosion);
    let d_ridges = TerrainDensity::with_root(0, DensityRoot::Ridges);

    println!("=== DENSITY FUNCTIONS AT (wx=24, y=64, wz=0) ===");
    let (x, y, z) = (24.0, 64.0, 0.0);
    println!("continents: {:.5}", d_continents.density(x, y, z));
    println!("erosion:    {:.5}", d_erosion.density(x, y, z));
    println!("ridges:     {:.5}", d_ridges.density(x, y, z));
    println!("offset:     {:.5}", d_offset.density(x, y, z));
    println!("factor:     {:.5}", d_factor.density(x, y, z));
    println!("jaggedness: {:.5}", d_jagged.density(x, y, z));
}
