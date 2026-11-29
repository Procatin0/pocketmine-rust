//! Normal World Generator (Redirected to VanillaGenerator for authentic Minecraft 1.18+ / 26.3 generation).
//!
//! Legacy PocketMine Normal generator has been replaced by VanillaGenerator to achieve
//! 100% terrain shape parity with Java 26.3 / Horizon.

use crate::chunk::Chunk;
use crate::generator::structures::{self, StructurePosition};
use crate::generator::vanilla::VanillaGenerator;
use crate::generator::WorldGenerator;

pub struct NormalGenerator {
    inner: VanillaGenerator,
    seed: i64,
}

impl NormalGenerator {
    pub const SEA_LEVEL: i32 = 63;

    pub fn new(seed: i64) -> Self {
        Self {
            inner: VanillaGenerator::new(seed as u64),
            seed,
        }
    }

    pub fn generate_base_chunk(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        self.inner.generate_base_chunk(chunk_x, chunk_z)
    }

    pub fn generate_chunk_internal(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        self.inner.generate_chunk_internal(chunk_x, chunk_z)
    }

    pub fn structures_at(&self, chunk_x: i32, chunk_z: i32) -> Vec<StructurePosition> {
        structures::structure_positions_for_chunk(self.seed, chunk_x, chunk_z)
    }
}

impl WorldGenerator for NormalGenerator {
    fn generator_type(&self) -> i32 {
        self.inner.generator_type()
    }

    fn seed(&self) -> i64 {
        self.seed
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

    fn generate_chunk_with_edits(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        edits: &[(i32, i32, i32, u32)],
    ) -> (u32, Vec<u8>) {
        self.inner.generate_chunk_with_edits(chunk_x, chunk_z, edits)
    }
}
