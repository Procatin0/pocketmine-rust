//! In-memory Bedrock Chunk (16x16 with 24 subchunks from index -4 to 19, Y = -64..319).

use crate::block_id;
use crate::subchunk::SubChunk;
use bedrock_protocol::Writer;

pub const MIN_SUBCHUNK_INDEX: i32 = -4;
pub const MAX_SUBCHUNK_INDEX: i32 = 19;
pub const TOTAL_SUBCHUNKS: usize = (MAX_SUBCHUNK_INDEX - MIN_SUBCHUNK_INDEX + 1) as usize; // 24

#[derive(Debug, Clone)]
pub struct Chunk {
    pub subchunks: [SubChunk; TOTAL_SUBCHUNKS],
    pub biomes: [u8; 256],
}

impl Default for Chunk {
    fn default() -> Self {
        Self::new(1) // PLAINS
    }
}

impl Chunk {
    pub fn new(biome_id: u8) -> Self {
        Self {
            subchunks: std::array::from_fn(|_| SubChunk::empty()),
            biomes: [biome_id; 256],
        }
    }

    #[inline(always)]
    pub fn subchunk_index(y: i32) -> Option<usize> {
        let sc = (y >> 4) - MIN_SUBCHUNK_INDEX;
        if sc >= 0 && (sc as usize) < TOTAL_SUBCHUNKS {
            Some(sc as usize)
        } else {
            None
        }
    }

    #[inline(always)]
    pub fn get_block(&self, x: usize, y: i32, z: usize) -> u32 {
        if let Some(sc_idx) = Self::subchunk_index(y) {
            let by = (y & 15) as usize;
            let id = self.subchunks[sc_idx].get_block(x, by, z, 0);
            if id == 0 {
                block_id::AIR
            } else {
                id
            }
        } else {
            block_id::AIR
        }
    }

    #[inline(always)]
    pub fn set_block(&mut self, x: usize, y: i32, z: usize, id: u32) {
        if let Some(sc_idx) = Self::subchunk_index(y) {
            let by = (y & 15) as usize;
            self.subchunks[sc_idx].set_block(x, by, z, 0, id);
            if block_id::is_water_plant(id) {
                // In Bedrock edition, underwater plants (seagrass, kelp, sea pickle)
                // must be waterlogged: Layer 0 holds the plant, Layer 1 holds WATER.
                // Without Layer 1, Bedrock treats the block as air, creating visible air pockets.
                self.subchunks[sc_idx].set_block(x, by, z, 1, block_id::WATER);
            } else if self.subchunks[sc_idx].layers.len() > 1 {
                self.subchunks[sc_idx].set_block(x, by, z, 1, block_id::AIR);
            }
        }
    }

    #[inline(always)]
    pub fn set_block_layer(&mut self, x: usize, y: i32, z: usize, layer: usize, id: u32) {
        if let Some(sc_idx) = Self::subchunk_index(y) {
            let by = (y & 15) as usize;
            self.subchunks[sc_idx].set_block(x, by, z, layer, id);
        }
    }

    #[inline(always)]
    pub fn get_block_layer(&self, x: usize, y: i32, z: usize, layer: usize) -> u32 {
        if let Some(sc_idx) = Self::subchunk_index(y) {
            let by = (y & 15) as usize;
            self.subchunks[sc_idx].get_block(x, by, z, layer)
        } else {
            block_id::AIR
        }
    }

    /// Fills `y_start..=y_end` of column `(x, z)` with `id`.
    ///
    /// Same result as [`Self::set_block`] per cell, but resolves the palette
    /// entry once per subchunk instead of once per block; the terrain
    /// generator fills whole columns (stone up to the surface, then water), so
    /// this is the hot fill path.
    pub fn fill_column(&mut self, x: usize, z: usize, y_start: i32, y_end: i32, id: u32) {
        let mut y = y_start;
        while y <= y_end {
            let Some(sc_idx) = Self::subchunk_index(y) else {
                y = (y & !15) + 16;
                continue;
            };
            let by = (y & 15) as usize;
            let last = if (y_end >> 4) == (y >> 4) {
                (y_end & 15) as usize
            } else {
                15
            };
            self.subchunks[sc_idx].fill_column(x, z, by, last, 0, id);
            y = (y & !15) + 16;
        }
    }

    pub fn get_highest_block_at(&self, x: usize, z: usize) -> Option<i32> {
        for sc_idx in (0..TOTAL_SUBCHUNKS).rev() {
            if self.subchunks[sc_idx].is_empty() {
                continue;
            }
            let base_y = (sc_idx as i32 + MIN_SUBCHUNK_INDEX) * 16;
            for by in (0..16).rev() {
                let id = self.subchunks[sc_idx].get_block(x, by, z, 0);
                if id != 0 && id != block_id::AIR {
                    return Some(base_y + by as i32);
                }
            }
        }
        None
    }

