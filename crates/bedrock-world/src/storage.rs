//! Pure-Rust Bedrock/PocketMine-compatible region disk world storage (`pmregion`).
//!
//! Layout inside `<world_dir>`:
//! - `level.dat` (plus `level.dat_old` backup) via [`crate::nbt_le::LevelDat`]
//! - `region/r.<rx>.<rz>.pmr` storing up to 32x32 chunks per file:
//!   - Bytes `0..8192`: 1024-entry `[offset: u32 LE, len: u32 LE]` table
//!     (`slot = (cz.rem_euclid(32) * 32) + cx.rem_euclid(32)`)
//!   - Bytes `8192..`: concatenated zlib-compressed `PMCK` chunk records
//!
//! Chunk record (`PMCK` v1):
//! - Magic `b"PMCK"` (4 bytes) + version `1u8`
//! - `populated: u8` (`0` or `1`)
//! - `biomes: [u8; 256]`
//! - `subchunk_count: u8` followed by sparse subchunks
//!   `(subchunk_index: u8, layer_count: u8, layers...)`
//! - Each layer stores its block palette as canonical `(name, properties as LE-NBT)`
//!   with raw `u32` runtime-ID fallback (`kind = 0`), `bits_per_block: u8`, and
//!   packed `words` (`u32 LE`)
//! - `tiles_blob` (`u32 LE` len + bytes) and `entities_blob` (`u32 LE` len + bytes)

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use parking_lot::Mutex;
use thiserror::Error;

use crate::block_id;
use crate::block_states::{self, Value as BlockStateValue};
use crate::chunk::{Chunk, TOTAL_SUBCHUNKS};
use crate::nbt_le::{read_le_nbt_at, write_le_nbt_to, LevelDat, NbtError, NbtTag};
use crate::paletted_block_array::PalettedBlockArray;
use crate::subchunk::SubChunk;

pub const CHUNK_RECORD_MAGIC: [u8; 4] = *b"PMCK";
pub const CHUNK_RECORD_VERSION: u8 = 1;

const REGION_DIM: i32 = 32;
const REGION_SLOTS: usize = 1024;
const REGION_HEADER_BYTES: usize = REGION_SLOTS * 8;
const MAX_DECOMPRESSED_CHUNK_BYTES: usize = 64 * 1024 * 1024;

const PALETTE_ENTRY_RAW: u8 = 0;
const PALETTE_ENTRY_CANONICAL: u8 = 1;

/// Errors returned by chunk codec and disk storage operations.
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("Storage I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid storage format: {0}")]
    InvalidFormat(String),
    #[error("NBT error: {0}")]
    Nbt(String),
}

impl From<NbtError> for StorageError {
    fn from(err: NbtError) -> Self {
        match err {
            NbtError::Io(e) => Self::Io(e),
            NbtError::InvalidFormat(msg) => Self::InvalidFormat(msg),
            NbtError::Nbt(msg) => Self::Nbt(msg),
        }
    }
}

/// Persisted representation of a single chunk column and its auxiliary blobs.
#[derive(Debug, Clone)]
pub struct PersistedChunk {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub chunk: Chunk,
    pub populated: bool,
    pub tiles_blob: Vec<u8>,
    pub entities_blob: Vec<u8>,
}

impl PersistedChunk {
    /// Creates a populated chunk record with empty tile/entity blobs.
    pub fn new(chunk_x: i32, chunk_z: i32, chunk: Chunk) -> Self {
        Self {
            chunk_x,
            chunk_z,
            chunk,
            populated: true,
            tiles_blob: Vec::new(),
            entities_blob: Vec::new(),
        }
    }
}

/// Serializes a [`PersistedChunk`] into an uncompressed `PMCK` v1 record.
pub fn encode_chunk_record(record: &PersistedChunk) -> Result<Vec<u8>, StorageError> {
    let mut out = Vec::with_capacity(4096);
    out.extend_from_slice(&CHUNK_RECORD_MAGIC);
    out.push(CHUNK_RECORD_VERSION);
    out.push(u8::from(record.populated));
    out.extend_from_slice(&record.chunk.biomes);

    let non_empty: Vec<(usize, &SubChunk)> = record
        .chunk
        .subchunks
        .iter()
        .enumerate()
        .filter(|(_, sc)| !sc.is_empty())
        .collect();

    out.push(non_empty.len() as u8);
    for (sc_idx, subchunk) in non_empty {
        let layer_count = u8::try_from(subchunk.layers.len()).map_err(|_| {
            StorageError::InvalidFormat(format!(
                "subchunk {sc_idx} layer count {} exceeds u8::MAX",
                subchunk.layers.len()
            ))
        })?;
        out.push(sc_idx as u8);
        out.push(layer_count);

        for layer in &subchunk.layers {
            encode_layer(&mut out, layer)?;
        }
    }

    write_blob(&mut out, &record.tiles_blob, "tiles_blob")?;
    write_blob(&mut out, &record.entities_blob, "entities_blob")?;
    Ok(out)
}

