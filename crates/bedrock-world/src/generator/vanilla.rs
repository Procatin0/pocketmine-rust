//! High-Performance Vanilla 3D Terrain Generator (1.18+ / 26.3 Architecture).
//!
//! Implements the core architecture of Horizon / Vanilla Minecraft 26.3:
//! 1. 3D Density sampling on a 4x8x4 cell grid (5x5 horizontal, 49 vertical = 1,225 points).
//! 2. Fast trilinear interpolation into the voxel grid.
//! 3. Subchunk-level O(1) skipping (all air / all deepslate / all stone).
//! 4. 100% Pure Rust Vanilla Multi-Noise Biome sampling via `JavaBiomes` (26.3 / 1.18+ climate stack).
//! 5. Column-based surface and water placement (eliminates underground flooded caves).
//! 6. Full authentic Ground Cover surface rules (Grass, Dirt, Sand, Sandstone, Terracotta, Snow, Mountain Rock).
//! 7. 3D Cave carving through stone and deepslate layers.
//! 8. Biome-specific decorators with 3x3 neighborhood tree cross-border preservation and waterlogging.

use crate::block_id;
use crate::chunk::Chunk;
use crate::generator::biome;
use crate::generator::caves::{CavePopulator, LegacyRandom};
use crate::generator::java_biomes::JavaBiomes;
use crate::generator::java_density::{DensityRoot, TerrainDensity, WORLD_BOTTOM};
use crate::generator::manager::ChunkManager;
use crate::generator::populators::{
    OrePopulator, TallGrassPopulator, TreePopulator, TreeType, UnderwaterPopulator,
};
use crate::generator::random::Random;
use crate::generator::surface_rules::SurfaceRules;
use crate::generator::WorldGenerator;
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

pub const SEA_LEVEL: i32 = 62;
pub const CELL_SIZE_X: usize = 4;
pub const CELL_SIZE_Z: usize = 4;
pub const CELL_SIZE_Y: usize = 8;

pub const CELLS_X: usize = 4;
pub const CELLS_Z: usize = 4;
pub const CELLS_Y: usize = 48; // (320 - (-64)) / 8 = 48 cells

pub const GRID_X: usize = CELLS_X + 1; // 5
pub const GRID_Z: usize = CELLS_Z + 1; // 5
pub const GRID_Y: usize = CELLS_Y + 1; // 49

const COLUMN_CACHE_CAP: usize = 128;

#[derive(Default)]
struct ColumnCache {
    entries: HashMap<(i32, i32), Arc<Chunk>>,
    order: VecDeque<(i32, i32)>,
}

impl ColumnCache {
    fn get(&self, key: (i32, i32)) -> Option<Arc<Chunk>> {
        self.entries.get(&key).cloned()
    }

    fn insert(&mut self, key: (i32, i32), chunk: Arc<Chunk>, cap: usize) {
        if self.entries.insert(key, chunk).is_none() {
            self.order.push_back(key);
            while self.order.len() > cap {
                if let Some(oldest) = self.order.pop_front() {
                    self.entries.remove(&oldest);
                }
            }
        }
    }
}

/// A zero-allocation wrapper that adapts absolute world coordinates `(chunk_x << 4) + ...`
/// to local chunk coordinates `0..16`, preventing populators from silently discarding blocks.
/// Supports neighbor chunk block queries via density surface height for cross-chunk tree canopies.
pub struct ChunkWrapper<'a> {
    pub chunk: &'a mut Chunk,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub density: &'a TerrainDensity,
    pub height_cache: std::cell::Cell<Option<(i32, i32, i32)>>,
}

impl<'a> ChunkWrapper<'a> {
    pub fn new(chunk: &'a mut Chunk, chunk_x: i32, chunk_z: i32, density: &'a TerrainDensity) -> Self {
        Self {
            chunk,
            chunk_x,
            chunk_z,
            density,
            height_cache: std::cell::Cell::new(None),
        }
    }

