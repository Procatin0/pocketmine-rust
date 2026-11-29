//! Vanilla 1.18+ / 26.3 Surface Rules (Clean-room implementation matching Java/Horizon).
//!
//! Replaces legacy PocketMine GroundCoverPopulator with authentic Minecraft Java / Horizon rules:
//! - Dry land (Y >= 63):
//!   - Top block: GRASS_BLOCK in plains, forest, taiga, jungle, savanna, swamp, meadow, etc.
//!   - Subsurface (3-4 blocks): DIRT.
//!   - Beaches / Deserts: SAND on top, SANDSTONE underneath.
//!   - Badlands: RED_SAND / RED_SANDSTONE bands.
//!   - Stony peaks / Windswept hills: STONE / GRAVEL.
//!   - River banks: lush GRASS_BLOCK right up to the water line (no artificial gravel/stone terraces).
//! - Underwater (Y < 63):
//!   - Fluid: WATER completely filled to SEA_LEVEL (Y = 63).
//!   - Floor: DIRT in rivers with sand/gravel patches, SAND/GRAVEL in oceans.
//! - Bedrock layer:
//!   - Y = -64: solid BEDROCK.
//!   - Y = -63..-61: deterministic noisy bedrock.

use crate::block_id;
use crate::chunk::Chunk;
use crate::generator::biome;
use crate::generator::java_density::WORLD_BOTTOM;
use crate::generator::random::Random;
use crate::generator::vanilla::SEA_LEVEL;

pub struct SurfaceRules {
    seed: u64,
}

impl SurfaceRules {
    pub fn new(seed: u64) -> Self {
        Self { seed }
    }

