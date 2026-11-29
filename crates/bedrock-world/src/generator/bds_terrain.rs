//! BDS Terrain Generator (Redirected to VanillaGenerator for authentic Minecraft 1.18+ / 26.3 generation).
//!
//! Replaces legacy synthetic splines and heuristic noise with VanillaGenerator / Horizon density graphs
//! to achieve genuine parity with Minecraft 1.18+ / 26.3.

use crate::chunk::Chunk;
use crate::generator::structures::{self, StructurePosition};
use crate::generator::vanilla::VanillaGenerator;
use crate::generator::WorldGenerator;

pub const BDS_SEA_LEVEL: i32 = 63;

pub struct BDSTerrain {
    inner: VanillaGenerator,
    seed: u64,
}

impl BDSTerrain {
    pub fn new(seed: u64) -> Self {
        Self {
            inner: VanillaGenerator::new(seed),
            seed,
        }
    }

    pub fn generate_base_chunk(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        self.inner.generate_base_chunk(chunk_x, chunk_z)
    }

    pub fn generate_chunk_internal(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        self.inner.generate_chunk_internal(chunk_x, chunk_z)
    }

    pub fn generate_region(
        &self,
        start_x: i32,
        start_z: i32,
        width: i32,
        depth: i32,
    ) -> Vec<((i32, i32), Chunk)> {
        self.inner.generate_region(start_x, start_z, width, depth)
    }

    pub fn biome_at(&self, x: i32, z: i32) -> u8 {
        self.inner.generate_base_chunk(x >> 4, z >> 4).biomes[((x & 15) as usize) * 16 + ((z & 15) as usize)]
    }

    pub fn biome_at_bds(&self, x: i32, z: i32) -> u8 {
        self.biome_at(x, z)
    }

    pub fn surface_height(&self, x: i32, z: i32) -> Option<i32> {
        let chunk = self.inner.generate_base_chunk(x >> 4, z >> 4);
        chunk.get_highest_block_at((x & 15) as usize, (z & 15) as usize)
    }

    pub fn structures_at(&self, chunk_x: i32, chunk_z: i32) -> Vec<StructurePosition> {
        structures::structure_positions_for_chunk(self.seed as i64, chunk_x, chunk_z)
    }
}

impl WorldGenerator for BDSTerrain {
    fn generator_type(&self) -> i32 {
        self.inner.generator_type()
    }

    fn seed(&self) -> i64 {
        self.seed as i64
    }

    fn spawn_position(&self) -> (i32, i32, i32) {
        self.inner.spawn_position()
    }

    fn player_position(&self) -> (f32, f32, f32) {
        self.inner.player_position()
    }

    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> (u32, Vec<u8>) {
        self.inner.generate_chunk(chunk_x, chunk_z)
    }

    fn generate_chunk_object(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        self.inner.generate_chunk_object(chunk_x, chunk_z)
    }

    fn block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.inner.block_at(x, y, z)
    }

    fn highest_block_at(&self, x: i32, z: i32) -> i32 {
        self.inner.highest_block_at(x, z)
    }

    fn generate_region(
        &self,
        start_x: i32,
        start_z: i32,
        width: i32,
        depth: i32,
    ) -> Vec<((i32, i32), Chunk)> {
        self.inner.generate_region(start_x, start_z, width, depth)
    }

    fn generate_chunk_with_edits(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        edits: &[(i32, i32, i32, u32)],
    ) -> (u32, Vec<u8>) {
        self.inner.generate_chunk_with_edits(chunk_x, chunk_z, edits)
    }
}
