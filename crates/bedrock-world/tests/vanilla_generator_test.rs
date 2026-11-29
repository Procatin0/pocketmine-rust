use bedrock_world::block_id;
use bedrock_world::generator::{create_generator, VanillaGenerator};
use std::time::Instant;

#[test]
fn test_vanilla_generator_contract() {
    let gen = VanillaGenerator::new(0);
    println!("\n=== COMPARING BASE CHUNK vs FULL CHUNK SURFACE BLOCKS ===");
    let mut base_counts = std::collections::HashMap::new();
    let mut full_counts = std::collections::HashMap::new();

    for cz in -3..=3 {
        for cx in -3..=3 {
            let base_chunk = gen.generate_base_chunk(cx, cz);
            let full_chunk = gen.generate_chunk_internal(cx, cz);
            for x in 0..16 {
                for z in 0..16 {
                    let h_base = base_chunk.get_highest_block_at(x, z).unwrap_or(0);
                    let b_base = base_chunk.get_block(x, h_base, z);
                    *base_counts.entry(b_base).or_insert(0) += 1;

                    let h_full = full_chunk.get_highest_block_at(x, z).unwrap_or(0);
                    let b_full = full_chunk.get_block(x, h_full, z);
                    *full_counts.entry(b_full).or_insert(0) += 1;
                }
            }
        }
    }

    println!("--- BASE CHUNK (before cave carving & populators) ---");
    for (b, count) in &base_counts {
        println!("Block ID {:11}: count {}", b, count);
    }

    println!("\n--- FULL CHUNK (after cave carving & populators) ---");
    for (b, count) in &full_counts {
        println!("Block ID {:11}: count {}", b, count);
    }
}

#[test]
fn test_vanilla_generator_blocks_and_structure() {
    use bedrock_world::generator::java_density::{TerrainDensity, DensityRoot};

    let density = TerrainDensity::with_root(0, DensityRoot::FinalDensity);
    let val_sky = density.density(0.0, 260.0, 0.0);
    let val_ground = density.density(0.0, 50.0, 0.0);
    let val_bottom = density.density(0.0, -60.0, 0.0);
    println!("[TEST] final_density(0, 260, 0) = {}", val_sky);
    println!("[TEST] final_density(0, 50, 0) = {}", val_ground);
    println!("[TEST] final_density(0, -60, 0) = {}", val_bottom);
    assert!(val_sky < 0.0, "Sky must be air (negative density)");
    assert!(val_bottom > 0.0, "Bedrock layer must be solid (positive density)");

    let gen = VanillaGenerator::new(42);
    let chunk = gen.generate_base_chunk(0, 0);

    // Bedrock must be present at Y = -64
    for x in 0..16 {
        for z in 0..16 {
            assert_eq!(chunk.get_block(x, -64, z), bedrock_world::block_id::BEDROCK);
        }
    }

    // Verify presence of solid terrain
    let mut has_deepslate = false;
    let mut has_stone = false;
    let mut has_surface = false;

    for x in 0..16 {
        for z in 0..16 {
            if let Some(h) = chunk.get_highest_block_at(x, z) {
                if h >= -64 {
                    has_surface = true;
                }
            }
            // Check deep underground for deepslate (e.g. Y = -40)
            let b_under = chunk.get_block(x, -40, z);
            if b_under == bedrock_world::block_id::DEEPSLATE {
                has_deepslate = true;
            }
            // Check mid underground for stone (e.g. Y = 20)
            let b_mid = chunk.get_block(x, 20, z);
            if b_mid == bedrock_world::block_id::STONE {
                has_stone = true;
            }
        }
    }

    assert!(has_surface, "Chunk should have surface terrain");
    assert!(has_deepslate, "Chunk should contain deepslate under Y=0");
    assert!(has_stone, "Chunk should contain stone above Y=0");
}

#[test]
fn test_vanilla_generator_factory_and_speed() {
    let gen = create_generator("vanilla", 1337);
    assert_eq!(gen.generator_type(), 2);

    let start = Instant::now();
    let count = 10;
    for i in 0..count {
        let (subchunks, payload) = gen.generate_chunk(i, 0);
        assert!(subchunks > 0);
        assert!(!payload.is_empty());
    }
    let elapsed = start.elapsed();
    let per_chunk = elapsed / count as u32;
    println!("\n[BENCHMARK] VanillaGenerator: {:.2?} per chunk ({:.1} chunks/sec)", 
             per_chunk, count as f64 / elapsed.as_secs_f64());
}

#[test]
fn test_caves_and_decorators() {
    let gen = VanillaGenerator::new(12345);
    let chunk = gen.generate_chunk_internal(0, 0);

    // Verify presence of surface cover (grass or sand)
    let mut has_grass_or_sand = false;
    for x in 0..16 {
        for z in 0..16 {
            if let Some(h) = chunk.get_highest_block_at(x, z) {
                let top = chunk.get_block(x, h, z);
                if top == bedrock_world::block_id::GRASS_BLOCK 
                    || top == bedrock_world::block_id::SAND 
                    || top == bedrock_world::block_id::WATER 
                {
                    has_grass_or_sand = true;
                }
            }
        }
    }
    assert!(has_grass_or_sand, "Surface must have grass/sand/water ground cover");

    // Under dry land, subterranean hollow spaces must be AIR (caves), not solid WATER!
    for x in 0..16 {
        for z in 0..16 {
            if let Some(h) = chunk.get_highest_block_at(x, z) {
                let top = chunk.get_block(x, h, z);
                if top == bedrock_world::block_id::GRASS_BLOCK && h > 62 {
                    for y in 0..h {
                        let b = chunk.get_block(x, y, z);
                        // No water pockets inside solid dry land hills
                        assert_ne!(b, bedrock_world::block_id::WATER, "Underground land should not be flooded at ({}, {}, {})", x, y, z);
                    }
                }
            }
        }
    }
}