/// Decodes a `PMCK` v1 chunk record for `(chunk_x, chunk_z)`.
pub fn decode_chunk_record(
    data: &[u8],
    chunk_x: i32,
    chunk_z: i32,
) -> Result<PersistedChunk, StorageError> {
    let mut pos = 0usize;
    let magic = read_bytes(data, &mut pos, 4)?;
    if magic != CHUNK_RECORD_MAGIC {
        return Err(StorageError::InvalidFormat(format!(
            "invalid chunk magic {:?}, expected {:?}",
            magic, CHUNK_RECORD_MAGIC
        )));
    }
    let version = read_u8(data, &mut pos)?;
    if version != CHUNK_RECORD_VERSION {
        return Err(StorageError::InvalidFormat(format!(
            "unsupported chunk record version {version}"
        )));
    }
    let populated = match read_u8(data, &mut pos)? {
        0 => false,
        1 => true,
        other => {
            return Err(StorageError::InvalidFormat(format!(
                "invalid populated flag {other}"
            )))
        }
    };

    let biomes_slice = read_bytes(data, &mut pos, 256)?;
    let mut chunk = Chunk::new(1);
    chunk.biomes.copy_from_slice(biomes_slice);

    let subchunk_count = read_u8(data, &mut pos)? as usize;
    if subchunk_count > TOTAL_SUBCHUNKS {
        return Err(StorageError::InvalidFormat(format!(
            "subchunk count {subchunk_count} exceeds maximum {TOTAL_SUBCHUNKS}"
        )));
    }

    let mut seen = [false; TOTAL_SUBCHUNKS];
    for _ in 0..subchunk_count {
        let sc_idx = read_u8(data, &mut pos)? as usize;
        if sc_idx >= TOTAL_SUBCHUNKS {
            return Err(StorageError::InvalidFormat(format!(
                "subchunk index {sc_idx} out of range 0..{TOTAL_SUBCHUNKS}"
            )));
        }
        if seen[sc_idx] {
            return Err(StorageError::InvalidFormat(format!(
                "duplicate subchunk index {sc_idx}"
            )));
        }
        seen[sc_idx] = true;

        let layer_count = read_u8(data, &mut pos)? as usize;
        let mut layers = Vec::with_capacity(layer_count);
        for _ in 0..layer_count {
            layers.push(decode_layer(data, &mut pos)?);
        }
        chunk.subchunks[sc_idx] = SubChunk {
            default_block: block_id::AIR,
            layers,
        };
    }

    let tiles_blob = read_blob(data, &mut pos)?;
    let entities_blob = read_blob(data, &mut pos)?;

    if pos != data.len() {
        return Err(StorageError::InvalidFormat(format!(
            "trailing {} byte(s) in chunk record",
            data.len() - pos
        )));
    }

    Ok(PersistedChunk {
        chunk_x,
        chunk_z,
        chunk,
        populated,
        tiles_blob,
        entities_blob,
    })
}

fn encode_layer(out: &mut Vec<u8>, layer: &PalettedBlockArray) -> Result<(), StorageError> {
    let palette = layer.palette();
    let palette_len = u32::try_from(palette.len()).map_err(|_| {
        StorageError::InvalidFormat(format!("palette length {} exceeds u32::MAX", palette.len()))
    })?;
    out.extend_from_slice(&palette_len.to_le_bytes());

    for &runtime_id in palette {
        if let Some(name) = block_states::state_name(runtime_id) {
            out.push(PALETTE_ENTRY_CANONICAL);
            write_str_u16(out, name)?;
            let props = block_states::state_properties(runtime_id).unwrap_or(&[]);
            let compound = props_to_nbt(props);
            write_le_nbt_to(out, &compound)?;
        } else {
            out.push(PALETTE_ENTRY_RAW);
            out.extend_from_slice(&runtime_id.to_le_bytes());
        }
    }

    let bpb = layer.bits_per_block();
    out.push(bpb);
    let words = layer.words();
    let words_len = u32::try_from(words.len()).map_err(|_| {
        StorageError::InvalidFormat(format!("words length {} exceeds u32::MAX", words.len()))
    })?;
    out.extend_from_slice(&words_len.to_le_bytes());
    for &word in words {
        out.extend_from_slice(&word.to_le_bytes());
    }
    Ok(())
}