    fn neighbor_surface_height(&self, x: i32, z: i32) -> i32 {
        self.density.surface_height(x, z).unwrap_or(SEA_LEVEL)
    }
}

impl<'a> ChunkManager for ChunkWrapper<'a> {
    fn get_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        let lx = x - (self.chunk_x << 4);
        let lz = z - (self.chunk_z << 4);
        if (0..16).contains(&lx) && (0..16).contains(&lz) && (-64..320).contains(&y) {
            self.chunk.get_block(lx as usize, y, lz as usize)
        } else if (-64..320).contains(&y) {
            // For the trunk coordinate being tested, return ground below and air above
            if let Some((cx, cz, ch)) = self.height_cache.get() {
                if cx == x && cz == z {
                    return if y <= ch { block_id::GRASS_BLOCK } else { block_id::AIR };
                }
            }
            // For neighbor leaves/canopy check queries, return AIR so canopies can freely expand
            block_id::AIR
        } else {
            block_id::AIR
        }
    }

    fn set_block_at(&mut self, x: i32, y: i32, z: i32, block: u32) {
        let lx = x - (self.chunk_x << 4);
        let lz = z - (self.chunk_z << 4);
        if (0..16).contains(&lx) && (0..16).contains(&lz) && (-64..320).contains(&y) {
            self.chunk.set_block(lx as usize, y, lz as usize, block);
        }
    }

    fn get_highest_block_at(&self, x: i32, z: i32) -> Option<i32> {
        let lx = x - (self.chunk_x << 4);
        let lz = z - (self.chunk_z << 4);
        if (0..16).contains(&lx) && (0..16).contains(&lz) {
            self.chunk.get_highest_block_at(lx as usize, lz as usize)
        } else {
            Some(self.neighbor_surface_height(x, z))
        }
    }
}

pub struct VanillaGenerator {
    seed: u64,
    density: TerrainDensity,
    java_biomes: JavaBiomes,
    spawn_pos: (i32, i32, i32),
    surface_rules: SurfaceRules,
    ore_populator: OrePopulator,
    emerald_ore: OrePopulator,
    tall_grass_plains: TallGrassPopulator,
    tall_grass_forest: TallGrassPopulator,
    tall_grass_taiga: TallGrassPopulator,
    underwater: UnderwaterPopulator,
    caves: CavePopulator,
    column_cache: Mutex<ColumnCache>,
}

struct TreeCandidate {
    priority: u64,
    tx: i32,
    tz: i32,
    ty: i32,
    tree_type: TreeType,
    seed: i64,
}

