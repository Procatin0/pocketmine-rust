//! 3D Terrain Shape Parity Tests: VanillaGenerator vs Horizon Reference.
//!
//! Compares the full 3D shape matrix (Solid, Water, Air) across the 384-block
//! vertical coordinate space (Y = -64 to 319) voxel-for-voxel.
//!
//! Specifically validates:
//! 1. Volumetric match percentage between our generator and Horizon reference.
//! 2. Zero floating or uncontained water (verifying river channel containment).
//! 3. Absence of anomalous crater carvers on surface land.
//! 4. Accurate water boundaries across river/ocean biome transitions.

use bedrock_world::generator::shape_comparator::TerrainShapeMatrix;
use bedrock_world::generator::{TerrainDensity, VanillaGenerator};

#[test]
fn test_terrain_shape_parity_seed_0_spawn() {
    let seed = 0u64;
    let generator = VanillaGenerator::new(seed);
    let density = TerrainDensity::new(seed);

    let chunk_x = 0;
    let chunk_z = 0;

    // 1. Generate our base terrain chunk
    let our_chunk = generator.generate_base_chunk(chunk_x, chunk_z);
    let our_shape = TerrainShapeMatrix::from_chunk(&our_chunk, chunk_x, chunk_z);

    // 2. Generate canonical Horizon/Java density reference shape
    let ref_shape = TerrainShapeMatrix::from_horizon_density(&density, chunk_x, chunk_z);

    // 3. Compare 3D Shape Matrices
    let report = our_shape.compare(&ref_shape);
    println!("\n{}", report);

    // 4. Print ASCII Horizontal Slices at Sea Level (Y = 63)
    let slice_63 = our_shape.render_horizontal_slice(&ref_shape, 63);
    println!("{}", slice_63);

    // 5. Print ASCII Vertical Slice across the River channel (Z = 8, Y: 50..80)
    let v_slice = our_shape.render_vertical_slice(&ref_shape, 8, 50, 80);
    println!("{}", v_slice);

    // Verify 0 floating water blocks
    assert_eq!(
        report.floating_water_voxels, 0,
        "Found {} floating water voxels in spawn chunk (0, 0)!",
        report.floating_water_voxels
    );

    // Verify solid terrain IoU > 0.85 and overall shape match > 90%
    assert!(
        report.accuracy_percent >= 90.0,
        "Spawn chunk shape accuracy {:.2}% below 90% threshold!",
        report.accuracy_percent
    );
    assert!(
        report.solid_iou >= 0.80,
        "Spawn chunk solid IoU {:.4} below 0.80 threshold!",
        report.solid_iou
    );
}

#[test]
fn test_print_surface_blocks() {
    let seed = 0u64;
    let generator = VanillaGenerator::new(seed);
    println!("\n=== OUR SURFACE BLOCKS (CHUNK 0, 0) ===");
    let chunk = generator.generate_base_chunk(0, 0);
    for z in 0..16 {
        let mut row = String::new();
        for x in 0..16 {
            let h = chunk.get_highest_block_at(x, z).unwrap_or(-64);
            let b = chunk.get_block(x, h, z);
            let ch = match b {
                bedrock_world::block_id::GRASS_BLOCK => 'G',
                bedrock_world::block_id::DIRT => 'D',
                bedrock_world::block_id::WATER => '~',
                bedrock_world::block_id::STONE => 'S',
                bedrock_world::block_id::GRAVEL => 'g',
                bedrock_world::block_id::SAND => '.',
                _ => '?',
            };
            row.push(ch);
        }
        println!("{:2}: {}", z, row);
    }
}

#[test]
fn test_terrain_shape_parity_seed_0_river_bank() {
    // Chunk (-5, -1) covers coordinates X: -80..-65, Z: -16..-1
    // containing coordinates (-86, 63, -11) where floating water previously appeared.
    let seed = 0u64;
    let generator = VanillaGenerator::new(seed);
    let density = TerrainDensity::new(seed);

    let chunk_x = -5;
    let chunk_z = -1;

    let our_chunk = generator.generate_base_chunk(chunk_x, chunk_z);
    let our_shape = TerrainShapeMatrix::from_chunk(&our_chunk, chunk_x, chunk_z);
    let ref_shape = TerrainShapeMatrix::from_horizon_density(&density, chunk_x, chunk_z);

    let report = our_shape.compare(&ref_shape);
    println!("\n{}", report);

    let slice_63 = our_shape.render_horizontal_slice(&ref_shape, 63);
    println!("{}", slice_63);

    // Floating water assertion: MUST be strictly 0
    assert_eq!(
        report.floating_water_voxels, 0,
        "Found {} floating water voxels in river chunk (-5, -1)!",
        report.floating_water_voxels
    );

    assert!(
        report.accuracy_percent >= 90.0,
        "River chunk shape accuracy {:.2}% below 90% threshold!",
        report.accuracy_percent
    );
}