    /// Applies surface rules to the chunk.
    pub fn apply(&self, chunk: &mut Chunk, chunk_x: i32, chunk_z: i32) {
        let base_x = chunk_x * 16;
        let base_z = chunk_z * 16;

        for lx in 0..16 {
            let wx = base_x + lx as i32;
            for lz in 0..16 {
                let wz = base_z + lz as i32;
                let biome_id = chunk.biomes[lx * 16 + lz];

                // Column pseudo-random generator
                let col_seed = (self.seed as i64)
                    .wrapping_mul(6364136223846793005i64)
                    .wrapping_add((wx as i64).wrapping_mul(1442695040888963407i64))
                    .wrapping_add(wz as i64);
                let mut rng = Random::new(col_seed);

                // 1. Bottom Bedrock Layer (Y = -64..-60)
                chunk.set_block(lx, WORLD_BOTTOM, lz, block_id::BEDROCK);
                for y in (WORLD_BOTTOM + 1)..=(WORLD_BOTTOM + 3) {
                    let threshold = 4 - (y - WORLD_BOTTOM);
                    if rng.next_bounded_int(5) < threshold {
                        chunk.set_block(lx, y, lz, block_id::BEDROCK);
                    }
                }

                // 2. Find the natural terrain surface: the highest block that
                // is neither air, a fluid, nor a plant (the `OCEAN_FLOOR`
                // heightmap). Looking only for stone would find a cave floor
                // whenever a carver opened the column, which used to put water
                // inside caves during the refill below.
                let mut solid_y = WORLD_BOTTOM;
                for y in (WORLD_BOTTOM..320).rev() {
                    if blocks_motion(chunk.get_block(lx, y, lz)) {
                        solid_y = y;
                        break;
                    }
                }

                if solid_y == WORLD_BOTTOM {
                    // Deep abyss / void column, fill water if below sea level
                    for y in WORLD_BOTTOM..=SEA_LEVEL {
                        chunk.set_block(lx, y, lz, block_id::WATER);
                    }
                    continue;
                }

                // 3. Underwater Floor vs Dry Land Surface
                //
                // Water was already filled to sea level before the carvers ran
                // (`VanillaGenerator::generate_base_chunk`), so nothing is
                // refilled here: refilling after carving would flood caves
                // whose ceiling a carver removed, which Java does not do.
                if solid_y < SEA_LEVEL {
                    // Apply canonical Minecraft vanilla sea/river base floor material
                    let (floor_block, sub_block) = match biome_id {
                        biome::WARM_OCEAN | biome::LUKEWARM_OCEAN | biome::DEEP_LUKEWARM_OCEAN => {
                            (block_id::SAND, block_id::SANDSTONE)
                        }
                        biome::DEEP_OCEAN | biome::COLD_OCEAN | biome::DEEP_COLD_OCEAN => {
                            (block_id::GRAVEL, block_id::STONE)
                        }
                        // In Minecraft Java 1.18+ / 26.3, rivers, swamps, lakes and inland water
                        // have DIRT as the uniform base bed. Sand, Clay, and Gravel are placed
                        // as natural coherent disk features, NOT white noise.
                        _ => (block_id::DIRT, block_id::DIRT),
                    };

                    chunk.set_block(lx, solid_y, lz, floor_block);
                    for dy in 1..=3 {
                        let y = solid_y - dy;
                        if y > WORLD_BOTTOM
                            && (chunk.get_block(lx, y, lz) == block_id::STONE
                                || chunk.get_block(lx, y, lz) == block_id::DEEPSLATE)
                        {
                            chunk.set_block(lx, y, lz, sub_block);
                        }
                    }
                } else {
                    // Dry Land (solid_y >= SEA_LEVEL)
                    // Determine authentic Vanilla surface blocks by biome
                    let (top_block, sub_block) = match biome_id {
                        biome::DESERT | biome::BEACH => (block_id::SAND, block_id::SANDSTONE),
                        biome::SNOWY_BEACH => (block_id::SAND, block_id::DIRT),
                        biome::RIVER | biome::FROZEN_RIVER => {
                            (block_id::GRASS_BLOCK, block_id::DIRT)
                        }
                        biome::BADLANDS
                        | biome::ERODED_BADLANDS
                        | biome::WOODED_BADLANDS_PLATEAU
                        | biome::BADLANDS_PLATEAU => {
                            (block_id::RED_SAND, block_id::RED_SANDSTONE)
                        }
                        biome::STONY_PEAKS | biome::EXTREME_HILLS => {
                            (block_id::STONE, block_id::STONE)
                        }
                        biome::GRAVELLY_MOUNTAINS => (block_id::GRAVEL, block_id::STONE),
                        biome::SNOWY_SLOPES | biome::JAGGED_PEAKS | biome::FROZEN_PEAKS => {
                            (block_id::STONE, block_id::STONE)
                        }
                        biome::GIANT_TREE_TAIGA | biome::GIANT_SPRUCE_TAIGA => {
                            let p = rng.next_float();
                            if p < 0.45 {
                                (block_id::PODZOL, block_id::DIRT)
                            } else if p < 0.65 {
                                (block_id::COARSE_DIRT, block_id::DIRT)
                            } else {
                                (block_id::GRASS_BLOCK, block_id::DIRT)
                            }
                        }
                        // Default temperate & forest biomes: lush green grass on top, dirt underneath!
                        _ => (block_id::GRASS_BLOCK, block_id::DIRT),
                    };

                    chunk.set_block(lx, solid_y, lz, top_block);
                    let depth = 3 + (rng.next_bounded_int(2) as i32);
                    for dy in 1..=depth {
                        let y = solid_y - dy;
                        if y > WORLD_BOTTOM
                            && (chunk.get_block(lx, y, lz) == block_id::STONE
                                || chunk.get_block(lx, y, lz) == block_id::DEEPSLATE)
                        {
                            chunk.set_block(lx, y, lz, sub_block);
                        }
                    }
                }
            }
        }

        // 4. Authentic Minecraft Java disk features: disk_sand, disk_clay, disk_gravel
        // Stamps coherent, organic oval/circular patches of sand, clay and gravel into the dirt riverbed
        self.apply_underwater_disks(chunk, chunk_x, chunk_z);
    }