fn decode_layer(data: &[u8], pos: &mut usize) -> Result<PalettedBlockArray, StorageError> {
    let palette_len = read_u32_le(data, pos)? as usize;
    if palette_len == 0 || palette_len > PalettedBlockArray::SIZE {
        return Err(StorageError::InvalidFormat(format!(
            "invalid layer palette length {palette_len}"
        )));
    }
    let remaining = data.len().saturating_sub(*pos);
    if palette_len > remaining {
        return Err(StorageError::InvalidFormat(format!(
            "layer palette length {palette_len} exceeds remaining {remaining} bytes"
        )));
    }

    let mut palette = Vec::with_capacity(palette_len);
    for _ in 0..palette_len {
        let kind = read_u8(data, pos)?;
        let runtime_id = match kind {
            PALETTE_ENTRY_RAW => read_u32_le(data, pos)?,
            PALETTE_ENTRY_CANONICAL => {
                let name = read_str_u16(data, pos)?;
                let nbt = read_le_nbt_at(data, pos)?;
                let props = nbt_to_props(&nbt)?;
                block_states::network_id_with_properties(&name, &props).unwrap_or_else(|| {
                    tracing::warn!(
                        "Unknown canonical block '{name}' while decoding chunk; substituting air"
                    );
                    block_id::AIR
                })
            }
            other => {
                return Err(StorageError::InvalidFormat(format!(
                    "unknown palette entry kind {other}"
                )))
            }
        };
        palette.push(runtime_id);
    }

    let bits_per_block = read_u8(data, pos)?;
    let expected_words = PalettedBlockArray::words_count_for_bpb(bits_per_block).ok_or_else(|| {
        StorageError::InvalidFormat(format!("unsupported bits_per_block {bits_per_block}"))
    })?;
    if bits_per_block == 0 && palette.len() != 1 {
        return Err(StorageError::InvalidFormat(format!(
            "bits_per_block=0 requires 1 palette entry, got {}",
            palette.len()
        )));
    }

    let words_len = read_u32_le(data, pos)? as usize;
    if words_len != expected_words {
        return Err(StorageError::InvalidFormat(format!(
            "words length {words_len} does not match expected {expected_words} for bpb={bits_per_block}"
        )));
    }
    let word_bytes_len = words_len
        .checked_mul(4)
        .ok_or_else(|| StorageError::InvalidFormat("words byte length overflow".to_string()))?;
    let raw_words = read_bytes(data, pos, word_bytes_len)?;
    let mut words = Vec::with_capacity(words_len);
    for chunk in raw_words.chunks_exact(4) {
        words.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }

    Ok(PalettedBlockArray::from_raw(bits_per_block, words, palette))
}

fn props_to_nbt(props: &[(String, BlockStateValue)]) -> NbtTag {
    let entries = props
        .iter()
        .map(|(k, v)| (k.clone(), value_to_nbt(v)))
        .collect();
    NbtTag::Compound(entries)
}

fn value_to_nbt(value: &BlockStateValue) -> NbtTag {
    match value {
        BlockStateValue::Byte(v) => NbtTag::Byte(*v),
        BlockStateValue::Short(v) => NbtTag::Short(*v),
        BlockStateValue::Int(v) => NbtTag::Int(*v),
        BlockStateValue::Long(v) => NbtTag::Long(*v),
        BlockStateValue::Float(v) => NbtTag::Float(*v),
        BlockStateValue::Double(v) => NbtTag::Double(*v),
        BlockStateValue::String(v) => NbtTag::String(v.clone()),
        BlockStateValue::Compound(entries) => NbtTag::Compound(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), value_to_nbt(v)))
                .collect(),
        ),
    }
}

fn nbt_to_props(tag: &NbtTag) -> Result<Vec<(String, BlockStateValue)>, StorageError> {
    let entries = tag
        .as_compound()
        .ok_or_else(|| StorageError::Nbt("block state properties must be TAG_Compound".into()))?;
    entries
        .iter()
        .map(|(k, v)| Ok((k.clone(), nbt_to_value(v)?)))
        .collect()
}

fn nbt_to_value(tag: &NbtTag) -> Result<BlockStateValue, StorageError> {
    match tag {
        NbtTag::Byte(v) => Ok(BlockStateValue::Byte(*v)),
        NbtTag::Short(v) => Ok(BlockStateValue::Short(*v)),
        NbtTag::Int(v) => Ok(BlockStateValue::Int(*v)),
        NbtTag::Long(v) => Ok(BlockStateValue::Long(*v)),
        NbtTag::Float(v) => Ok(BlockStateValue::Float(*v)),
        NbtTag::Double(v) => Ok(BlockStateValue::Double(*v)),
        NbtTag::String(v) => Ok(BlockStateValue::String(v.clone())),
        NbtTag::Compound(entries) => {
            let children = entries
                .iter()
                .map(|(k, v)| Ok((k.clone(), nbt_to_value(v)?)))
                .collect::<Result<Vec<_>, StorageError>>()?;
            Ok(BlockStateValue::Compound(children))
        }
        other => Err(StorageError::Nbt(format!(
            "unsupported block property NBT tag type {}",
            other.type_id()
        ))),
    }
}

fn write_str_u16(out: &mut Vec<u8>, s: &str) -> Result<(), StorageError> {
    let len = u16::try_from(s.len()).map_err(|_| {
        StorageError::InvalidFormat(format!("string exceeds u16::MAX ({} bytes)", s.len()))
    })?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

fn write_blob(out: &mut Vec<u8>, blob: &[u8], label: &str) -> Result<(), StorageError> {
    let len = u32::try_from(blob.len()).map_err(|_| {
        StorageError::InvalidFormat(format!("{label} length {} exceeds u32::MAX", blob.len()))
    })?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(blob);
    Ok(())
}

fn read_bytes<'a>(data: &'a [u8], pos: &mut usize, len: usize) -> Result<&'a [u8], StorageError> {
    let end = pos
        .checked_add(len)
        .filter(|&end| end <= data.len())
        .ok_or_else(|| {
            StorageError::InvalidFormat(format!(
                "unexpected EOF reading {len} byte(s) at offset {}",
                *pos
            ))
        })?;
    let slice = &data[*pos..end];
    *pos = end;
    Ok(slice)
}

fn read_u8(data: &[u8], pos: &mut usize) -> Result<u8, StorageError> {
    Ok(read_bytes(data, pos, 1)?[0])
}

