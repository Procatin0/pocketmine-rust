//! Dump one column from Horizon's worldgen in the format the parity metrics read.
//!
//! `dump_horizon [cx] [cz] [--no-decorate]`: same sections as
//! `dump_chunk_0_0`, so `target/tmp/metrics.py` can score it against the Java
//! save unchanged.

use bedrock_world::block_states::state_name;
use bedrock_world::generator::horizon::HorizonGenerator;
use bedrock_world::generator::WorldGenerator;
use std::env;

fn name(id: u32) -> &'static str {
    state_name(id).unwrap_or("air")
}

fn is_tree(id: u32) -> bool {
    let n = name(id);
    n.contains("leaves") || n.contains("log")
}

fn skips_height(id: u32) -> bool {
    let n = name(id);
    n.contains("air") || n.contains("water") || n.contains("leaves") || n.contains("log") || n.contains("lava")
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let decorate = !args.iter().any(|a| a == "--no-decorate");
    let nums: Vec<i32> = args
        .iter()
        .filter_map(|a| a.parse().ok())
        .collect();
    let cx = *nums.first().unwrap_or(&0);
    let cz = *nums.get(1).unwrap_or(&0);

    let generator = HorizonGenerator::from_env(0).expect("horizon 26.3 resources");
    generator.set_decorates(decorate);
    let chunk = generator.generate_chunk_object(cx, cz);

    // `--at X Y Z`: the block at absolute world coordinates, for spot checks.
    if let Some(pos) = args.iter().position(|a| a == "--at") {
        let at: Vec<i32> = args[pos + 1..].iter().filter_map(|a| a.parse().ok()).collect();
        if at.len() == 3 {
            let (wx, wy, wz) = (at[0], at[1], at[2]);
            let local = generator.generate_chunk_object(wx >> 4, wz >> 4);
            let id = local.get_block((wx & 15) as usize, wy, (wz & 15) as usize);
            let above = local.get_block((wx & 15) as usize, wy + 1, (wz & 15) as usize);
            println!(
                "block at ({}, {}, {}): {} (above: {})",
                wx, wy, wz, name(id), name(above)
            );
        }
    }

    println!(
        "=== HORIZON GENERATOR (Seed 0, Chunk {}, {}) decorate={} ===",
        cx, cz, decorate
    );
    let header = (0..16).map(|x| format!("{:3}", x)).collect::<Vec<_>>().join("");

    println!("\n--- Surface Height Matrix ---");
    println!("   {}", header);
    let mut heights = [[-64i32; 16]; 16];
    let mut surface_blocks = [[0u32; 16]; 16];
    for lz in 0..16 {
        for lx in 0..16 {
            let mut h = -64;
            let mut sb = 0;
            for y in (-64..320).rev() {
                let b = chunk.get_block(lx, y, lz);
                if name(b) != "air" {
                    h = y;
                    sb = b;
                    break;
                }
            }
            heights[lz][lx] = h;
            surface_blocks[lz][lx] = sb;
        }
        let row = (0..16).map(|lx| format!("{:3}", heights[lz][lx])).collect::<Vec<_>>().join("");
        println!("{:2} {}", lz, row);
    }

    println!("\n--- Surface Block Matrix ---");
    for lz in 0..16 {
        let mut row = String::new();
        for lx in 0..16 {
            let ch = match name(surface_blocks[lz][lx]) {
                "water" => '~',
                "grass_block" => 'G',
                "sand" => '.',
                "gravel" => 'g',
                "dirt" => 'D',
                "air" => ' ',
                n if n.contains("leaves") || n.contains("log") => 'T',
                _ => '#',
            };
            row.push(ch);
        }
        println!("{:2} {}", lz, row);
    }

    println!("\n--- Solid Terrain Height (Ignoring water/leaves) ---");
    println!("   {}", header);
    for lz in 0..16 {
        let mut row = String::new();
        for lx in 0..16 {
            let mut h = -64;
            for y in (-64..320).rev() {
                let b = chunk.get_block(lx, y, lz);
                if !skips_height(b) {
                    h = y;
                    break;
                }
            }
            row.push_str(&format!("{:3}", h));
        }
        println!("{:2} {}", lz, row);
    }

    let mut cave_air = 0;
    let mut water = 0;
    let mut trees = 0;
    for lz in 0..16 {
        for lx in 0..16 {
            for y in -64..320 {
                let b = chunk.get_block(lx, y, lz);
                let n = name(b);
                if (-60..55).contains(&y) && n == "air" {
                    cave_air += 1;
                }
                if n == "water" {
                    water += 1;
                }
                if is_tree(b) {
                    trees += 1;
                }
            }
        }
    }
    println!("\nCave Air Voxels (-60..55): {}", cave_air);
    println!("Water Voxels: {}", water);
    println!("Tree Voxels: {}", trees);
}