    /// Stamps the `minecraft:disk_sand`, `minecraft:disk_clay` and
    /// `minecraft:disk_gravel` placed features.
    ///
    /// Ported from `horizon-world/src/worldgen/disk.rs` with the pinned 26.3
    /// `data/minecraft/worldgen/{feature,placed_feature}/disk_*.json` values:
    ///
    /// | feature | count | radius | half_height | target |
    /// |---|---|---|---|---|
    /// | disk_sand | 3 | 2..=6 | 2 | dirt, grass_block |
    /// | disk_clay | 1 | 2..=3 | 1 | dirt, clay |
    /// | disk_gravel | 1 | 2..=5 | 2 | dirt, grass_block |
    ///
    /// Each position is drawn `in_square`, only runs where the column's
    /// `OCEAN_FLOOR_WG` cell holds water, and then walks from
    /// `origin_y + half_height` down to `origin_y - half_height - 1`,
    /// replacing target blocks inside the sampled radius. That yields the
    /// continuous dirt bed with coherent organic sand/clay/gravel patches of
    /// Java, instead of per-voxel noise.
    fn apply_underwater_disks(&self, chunk: &mut Chunk, chunk_x: i32, chunk_z: i32) {
        for nx in (chunk_x - 1)..=(chunk_x + 1) {
            for nz in (chunk_z - 1)..=(chunk_z + 1) {
                self.place_disk_feature(chunk, nx, nz, DiskKind::Sand, 3, 0);
                self.place_disk_feature(chunk, nx, nz, DiskKind::Clay, 1, 1);
                self.place_disk_feature(chunk, nx, nz, DiskKind::Gravel, 1, 2);
            }
        }
    }

    fn place_disk_feature(
        &self,
        chunk: &mut Chunk,
        origin_x: i32,
        origin_z: i32,
        kind: DiskKind,
        count: i32,
        index: u64,
    ) {
        let origin_min_x = origin_x * 16;
        let origin_min_z = origin_z * 16;
        for attempt in 0..count {
            let mut rng = Random::new(self.feature_seed(
                origin_x,
                origin_z,
                index * 16 + attempt as u64,
            ));
            // `in_square`: an independent position inside the origin chunk.
            let wx = origin_min_x + rng.next_range(0, 15);
            let wz = origin_min_z + rng.next_range(0, 15);
            let (radius_min, radius_max, half_height) = kind.shape();
            let radius = rng.next_range(radius_min, radius_max);
            Self::stamp_disk(
                chunk,
                origin_x,
                origin_z,
                wx,
                wz,
                radius,
                half_height,
                kind,
            );
        }
    }

