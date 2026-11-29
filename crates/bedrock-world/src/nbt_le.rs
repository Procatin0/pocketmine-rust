//! Pure-Rust Bedrock Little-Endian NBT codec and `level.dat` persistence.
//!
//! Bedrock on-disk NBT differs from network NBT in that lengths and integers
//! are fixed little-endian values rather than zigzag varints:
//! - `TAG_Byte` (1): `i8`
//! - `TAG_Short` (2): `i16` LE
//! - `TAG_Int` (3): `i32` LE
//! - `TAG_Long` (4): `i64` LE
//! - `TAG_Float` (5): `f32` LE
//! - `TAG_Double` (6): `f64` LE
//! - `TAG_Byte_Array` (7): `i32` LE length + raw bytes
//! - `TAG_String` (8): `u16` LE byte length + UTF-8 bytes
//! - `TAG_List` (9): `u8` element type + `i32` LE count + payloads
//! - `TAG_Compound` (10): named entries terminated by `TAG_End` (0)
//! - `TAG_Int_Array` (11): `i32` LE count + `i32` LE elements
//!
//! Bedrock `level.dat` frames the root compound with an 8-byte header:
//! `storage_version: i32 LE` (`10`) + `payload_len: u32 LE` + root `TAG_Compound`.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use thiserror::Error;

pub const TAG_END: u8 = 0;
pub const TAG_BYTE: u8 = 1;
pub const TAG_SHORT: u8 = 2;
pub const TAG_INT: u8 = 3;
pub const TAG_LONG: u8 = 4;
pub const TAG_FLOAT: u8 = 5;
pub const TAG_DOUBLE: u8 = 6;
pub const TAG_BYTE_ARRAY: u8 = 7;
pub const TAG_STRING: u8 = 8;
pub const TAG_LIST: u8 = 9;
pub const TAG_COMPOUND: u8 = 10;
pub const TAG_INT_ARRAY: u8 = 11;

/// Current Bedrock `level.dat` container storage version.
pub const LEVEL_DAT_STORAGE_VERSION: i32 = 10;

const MAX_NBT_DEPTH: usize = 512;

/// Errors produced by Little-Endian NBT and `level.dat` operations.
#[derive(Debug, Error)]
pub enum NbtError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid level.dat format: {0}")]
    InvalidFormat(String),
    #[error("NBT codec error: {0}")]
    Nbt(String),
}

/// One Bedrock Little-Endian NBT value.
#[derive(Debug, Clone, PartialEq)]
pub enum NbtTag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<NbtTag>),
    Compound(Vec<(String, NbtTag)>),
    IntArray(Vec<i32>),
}

impl NbtTag {
    /// Returns the numeric NBT tag type ID for this variant.
    pub const fn type_id(&self) -> u8 {
        match self {
            Self::Byte(_) => TAG_BYTE,
            Self::Short(_) => TAG_SHORT,
            Self::Int(_) => TAG_INT,
            Self::Long(_) => TAG_LONG,
            Self::Float(_) => TAG_FLOAT,
            Self::Double(_) => TAG_DOUBLE,
            Self::ByteArray(_) => TAG_BYTE_ARRAY,
            Self::String(_) => TAG_STRING,
            Self::List(_) => TAG_LIST,
            Self::Compound(_) => TAG_COMPOUND,
            Self::IntArray(_) => TAG_INT_ARRAY,
        }
    }

    /// Returns compound entries if this tag is a `TAG_Compound`.
    pub fn as_compound(&self) -> Option<&[(String, NbtTag)]> {
        match self {
            Self::Compound(entries) => Some(entries.as_slice()),
            _ => None,
        }
    }