fn read_u16_le(data: &[u8], pos: &mut usize) -> Result<u16, StorageError> {
    let s = read_bytes(data, pos, 2)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(data: &[u8], pos: &mut usize) -> Result<u32, StorageError> {
    let s = read_bytes(data, pos, 4)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_str_u16(data: &[u8], pos: &mut usize) -> Result<String, StorageError> {
    let len = read_u16_le(data, pos)? as usize;
    let raw = read_bytes(data, pos, len)?;
    Ok(String::from_utf8_lossy(raw).into_owned())
}

fn read_blob(data: &[u8], pos: &mut usize) -> Result<Vec<u8>, StorageError> {
    let len = read_u32_le(data, pos)? as usize;
    Ok(read_bytes(data, pos, len)?.to_vec())
}

/// Pure-Rust region-based disk world provider (`pmregion`).
#[derive(Debug)]
pub struct RegionWorldProvider {
    world_dir: PathBuf,
    io_lock: Mutex<()>,
}

impl RegionWorldProvider {
    pub const PROVIDER_NAME: &'static str = "pmregion";

    /// Opens an existing world directory or creates its `region/` directory and
    /// default `level.dat` when neither `level.dat` nor `level.dat_old` exists.
    pub fn open_or_create(dir: impl AsRef<Path>) -> Result<Self, StorageError> {
        let world_dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(world_dir.join("region"))?;
        if !world_dir.join("level.dat").exists() && !world_dir.join("level.dat_old").exists() {
            LevelDat::default().save_to_dir(&world_dir)?;
        }
        Ok(Self {
            world_dir,
            io_lock: Mutex::new(()),
        })
    }

    /// Returns `true` if `dir` already contains a `pmregion` world layout
    /// (`level.dat` or `level.dat_old`, plus `region/`).
    pub fn exists_in_dir(dir: impl AsRef<Path>) -> bool {
        let dir = dir.as_ref();
        (dir.join("level.dat").is_file() || dir.join("level.dat_old").is_file())
            && dir.join("region").is_dir()
    }

    /// Root world directory managed by this provider.
    pub fn world_dir(&self) -> &Path {
        &self.world_dir
    }

    /// Provider identifier (`"pmregion"`).
    pub fn provider_name(&self) -> &'static str {
        Self::PROVIDER_NAME
    }

    /// Loads `<world_dir>/level.dat` (recovering from `level.dat_old` if needed).
    pub fn load_level_dat(&self) -> Result<LevelDat, StorageError> {
        let _guard = self.io_lock.lock();
        Ok(LevelDat::load_from_dir(&self.world_dir)?)
    }

    /// Atomically writes `<world_dir>/level.dat` with `level.dat_old` backup.
    pub fn save_level_dat(&self, level_dat: &LevelDat) -> Result<(), StorageError> {
        let _guard = self.io_lock.lock();
        Ok(level_dat.save_to_dir(&self.world_dir)?)
    }

    /// Returns `true` if chunk `(cx, cz)` has a saved entry in its region file.
    pub fn chunk_exists(&self, cx: i32, cz: i32) -> bool {
        let _guard = self.io_lock.lock();
        let (rx, rz) = region_coords(cx, cz);
        let slot = chunk_slot(cx, cz);
        let path = self.region_path(rx, rz);
        let Ok(mut file) = File::open(path) else {
            return false;
        };
        let Ok(meta) = file.metadata() else {
            return false;
        };
        let file_len = meta.len();
        if file_len < REGION_HEADER_BYTES as u64 {
            return false;
        }
        if file.seek(SeekFrom::Start((slot * 8) as u64)).is_err() {
            return false;
        }
        let mut entry = [0u8; 8];
        if file.read_exact(&mut entry).is_err() {
            return false;
        }
        let offset = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
        let len = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]);
        offset >= REGION_HEADER_BYTES as u32
            && len > 0
            && (offset as u64).saturating_add(len as u64) <= file_len
    }

    /// Loads and decodes chunk `(cx, cz)`, returning `Ok(None)` if absent.
    pub fn load_chunk(&self, cx: i32, cz: i32) -> Result<Option<PersistedChunk>, StorageError> {
        let _guard = self.io_lock.lock();
        let (rx, rz) = region_coords(cx, cz);
        let slot = chunk_slot(cx, cz);
        let path = self.region_path(rx, rz);
        if !path.exists() {
            return Ok(None);
        }

        let mut file = File::open(&path)?;
        let file_len = file.metadata()?.len();
        if file_len < REGION_HEADER_BYTES as u64 {
            return Err(StorageError::InvalidFormat(format!(
                "region file {} truncated ({file_len} bytes)",
                path.display()
            )));
        }

        file.seek(SeekFrom::Start((slot * 8) as u64))?;
        let mut entry = [0u8; 8];
        file.read_exact(&mut entry)?;
        let offset = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
        let len = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]);
        if offset == 0 && len == 0 {
            return Ok(None);
        }
        validate_region_entry(offset, len, file_len, &path, slot)?;

        file.seek(SeekFrom::Start(offset as u64))?;
        let mut compressed = vec![0u8; len as usize];
        file.read_exact(&mut compressed)?;

        let raw = zlib_decompress(&compressed)?;
        decode_chunk_record(&raw, cx, cz).map(Some)
    }

    /// Saves a single chunk atomically into its region file.
    pub fn save_chunk(&self, chunk: &PersistedChunk) -> Result<(), StorageError> {
        self.save_chunks(std::slice::from_ref(chunk))
    }

    /// Groups dirty chunks by region, zlib-compresses only dirty chunks, copies
    /// untouched region entries verbatim without recompressing, and writes each
    /// affected region atomically via `.pmr.tmp` -> rename.
    pub fn save_chunks(&self, chunks: &[PersistedChunk]) -> Result<(), StorageError> {
        if chunks.is_empty() {
            return Ok(());
        }

        let mut grouped: BTreeMap<(i32, i32), BTreeMap<usize, Vec<u8>>> = BTreeMap::new();
        for chunk in chunks {
            let (rx, rz) = region_coords(chunk.chunk_x, chunk.chunk_z);
            let slot = chunk_slot(chunk.chunk_x, chunk.chunk_z);
            let encoded = encode_chunk_record(chunk)?;
            let compressed = zlib_compress(&encoded)?;
            grouped
                .entry((rx, rz))
                .or_default()
                .insert(slot, compressed);
        }

        let _guard = self.io_lock.lock();
        std::fs::create_dir_all(self.world_dir.join("region"))?;

        for ((rx, rz), dirty_slots) in grouped {
            let region_path = self.region_path(rx, rz);
            let tmp_path = self.region_tmp_path(rx, rz);
            let existing = if region_path.exists() {
                let bytes = std::fs::read(&region_path)?;
                if bytes.len() < REGION_HEADER_BYTES {
                    return Err(StorageError::InvalidFormat(format!(
                        "region file {} truncated ({} bytes)",
                        region_path.display(),
                        bytes.len()
                    )));
                }
                Some(bytes)
            } else {
                None
            };

            let out = rebuild_region_buffer(existing.as_deref(), &region_path, |slot| {
                if let Some(dirty) = dirty_slots.get(&slot) {
                    return SlotAction::Replace(dirty.as_slice());
                }
                SlotAction::KeepExisting
            })?;

            write_region_atomic(&tmp_path, &region_path, &out)?;
        }

        Ok(())
    }

    /// Deletes chunk `(cx, cz)` from its region file while preserving all other
    /// chunks' compressed payloads without recompressing.
    pub fn delete_chunk(&self, cx: i32, cz: i32) -> Result<(), StorageError> {
        let _guard = self.io_lock.lock();
        let (rx, rz) = region_coords(cx, cz);
        let target_slot = chunk_slot(cx, cz);
        let region_path = self.region_path(rx, rz);
        if !region_path.exists() {
            return Ok(());
        }

        let existing = std::fs::read(&region_path)?;
        if existing.len() < REGION_HEADER_BYTES {
            return Err(StorageError::InvalidFormat(format!(
                "region file {} truncated ({} bytes)",
                region_path.display(),
                existing.len()
            )));
        }

        let (offset, len) = read_table_entry(&existing, target_slot);
        if offset == 0 && len == 0 {
            return Ok(());
        }

        let out = rebuild_region_buffer(Some(&existing), &region_path, |slot| {
            if slot == target_slot {
                SlotAction::Delete
            } else {
                SlotAction::KeepExisting
            }
        })?;

        if out.len() == REGION_HEADER_BYTES {
            std::fs::remove_file(&region_path)?;
        } else {
            let tmp_path = self.region_tmp_path(rx, rz);
            write_region_atomic(&tmp_path, &region_path, &out)?;
        }

        Ok(())
    }

    /// Lists all saved `(chunk_x, chunk_z)` coordinates across all region files.
    pub fn list_saved_chunks(&self) -> Vec<(i32, i32)> {
        let _guard = self.io_lock.lock();
        let region_dir = self.world_dir.join("region");
        let Ok(entries) = std::fs::read_dir(region_dir) else {
            return Vec::new();
        };

        let mut chunks = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some((rx, rz)) = parse_region_filename(name) else {
                continue;
            };
            let Ok(mut file) = File::open(&path) else {
                continue;
            };
            let Ok(meta) = file.metadata() else {
                continue;
            };
            let file_len = meta.len();
            if file_len < REGION_HEADER_BYTES as u64 {
                continue;
            }
            let mut header = vec![0u8; REGION_HEADER_BYTES];
            if file.read_exact(&mut header).is_err() {
                continue;
            }
            for slot in 0..REGION_SLOTS {
                let (offset, len) = read_table_entry(&header, slot);
                if offset >= REGION_HEADER_BYTES as u32
                    && len > 0
                    && (offset as u64).saturating_add(len as u64) <= file_len
                {
                    chunks.push(slot_to_coords(rx, rz, slot));
                }
            }
        }

        chunks.sort_unstable();
        chunks
    }

    fn region_path(&self, rx: i32, rz: i32) -> PathBuf {
        self.world_dir
            .join("region")
            .join(format!("r.{rx}.{rz}.pmr"))
    }

    fn region_tmp_path(&self, rx: i32, rz: i32) -> PathBuf {
        self.world_dir
            .join("region")
            .join(format!("r.{rx}.{rz}.pmr.tmp"))
    }
}

