//! Deprecated legacy ground cover populator.
//!
//! Replaced by authentic Minecraft 1.18+ / 26.3 surface rules (`generator::surface_rules`).
//! This avoids artificial stone/gravel terraces along water shores and keeps lush grass.

use crate::chunk::Chunk;

pub struct GroundCoverPopulator;

impl GroundCoverPopulator {
    pub fn new(_seed: u64) -> Self {
        Self
    }

    /// No-op in modern world generation (handled by SurfaceRules).
    pub fn populate(&self, _chunk: &mut Chunk, _chunk_x: i32, _chunk_z: i32) {}
}