    /// Looks up a child entry by key if this tag is a `TAG_Compound`.
    pub fn get(&self, key: &str) -> Option<&NbtTag> {
        self.as_compound()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Byte(v) => Some(*v as i64),
            Self::Short(v) => Some(*v as i64),
            Self::Int(v) => Some(*v as i64),
            Self::Long(v) => Some(*v),
            _ => None,
        }
    }

    fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Byte(v) => Some(*v as i32),
            Self::Short(v) => Some(*v as i32),
            Self::Int(v) => Some(*v),
            Self::Long(v) => i32::try_from(*v).ok(),
            _ => None,
        }
    }

    fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Double(v) => Some(*v as f32),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Byte(v) => Some(*v != 0),
            Self::Int(v) => Some(*v != 0),
            Self::Short(v) => Some(*v != 0),
            _ => None,
        }
    }
}

/// Encodes a root Little-Endian NBT tag (type byte, empty root name, payload).
pub fn write_le_nbt(root: &NbtTag) -> Result<Vec<u8>, NbtError> {
    let mut out = Vec::with_capacity(64);
    write_le_nbt_to(&mut out, root)?;
    Ok(out)
}

/// Appends a root Little-Endian NBT tag (type byte, empty root name, payload) into `out`.
pub fn write_le_nbt_to(out: &mut Vec<u8>, root: &NbtTag) -> Result<(), NbtError> {
    out.push(root.type_id());
    write_le_string(out, "")?;
    write_payload(out, root, 0)
}

/// Decodes a root Little-Endian NBT tag, rejecting trailing unconsumed bytes.
pub fn read_le_nbt(bytes: &[u8]) -> Result<NbtTag, NbtError> {
    let mut pos = 0;
    let tag = read_le_nbt_at(bytes, &mut pos)?;
    if pos != bytes.len() {
        return Err(NbtError::Nbt(format!(
            "trailing {} byte(s) after root LE NBT tag",
            bytes.len() - pos
        )));
    }
    Ok(tag)
}

/// Decodes a root Little-Endian NBT tag starting at `*pos`, advancing `*pos`.
pub fn read_le_nbt_at(bytes: &[u8], pos: &mut usize) -> Result<NbtTag, NbtError> {
    let root_type = read_u8(bytes, pos)?;
    if root_type == TAG_END {
        return Err(NbtError::Nbt("unexpected TAG_End as root tag".to_string()));
    }
    let _root_name = read_le_string(bytes, pos)?;
    read_payload(bytes, pos, root_type, 0)
}