enum SlotAction<'a> {
    KeepExisting,
    Replace(&'a [u8]),
    Delete,
}

fn rebuild_region_buffer<'a>(
    existing: Option<&'a [u8]>,
    region_path: &Path,
    mut action: impl FnMut(usize) -> SlotAction<'a>,
) -> Result<Vec<u8>, StorageError> {
    let mut out = vec![0u8; REGION_HEADER_BYTES];
    let existing_len = existing.map_or(0, |b| b.len() as u64);

    for slot in 0..REGION_SLOTS {
        let payload: Option<&[u8]> = match action(slot) {
            SlotAction::Replace(bytes) => Some(bytes),
            SlotAction::Delete => None,
            SlotAction::KeepExisting => {
                if let Some(existing_bytes) = existing {
                    let (offset, len) = read_table_entry(existing_bytes, slot);
                    if offset == 0 && len == 0 {
                        None
                    } else {
                        validate_region_entry(offset, len, existing_len, region_path, slot)?;
                        let start = offset as usize;
                        let end = start + len as usize;
                        Some(&existing_bytes[start..end])
                    }
                } else {
                    None
                }
            }
        };

        if let Some(bytes) = payload {
            let offset = u32::try_from(out.len()).map_err(|_| {
                StorageError::InvalidFormat("region file exceeded 4 GiB offset limit".to_string())
            })?;
            let len = u32::try_from(bytes.len()).map_err(|_| {
                StorageError::InvalidFormat("chunk compressed payload exceeded u32::MAX".to_string())
            })?;
            let base = slot * 8;
            out[base..base + 4].copy_from_slice(&offset.to_le_bytes());
            out[base + 4..base + 8].copy_from_slice(&len.to_le_bytes());
            out.extend_from_slice(bytes);
        }
    }

    Ok(out)
}