impl VanillaGenerator {
    pub fn new(seed: u64) -> Self {
        // DensityRoot::FinalDensity provides the complete 1.18+ / 26.3 Java density graph:
        // sloped_cheese relief, bottom/top slides, cave entrances, spaghetti 2D, noodle, and pillars.
        let density = TerrainDensity::with_root(seed, DensityRoot::FinalDensity);
        let java_biomes = JavaBiomes::new(seed);
        let surface_rules = SurfaceRules::new(seed);
        let ore_populator = OrePopulator::new_vanilla_3d();
        let emerald_ore = OrePopulator::new_emerald();

        let tall_grass_plains = TallGrassPopulator::new(12);
        let tall_grass_forest = TallGrassPopulator::new(4);
        let tall_grass_taiga = TallGrassPopulator::new(2);
        let underwater = UnderwaterPopulator;
        let caves = CavePopulator::new(seed as i64);

        let mut gen = Self {
            seed,
            density,
            java_biomes,
            spawn_pos: (0, SEA_LEVEL + 2, 0),
            surface_rules,
            ore_populator,
            emerald_ore,
            tall_grass_plains,
            tall_grass_forest,
            tall_grass_taiga,
            underwater,
            caves,
            column_cache: Mutex::new(ColumnCache::default()),
        };

        // Determine a safe spawn point on land above sea level (spiral search around 0,0)
        let mut spawn_pos = (8, SEA_LEVEL + 2, 8);
        'search: for r in 0i32..=12i32 {
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx.abs() != r && dz.abs() != r {
                        continue;
                    }
                    let wx = dx * 16 + 8;
                    let wz = dz * 16 + 8;
                    let b = gen.java_biomes.biome_at(wx, 64, wz);
                    if b != biome::OCEAN
                        && b != biome::DEEP_OCEAN
                        && b != biome::WARM_OCEAN
                        && b != biome::LUKEWARM_OCEAN
                        && b != biome::COLD_OCEAN
                        && b != biome::FROZEN_OCEAN
                        && b != biome::RIVER
                        && b != biome::FROZEN_RIVER
                    {
                        let base_chunk = gen.generate_base_chunk(dx, dz);
                        if let Some(h) = base_chunk.get_highest_block_at(8, 8) {
                            if h >= SEA_LEVEL + 1 {
                                spawn_pos = (wx, h + 1, wz);
                                break 'search;
                            }
                        }
                    }
                }
            }
        }
        gen.spawn_pos = spawn_pos;
        gen
    }

    /// Generates base terrain for a chunk using cell-based sampling and trilinear interpolation.
    pub fn generate_base_chunk(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        let base_x = chunk_x * 16;
        let base_z = chunk_z * 16;

        // 1. Biomes sampled natively via JavaBiomes on a 4x4 quart grid (BDS / Java vanilla parity)
        let dominant_biome = self.java_biomes.biome_at(base_x + 8, 64, base_z + 8);
        let mut chunk = Chunk::new(dominant_biome);

        for qx in 0..4 {
            for qz in 0..4 {
                let wx = base_x + (qx * 4 + 2) as i32;
                let wz = base_z + (qz * 4 + 2) as i32;
                let b = self.java_biomes.biome_at(wx, 64, wz);
                for dx in 0..4 {
                    for dz in 0..4 {
                        chunk.biomes[(qx * 4 + dx) * 16 + (qz * 4 + dz)] = b;
                    }
                }
            }
        }

        // 2. Coarse 3D Density Grid (5x5x49 points)
        let mut grid = [[[0.0f32; GRID_Y]; GRID_Z]; GRID_X];
        for gx in 0..GRID_X {
            let wx = (base_x + (gx * CELL_SIZE_X) as i32) as f64;
            for gz in 0..GRID_Z {
                let wz = (base_z + (gz * CELL_SIZE_Z) as i32) as f64;
                for gy in 0..GRID_Y {
                    let wy = (WORLD_BOTTOM + (gy * CELL_SIZE_Y) as i32) as f64;
                    grid[gx][gz][gy] = self.density.density(wx, wy, wz) as f32;
                }
            }
        }

        // 3. Subchunk-Level Evaluation with O(1) Skipping
        for sc in 0..24 {
            let gy_start = sc * 2;
            let gy_end = gy_start + 2;
            let sc_y_bottom = WORLD_BOTTOM + (sc as i32) * 16;
            let sc_y_top = sc_y_bottom + 15;

            let mut min_val = f32::INFINITY;
            let mut max_val = f32::NEG_INFINITY;
            for gx in 0..GRID_X {
                for gz in 0..GRID_Z {
                    for gy in gy_start..=gy_end {
                        let v = grid[gx][gz][gy];
                        if v < min_val {
                            min_val = v;
                        }
                        if v > max_val {
                            max_val = v;
                        }
                    }
                }
            }

            // O(1) Optimization: completely empty air above sea level
            if max_val < 0.0 && sc_y_bottom > SEA_LEVEL {
                continue;
            }

            // O(1) Optimization: solid deepslate underground
            if min_val > 0.0 && sc_y_top < 0 {
                chunk.subchunks[sc] = crate::subchunk::SubChunk::new(block_id::DEEPSLATE);
                continue;
            }

            // O(1) Optimization: solid stone
            if min_val > 0.0 && sc_y_top < (SEA_LEVEL - 8) {
                chunk.subchunks[sc] = crate::subchunk::SubChunk::new(block_id::STONE);
                continue;
            }

            // Active cell: interpolate voxels
            let sc_cell_y_start = sc * 2;
            for cell_y in sc_cell_y_start..(sc_cell_y_start + 2) {
                let y_base = WORLD_BOTTOM + (cell_y * CELL_SIZE_Y) as i32;

                for cell_x in 0..CELLS_X {
                    let x_base = cell_x * CELL_SIZE_X;

                    for cell_z in 0..CELLS_Z {
                        let z_base = cell_z * CELL_SIZE_Z;

                        let c000 = grid[cell_x][cell_z][cell_y];
                        let c100 = grid[cell_x + 1][cell_z][cell_y];
                        let c010 = grid[cell_x][cell_z][cell_y + 1];
                        let c110 = grid[cell_x + 1][cell_z][cell_y + 1];
                        let c001 = grid[cell_x][cell_z + 1][cell_y];
                        let c101 = grid[cell_x + 1][cell_z + 1][cell_y];
                        let c011 = grid[cell_x][cell_z + 1][cell_y + 1];
                        let c111 = grid[cell_x + 1][cell_z + 1][cell_y + 1];

                        for dx in 0..CELL_SIZE_X {
                            let tx = dx as f32 * (1.0 / CELL_SIZE_X as f32);
                            let x = x_base + dx;

                            let x00 = c000 + tx * (c100 - c000);
                            let x01 = c001 + tx * (c101 - c001);
                            let x10 = c010 + tx * (c110 - c010);
                            let x11 = c011 + tx * (c111 - c011);

                            for dz in 0..CELL_SIZE_Z {
                                let tz = dz as f32 * (1.0 / CELL_SIZE_Z as f32);
                                let z = z_base + dz;

                                let z0 = x00 + tz * (x01 - x00);
                                let z1 = x10 + tz * (x11 - x10);

                                for dy in 0..CELL_SIZE_Y {
                                    let ty = dy as f32 * (1.0 / CELL_SIZE_Y as f32);
                                    let y = y_base + dy as i32;

                                    let density = z0 + ty * (z1 - z0);
                                    if density > 0.0 {
                                        let b = if y < 0 {
                                            block_id::DEEPSLATE
                                        } else {
                                            block_id::STONE
                                        };
                                        chunk.set_block(x, y, z, b);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 3. Top-Down Water Placement (Oceans, Lakes & Rivers)
        // Fills natural river channels and ocean basins below sea level (Y <= 63)
        // ensuring completely smooth and continuous water surfaces with zero vertical cliffs.
        for x in 0..16 {
            for z in 0..16 {
                let natural_surface = chunk.get_highest_block_at(x, z).unwrap_or(WORLD_BOTTOM);
                if natural_surface < SEA_LEVEL {
                    for y in (natural_surface + 1)..=SEA_LEVEL {
                        chunk.set_block(x, y, z, block_id::WATER);
                    }
                }
            }
        }

        // 4. Caves & Underground Carvers (Authentic Java 1.18+ / 26.3 Carvers)
        self.caves.carve_chunk(&mut chunk, chunk_x, chunk_z);

        // 5. Vanilla Surface Rules (Grass, Dirt, Beaches, Underwater Floor & Bedrock)
        // Replaces legacy GroundCover and synthetic carvers with authentic Minecraft 1.18+ / Horizon rules.
        self.surface_rules.apply(&mut chunk, chunk_x, chunk_z);

        chunk
    }

    /// Generates a full chunk with populators (caves, ores, trees, flora, decorators).
    pub fn generate_chunk_internal(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        let mut chunk = self.generate_base_chunk(chunk_x, chunk_z);
        let base_x = chunk_x * 16;
        let base_z = chunk_z * 16;
        let dominant_biome = chunk.biomes[7 * 16 + 7];

        let mut random = Random::new(
            0x5f3759df ^ ((chunk_x as i64) << 16) ^ (chunk_z as i64) ^ (self.seed as i64),
        );

        // Wrap chunk so populators using absolute world coordinates correctly map to 0..16
        let mut wrapper = ChunkWrapper::new(&mut chunk, chunk_x, chunk_z, &self.density);

        // 1. 3D Ores Generation (Coal, Iron, Copper, Gold, Redstone, Diamond, Lapis, Gravel, Dirt)
        self.ore_populator
            .populate(&mut wrapper, chunk_x, chunk_z, &mut random);

        // 3. Biome-Specific Trees (Sampled over 3x3 neighbourhood with isolated seeds for seamless borders)
        self.populate_neighborhood_trees(&mut wrapper, chunk_x, chunk_z);

        // 4. Foliage, flowers and underwater decorations for the current chunk
        match dominant_biome {
            biome::PLAINS | biome::SUNFLOWER_PLAINS => {
                self.tall_grass_plains
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
                // Flower patches (Poppy & Dandelion)
                let flower_count = random.next_range(3, 7);
                for _ in 0..flower_count {
                    let fx = base_x + random.next_range(0, 15);
                    let fz = base_z + random.next_range(0, 15);
                    if let Some(hy) = wrapper.get_highest_block_at(fx, fz) {
                        if wrapper.get_block_at(fx, hy, fz) == block_id::GRASS_BLOCK {
                            let flower = if random.next_boolean() {
                                block_id::DANDELION
                            } else {
                                block_id::POPPY
                            };
                            wrapper.set_block_at(fx, hy + 1, fz, flower);
                        }
                    }
                }
            }
            biome::FOREST | biome::FLOWER_FOREST | biome::DARK_FOREST => {
                self.tall_grass_forest
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
                let flower_count = if dominant_biome == biome::FLOWER_FOREST {
                    16
                } else {
                    4
                };
                for _ in 0..flower_count {
                    let fx = base_x + random.next_range(0, 15);
                    let fz = base_z + random.next_range(0, 15);
                    if let Some(hy) = wrapper.get_highest_block_at(fx, fz) {
                        if wrapper.get_block_at(fx, hy, fz) == block_id::GRASS_BLOCK {
                            let flower = if random.next_boolean() {
                                block_id::DANDELION
                            } else {
                                block_id::POPPY
                            };
                            wrapper.set_block_at(fx, hy + 1, fz, flower);
                        }
                    }
                }
            }
            biome::BIRCH_FOREST | biome::TALL_BIRCH_FOREST => {
                self.tall_grass_forest
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
            }
            biome::TAIGA
            | biome::SNOWY_TAIGA
            | biome::GIANT_TREE_TAIGA
            | biome::GIANT_SPRUCE_TAIGA => {
                self.tall_grass_taiga
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
            }
            biome::SAVANNA | biome::SAVANNA_PLATEAU => {
                self.tall_grass_plains
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
            }
            biome::JUNGLE | biome::JUNGLE_EDGE | biome::BAMBOO_JUNGLE => {
                self.tall_grass_forest
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
            }
            biome::EXTREME_HILLS
            | biome::EXTREME_HILLS_EDGE
            | biome::WOODED_MOUNTAINS
            | biome::GRAVELLY_MOUNTAINS
            | biome::MEADOW
            | biome::GROVE
            | biome::SNOWY_SLOPES
            | biome::JAGGED_PEAKS
            | biome::FROZEN_PEAKS
            | biome::STONY_PEAKS => {
                self.emerald_ore
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
            }
            biome::OCEAN
            | biome::DEEP_OCEAN
            | biome::WARM_OCEAN
            | biome::LUKEWARM_OCEAN
            | biome::DEEP_LUKEWARM_OCEAN
            | biome::COLD_OCEAN
            | biome::DEEP_COLD_OCEAN
            | biome::FROZEN_OCEAN
            | biome::DEEP_FROZEN_OCEAN
            | biome::RIVER
            | biome::FROZEN_RIVER
            | biome::SWAMPLAND
            | biome::MANGROVE_SWAMP => {
                self.underwater
                    .populate(&mut wrapper, chunk_x, chunk_z, &mut random, dominant_biome);
            }
            _ => {
                // If it's a generic land biome, place foliage and occasional flowers
                if dominant_biome < 40 {
                    self.tall_grass_plains
                        .populate(&mut wrapper, chunk_x, chunk_z, &mut random);
                }
            }
        }

        chunk
    }

    fn populate_neighborhood_trees(&self, wrapper: &mut ChunkWrapper, chunk_x: i32, chunk_z: i32) {
        let target_min_x = chunk_x << 4;
        let target_max_x = target_min_x + 15;
        let target_min_z = chunk_z << 4;
        let target_max_z = target_min_z + 15;

        // Maximum canopy reach from trunk (Fancy Oaks can spread up to 6 blocks)
        const MAX_RADIUS: i32 = 6;
        let stamp_min_x = target_min_x - MAX_RADIUS;
        let stamp_max_x = target_max_x + MAX_RADIUS;
        let stamp_min_z = target_min_z - MAX_RADIUS;
        let stamp_max_z = target_max_z + MAX_RADIUS;

        // Collect all tree candidates in the 3x3 chunk neighborhood
        let mut candidates = Vec::new();

        for dx in -1..=1 {
            for dz in -1..=1 {
                let nx = chunk_x + dx;
                let nz = chunk_z + dz;
                let n_dominant_biome = self.java_biomes.biome_at((nx << 4) + 8, 64, (nz << 4) + 8);

                // Determine tree attempts for this chunk based on authentic vanilla rates
                let attempts = match n_dominant_biome {
                    biome::FOREST => 12,
                    biome::FLOWER_FOREST => 8,
                    biome::BIRCH_FOREST | biome::TALL_BIRCH_FOREST => 10,
                    biome::DARK_FOREST => 16,
                    biome::TAIGA | biome::SNOWY_TAIGA => 10,
                    biome::GIANT_TREE_TAIGA | biome::GIANT_SPRUCE_TAIGA => 12,
                    biome::SAVANNA | biome::SAVANNA_PLATEAU => 2,
                    biome::JUNGLE | biome::JUNGLE_EDGE => 14,
                    biome::EXTREME_HILLS | biome::WOODED_MOUNTAINS => 3,
                    biome::PLAINS | biome::SUNFLOWER_PLAINS => 1,
                    biome::MEADOW => 1,
                    _ => 0,
                };

                if attempts == 0 {
                    continue;
                }

                for i in 0..attempts {
                    // Isolated deterministic PRNG for this specific tree attempt
                    let attempt_seed = (self.seed as u64)
                        .wrapping_add((nx as u64).wrapping_mul(0x9E3779B9_7F4A7C15))
                        .wrapping_add((nz as u64).wrapping_mul(0xBF58476D_1CE4E5B9))
                        .wrapping_add((i as u64).wrapping_mul(0x94D049BB_133111EB));
                    let mut rng = Random::new(attempt_seed as i64);

                    if (n_dominant_biome == biome::PLAINS || n_dominant_biome == biome::SUNFLOWER_PLAINS)
                        && rng.next_bounded_int(10) != 0
                    {
                        continue;
                    }
                    if n_dominant_biome == biome::MEADOW && rng.next_bounded_int(20) != 0 {
                        continue;
                    }

                    let tx = (nx << 4) + rng.next_range(0, 15);
                    let tz = (nz << 4) + rng.next_range(0, 15);

                    let base_x = chunk_x * 16;
                    let base_z = chunk_z * 16;
                    // Trees from neighbor chunks that cannot reach current chunk boundaries are skipped
                    if nx != chunk_x || nz != chunk_z {
                        if tx < base_x - 3 || tx > base_x + 18 || tz < base_z - 3 || tz > base_z + 18 {
                            continue;
                        }
                    }

                    // Check exact biome at trunk point: never spawn trees in rivers, oceans, or beaches
                    let point_biome = self.java_biomes.biome_at(tx, 64, tz);
                    if matches!(
                        point_biome,
                        biome::RIVER
                            | biome::FROZEN_RIVER
                            | biome::OCEAN
                            | biome::DEEP_OCEAN
                            | biome::WARM_OCEAN
                            | biome::LUKEWARM_OCEAN
                            | biome::COLD_OCEAN
                            | biome::FROZEN_OCEAN
                            | biome::BEACH
                            | biome::SNOWY_BEACH
                            | biome::DESERT
                    ) {
                        continue;
                    }

                    // Ground height at trunk point: use local chunk height if within current chunk
                    let ty = if nx == chunk_x && nz == chunk_z {
                        let lx = (tx - base_x) as usize;
                        let lz = (tz - base_z) as usize;
                        wrapper.chunk.get_highest_block_at(lx, lz).unwrap_or(SEA_LEVEL)
                    } else {
                        self.density.surface_height(tx, tz).unwrap_or(SEA_LEVEL)
                    };
                    if ty < SEA_LEVEL {
                        continue; // Underwater, skip!
                    }

                    // Pick tree type and height deterministically
                    let (tree_type, _height) = match point_biome {
                        biome::TAIGA
                        | biome::SNOWY_TAIGA
                        | biome::GIANT_TREE_TAIGA
                        | biome::GIANT_SPRUCE_TAIGA => {
                            (TreeType::Spruce, rng.next_bounded_int(4) + 6)
                        }
                        biome::BIRCH_FOREST | biome::TALL_BIRCH_FOREST => {
                            let is_super = rng.next_bounded_int(39) == 0;
                            let mut h = rng.next_bounded_int(3) + 5;
                            if is_super {
                                h += 5;
                            }
                            (TreeType::Birch, h)
                        }
                        biome::MEADOW => {
                            // 100% Fancy Oak in meadows (matching canonical vanilla)
                            (TreeType::FancyOak, rng.next_bounded_int(5) + 8)
                        }
                        biome::PLAINS | biome::SUNFLOWER_PLAINS => {
                            // 33% Fancy Oak in plains (matching trees_plains.json)
                            if rng.next_bounded_int(3) == 0 {
                                (TreeType::FancyOak, rng.next_bounded_int(5) + 8)
                            } else {
                                (TreeType::Oak, rng.next_bounded_int(3) + 4)
                            }
                        }
                        biome::FOREST | biome::FLOWER_FOREST => {
                            // 15% Fancy Oak, 20% Birch, 65% Normal Oak (vanilla forest mix)
                            let roll = rng.next_bounded_int(100);
                            if roll < 15 {
                                (TreeType::FancyOak, rng.next_bounded_int(5) + 7)
                            } else if roll < 35 {
                                let is_super = rng.next_bounded_int(39) == 0;
                                let mut h = rng.next_bounded_int(3) + 5;
                                if is_super {
                                    h += 5;
                                }
                                (TreeType::Birch, h)
                            } else {
                                (TreeType::Oak, rng.next_bounded_int(3) + 4)
                            }
                        }
                        _ => {
                            if rng.next_bounded_int(10) == 0 {
                                (TreeType::FancyOak, rng.next_bounded_int(4) + 7)
                            } else {
                                (TreeType::Oak, rng.next_bounded_int(3) + 4)
                            }
                        }
                    };

                    candidates.push(TreeCandidate {
                        priority: attempt_seed,
                        tx,
                        tz,
                        ty,
                        tree_type,
                        seed: attempt_seed as i64,
                    });
                }
            }
        }

        // Deterministic sort by priority key (attempt_seed)
        candidates.sort_by_key(|c| c.priority);

        // Filter out candidates that violate minimum trunk distance (prevents fused trunks / double trees)
        let mut accepted: Vec<TreeCandidate> = Vec::with_capacity(candidates.len());
        for cand in candidates {
            let min_dist_sq = match cand.tree_type {
                TreeType::FancyOak => 16, // Fancy oaks require >= 4 blocks trunk separation
                _ => 8,                  // Normal trees require >= 3 blocks trunk separation (dx^2 + dz^2 >= 8)
            };
            let collides = accepted.iter().any(|other| {
                let dx = cand.tx - other.tx;
                let dz = cand.tz - other.tz;
                let dy = (cand.ty - other.ty).abs();
                (dx * dx + dz * dz < min_dist_sq) && dy < 6
            });
            if !collides {
                accepted.push(cand);
            }
        }

        // Stamp only accepted trees that can reach the target chunk
        for cand in accepted {
            if cand.tx >= stamp_min_x
                && cand.tx <= stamp_max_x
                && cand.tz >= stamp_min_z
                && cand.tz <= stamp_max_z
            {
                let mut rng = Random::new(cand.seed);
                self.stamp_tree_into_chunk(
                    wrapper,
                    target_min_x,
                    target_min_z,
                    cand.tx,
                    cand.ty,
                    cand.tz,
                    cand.tree_type,
                    0,
                    &mut rng,
                );
            }
        }
    }

    /// Grows one tree with Horizon's trunk/foliage placers.
    ///
    /// `ty` is the top block of the ground column, so the trunk base is
    /// `ty + 1`, exactly where vanilla's tree feature origin sits.
    fn stamp_tree_into_chunk(
        &self,
        wrapper: &mut ChunkWrapper,
        _target_min_x: i32,
        _target_min_z: i32,
        tx: i32,
        ty: i32,
        tz: i32,
        tree_type: TreeType,
        _height: i32,
        rng: &mut Random,
    ) {
        let populator = TreePopulator::new(tree_type, 0, 0);
        let mut java = LegacyRandom::new(rng.next_int() as i64);
        populator.grow(wrapper, tx, ty + 1, tz, &mut java);
    }

    fn cached_chunk(&self, chunk_x: i32, chunk_z: i32) -> Arc<Chunk> {
        let key = (chunk_x, chunk_z);
        if let Some(c) = self.column_cache.lock().get(key) {
            return c;
        }
        let chunk = Arc::new(self.generate_chunk_internal(chunk_x, chunk_z));
        self.column_cache
            .lock()
            .insert(key, Arc::clone(&chunk), COLUMN_CACHE_CAP);
        chunk
    }
}

impl WorldGenerator for VanillaGenerator {
    fn generator_type(&self) -> i32 {
        2 // DEFAULT / INFINITE
    }

    fn seed(&self) -> i64 {
        self.seed as i64
    }

    fn spawn_position(&self) -> (i32, i32, i32) {
        self.spawn_pos
    }

    fn player_position(&self) -> (f32, f32, f32) {
        (
            self.spawn_pos.0 as f32 + 0.5,
            self.spawn_pos.1 as f32 + 1.62,
            self.spawn_pos.2 as f32 + 0.5,
        )
    }

    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> (u32, Vec<u8>) {
        let chunk = self.cached_chunk(chunk_x, chunk_z);
        let dominant_biome = chunk.biomes[7 * 16 + 7];
        chunk.serialize_network_payload(dominant_biome)
    }

    fn generate_chunk_object(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        (*self.cached_chunk(chunk_x, chunk_z)).clone()
    }

    fn block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        let cx = x >> 4;
        let cz = z >> 4;
        let chunk = self.cached_chunk(cx, cz);
        let bx = (x & 15) as usize;
        let bz = (z & 15) as usize;
        chunk.get_block(bx, y, bz)
    }

    fn highest_block_at(&self, x: i32, z: i32) -> i32 {
        self.density.surface_height(x, z).unwrap_or(SEA_LEVEL)
    }
}