    /// Serializes a 4x4x4 (64-entry) subchunk biome palette into Bedrock network format.
    pub fn write_biome_palette(writer: &mut Writer, biomes: &[u8; 64]) {
        let mut palette: Vec<u8> = Vec::with_capacity(4);
        for &b in biomes {
            if !palette.contains(&b) {
                palette.push(b);
            }
        }

        if palette.len() <= 1 {
            // bits_per_block = 0, is_runtime = 1 -> header = 1
            writer.write_byte(1);
            let id = palette.first().copied().unwrap_or(1);
            writer.write_var_i32(id as i32);
            return;
        }

        let bpb: usize = match palette.len() {
            2 => 1,
            3..=4 => 2,
            5..=8 => 3,
            9..=16 => 4,
            17..=32 => 5,
            _ => 6,
        };

        let entries_per_word = 32 / bpb;
        let word_count = (64 + entries_per_word - 1) / entries_per_word;
        let mut words = vec![0u32; word_count];
        let mask = (1u32 << bpb) - 1;

        for (i, &b) in biomes.iter().enumerate() {
            let p_idx = palette.iter().position(|&p| p == b).unwrap_or(0) as u32;
            let word_idx = i / entries_per_word;
            let bit_offset = (i % entries_per_word) * bpb;
            words[word_idx] |= (p_idx & mask) << bit_offset;
        }

        // Header: (bpb << 1) | 1
        writer.write_byte(((bpb as u8) << 1) | 1);
        for word in words {
            writer.write_u32_le(word);
        }
        writer.write_var_i32(palette.len() as i32);
        for &id in &palette {
            writer.write_var_i32(id as i32);
        }
    }

    /// Serializes chunk into Bedrock network format payload:
    /// - `subchunk_count` SubChunks (from -4 up to highest non-empty subchunk)
    /// - 24 Overworld Biome Palettes
    /// - 0 border blocks
    /// - 0 block entities
    ///
    /// Mirrors `ChunkSerializer::serializeFullChunk` /
    /// `ChunkSerializer::getSubChunkCount`: the count covers `-4` up to the
    /// top non-empty subchunk, and a fully empty column reports `0` (no
    /// subchunks are written, but the 24 biome palettes, 0 border blocks
    /// and the empty tiles section still follow, exactly like the
    /// reference). There is no minimum count; the old `.max(5)` floor is
    /// removed because a flat-world column already reports 5 on its own
    /// (subchunk 0 holds bedrock/dirt/grass).
    pub fn serialize_network_payload(&self, dominant_biome_id: u8) -> (u32, Vec<u8>) {
        let mut top_sc_idx = 0;
        let mut found_non_empty = false;
        for sc_idx in (0..TOTAL_SUBCHUNKS).rev() {
            if !self.subchunks[sc_idx].is_empty() {
                top_sc_idx = sc_idx;
                found_non_empty = true;
                break;
            }
        }

        let subchunk_count = if found_non_empty {
            (top_sc_idx + 1) as u32
        } else {
            0
        };

        let mut writer = Writer::new();
        for sc_idx in 0..(subchunk_count as usize) {
            let sc = &self.subchunks[sc_idx];
            if sc.is_empty() {
                writer.write_byte(8); // version 8
                writer.write_byte(0); // 0 layers
            } else {
                sc.serialize_network_to(&mut writer);
            }
        }

        // 24 Overworld Biome Palettes
        let mut sc_biomes = [dominant_biome_id; 64];
        for qx in 0..4 {
            for qz in 0..4 {
                let col_biome = self.biomes[(qx * 4 + 2) * 16 + (qz * 4 + 2)];
                for qy in 0..4 {
                    let idx = (qx << 4) | (qz << 2) | qy;
                    sc_biomes[idx] = col_biome;
                }
            }
        }
        for _ in 0..24 {
            Self::write_biome_palette(&mut writer, &sc_biomes);
        }

        // Border blocks: 0
        writer.write_byte(0);

        // Tiles as byte array (empty = varu length 0, like `writeByteArray`)
        writer.write_var_u32(0);

        (subchunk_count, writer.into_bytes().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_chunk_reports_zero_subchunks() {
        // `ChunkSerializer::getSubChunkCount` returns 0 for a fully empty
        // column; the payload still carries 24 biome palettes, the 0
        // border-block byte and no tiles.
        let chunk = Chunk::new(1);
        let (count, payload) = chunk.serialize_network_payload(1);
        assert_eq!(count, 0);
        // 24 * (header byte + var_i32 biome) + 1 border byte.
        assert_eq!(payload.len(), 24 * 2 + 1 + 1);
    }

    /// [`Chunk::fill_column`] must land exactly the same blocks as the
    /// per-block `set_block` loop it replaced, across subchunk borders and
    /// layers.
    #[test]
    fn fill_column_matches_set_block() {
        let mut filled = Chunk::new(1);
        let mut reference = Chunk::new(1);
        for x in 0..16usize {
            for z in 0..16usize {
                let top = 40 + (x * 7 + z * 3) as i32;
                filled.fill_column(x, z, 1, top, block_id::STONE);
                for y in 1..=top {
                    reference.set_block(x, y, z, block_id::STONE);
                }
            }
        }
        filled.fill_column(3, 5, 41, 80, block_id::WATER);
        for y in 41..=80 {
            reference.set_block(3, y, 5, block_id::WATER);
        }
        for x in 0..16usize {
            for z in 0..16usize {
                for y in 0..96 {
                    assert_eq!(
                        filled.get_block(x, y, z),
                        reference.get_block(x, y, z),
                        "block at ({x},{y},{z})"
                    );
                }
            }
        }
    }

    #[test]
    fn flat_column_reports_five_subchunks() {
        // Bedrock at Y=0 lives in subchunk 0 (index 4 from -4), so the
        // overworld count is 4 + 1 = 5, like the PM flat generator.
        let mut chunk = Chunk::new(1);
        chunk.set_block(0, 0, 0, block_id::BEDROCK);
        let (count, _) = chunk.serialize_network_payload(1);
        assert_eq!(count, 5);
    }
}