#[test]
fn test_trees_and_flora_generate_in_world() {
    use bedrock_world::block_id;

    let gen = VanillaGenerator::new(0);
    let mut total_tree_blocks = 0;
    let mut total_flora = 0;

    // Scan a 5x5 chunk area
    for cx in -2..=2 {
        for cz in -2..=2 {
            let chunk = gen.generate_chunk_internal(cx, cz);
            for x in 0..16 {
                for z in 0..16 {
                    for y in -64..320 {
                        let b = chunk.get_block(x, y, z);
                        if b == block_id::OAK_LOG 
                            || b == block_id::OAK_LEAVES 
                            || b == block_id::BIRCH_LOG 
                            || b == block_id::BIRCH_LEAVES 
                            || b == block_id::SPRUCE_LOG 
                            || b == block_id::SPRUCE_LEAVES 
                        {
                            total_tree_blocks += 1;
                        }
                        if b == block_id::SHORT_GRASS 
                            || b == block_id::DANDELION 
                            || b == block_id::POPPY 
                            || b == block_id::SEAGRASS 
                            || block_id::is_kelp(b) 
                        {
                            total_flora += 1;
                        }
                    }
                }
            }
        }
    }

    println!("[TEST] Total tree blocks in 5x5 chunks: {}", total_tree_blocks);
    println!("[TEST] Total flora blocks in 5x5 chunks: {}", total_flora);
    assert!(total_tree_blocks > 0, "Trees must generate across chunks!");
    assert!(total_flora > 0, "Flora (flowers, grass, kelp/seagrass) must generate across chunks!");

    // Test Ocean biome specifically for Kelp and Seagrass
    let mut ocean_flora = 0;
    let ocean_chunk = gen.generate_chunk_internal(0, 0); // chunk (0, 0) is RIVER (7)
    for x in 0..16 {
        for z in 0..16 {
            for y in -64..320 {
                let b = ocean_chunk.get_block(x, y, z);
                if b == block_id::SEAGRASS 
                    || b == block_id::SEAGRASS_DOUBLE_BOT 
                    || b == block_id::SEAGRASS_DOUBLE_TOP 
                    || block_id::is_kelp(b) 
                {
                    ocean_flora += 1;
                    // Verify waterlogging: Layer 1 must contain WATER!
                    let layer1 = ocean_chunk.get_block_layer(x, y, z, 1);
                    assert_eq!(layer1, block_id::WATER, "Underwater plant at ({}, {}, {}) must be waterlogged on Layer 1!", x, y, z);
                }
            }
        }
    }
    println!("[TEST] River/Water flora blocks in chunk (0,0): {}", ocean_flora);
    assert!(ocean_flora > 0, "River/Ocean chunk must have underwater flora (seagrass/kelp)!");
}

#[test]
fn test_no_adjacent_tree_trunks() {
    use bedrock_world::block_id;

    let gen = VanillaGenerator::new(0);
    let mut trunk_bases = Vec::new();

    // Scan chunks around X=416, Z=-42 (chunk cx=24..=28, cz=-5..=-1)
    for cx in 24..=28 {
        for cz in -5..=-1 {
            let chunk = gen.generate_chunk_internal(cx, cz);
            let base_x = cx * 16;
            let base_z = cz * 16;
            for x in 0..16 {
                for z in 0..16 {
                    for y in 60..120 {
                        let b = chunk.get_block(x, y, z);
                        if b == block_id::OAK_LOG || b == block_id::BIRCH_LOG || b == block_id::SPRUCE_LOG {
                            let below = chunk.get_block(x, y - 1, z);
                            // Trunk base is directly on dirt
                            if below == block_id::DIRT {
                                trunk_bases.push((base_x + x as i32, y, base_z + z as i32));
                            }
                        }
                    }
                }
            }
        }
    }

    println!("[TEST] Found {} tree trunks around X=416, Z=-42", trunk_bases.len());
    // Verify no two tree trunks are within distance < 3 blocks (no adjacent/double trunks)
    for i in 0..trunk_bases.len() {
        for j in (i + 1)..trunk_bases.len() {
            let (x1, y1, z1) = trunk_bases[i];
            let (x2, y2, z2) = trunk_bases[j];
            let dx = x1 - x2;
            let dz = z1 - z2;
            let dist_sq = dx * dx + dz * dz;
            let dy = (y1 - y2).abs();
            if dy < 8 {
                assert!(
                    dist_sq >= 9,
                    "Found touching/double tree trunks! Tree 1 at ({}, {}, {}), Tree 2 at ({}, {}, {}), dist_sq={}",
                    x1, y1, z1, x2, y2, z2, dist_sq
                );
            }
        }
    }
}