fn write_region_atomic(tmp_path: &Path, target_path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    {
        let mut file = File::create(tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(tmp_path, target_path)?;
    Ok(())
}

fn read_table_entry(header: &[u8], slot: usize) -> (u32, u32) {
    let base = slot * 8;
    let offset = u32::from_le_bytes([
        header[base],
        header[base + 1],
        header[base + 2],
        header[base + 3],
    ]);
    let len = u32::from_le_bytes([
        header[base + 4],
        header[base + 5],
        header[base + 6],
        header[base + 7],
    ]);
    (offset, len)
}

fn validate_region_entry(
    offset: u32,
    len: u32,
    file_len: u64,
    path: &Path,
    slot: usize,
) -> Result<(), StorageError> {
    let end = (offset as u64).checked_add(len as u64);
    if offset < REGION_HEADER_BYTES as u32
        || len == 0
        || end.is_none_or(|e| e > file_len)
    {
        return Err(StorageError::InvalidFormat(format!(
            "corrupt slot {slot} in {}: offset={offset}, len={len}, file_len={file_len}",
            path.display()
        )));
    }
    Ok(())
}

fn zlib_compress(raw: &[u8]) -> Result<Vec<u8>, StorageError> {
    let mut encoder = ZlibEncoder::new(Vec::with_capacity(raw.len() / 2), Compression::default());
    encoder.write_all(raw)?;
    Ok(encoder.finish()?)
}

fn zlib_decompress(compressed: &[u8]) -> Result<Vec<u8>, StorageError> {
    let decoder = ZlibDecoder::new(compressed);
    let mut limited = decoder.take(MAX_DECOMPRESSED_CHUNK_BYTES as u64 + 1);
    let mut raw = Vec::new();
    limited
        .read_to_end(&mut raw)
        .map_err(|e| StorageError::InvalidFormat(format!("zlib decompression failed: {e}")))?;
    if raw.len() > MAX_DECOMPRESSED_CHUNK_BYTES {
        return Err(StorageError::InvalidFormat(format!(
            "decompressed chunk record exceeded {MAX_DECOMPRESSED_CHUNK_BYTES} bytes"
        )));
    }
    Ok(raw)
}

#[inline]
fn region_coords(cx: i32, cz: i32) -> (i32, i32) {
    (cx.div_euclid(REGION_DIM), cz.div_euclid(REGION_DIM))
}

#[inline]
fn chunk_slot(cx: i32, cz: i32) -> usize {
    let lx = cx.rem_euclid(REGION_DIM) as usize;
    let lz = cz.rem_euclid(REGION_DIM) as usize;
    lz * (REGION_DIM as usize) + lx
}

#[inline]
fn slot_to_coords(rx: i32, rz: i32, slot: usize) -> (i32, i32) {
    let lx = (slot % (REGION_DIM as usize)) as i32;
    let lz = (slot / (REGION_DIM as usize)) as i32;
    (rx * REGION_DIM + lx, rz * REGION_DIM + lz)
}

fn parse_region_filename(name: &str) -> Option<(i32, i32)> {
    let inner = name.strip_prefix("r.")?.strip_suffix(".pmr")?;
    let (rx_str, rz_str) = inner.split_once('.')?;
    if rz_str.contains('.') {
        return None;
    }
    let rx = rx_str.parse::<i32>().ok()?;
    let rz = rz_str.parse::<i32>().ok()?;
    Some((rx, rz))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "bedrock_world_storage_{label}_{}_{}",
                std::process::id(),
                id
            ));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn canonical_block_palette_and_waterlogged_layers_roundtrip() {
        let mut chunk = Chunk::new(4); // FOREST
        for i in 0..256 {
            chunk.biomes[i] = (i % 25) as u8;
        }

        // Stairs with direction + upside-down property.
        let stairs = block_states::with_property(
            block_states::with_property(
                block_states::network_id("oak_stairs").expect("oak_stairs"),
                "weirdo_direction",
                "3",
            )
            .unwrap(),
            "upside_down_bit",
            "true",
        )
        .unwrap();

        // Door with facing + open_bit + upper_block_bit.
        let door = block_states::with_property(
            block_states::with_property(
                block_states::network_id("spruce_door").expect("spruce_door"),
                "minecraft:cardinal_direction",
                "east",
            )
            .unwrap(),
            "open_bit",
            "true",
        )
        .unwrap();

        // Redstone repeater with delay + direction.
        let repeater = block_states::with_property(
            block_states::with_property(
                block_states::network_id("unpowered_repeater").expect("repeater"),
                "repeater_delay",
                "3",
            )
            .unwrap(),
            "minecraft:cardinal_direction",
            "south",
        )
        .unwrap();

        // Non-canonical custom runtime ID fallback.
        let custom_id = 0x1357_9BDFu32;

        chunk.set_block(1, -60, 2, block_id::BEDROCK);
        chunk.set_block(3, 64, 4, stairs);
        chunk.set_block(5, 65, 6, door);
        chunk.set_block(7, 66, 8, repeater);
        chunk.set_block(9, 120, 10, custom_id);
        // Waterlogged seagrass (sets layer 0 = SEAGRASS and layer 1 = WATER).
        chunk.set_block(2, 62, 3, block_id::SEAGRASS);
        // Also manually waterlog stairs on layer 1.
        chunk.set_block_layer(3, 64, 4, 1, block_id::WATER);

        let persisted = PersistedChunk {
            chunk_x: -5,
            chunk_z: 12,
            chunk,
            populated: true,
            tiles_blob: vec![0x0A, 0x00, 0x00, 0x00],
            entities_blob: vec![1, 2, 3, 4, 5],
        };

        let encoded = encode_chunk_record(&persisted).expect("encode PMCK");
        assert_eq!(&encoded[0..4], b"PMCK");
        assert_eq!(encoded[4], CHUNK_RECORD_VERSION);

        let decoded = decode_chunk_record(&encoded, -5, 12).expect("decode PMCK");
        assert_eq!(decoded.chunk_x, -5);
        assert_eq!(decoded.chunk_z, 12);
        assert!(decoded.populated);
        assert_eq!(decoded.tiles_blob, persisted.tiles_blob);
        assert_eq!(decoded.entities_blob, persisted.entities_blob);
        assert_eq!(decoded.chunk.biomes, persisted.chunk.biomes);

        assert_eq!(decoded.chunk.get_block(1, -60, 2), block_id::BEDROCK);
        assert_eq!(decoded.chunk.get_block(3, 64, 4), stairs);
        assert_eq!(decoded.chunk.get_block_layer(3, 64, 4, 1), block_id::WATER);
        assert_eq!(decoded.chunk.get_block(5, 65, 6), door);
        assert_eq!(decoded.chunk.get_block(7, 66, 8), repeater);
        assert_eq!(decoded.chunk.get_block(9, 120, 10), custom_id);
        assert_eq!(decoded.chunk.get_block(2, 62, 3), block_id::SEAGRASS);
        assert_eq!(decoded.chunk.get_block_layer(2, 62, 3, 1), block_id::WATER);
        assert_eq!(decoded.chunk.get_block(0, 200, 0), block_id::AIR);
    }

    #[test]
    fn multi_region_and_negative_coordinate_persistence() {
        let dir = TempDir::new("multi_region");
        assert!(!RegionWorldProvider::exists_in_dir(&dir.0));

        let provider = RegionWorldProvider::open_or_create(&dir.0).expect("open_or_create");
        assert!(RegionWorldProvider::exists_in_dir(&dir.0));
        assert_eq!(provider.provider_name(), "pmregion");
        assert_eq!(provider.world_dir(), dir.0.as_path());

        let mut level = LevelDat::default();
        level.level_name = "Region Test".to_string();
        level.random_seed = 424242;
        provider.save_level_dat(&level).expect("save level.dat");
        assert_eq!(provider.load_level_dat().expect("load level.dat"), level);

        let coords: [(i32, i32); 6] = [
            (0, 0),
            (31, 31),
            (-1, -1),
            (-32, -32),
            (-33, 64),
            (65, -35),
        ];
        let mut to_save = Vec::new();
        for &(cx, cz) in &coords {
            let mut chunk = Chunk::new(1);
            chunk.set_block(0, 64, 0, block_id::STONE);
            chunk.set_block(15, -30, 15, block_id::DEEPSLATE);
            chunk.biomes[0] = (cx.rem_euclid(17) + cz.rem_euclid(11)) as u8;
            to_save.push(PersistedChunk {
                chunk_x: cx,
                chunk_z: cz,
                chunk,
                populated: cx >= 0,
                tiles_blob: vec![cx as u8],
                entities_blob: vec![cz as u8],
            });
        }

        provider.save_chunks(&to_save).expect("save batch");

        // Verify region files exist for expected negative/positive region coordinates.
        assert!(dir.0.join("region").join("r.0.0.pmr").is_file());
        assert!(dir.0.join("region").join("r.-1.-1.pmr").is_file());
        assert!(dir.0.join("region").join("r.-2.2.pmr").is_file());
        assert!(dir.0.join("region").join("r.2.-2.pmr").is_file());

        let mut expected_sorted = coords.to_vec();
        expected_sorted.sort_unstable();
        assert_eq!(provider.list_saved_chunks(), expected_sorted);

        for &(cx, cz) in &coords {
            assert!(provider.chunk_exists(cx, cz));
            let loaded = provider
                .load_chunk(cx, cz)
                .expect("load_chunk")
                .expect("chunk present");
            assert_eq!(loaded.chunk_x, cx);
            assert_eq!(loaded.chunk_z, cz);
            assert_eq!(loaded.populated, cx >= 0);
            assert_eq!(loaded.chunk.get_block(0, 64, 0), block_id::STONE);
            assert_eq!(loaded.chunk.get_block(15, -30, 15), block_id::DEEPSLATE);
            assert_eq!(loaded.tiles_blob, vec![cx as u8]);
            assert_eq!(loaded.entities_blob, vec![cz as u8]);
        }

        assert!(!provider.chunk_exists(1, 1));
        assert!(provider.load_chunk(1, 1).expect("missing chunk").is_none());
    }

    #[test]
    fn partial_region_updates_preserve_untouched_compressed_bytes_and_delete_works() {
        let dir = TempDir::new("partial_update");
        let provider = RegionWorldProvider::open_or_create(&dir.0).expect("open");

        let mut c0 = Chunk::new(1);
        c0.fill_column(2, 3, -64, 64, block_id::STONE);
        let mut c1 = Chunk::new(2);
        c1.set_block(4, 70, 5, block_id::GRASS_BLOCK);

        provider
            .save_chunks(&[
                PersistedChunk::new(0, 0, c0.clone()),
                PersistedChunk::new(1, 0, c1.clone()),
            ])
            .expect("initial save");

        let region_path = dir.0.join("region").join("r.0.0.pmr");
        let initial_bytes = std::fs::read(&region_path).unwrap();
        let (off0, len0) = read_table_entry(&initial_bytes, chunk_slot(0, 0));
        let slot0_compressed_before =
            initial_bytes[off0 as usize..(off0 + len0) as usize].to_vec();

        // Update only (1, 0) and add (2, 0); (0, 0) must keep identical compressed bytes.
        let mut c1_updated = c1;
        c1_updated.set_block(4, 71, 5, block_id::OAK_LOG);
        let mut c2 = Chunk::new(3);
        c2.set_block(0, 64, 0, block_id::SAND);

        provider
            .save_chunks(&[
                PersistedChunk::new(1, 0, c1_updated),
                PersistedChunk::new(2, 0, c2),
            ])
            .expect("partial update");

        assert!(!dir.0.join("region").join("r.0.0.pmr.tmp").exists());

        let updated_bytes = std::fs::read(&region_path).unwrap();
        let (off0_after, len0_after) = read_table_entry(&updated_bytes, chunk_slot(0, 0));
        assert_eq!(len0_after, len0);
        assert_eq!(
            &updated_bytes[off0_after as usize..(off0_after + len0_after) as usize],
            slot0_compressed_before.as_slice()
        );

        assert_eq!(
            provider.load_chunk(1, 0).unwrap().unwrap().chunk.get_block(4, 71, 5),
            block_id::OAK_LOG
        );
        assert_eq!(
            provider.load_chunk(2, 0).unwrap().unwrap().chunk.get_block(0, 64, 0),
            block_id::SAND
        );

        // Delete (1, 0) while keeping (0, 0) and (2, 0) intact.
        provider.delete_chunk(1, 0).expect("delete (1, 0)");
        assert!(!provider.chunk_exists(1, 0));
        assert!(provider.load_chunk(1, 0).unwrap().is_none());
        assert_eq!(provider.list_saved_chunks(), vec![(0, 0), (2, 0)]);

        // Deleting remaining chunks removes the empty region file cleanly.
        provider.delete_chunk(0, 0).expect("delete (0, 0)");
        provider.delete_chunk(2, 0).expect("delete (2, 0)");
        assert!(provider.list_saved_chunks().is_empty());
        assert!(!region_path.exists());
    }

    #[test]
    fn empty_chunk_single_save_and_corrupt_record_errors() {
        let dir = TempDir::new("single_and_corrupt");
        let provider = RegionWorldProvider::open_or_create(&dir.0).expect("open");

        let empty = PersistedChunk {
            chunk_x: -7,
            chunk_z: 9,
            chunk: Chunk::new(12),
            populated: false,
            tiles_blob: Vec::new(),
            entities_blob: Vec::new(),
        };
        provider.save_chunk(&empty).expect("save_chunk");
        let loaded = provider
            .load_chunk(-7, 9)
            .expect("load")
            .expect("present");
        assert!(!loaded.populated);
        assert_eq!(loaded.chunk.biomes, [12; 256]);
        assert!(loaded.chunk.subchunks.iter().all(SubChunk::is_empty));

        assert!(decode_chunk_record(b"BAD!", 0, 0).is_err());
        assert!(decode_chunk_record(b"PMCK\x02", 0, 0).is_err());

        // Deleting a missing chunk is a no-op.
        provider.delete_chunk(999, -999).expect("delete absent");
    }
}