    /// The `DiskFeature.place` traversal: a circular footprint whose columns
    /// descend through the target blocks around the origin height.
    #[allow(clippy::too_many_arguments)]
    fn stamp_disk(
        chunk: &mut Chunk,
        origin_x: i32,
        origin_z: i32,
        cx: i32,
        cz: i32,
        radius: i32,
        half_height: i32,
        kind: DiskKind,
    ) {
        let base_x = origin_x * 16;
        let base_z = origin_z * 16;
        // The features are applied for the 3x3 neighbourhood, so only the part
        // of the disk that falls in the target chunk is written here.
        let min_x = (cx - radius).max(base_x);
        let max_x = (cx + radius).min(base_x + 15);
        let min_z = (cz - radius).max(base_z);
        let max_z = (cz + radius).min(base_z + 15);
        if min_x > max_x || min_z > max_z {
            return;
        }
        let radius_sq = radius.wrapping_mul(radius);

        for wx in min_x..=max_x {
            let dx = wx - cx;
            let lx = (wx - base_x) as usize;
            for wz in min_z..=max_z {
                let dz = wz - cz;
                if dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz)) > radius_sq {
                    continue;
                }
                let lz = (wz - base_z) as usize;

                // `heightmap: OCEAN_FLOOR_WG` — first cell above the highest
                // motion-blocking block (fluids ignored), then the water test.
                let Some(origin_y) = ocean_floor_height(chunk, lx, lz) else {
                    continue;
                };
                if chunk.get_block(lx, origin_y, lz) != block_id::WATER {
                    continue;
                }

                let top = origin_y.wrapping_add(half_height);
                let bottom = origin_y.wrapping_sub(half_height).wrapping_sub(1);
                let mut y = top;
                while y > bottom {
                    if !(-64..320).contains(&y) {
                        y -= 1;
                        continue;
                    }
                    let current = chunk.get_block(lx, y, lz);
                    if kind.targets(current) {
                        // disk_sand's `rule_based` provider: sandstone when the
                        // cell below is air, sand otherwise.
                        let state = if kind == DiskKind::Sand
                            && y - 1 > WORLD_BOTTOM
                            && chunk.get_block(lx, y - 1, lz) == block_id::AIR
                        {
                            block_id::SANDSTONE
                        } else {
                            kind.block()
                        };
                        chunk.set_block(lx, y, lz, state);
                    }
                    y -= 1;
                }
            }
        }
    }

    /// `WorldgenRandom.setFeatureSeed`, mixed per (origin chunk, feature
    /// index) so every feature gets an independent, position-stable stream.
    fn feature_seed(&self, chunk_x: i32, chunk_z: i32, index: u64) -> i64 {
        let mut hash = self.seed ^ 0x9E37_79B9_7F4A_7C15;
        hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ (chunk_x as i64 as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
        hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ (chunk_z as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ index.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
        (hash ^ (hash >> 31)) as i64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiskKind {
    Sand,
    Clay,
    Gravel,
}

impl DiskKind {
    /// (radius min, radius max, half_height) from the configured feature JSON.
    fn shape(self) -> (i32, i32, i32) {
        match self {
            Self::Sand => (2, 6, 2),
            Self::Clay => (2, 3, 1),
            Self::Gravel => (2, 5, 2),
        }
    }

    fn block(self) -> u32 {
        match self {
            Self::Sand => block_id::SAND,
            Self::Clay => block_id::CLAY,
            Self::Gravel => block_id::GRAVEL,
        }
    }

    /// `target` in `disk_sand.json` / `disk_clay.json` / `disk_gravel.json`.
    fn targets(self, block: u32) -> bool {
        match self {
            Self::Sand | Self::Gravel => {
                block == block_id::DIRT || block == block_id::GRASS_BLOCK
            }
            Self::Clay => block == block_id::DIRT || block == block_id::CLAY,
        }
    }
}

/// `Heightmap.OCEAN_FLOOR_WG`: the first cell above the highest block that
/// blocks motion, ignoring fluids. `None` outside the chunk's build height.
fn ocean_floor_height(chunk: &Chunk, lx: usize, lz: usize) -> Option<i32> {
    for y in (-64..320).rev() {
        let block = chunk.get_block(lx, y, lz);
        if blocks_motion(block) {
            return Some(y + 1).filter(|&y| y < 320);
        }
    }
    None
}

/// `BlocksMotion`/`NOT_AIR` approximation for the heightmap: air, fluids,
/// water plants and leaves do not contribute to the ocean floor.
fn blocks_motion(block: u32) -> bool {
    block != block_id::AIR
        && block != block_id::WATER
        && block != block_id::LAVA
        && block != block_id::OAK_LEAVES
        && block != block_id::BIRCH_LEAVES
        && block != block_id::SPRUCE_LEAVES
        && block != block_id::SHORT_GRASS
        && block != block_id::TALL_GRASS
        && block != block_id::DANDELION
        && block != block_id::POPPY
        && !block_id::is_water_plant(block)
}
