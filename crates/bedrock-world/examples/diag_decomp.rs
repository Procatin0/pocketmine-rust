use bedrock_world::generator::java_blended_noise::BlendedNoise;
use bedrock_world::generator::java_density::TerrainDensity;

fn main() {
    let td = TerrainDensity::new(0);
    let blended = BlendedNoise::base_3d_noise(0);

    let x = 24.0;
    let y = 64.0;
    let z = 0.0;

    let b3d = blended.sample(x * 0.25, y * 0.125, z * 0.25);
    let sloped = td.density(x, y, z);

    println!("=== AT (x={}, y={}, z={}) ===", x, y, z);
    println!("base_3d_noise: {:.6}", b3d);
    println!("sloped_cheese: {:.6}", sloped);
    for name in ["continents", "erosion", "ridges", "ridges_folded", "offset", "factor", "jaggedness", "depth"] {
        if let Some(val) = td.eval_extra(name, x, y, z) {
            println!("{:14}: {:.6}", name, val);
        }
    }
}