fn write_le_string(out: &mut Vec<u8>, s: &str) -> Result<(), NbtError> {
    let len = u16::try_from(s.len())
        .map_err(|_| NbtError::Nbt(format!("NBT string exceeds u16::MAX ({} bytes)", s.len())))?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

fn write_payload(out: &mut Vec<u8>, tag: &NbtTag, depth: usize) -> Result<(), NbtError> {
    if depth > MAX_NBT_DEPTH {
        return Err(NbtError::Nbt("NBT nesting depth exceeded".to_string()));
    }
    match tag {
        NbtTag::Byte(v) => out.push(*v as u8),
        NbtTag::Short(v) => out.extend_from_slice(&v.to_le_bytes()),
        NbtTag::Int(v) => out.extend_from_slice(&v.to_le_bytes()),
        NbtTag::Long(v) => out.extend_from_slice(&v.to_le_bytes()),
        NbtTag::Float(v) => out.extend_from_slice(&v.to_le_bytes()),
        NbtTag::Double(v) => out.extend_from_slice(&v.to_le_bytes()),
        NbtTag::ByteArray(bytes) => {
            let len = i32::try_from(bytes.len()).map_err(|_| {
                NbtError::Nbt(format!("ByteArray exceeds i32::MAX ({})", bytes.len()))
            })?;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(bytes);
        }
        NbtTag::String(s) => write_le_string(out, s)?,
        NbtTag::List(items) => {
            let elem_type = items.first().map(NbtTag::type_id).unwrap_or(TAG_END);
            let count = i32::try_from(items.len())
                .map_err(|_| NbtError::Nbt(format!("List exceeds i32::MAX ({})", items.len())))?;
            out.push(elem_type);
            out.extend_from_slice(&count.to_le_bytes());
            for item in items {
                if item.type_id() != elem_type {
                    return Err(NbtError::Nbt(format!(
                        "heterogeneous TAG_List: expected type {elem_type}, found {}",
                        item.type_id()
                    )));
                }
                write_payload(out, item, depth + 1)?;
            }
        }
        NbtTag::Compound(entries) => {
            for (name, value) in entries {
                out.push(value.type_id());
                write_le_string(out, name)?;
                write_payload(out, value, depth + 1)?;
            }
            out.push(TAG_END);
        }
        NbtTag::IntArray(values) => {
            let len = i32::try_from(values.len()).map_err(|_| {
                NbtError::Nbt(format!("IntArray exceeds i32::MAX ({})", values.len()))
            })?;
            out.extend_from_slice(&len.to_le_bytes());
            for v in values {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    Ok(())
}

fn read_slice<'a>(bytes: &'a [u8], pos: &mut usize, len: usize) -> Result<&'a [u8], NbtError> {
    let end = pos
        .checked_add(len)
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| {
            NbtError::Nbt(format!(
                "unexpected EOF reading {len} byte(s) at offset {}",
                *pos
            ))
        })?;
    let slice = &bytes[*pos..end];
    *pos = end;
    Ok(slice)
}

fn read_u8(bytes: &[u8], pos: &mut usize) -> Result<u8, NbtError> {
    Ok(read_slice(bytes, pos, 1)?[0])
}

fn read_i16_le(bytes: &[u8], pos: &mut usize) -> Result<i16, NbtError> {
    let s = read_slice(bytes, pos, 2)?;
    Ok(i16::from_le_bytes([s[0], s[1]]))
}

fn read_u16_le(bytes: &[u8], pos: &mut usize) -> Result<u16, NbtError> {
    let s = read_slice(bytes, pos, 2)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_i32_le(bytes: &[u8], pos: &mut usize) -> Result<i32, NbtError> {
    let s = read_slice(bytes, pos, 4)?;
    Ok(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_i64_le(bytes: &[u8], pos: &mut usize) -> Result<i64, NbtError> {
    let s = read_slice(bytes, pos, 8)?;
    Ok(i64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn read_le_string(bytes: &[u8], pos: &mut usize) -> Result<String, NbtError> {
    let len = read_u16_le(bytes, pos)? as usize;
    let raw = read_slice(bytes, pos, len)?;
    Ok(String::from_utf8_lossy(raw).into_owned())
}

fn read_payload(
    bytes: &[u8],
    pos: &mut usize,
    tag_type: u8,
    depth: usize,
) -> Result<NbtTag, NbtError> {
    if depth > MAX_NBT_DEPTH {
        return Err(NbtError::Nbt("NBT nesting depth exceeded".to_string()));
    }
    match tag_type {
        TAG_BYTE => Ok(NbtTag::Byte(read_u8(bytes, pos)? as i8)),
        TAG_SHORT => Ok(NbtTag::Short(read_i16_le(bytes, pos)?)),
        TAG_INT => Ok(NbtTag::Int(read_i32_le(bytes, pos)?)),
        TAG_LONG => Ok(NbtTag::Long(read_i64_le(bytes, pos)?)),
        TAG_FLOAT => {
            let bits = read_i32_le(bytes, pos)? as u32;
            Ok(NbtTag::Float(f32::from_bits(bits)))
        }
        TAG_DOUBLE => {
            let bits = read_i64_le(bytes, pos)? as u64;
            Ok(NbtTag::Double(f64::from_bits(bits)))
        }
        TAG_BYTE_ARRAY => {
            let len = read_i32_le(bytes, pos)?;
            if len < 0 {
                return Err(NbtError::Nbt(format!("negative ByteArray length {len}")));
            }
            let raw = read_slice(bytes, pos, len as usize)?;
            Ok(NbtTag::ByteArray(raw.to_vec()))
        }
        TAG_STRING => Ok(NbtTag::String(read_le_string(bytes, pos)?)),
        TAG_LIST => {
            let elem_type = read_u8(bytes, pos)?;
            let count = read_i32_le(bytes, pos)?;
            if count < 0 {
                return Err(NbtError::Nbt(format!("negative List length {count}")));
            }
            let count = count as usize;
            if count > 0 && elem_type == TAG_END {
                return Err(NbtError::Nbt(
                    "non-empty TAG_List cannot have TAG_End element type".to_string(),
                ));
            }
            let remaining = bytes.len().saturating_sub(*pos);
            if count > remaining {
                return Err(NbtError::Nbt(format!(
                    "TAG_List count {count} exceeds remaining {remaining} bytes"
                )));
            }
            let mut items = Vec::with_capacity(count);
            for _ in 0..count {
                items.push(read_payload(bytes, pos, elem_type, depth + 1)?);
            }
            Ok(NbtTag::List(items))
        }
        TAG_COMPOUND => {
            let mut entries = Vec::new();
            loop {
                let child_type = read_u8(bytes, pos)?;
                if child_type == TAG_END {
                    break;
                }
                let name = read_le_string(bytes, pos)?;
                let value = read_payload(bytes, pos, child_type, depth + 1)?;
                entries.push((name, value));
            }
            Ok(NbtTag::Compound(entries))
        }
        TAG_INT_ARRAY => {
            let count = read_i32_le(bytes, pos)?;
            if count < 0 {
                return Err(NbtError::Nbt(format!("negative IntArray length {count}")));
            }
            let count = count as usize;
            let byte_len = count.checked_mul(4).ok_or_else(|| {
                NbtError::Nbt("IntArray byte size overflow".to_string())
            })?;
            let raw = read_slice(bytes, pos, byte_len)?;
            let mut ints = Vec::with_capacity(count);
            for chunk in raw.chunks_exact(4) {
                ints.push(i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            Ok(NbtTag::IntArray(ints))
        }
        other => Err(NbtError::Nbt(format!("unsupported NBT tag type {other}"))),
    }
}

/// Bedrock `level.dat` metadata, matching Bedrock LE NBT fields and preserving
/// unrecognized Bedrock/BDS tags in [`LevelDat::extra_tags`].
#[derive(Debug, Clone, PartialEq)]
pub struct LevelDat {
    pub level_name: String,
    pub random_seed: i64,
    pub time: i64,
    pub current_tick: i64,
    pub spawn_x: i32,
    pub spawn_y: i32,
    pub spawn_z: i32,
    pub difficulty: i32,
    pub game_type: i32,
    pub generator: i32,
    pub generator_name: String,
    pub generator_options: String,
    pub rain_level: f32,
    pub lightning_level: f32,
    pub weather: i32,
    pub do_daylight_cycle: bool,
    pub auto_save: bool,
    pub auto_save_interval: i32,
    pub format_version: i32,
    pub extra_tags: Vec<(String, NbtTag)>,
}

impl Default for LevelDat {
    fn default() -> Self {
        Self {
            level_name: "world".to_string(),
            random_seed: 0,
            time: 0,
            current_tick: 0,
            spawn_x: 0,
            spawn_y: 64,
            spawn_z: 0,
            difficulty: 1,
            game_type: 0,
            generator: 1,
            generator_name: "default".to_string(),
            generator_options: String::new(),
            rain_level: 0.0,
            lightning_level: 0.0,
            weather: 0,
            do_daylight_cycle: true,
            auto_save: true,
            auto_save_interval: 6000,
            format_version: LEVEL_DAT_STORAGE_VERSION,
            extra_tags: Vec::new(),
        }
    }
}

impl LevelDat {
    /// Converts this metadata into the root `TAG_Compound` representation.
    pub fn to_nbt(&self) -> NbtTag {
        let mut entries = vec![
            ("LevelName".to_string(), NbtTag::String(self.level_name.clone())),
            ("RandomSeed".to_string(), NbtTag::Long(self.random_seed)),
            ("Time".to_string(), NbtTag::Long(self.time)),
            ("currentTick".to_string(), NbtTag::Long(self.current_tick)),
            ("SpawnX".to_string(), NbtTag::Int(self.spawn_x)),
            ("SpawnY".to_string(), NbtTag::Int(self.spawn_y)),
            ("SpawnZ".to_string(), NbtTag::Int(self.spawn_z)),
            ("Difficulty".to_string(), NbtTag::Int(self.difficulty)),
            ("GameType".to_string(), NbtTag::Int(self.game_type)),
            ("Generator".to_string(), NbtTag::Int(self.generator)),
            (
                "generatorName".to_string(),
                NbtTag::String(self.generator_name.clone()),
            ),
            (
                "generatorOptions".to_string(),
                NbtTag::String(self.generator_options.clone()),
            ),
            ("rainLevel".to_string(), NbtTag::Float(self.rain_level)),
            (
                "lightningLevel".to_string(),
                NbtTag::Float(self.lightning_level),
            ),
            ("weather".to_string(), NbtTag::Int(self.weather)),
            (
                "dodaylightcycle".to_string(),
                NbtTag::Byte(i8::from(self.do_daylight_cycle)),
            ),
            ("autoSave".to_string(), NbtTag::Byte(i8::from(self.auto_save))),
            (
                "autoSaveInterval".to_string(),
                NbtTag::Int(self.auto_save_interval),
            ),
            (
                "StorageVersion".to_string(),
                NbtTag::Int(self.format_version),
            ),
        ];

        for (key, value) in &self.extra_tags {
            if !is_known_level_key(key) {
                entries.push((key.clone(), value.clone()));
            }
        }
        NbtTag::Compound(entries)
    }

    /// Parses a root `TAG_Compound` into `LevelDat`, using `header_version`
    /// when `"StorageVersion"` is absent.
    pub fn from_nbt(tag: &NbtTag, header_version: i32) -> Result<Self, NbtError> {
        let entries = tag.as_compound().ok_or_else(|| {
            NbtError::InvalidFormat("level.dat root NBT tag must be TAG_Compound".to_string())
        })?;
        let mut out = Self {
            format_version: header_version,
            ..Self::default()
        };
        let mut saw_weather = false;

        for (key, value) in entries {
            match key.as_str() {
                "LevelName" => {
                    if let NbtTag::String(s) = value {
                        out.level_name = s.clone();
                    }
                }
                "RandomSeed" => {
                    if let Some(v) = value.as_i64() {
                        out.random_seed = v;
                    }
                }
                "Time" => {
                    if let Some(v) = value.as_i64() {
                        out.time = v;
                    }
                }
                "currentTick" => {
                    if let Some(v) = value.as_i64() {
                        out.current_tick = v;
                    }
                }
                "SpawnX" => {
                    if let Some(v) = value.as_i32() {
                        out.spawn_x = v;
                    }
                }
                "SpawnY" => {
                    if let Some(v) = value.as_i32() {
                        out.spawn_y = v;
                    }
                }
                "SpawnZ" => {
                    if let Some(v) = value.as_i32() {
                        out.spawn_z = v;
                    }
                }
                "Difficulty" => {
                    if let Some(v) = value.as_i32() {
                        out.difficulty = v;
                    }
                }
                "GameType" => {
                    if let Some(v) = value.as_i32() {
                        out.game_type = v;
                    }
                }
                "Generator" => {
                    if let Some(v) = value.as_i32() {
                        out.generator = v;
                    }
                }
                "generatorName" => {
                    if let NbtTag::String(s) = value {
                        out.generator_name = s.clone();
                    }
                }
                "generatorOptions" => {
                    if let NbtTag::String(s) = value {
                        out.generator_options = s.clone();
                    }
                }
                "rainLevel" => {
                    if let Some(v) = value.as_f32() {
                        out.rain_level = v;
                    }
                }
                "lightningLevel" => {
                    if let Some(v) = value.as_f32() {
                        out.lightning_level = v;
                    }
                }
                "weather" => {
                    if let Some(v) = value.as_i32() {
                        out.weather = v;
                        saw_weather = true;
                    }
                }
                "dodaylightcycle" | "doDaylightCycle" => {
                    if let Some(v) = value.as_bool() {
                        out.do_daylight_cycle = v;
                    }
                }
                "autoSave" | "auto_save" => {
                    if let Some(v) = value.as_bool() {
                        out.auto_save = v;
                    }
                }
                "autoSaveInterval" | "auto_save_interval" => {
                    if let Some(v) = value.as_i32() {
                        out.auto_save_interval = v;
                    }
                }
                "StorageVersion" | "formatVersion" => {
                    if let Some(v) = value.as_i32() {
                        out.format_version = v;
                    }
                }
                _ => out.extra_tags.push((key.clone(), value.clone())),
            }
        }

        if !saw_weather {
            out.weather = if out.lightning_level > 0.0 {
                2
            } else if out.rain_level > 0.0 {
                1
            } else {
                0
            };
        }

        Ok(out)
    }

    /// Encodes `level.dat` with the Bedrock 8-byte header (`storage_version = 10`,
    /// `payload_len: u32 LE`) followed by the root LE-NBT `TAG_Compound`.
    pub fn encode_bytes(&self) -> Result<Vec<u8>, NbtError> {
        let payload = write_le_nbt(&self.to_nbt())?;
        let payload_len = u32::try_from(payload.len()).map_err(|_| {
            NbtError::InvalidFormat(format!(
                "level.dat payload exceeds u32::MAX ({} bytes)",
                payload.len()
            ))
        })?;

        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&LEVEL_DAT_STORAGE_VERSION.to_le_bytes());
        out.extend_from_slice(&payload_len.to_le_bytes());
        out.extend_from_slice(&payload);
        Ok(out)
    }

    /// Decodes `level.dat` bytes, validating the 8-byte Bedrock header and root LE-NBT.
    pub fn decode_bytes(bytes: &[u8]) -> Result<Self, NbtError> {
        if bytes.len() < 8 {
            return Err(NbtError::InvalidFormat(format!(
                "level.dat too short ({} bytes, minimum 8)",
                bytes.len()
            )));
        }
        let storage_version = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if !(1..=100).contains(&storage_version) {
            return Err(NbtError::InvalidFormat(format!(
                "unsupported level.dat storage_version {storage_version}"
            )));
        }
        let payload_len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        if payload_len == 0 {
            return Err(NbtError::InvalidFormat(
                "level.dat payload_len is 0".to_string(),
            ));
        }
        let expected_len = 8usize
            .checked_add(payload_len)
            .ok_or_else(|| NbtError::InvalidFormat("level.dat length overflow".to_string()))?;
        if bytes.len() != expected_len {
            return Err(NbtError::InvalidFormat(format!(
                "level.dat length mismatch: header declares {} bytes, buffer has {}",
                expected_len,
                bytes.len()
            )));
        }

        let root = read_le_nbt(&bytes[8..])?;
        Self::from_nbt(&root, storage_version)
    }

    /// Atomically writes `<dir>/level.dat` via `level.dat.tmp` -> rename,
    /// backing up any existing `level.dat` to `level.dat_old` first.
    pub fn save_to_dir(&self, dir: &Path) -> Result<(), NbtError> {
        let bytes = self.encode_bytes()?;
        std::fs::create_dir_all(dir)?;

        let target = dir.join("level.dat");
        let backup = dir.join("level.dat_old");
        let backup_tmp = dir.join("level.dat_old.tmp");
        let tmp = dir.join("level.dat.tmp");

        if target.exists() {
            std::fs::copy(&target, &backup_tmp)?;
            std::fs::rename(&backup_tmp, &backup)?;
        }

        {
            let mut file = File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
        std::fs::rename(&tmp, &target)?;
        Ok(())
    }

    /// Loads `<dir>/level.dat`, falling back to `<dir>/level.dat_old` if the
    /// primary file is missing or unreadable/corrupted.
    pub fn load_from_dir(dir: &Path) -> Result<Self, NbtError> {
        let primary = dir.join("level.dat");
        let backup = dir.join("level.dat_old");

        if primary.exists() {
            let primary_result = std::fs::read(&primary)
                .map_err(NbtError::from)
                .and_then(|bytes| Self::decode_bytes(&bytes));
            match primary_result {
                Ok(level) => return Ok(level),
                Err(primary_err) => {
                    if backup.exists() {
                        if let Ok(backup_bytes) = std::fs::read(&backup) {
                            if let Ok(level) = Self::decode_bytes(&backup_bytes) {
                                tracing::warn!(
                                    "Failed to load {}: {primary_err}; recovered from level.dat_old",
                                    primary.display()
                                );
                                return Ok(level);
                            }
                        }
                    }
                    return Err(primary_err);
                }
            }
        }

        if backup.exists() {
            let bytes = std::fs::read(&backup)?;
            return Self::decode_bytes(&bytes);
        }

        Err(NbtError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("level.dat not found in {}", dir.display()),
        )))
    }
}

fn is_known_level_key(key: &str) -> bool {
    matches!(
        key,
        "LevelName"
            | "RandomSeed"
            | "Time"
            | "currentTick"
            | "SpawnX"
            | "SpawnY"
            | "SpawnZ"
            | "Difficulty"
            | "GameType"
            | "Generator"
            | "generatorName"
            | "generatorOptions"
            | "rainLevel"
            | "lightningLevel"
            | "weather"
            | "dodaylightcycle"
            | "doDaylightCycle"
            | "autoSave"
            | "auto_save"
            | "autoSaveInterval"
            | "auto_save_interval"
            | "StorageVersion"
            | "formatVersion"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "bedrock_world_nbt_le_{label}_{}_{}",
                std::process::id(),
                id
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create temp test dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn le_nbt_roundtrips_all_tag_variants() {
        let root = NbtTag::Compound(vec![
            ("byte".to_string(), NbtTag::Byte(-42)),
            ("short".to_string(), NbtTag::Short(-12345)),
            ("int".to_string(), NbtTag::Int(0x1234_5678)),
            ("long".to_string(), NbtTag::Long(-9_223_372_036_854_775_000)),
            ("float".to_string(), NbtTag::Float(3.25)),
            ("double".to_string(), NbtTag::Double(-1234.56789)),
            (
                "bytes".to_string(),
                NbtTag::ByteArray(vec![0, 1, 127, 128, 255]),
            ),
            ("str".to_string(), NbtTag::String("Bedrock LE NBT".to_string())),
            (
                "list".to_string(),
                NbtTag::List(vec![
                    NbtTag::Compound(vec![("x".to_string(), NbtTag::Int(10))]),
                    NbtTag::Compound(vec![("x".to_string(), NbtTag::Int(-20))]),
                ]),
            ),
            ("empty_list".to_string(), NbtTag::List(Vec::new())),
            (
                "ints".to_string(),
                NbtTag::IntArray(vec![-1, 0, 1, i32::MAX, i32::MIN]),
            ),
        ]);

        let bytes = write_le_nbt(&root).expect("encode LE NBT");
        // Verify root header: TAG_Compound (10) + empty u16 LE name (0, 0).
        assert_eq!(&bytes[0..3], &[TAG_COMPOUND, 0, 0]);
        let decoded = read_le_nbt(&bytes).expect("decode LE NBT");
        assert_eq!(decoded, root);
    }

    #[test]
    fn level_dat_framing_and_roundtrip() {
        let level = LevelDat {
            level_name: "Survival Valley".to_string(),
            random_seed: -777_888_999_111,
            time: 12_345,
            current_tick: 98_765,
            spawn_x: -120,
            spawn_y: 72,
            spawn_z: 450,
            difficulty: 2,
            game_type: 1,
            generator: 2,
            generator_name: "flat".to_string(),
            generator_options: "2;7,2x3,2;1".to_string(),
            rain_level: 0.75,
            lightning_level: 0.25,
            weather: 2,
            do_daylight_cycle: false,
            auto_save: false,
            auto_save_interval: 1200,
            format_version: 10,
            extra_tags: vec![
                ("NetworkVersion".to_string(), NbtTag::Int(776)),
                ("InventoryVersion".to_string(), NbtTag::String("1.21.60".to_string())),
                (
                    "abilities".to_string(),
                    NbtTag::Compound(vec![("flying".to_string(), NbtTag::Byte(1))]),
                ),
            ],
        };

        let bytes = level.encode_bytes().expect("encode level.dat");
        assert_eq!(
            i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            LEVEL_DAT_STORAGE_VERSION
        );
        let payload_len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        assert_eq!(bytes.len(), 8 + payload_len);

        let decoded = LevelDat::decode_bytes(&bytes).expect("decode level.dat");
        assert_eq!(decoded, level);
    }

    #[test]
    fn level_dat_atomic_save_creates_old_backup_and_recovers() {
        let dir = TempDir::new("backup");

        let v1 = LevelDat {
            level_name: "World v1".to_string(),
            time: 100,
            ..LevelDat::default()
        };
        v1.save_to_dir(&dir.0).expect("save v1");
        assert!(dir.0.join("level.dat").is_file());
        assert!(!dir.0.join("level.dat_old").exists());
        assert!(!dir.0.join("level.dat.tmp").exists());

        let v2 = LevelDat {
            level_name: "World v2".to_string(),
            time: 200,
            ..LevelDat::default()
        };
        v2.save_to_dir(&dir.0).expect("save v2");
        assert!(dir.0.join("level.dat").is_file());
        assert!(dir.0.join("level.dat_old").is_file());
        assert!(!dir.0.join("level.dat.tmp").exists());
        assert!(!dir.0.join("level.dat_old.tmp").exists());

        assert_eq!(LevelDat::load_from_dir(&dir.0).unwrap(), v2);
        let old_bytes = std::fs::read(dir.0.join("level.dat_old")).unwrap();
        assert_eq!(LevelDat::decode_bytes(&old_bytes).unwrap(), v1);

        // Corrupt primary level.dat and verify load_from_dir recovers from level.dat_old.
        std::fs::write(dir.0.join("level.dat"), b"corrupt").unwrap();
        assert_eq!(LevelDat::load_from_dir(&dir.0).unwrap(), v1);
    }

    #[test]
    fn le_nbt_and_level_dat_reject_malformed_inputs() {
        assert!(LevelDat::decode_bytes(b"short").is_err());
        assert!(LevelDat::decode_bytes(&[0, 0, 0, 0, 1, 0, 0, 0, 10]).is_err());

        // Truncated list payload / negative array length must error, never panic or OOM.
        let neg_list = [TAG_LIST, 0, 0, TAG_INT, 0xFF, 0xFF, 0xFF, 0xFF];
        assert!(read_le_nbt(&neg_list).is_err());

        let huge_list = [TAG_LIST, 0, 0, TAG_INT, 0x00, 0x00, 0x00, 0x7F];
        assert!(read_le_nbt(&huge_list).is_err());
    }
}
