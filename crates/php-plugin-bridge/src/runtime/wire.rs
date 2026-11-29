//! Direct binary IPC framing and `igbinary` v2 codec for Rust <-> PHP communication.
//!
//! Avoids allocating intermediate `serde_json::Value` / `Map` DOM trees and
//! NDJSON line allocations on hot paths (`dispatch_event`, `tick`, `host_call`).
//!
//! Frame layout (little-endian length prefix, 8-byte header):
//!   - `[0..2]`: magic `b"PM"` (`0x50, 0x4D`)
//!   - `[2]`   : frame kind (`1` = Request, `2` = Response, `3` = HostCall, `4` = HostResult)
//!   - `[3]`   : codec (`1` = igbinary v2)
//!   - `[4..8]`: payload length (`u32` LE, capped at [`MAX_FRAME_BYTES`])
//!   - `[8..]` : `igbinary` v2 payload (`[0x00, 0x00, 0x00, 0x02, ...]`)

use serde::de::{
    self, DeserializeSeed, IntoDeserializer, MapAccess, SeqAccess, VariantAccess, Visitor,
};
use serde::ser::{
    self, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::fmt;
use std::io::{Read, Write};

use crate::context::PluginAction;
use crate::error::PluginError;
use crate::runtime::php::{DiscoveredPluginManifest, IpcResponse};

pub const FRAME_MAGIC: [u8; 2] = *b"PM";
pub const FRAME_HEADER_LEN: usize = 8;
pub const FRAME_KIND_REQUEST: u8 = 1;
pub const FRAME_KIND_RESPONSE: u8 = 2;
pub const FRAME_KIND_HOST_CALL: u8 = 3;
pub const FRAME_KIND_HOST_RESULT: u8 = 4;
pub const CODEC_IGBINARY: u8 = 1;
pub const IGBINARY_VERSION_V2: [u8; 4] = [0x00, 0x00, 0x00, 0x02];
/// Hard cap to prevent accidental OOM if stdout is corrupted by stray text.
pub const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

const MAX_DECODE_DEPTH: u8 = 64;

// `igbinary` v2 type opcodes.
const TAG_NULL: u8 = 0x00;
const TAG_REF8: u8 = 0x01;
const TAG_REF16: u8 = 0x02;
const TAG_REF32: u8 = 0x03;
const TAG_BOOL_FALSE: u8 = 0x04;
const TAG_BOOL_TRUE: u8 = 0x05;
const TAG_LONG8P: u8 = 0x06;
const TAG_LONG8N: u8 = 0x07;
const TAG_LONG16P: u8 = 0x08;
const TAG_LONG16N: u8 = 0x09;
const TAG_LONG32P: u8 = 0x0a;
const TAG_LONG32N: u8 = 0x0b;
const TAG_DOUBLE: u8 = 0x0c;
const TAG_STRING_EMPTY: u8 = 0x0d;
const TAG_STRING_ID8: u8 = 0x0e;
const TAG_STRING_ID16: u8 = 0x0f;
const TAG_STRING_ID32: u8 = 0x10;
const TAG_STRING8: u8 = 0x11;
const TAG_STRING16: u8 = 0x12;
const TAG_STRING32: u8 = 0x13;
const TAG_ARRAY8: u8 = 0x14;
const TAG_ARRAY16: u8 = 0x15;
const TAG_ARRAY32: u8 = 0x16;
const TAG_LONG64P: u8 = 0x20;
const TAG_LONG64N: u8 = 0x21;
const TAG_REF: u8 = 0x25;

/// Binary wire codec errors.
#[derive(Debug, Clone)]
pub struct WireError(String);

impl WireError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WireError {}

impl ser::Error for WireError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

impl de::Error for WireError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

impl From<WireError> for PluginError {
    fn from(value: WireError) -> Self {
        PluginError::PhpRuntime(value.0)
    }
}

/// Pre-indexed binary snapshot of `response["event"]` kept inside
/// [`IpcResponse`] so [`crate::Event::apply_wire`] hydrates Rust structs
/// directly from raw bytes without building an intermediate JSON/Value tree.
#[derive(Debug, Clone)]
pub struct BinaryEventData {
    pub frame: Vec<u8>,
    pub event_offset: usize,
    pub strings: Vec<(usize, usize)>,
    pub refs: Vec<usize>,
}

/// Prepares `buf` with an 8-byte frame header placeholder and the 4-byte
/// `igbinary` v2 magic header.
pub fn begin_frame(buf: &mut Vec<u8>, kind: u8) {
    buf.clear();
    buf.extend_from_slice(&[FRAME_MAGIC[0], FRAME_MAGIC[1], kind, CODEC_IGBINARY, 0, 0, 0, 0]);
    buf.extend_from_slice(&IGBINARY_VERSION_V2);
}

/// Finalizes the 8-byte header in `buf`.
pub fn finish_frame(buf: &mut [u8], kind: u8) -> Result<(), PluginError> {
    if buf.len() < FRAME_HEADER_LEN {
        return Err(PluginError::PhpRuntime("IPC binary frame underflow".to_string()));
    }
    let payload_len = buf.len() - FRAME_HEADER_LEN;
    if payload_len > MAX_FRAME_BYTES {
        return Err(PluginError::PhpRuntime(format!(
            "Outgoing IPC frame exceeds max size ({payload_len} > {MAX_FRAME_BYTES})"
        )));
    }
    buf[0] = FRAME_MAGIC[0];
    buf[1] = FRAME_MAGIC[1];
    buf[2] = kind;
    buf[3] = CODEC_IGBINARY;
    buf[4..8].copy_from_slice(&(payload_len as u32).to_le_bytes());
    Ok(())
}

/// Patches the frame header and writes the entire frame in one `write_all`.
pub fn finish_and_write_frame(
    writer: &mut impl Write,
    buf: &mut Vec<u8>,
    kind: u8,
) -> Result<(), PluginError> {
    finish_frame(buf, kind)?;
    writer.write_all(buf)?;
    Ok(())
}

/// Reads one binary frame into the reused `buf`, returning `Ok(None)` on clean EOF.
pub fn read_frame_into(
    reader: &mut impl Read,
    buf: &mut Vec<u8>,
) -> Result<Option<(u8, u8)>, PluginError> {
    let mut header = [0u8; FRAME_HEADER_LEN];
    let first = reader.read(&mut header[..1])?;
    if first == 0 {
        return Ok(None);
    }
    reader.read_exact(&mut header[1..])?;
    if header[0..2] != FRAME_MAGIC {
        let preview = String::from_utf8_lossy(&header);
        return Err(PluginError::PhpRuntime(format!(
            "Corrupt binary IPC frame header {:?} (utf8: {:?})",
            header, preview
        )));
    }
    let kind = header[2];
    let codec = header[3];
    let payload_len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if payload_len > MAX_FRAME_BYTES {
        return Err(PluginError::PhpRuntime(format!(
            "Incoming binary IPC frame too large: {payload_len} bytes"
        )));
    }
    buf.resize(payload_len, 0);
    if payload_len > 0 {
        reader.read_exact(buf)?;
    }
    Ok(Some((kind, codec)))
}

/// Direct `igbinary` v2 writer appending into a caller-owned `Vec<u8>`.
pub struct IgWriter<'a> {
    buf: &'a mut Vec<u8>,
}

impl<'a> IgWriter<'a> {
    pub fn new(buf: &'a mut Vec<u8>) -> Self {
        Self { buf }
    }

    pub fn write_version_header(&mut self) {
        self.buf.extend_from_slice(&IGBINARY_VERSION_V2);
    }

    #[inline]
    pub fn write_null(&mut self) {
        self.buf.push(TAG_NULL);
    }

    #[inline]
    pub fn write_bool(&mut self, value: bool) {
        self.buf.push(if value { TAG_BOOL_TRUE } else { TAG_BOOL_FALSE });
    }

    #[inline]
    pub fn write_i64(&mut self, value: i64) {
        if value >= 0 {
            self.write_u64(value as u64);
            return;
        }
        let mag = value.wrapping_neg() as u64;
        if mag <= u8::MAX as u64 {
            self.buf.push(TAG_LONG8N);
            self.buf.push(mag as u8);
        } else if mag <= u16::MAX as u64 {
            self.buf.push(TAG_LONG16N);
            self.buf.extend_from_slice(&(mag as u16).to_be_bytes());
        } else if mag <= u32::MAX as u64 {
            self.buf.push(TAG_LONG32N);
            self.buf.extend_from_slice(&(mag as u32).to_be_bytes());
        } else {
            self.buf.push(TAG_LONG64N);
            self.buf.extend_from_slice(&mag.to_be_bytes());
        }
    }

    #[inline]
    pub fn write_i32(&mut self, value: i32) {
        self.write_i64(value as i64);
    }

    #[inline]
    pub fn write_u32(&mut self, value: u32) {
        self.write_u64(value as u64);
    }

    #[inline]
    pub fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    #[inline]
    pub fn write_u64(&mut self, value: u64) {
        if value <= u8::MAX as u64 {
            self.buf.push(TAG_LONG8P);
            self.buf.push(value as u8);
        } else if value <= u16::MAX as u64 {
            self.buf.push(TAG_LONG16P);
            self.buf.extend_from_slice(&(value as u16).to_be_bytes());
        } else if value <= u32::MAX as u64 {
            self.buf.push(TAG_LONG32P);
            self.buf.extend_from_slice(&(value as u32).to_be_bytes());
        } else if value <= i64::MAX as u64 {
            self.buf.push(TAG_LONG64P);
            self.buf.extend_from_slice(&value.to_be_bytes());
        } else {
            // PHP ints are signed 64-bit; match JSON fallback to double above i64::MAX.
            self.write_f64(value as f64);
        }
    }

    #[inline]
    pub fn write_f64(&mut self, value: f64) {
        self.buf.push(TAG_DOUBLE);
        self.buf.extend_from_slice(&value.to_be_bytes());
    }

    #[inline]
    pub fn write_f32(&mut self, value: f32) {
        self.write_f64(value as f64);
    }

    #[inline]
    pub fn write_str(&mut self, s: &str) {
        self.write_bytes_raw(s.as_bytes());
    }

    #[inline]
    pub fn write_bytes_raw(&mut self, bytes: &[u8]) {
        let len = bytes.len();
        if len == 0 {
            self.buf.push(TAG_STRING_EMPTY);
            return;
        }
        if len <= u8::MAX as usize {
            self.buf.push(TAG_STRING8);
            self.buf.push(len as u8);
        } else if len <= u16::MAX as usize {
            self.buf.push(TAG_STRING16);
            self.buf.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            self.buf.push(TAG_STRING32);
            self.buf.extend_from_slice(&(len as u32).to_be_bytes());
        }
        self.buf.extend_from_slice(bytes);
    }

    #[inline]
    pub fn write_array_header(&mut self, count: usize) {
        if count <= u8::MAX as usize {
            self.buf.push(TAG_ARRAY8);
            self.buf.push(count as u8);
        } else if count <= u16::MAX as usize {
            self.buf.push(TAG_ARRAY16);
            self.buf.extend_from_slice(&(count as u16).to_be_bytes());
        } else {
            self.buf.push(TAG_ARRAY32);
            self.buf.extend_from_slice(&(count as u32).to_be_bytes());
        }
    }

    /// Writes `key` (string) and `value` into a map entry using a typed closure.
    #[inline]
    pub fn write_map_entry(&mut self, key: &str, f: impl FnOnce(&mut Self)) {
        self.write_str(key);
        f(self);
    }

    pub fn write_str_slice(&mut self, items: &[String]) {
        self.write_array_header(items.len());
        for (idx, item) in items.iter().enumerate() {
            self.write_usize(idx);
            self.write_str(item);
        }
    }

    pub fn write_serde<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), PluginError> {
        value.serialize(&mut *self).map_err(PluginError::from)
    }
}

pub struct IgCompoundSerializer<'w, 'a> {
    writer: &'w mut IgWriter<'a>,
    header_pos: Option<usize>,
    count: usize,
    is_seq: bool,
}

impl<'w, 'a> IgCompoundSerializer<'w, 'a> {
    fn start(writer: &'w mut IgWriter<'a>, len: Option<usize>, is_seq: bool) -> Self {
        let header_pos = match len {
            Some(exact) => {
                writer.write_array_header(exact);
                None
            }
            None => {
                let pos = writer.buf.len();
                writer.buf.extend_from_slice(&[TAG_ARRAY32, 0, 0, 0, 0]);
                Some(pos)
            }
        };
        Self {
            writer,
            header_pos,
            count: 0,
            is_seq,
        }
    }

    fn finish(self) {
        if let Some(pos) = self.header_pos {
            let bytes = (self.count as u32).to_be_bytes();
            self.writer.buf[pos + 1..pos + 5].copy_from_slice(&bytes);
        }
    }
}

impl<'w, 'a> SerializeSeq for IgCompoundSerializer<'w, 'a> {
    type Ok = ();
    type Error = WireError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WireError> {
        debug_assert!(self.is_seq);
        self.writer.write_usize(self.count);
        self.count += 1;
        value.serialize(&mut *self.writer)
    }

    fn end(self) -> Result<(), WireError> {
        self.finish();
        Ok(())
    }
}

impl<'w, 'a> SerializeTuple for IgCompoundSerializer<'w, 'a> {
    type Ok = ();
    type Error = WireError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WireError> {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<(), WireError> {
        SerializeSeq::end(self)
    }
}

impl<'w, 'a> SerializeTupleStruct for IgCompoundSerializer<'w, 'a> {
    type Ok = ();
    type Error = WireError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WireError> {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<(), WireError> {
        SerializeSeq::end(self)
    }
}

impl<'w, 'a> SerializeTupleVariant for IgCompoundSerializer<'w, 'a> {
    type Ok = ();
    type Error = WireError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WireError> {
        SerializeSeq::serialize_element(self, value)
    }

    fn end(self) -> Result<(), WireError> {
        SerializeSeq::end(self)
    }
}

impl<'w, 'a> SerializeMap for IgCompoundSerializer<'w, 'a> {
    type Ok = ();
    type Error = WireError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), WireError> {
        debug_assert!(!self.is_seq);
        self.count += 1;
        key.serialize(&mut *self.writer)
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), WireError> {
        value.serialize(&mut *self.writer)
    }

    fn serialize_entry<K: ?Sized + Serialize, V: ?Sized + Serialize>(
        &mut self,
        key: &K,
        value: &V,
    ) -> Result<(), WireError> {
        self.count += 1;
        key.serialize(&mut *self.writer)?;
        value.serialize(&mut *self.writer)
    }

    fn end(self) -> Result<(), WireError> {
        self.finish();
        Ok(())
    }
}

impl<'w, 'a> SerializeStruct for IgCompoundSerializer<'w, 'a> {
    type Ok = ();
    type Error = WireError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), WireError> {
        self.count += 1;
        self.writer.write_str(key);
        value.serialize(&mut *self.writer)
    }

    fn end(self) -> Result<(), WireError> {
        self.finish();
        Ok(())
    }
}

impl<'w, 'a> SerializeStructVariant for IgCompoundSerializer<'w, 'a> {
    type Ok = ();
    type Error = WireError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), WireError> {
        self.count += 1;
        self.writer.write_str(key);
        value.serialize(&mut *self.writer)
    }

    fn end(self) -> Result<(), WireError> {
        self.finish();
        Ok(())
    }
}

impl<'w, 'a> ser::Serializer for &'w mut IgWriter<'a> {
    type Ok = ();
    type Error = WireError;

    type SerializeSeq = IgCompoundSerializer<'w, 'a>;
    type SerializeTuple = IgCompoundSerializer<'w, 'a>;
    type SerializeTupleStruct = IgCompoundSerializer<'w, 'a>;
    type SerializeTupleVariant = IgCompoundSerializer<'w, 'a>;
    type SerializeMap = IgCompoundSerializer<'w, 'a>;
    type SerializeStruct = IgCompoundSerializer<'w, 'a>;
    type SerializeStructVariant = IgCompoundSerializer<'w, 'a>;

    fn serialize_bool(self, v: bool) -> Result<(), WireError> {
        self.write_bool(v);
        Ok(())
    }

    fn serialize_i8(self, v: i8) -> Result<(), WireError> {
        self.write_i64(v as i64);
        Ok(())
    }

    fn serialize_i16(self, v: i16) -> Result<(), WireError> {
        self.write_i64(v as i64);
        Ok(())
    }

    fn serialize_i32(self, v: i32) -> Result<(), WireError> {
        self.write_i64(v as i64);
        Ok(())
    }

    fn serialize_i64(self, v: i64) -> Result<(), WireError> {
        self.write_i64(v);
        Ok(())
    }

    fn serialize_u8(self, v: u8) -> Result<(), WireError> {
        self.write_u64(v as u64);
        Ok(())
    }

    fn serialize_u16(self, v: u16) -> Result<(), WireError> {
        self.write_u64(v as u64);
        Ok(())
    }

    fn serialize_u32(self, v: u32) -> Result<(), WireError> {
        self.write_u64(v as u64);
        Ok(())
    }

    fn serialize_u64(self, v: u64) -> Result<(), WireError> {
        self.write_u64(v);
        Ok(())
    }

    fn serialize_f32(self, v: f32) -> Result<(), WireError> {
        self.write_f32(v);
        Ok(())
    }

    fn serialize_f64(self, v: f64) -> Result<(), WireError> {
        self.write_f64(v);
        Ok(())
    }

    fn serialize_char(self, v: char) -> Result<(), WireError> {
        let mut buf = [0u8; 4];
        self.write_str(v.encode_utf8(&mut buf));
        Ok(())
    }

    fn serialize_str(self, v: &str) -> Result<(), WireError> {
        self.write_str(v);
        Ok(())
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<(), WireError> {
        self.write_bytes_raw(v);
        Ok(())
    }

    fn serialize_none(self) -> Result<(), WireError> {
        self.write_null();
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), WireError> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), WireError> {
        self.write_null();
        Ok(())
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), WireError> {
        self.write_null();
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), WireError> {
        self.write_str(variant);
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), WireError> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), WireError> {
        self.write_array_header(1);
        self.write_str(variant);
        value.serialize(self)
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, WireError> {
        Ok(IgCompoundSerializer::start(self, len, true))
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, WireError> {
        Ok(IgCompoundSerializer::start(self, Some(len), true))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, WireError> {
        Ok(IgCompoundSerializer::start(self, Some(len), true))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, WireError> {
        self.write_array_header(1);
        self.write_str(variant);
        Ok(IgCompoundSerializer::start(self, Some(len), true))
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, WireError> {
        Ok(IgCompoundSerializer::start(self, len, false))
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, WireError> {
        Ok(IgCompoundSerializer::start(self, Some(len), false))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, WireError> {
        self.write_array_header(1);
        self.write_str(variant);
        Ok(IgCompoundSerializer::start(self, Some(len), false))
    }
}

/// Zero-DOM `igbinary` v2 cursor and Serde deserializer.
pub struct IgReader<'a> {
    data: &'a [u8],
    pos: usize,
    strings: Vec<(usize, usize)>,
    refs: Vec<usize>,
    recording: bool,
    depth: u8,
}

impl<'a> IgReader<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self, WireError> {
        if data.len() < 4 || data[0..4] != IGBINARY_VERSION_V2 {
            return Err(WireError::msg("Invalid igbinary v2 header"));
        }
        Ok(Self {
            data,
            pos: 4,
            strings: Vec::with_capacity(16),
            refs: Vec::with_capacity(4),
            recording: true,
            depth: 0,
        })
    }

    pub fn from_parts(
        data: &'a [u8],
        pos: usize,
        strings: Vec<(usize, usize)>,
        refs: Vec<usize>,
    ) -> Self {
        Self {
            data,
            pos,
            strings,
            refs,
            recording: false,
            depth: 0,
        }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn into_tables(self) -> (Vec<(usize, usize)>, Vec<usize>) {
        (self.strings, self.refs)
    }

    #[inline]
    fn read_u8(&mut self) -> Result<u8, WireError> {
        if self.pos >= self.data.len() {
            return Err(WireError::msg("Unexpected EOF in igbinary stream"));
        }
        let b = self.data[self.pos];
        self.pos += 1;
        Ok(b)
    }

    #[inline]
    fn read_u16_be(&mut self) -> Result<u16, WireError> {
        if self.pos + 2 > self.data.len() {
            return Err(WireError::msg("Unexpected EOF reading u16 in igbinary"));
        }
        let v = u16::from_be_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        Ok(v)
    }

    #[inline]
    fn read_u32_be(&mut self) -> Result<u32, WireError> {
        if self.pos + 4 > self.data.len() {
            return Err(WireError::msg("Unexpected EOF reading u32 in igbinary"));
        }
        let v = u32::from_be_bytes([
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ]);
        self.pos += 4;
        Ok(v)
    }

    #[inline]
    fn read_u64_be(&mut self) -> Result<u64, WireError> {
        if self.pos + 8 > self.data.len() {
            return Err(WireError::msg("Unexpected EOF reading u64 in igbinary"));
        }
        let mut arr = [0u8; 8];
        arr.copy_from_slice(&self.data[self.pos..self.pos + 8]);
        self.pos += 8;
        Ok(u64::from_be_bytes(arr))
    }

    #[inline]
    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], WireError> {
        if self.pos + len > self.data.len() {
            return Err(WireError::msg("Unexpected EOF reading byte slice in igbinary"));
        }
        let slice = &self.data[self.pos..self.pos + len];
        self.pos += len;
        Ok(slice)
    }

    fn read_ref_index(&mut self, tag: u8) -> Result<usize, WireError> {
        let idx = match tag {
            TAG_REF8 => self.read_u8()? as usize,
            TAG_REF16 => self.read_u16_be()? as usize,
            TAG_REF32 => self.read_u32_be()? as usize,
            _ => return Err(WireError::msg("Invalid ref opcode")),
        };
        self.refs
            .get(idx)
            .copied()
            .ok_or_else(|| WireError::msg(format!("Invalid igbinary ref index {idx}")))
    }

    fn with_resolved<R>(
        &mut self,
        f: impl FnOnce(&mut Self, u8) -> Result<R, WireError>,
    ) -> Result<R, WireError> {
        if self.depth >= MAX_DECODE_DEPTH {
            return Err(WireError::msg("igbinary nesting/reference depth exceeded"));
        }
        let mut tag = self.read_u8()?;
        if tag == TAG_REF {
            let next_offset = self.pos;
            tag = self.read_u8()?;
            if !matches!(
                tag,
                TAG_REF8 | TAG_REF16 | TAG_REF32 | TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32
            ) && self.recording
            {
                self.refs.push(next_offset);
            }
            return self.finish_tag(tag, next_offset, f);
        }
        let offset = self.pos - 1;
        self.finish_tag(tag, offset, f)
    }

    fn finish_tag<R>(
        &mut self,
        tag: u8,
        tag_offset: usize,
        f: impl FnOnce(&mut Self, u8) -> Result<R, WireError>,
    ) -> Result<R, WireError> {
        match tag {
            TAG_REF8 | TAG_REF16 | TAG_REF32 => {
                let target = self.read_ref_index(tag)?;
                let saved_pos = self.pos;
                let saved_rec = self.recording;
                self.pos = target;
                self.recording = false;
                self.depth += 1;
                let result = self.with_resolved(f);
                self.depth -= 1;
                self.recording = saved_rec;
                self.pos = saved_pos;
                result
            }
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => {
                if self.recording {
                    self.refs.push(tag_offset);
                }
                f(self, tag)
            }
            _ => f(self, tag),
        }
    }

    fn read_string_bytes_for_tag(&mut self, tag: u8) -> Result<&'a [u8], WireError> {
        match tag {
            TAG_STRING_EMPTY => Ok(b""),
            TAG_STRING_ID8 => {
                let id = self.read_u8()? as usize;
                let (s, e) = *self
                    .strings
                    .get(id)
                    .ok_or_else(|| WireError::msg(format!("Invalid igbinary string_id8 {id}")))?;
                Ok(&self.data[s..e])
            }
            TAG_STRING_ID16 => {
                let id = self.read_u16_be()? as usize;
                let (s, e) = *self
                    .strings
                    .get(id)
                    .ok_or_else(|| WireError::msg(format!("Invalid igbinary string_id16 {id}")))?;
                Ok(&self.data[s..e])
            }
            TAG_STRING_ID32 => {
                let id = self.read_u32_be()? as usize;
                let (s, e) = *self
                    .strings
                    .get(id)
                    .ok_or_else(|| WireError::msg(format!("Invalid igbinary string_id32 {id}")))?;
                Ok(&self.data[s..e])
            }
            TAG_STRING8 => {
                let len = self.read_u8()? as usize;
                let start = self.pos;
                let slice = self.read_bytes(len)?;
                if self.recording {
                    self.strings.push((start, start + len));
                }
                Ok(slice)
            }
            TAG_STRING16 => {
                let len = self.read_u16_be()? as usize;
                let start = self.pos;
                let slice = self.read_bytes(len)?;
                if self.recording {
                    self.strings.push((start, start + len));
                }
                Ok(slice)
            }
            TAG_STRING32 => {
                let len = self.read_u32_be()? as usize;
                let start = self.pos;
                let slice = self.read_bytes(len)?;
                if self.recording {
                    self.strings.push((start, start + len));
                }
                Ok(slice)
            }
            other => Err(WireError::msg(format!(
                "Expected igbinary string tag, got 0x{other:02x}"
            ))),
        }
    }

    fn read_array_count_for_tag(&mut self, tag: u8) -> Result<usize, WireError> {
        match tag {
            TAG_ARRAY8 => Ok(self.read_u8()? as usize),
            TAG_ARRAY16 => Ok(self.read_u16_be()? as usize),
            TAG_ARRAY32 => Ok(self.read_u32_be()? as usize),
            other => Err(WireError::msg(format!(
                "Expected igbinary array tag, got 0x{other:02x}"
            ))),
        }
    }

    pub fn read_bool_opt(&mut self) -> Result<Option<bool>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL => Ok(None),
            TAG_BOOL_FALSE => Ok(Some(false)),
            TAG_BOOL_TRUE => Ok(Some(true)),
            TAG_LONG8P | TAG_LONG8N | TAG_LONG16P | TAG_LONG16N | TAG_LONG32P | TAG_LONG32N
            | TAG_LONG64P | TAG_LONG64N => Ok(Some(this.read_i64_for_tag(tag)? != 0)),
            _ => {
                this.skip_payload_for_tag(tag)?;
                Ok(None)
            }
        })
    }

    pub fn read_bool(&mut self) -> Result<bool, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_BOOL_FALSE => Ok(false),
            TAG_BOOL_TRUE => Ok(true),
            TAG_LONG8P | TAG_LONG8N | TAG_LONG16P | TAG_LONG16N | TAG_LONG32P | TAG_LONG32N
            | TAG_LONG64P | TAG_LONG64N => Ok(this.read_i64_for_tag(tag)? != 0),
            other => Err(WireError::msg(format!("Expected bool, got tag 0x{other:02x}"))),
        })
    }

    fn read_i64_for_tag(&mut self, tag: u8) -> Result<i64, WireError> {
        match tag {
            TAG_LONG8P => Ok(self.read_u8()? as i64),
            TAG_LONG8N => Ok(-(self.read_u8()? as i64)),
            TAG_LONG16P => Ok(self.read_u16_be()? as i64),
            TAG_LONG16N => Ok(-(self.read_u16_be()? as i64)),
            TAG_LONG32P => Ok(self.read_u32_be()? as i64),
            TAG_LONG32N => Ok(-(self.read_u32_be()? as i64)),
            TAG_LONG64P => Ok(self.read_u64_be()? as i64),
            TAG_LONG64N => Ok((self.read_u64_be()?).wrapping_neg() as i64),
            other => Err(WireError::msg(format!(
                "Expected igbinary int, got tag 0x{other:02x}"
            ))),
        }
    }

    pub fn read_i64(&mut self) -> Result<i64, WireError> {
        self.with_resolved(|this, tag| this.read_i64_for_tag(tag))
    }

    pub fn read_i32_opt(&mut self) -> Result<Option<i32>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL => Ok(None),
            _ => this.read_i64_for_tag(tag).map(|v| Some(v as i32)),
        })
    }

    pub fn read_u32(&mut self) -> Result<u32, WireError> {
        self.with_resolved(|this, tag| Ok(this.read_i64_for_tag(tag)?.max(0) as u32))
    }

    pub fn read_u64(&mut self) -> Result<u64, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_LONG64P => this.read_u64_be(),
            TAG_DOUBLE => Ok(this.read_f64_for_tag(tag)?.max(0.0) as u64),
            _ => Ok(this.read_i64_for_tag(tag)?.max(0) as u64),
        })
    }

    fn read_f64_for_tag(&mut self, tag: u8) -> Result<f64, WireError> {
        match tag {
            TAG_DOUBLE => Ok(f64::from_bits(self.read_u64_be()?)),
            _ => self.read_i64_for_tag(tag).map(|v| v as f64),
        }
    }

    pub fn read_f64(&mut self) -> Result<f64, WireError> {
        self.with_resolved(|this, tag| this.read_f64_for_tag(tag))
    }

    pub fn read_f32(&mut self) -> Result<f32, WireError> {
        self.read_f64().map(|v| v as f32)
    }

    /// Reads an inline/interned string borrowing directly from the frame buffer
    /// when valid UTF-8 (zero heap allocation).
    pub fn read_cow_str(&mut self) -> Result<Cow<'a, str>, WireError> {
        self.with_resolved(|this, tag| {
            let bytes = this.read_string_bytes_for_tag(tag)?;
            Ok(String::from_utf8_lossy(bytes))
        })
    }

    pub fn read_i64_lossy(&mut self) -> Result<Option<i64>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL | TAG_BOOL_FALSE | TAG_BOOL_TRUE => Ok(None),
            TAG_DOUBLE => Ok(Some(this.read_f64_for_tag(tag)? as i64)),
            TAG_LONG8P | TAG_LONG8N | TAG_LONG16P | TAG_LONG16N | TAG_LONG32P | TAG_LONG32N
            | TAG_LONG64P | TAG_LONG64N => this.read_i64_for_tag(tag).map(Some),
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32
            | TAG_STRING8 | TAG_STRING16 | TAG_STRING32 => {
                let bytes = this.read_string_bytes_for_tag(tag)?;
                Ok(std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|s| s.trim().parse::<i64>().ok()))
            }
            _ => {
                this.skip_payload_for_tag(tag)?;
                Ok(None)
            }
        })
    }

    pub fn read_u64_lossy(&mut self) -> Result<Option<u64>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL | TAG_BOOL_FALSE | TAG_BOOL_TRUE => Ok(None),
            TAG_DOUBLE => Ok(Some(this.read_f64_for_tag(tag)?.max(0.0) as u64)),
            TAG_LONG64P => this.read_u64_be().map(Some),
            TAG_LONG8P | TAG_LONG8N | TAG_LONG16P | TAG_LONG16N | TAG_LONG32P | TAG_LONG32N
            | TAG_LONG64N => this.read_i64_for_tag(tag).map(|v| Some(v.max(0) as u64)),
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32
            | TAG_STRING8 | TAG_STRING16 | TAG_STRING32 => {
                let bytes = this.read_string_bytes_for_tag(tag)?;
                Ok(std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|s| s.trim().parse::<u64>().ok()))
            }
            _ => {
                this.skip_payload_for_tag(tag)?;
                Ok(None)
            }
        })
    }

    /// Reads an integer coercing floats/numeric strings when needed (matches JSON helper resilience).
    pub fn read_i32_lossy(&mut self) -> Result<Option<i32>, WireError> {
        Ok(self.read_i64_lossy()?.map(|v| v as i32))
    }

    pub fn read_u32_lossy(&mut self) -> Result<Option<u32>, WireError> {
        Ok(self.read_i64_lossy()?.map(|v| v.max(0) as u32))
    }

    pub fn read_f64_opt(&mut self) -> Result<Option<f64>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL | TAG_BOOL_FALSE | TAG_BOOL_TRUE => Ok(None),
            TAG_DOUBLE | TAG_LONG8P | TAG_LONG8N | TAG_LONG16P | TAG_LONG16N | TAG_LONG32P
            | TAG_LONG32N | TAG_LONG64P | TAG_LONG64N => this.read_f64_for_tag(tag).map(Some),
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32
            | TAG_STRING8 | TAG_STRING16 | TAG_STRING32 => {
                let bytes = this.read_string_bytes_for_tag(tag)?;
                Ok(std::str::from_utf8(bytes)
                    .ok()
                    .and_then(|s| s.trim().parse::<f64>().ok()))
            }
            _ => {
                this.skip_payload_for_tag(tag)?;
                Ok(None)
            }
        })
    }

    /// Reads either a UTF-8 string or extracts `["name"]` from a player map (zero `Value` alloc).
    pub fn read_recipient_name(&mut self) -> Result<Option<String>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL => Ok(None),
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32 | TAG_STRING8
            | TAG_STRING16 | TAG_STRING32 => {
                let bytes = this.read_string_bytes_for_tag(tag)?;
                Ok(Some(String::from_utf8_lossy(bytes).into_owned()))
            }
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => {
                let count = this.read_array_count_for_tag(tag)?;
                this.depth += 1;
                let mut found = None;
                for _ in 0..count {
                    let k = this.read_cow_str()?;
                    if k.as_ref() == "name" {
                        found = this.read_opt_string()?;
                    } else {
                        this.skip_value()?;
                    }
                }
                this.depth -= 1;
                Ok(found)
            }
            _ => {
                this.skip_payload_for_tag(tag)?;
                Ok(None)
            }
        })
    }

    pub fn read_string(&mut self) -> Result<String, WireError> {
        self.read_cow_str().map(Cow::into_owned)
    }

    pub fn read_opt_string(&mut self) -> Result<Option<String>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL => Ok(None),
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32 | TAG_STRING8
            | TAG_STRING16 | TAG_STRING32 => {
                let bytes = this.read_string_bytes_for_tag(tag)?;
                Ok(Some(String::from_utf8_lossy(bytes).into_owned()))
            }
            _ => {
                this.skip_payload_for_tag(tag)?;
                Ok(None)
            }
        })
    }

    /// Reads a map/array header returning the entry count (or `None` when `null`).
    pub fn read_map_len(&mut self) -> Result<Option<usize>, WireError> {
        self.with_resolved(|this, tag| match tag {
            TAG_NULL => Ok(None),
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => this.read_array_count_for_tag(tag).map(Some),
            other => Err(WireError::msg(format!("Expected array/map, got tag 0x{other:02x}"))),
        })
    }

    pub fn read_string_list(&mut self) -> Result<Vec<String>, WireError> {
        let Some(len) = self.read_map_len()? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::with_capacity(len.min(4096));
        for _ in 0..len {
            self.skip_value()?; // index key
            if let Some(s) = self.read_opt_string()? {
                out.push(s);
            }
        }
        Ok(out)
    }

    pub fn is_next_null(&mut self) -> Result<bool, WireError> {
        if self.pos >= self.data.len() {
            return Err(WireError::msg("Unexpected EOF in igbinary stream"));
        }
        if self.data[self.pos] == TAG_NULL {
            self.pos += 1;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Reads an `igbinary` value into `serde_json::Value` (only used for
    /// dynamic payloads like `entity` snapshots and `host_call` `params`).
    pub fn read_value(&mut self) -> Result<Value, WireError> {
        Value::deserialize(IgDeserializer { reader: self })
    }

    pub fn deserialize<T: Deserialize<'a>>(&mut self) -> Result<T, WireError> {
        T::deserialize(IgDeserializer { reader: self })
    }

    /// Skips the next value in the stream while still indexing any newly seen
    /// strings/arrays into `strings` and `refs` so later backrefs remain exact.
    pub fn skip_value(&mut self) -> Result<(), WireError> {
        if self.depth >= MAX_DECODE_DEPTH {
            return Err(WireError::msg("igbinary nesting depth exceeded in skip_value"));
        }
        let offset = self.pos;
        let mut tag = self.read_u8()?;
        if tag == TAG_REF {
            let next_offset = self.pos;
            tag = self.read_u8()?;
            if matches!(tag, TAG_REF8 | TAG_REF16 | TAG_REF32) {
                let bytes = match tag {
                    TAG_REF8 => 1,
                    TAG_REF16 => 2,
                    _ => 4,
                };
                let _ = self.read_bytes(bytes)?;
                return Ok(());
            }
            if !matches!(tag, TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32) && self.recording {
                self.refs.push(next_offset);
            }
            return self.skip_tag(tag, next_offset);
        }
        self.skip_tag(tag, offset)
    }

    fn skip_tag(&mut self, tag: u8, tag_offset: usize) -> Result<(), WireError> {
        if matches!(tag, TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32) && self.recording {
            self.refs.push(tag_offset);
        }
        self.skip_payload_for_tag(tag)
    }

    fn skip_payload_for_tag(&mut self, tag: u8) -> Result<(), WireError> {
        match tag {
            TAG_NULL | TAG_BOOL_FALSE | TAG_BOOL_TRUE | TAG_STRING_EMPTY => Ok(()),
            TAG_REF8 | TAG_LONG8P | TAG_LONG8N | TAG_STRING_ID8 => {
                let _ = self.read_bytes(1)?;
                Ok(())
            }
            TAG_REF16 | TAG_LONG16P | TAG_LONG16N | TAG_STRING_ID16 => {
                let _ = self.read_bytes(2)?;
                Ok(())
            }
            TAG_REF32 | TAG_LONG32P | TAG_LONG32N | TAG_STRING_ID32 => {
                let _ = self.read_bytes(4)?;
                Ok(())
            }
            TAG_LONG64P | TAG_LONG64N | TAG_DOUBLE => {
                let _ = self.read_bytes(8)?;
                Ok(())
            }
            TAG_STRING8 => {
                let len = self.read_u8()? as usize;
                let start = self.pos;
                let _ = self.read_bytes(len)?;
                if self.recording {
                    self.strings.push((start, start + len));
                }
                Ok(())
            }
            TAG_STRING16 => {
                let len = self.read_u16_be()? as usize;
                let start = self.pos;
                let _ = self.read_bytes(len)?;
                if self.recording {
                    self.strings.push((start, start + len));
                }
                Ok(())
            }
            TAG_STRING32 => {
                let len = self.read_u32_be()? as usize;
                let start = self.pos;
                let _ = self.read_bytes(len)?;
                if self.recording {
                    self.strings.push((start, start + len));
                }
                Ok(())
            }
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => {
                let count = self.read_array_count_for_tag(tag)?;
                self.depth += 1;
                for _ in 0..count {
                    self.skip_value()?;
                    self.skip_value()?;
                }
                self.depth -= 1;
                Ok(())
            }
            other => Err(WireError::msg(format!(
                "Unsupported igbinary opcode 0x{other:02x} in skip_value"
            ))),
        }
    }

    /// Peeks whether a non-empty array at `self.pos` begins with integer key `0`
    /// (PHP sequential list) vs a string/non-zero key (associative map).
    fn peek_looks_like_list(&self, count: usize) -> bool {
        if count == 0 {
            return true;
        }
        self.data.get(self.pos) == Some(&TAG_LONG8P)
            && self.data.get(self.pos + 1) == Some(&0)
    }
}

pub struct IgDeserializer<'de, 'r> {
    pub reader: &'r mut IgReader<'de>,
}

impl<'de, 'r> de::Deserializer<'de> for IgDeserializer<'de, 'r> {
    type Error = WireError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.reader.with_resolved(|reader, tag| match tag {
            TAG_NULL => visitor.visit_unit(),
            TAG_BOOL_FALSE => visitor.visit_bool(false),
            TAG_BOOL_TRUE => visitor.visit_bool(true),
            TAG_LONG8P | TAG_LONG8N | TAG_LONG16P | TAG_LONG16N | TAG_LONG32P | TAG_LONG32N => {
                visitor.visit_i64(reader.read_i64_for_tag(tag)?)
            }
            TAG_LONG64P => {
                let raw = reader.read_u64_be()?;
                if raw <= i64::MAX as u64 {
                    visitor.visit_i64(raw as i64)
                } else {
                    visitor.visit_u64(raw)
                }
            }
            TAG_LONG64N => visitor.visit_i64((reader.read_u64_be()?).wrapping_neg() as i64),
            TAG_DOUBLE => visitor.visit_f64(f64::from_bits(reader.read_u64_be()?)),
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32 | TAG_STRING8
            | TAG_STRING16 | TAG_STRING32 => {
                let bytes = reader.read_string_bytes_for_tag(tag)?;
                match std::str::from_utf8(bytes) {
                    Ok(s) => visitor.visit_borrowed_str(s),
                    Err(_) => visitor.visit_string(String::from_utf8_lossy(bytes).into_owned()),
                }
            }
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => {
                let count = reader.read_array_count_for_tag(tag)?;
                if reader.peek_looks_like_list(count) {
                    reader.depth += 1;
                    let res = visitor.visit_seq(IgSeqAccess {
                        reader,
                        remaining: count,
                    });
                    reader.depth -= 1;
                    res
                } else {
                    reader.depth += 1;
                    let res = visitor.visit_map(IgMapAccess {
                        reader,
                        remaining: count,
                    });
                    reader.depth -= 1;
                    res
                }
            }
            other => Err(WireError::msg(format!(
                "Unsupported igbinary opcode 0x{other:02x}"
            ))),
        })
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_bool(self.reader.read_bool()?)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i8(self.reader.read_i64()? as i8)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i16(self.reader.read_i64()? as i16)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i32(self.reader.read_i64()? as i32)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i64(self.reader.read_i64()?)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_u8(self.reader.read_u64()? as u8)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_u16(self.reader.read_u64()? as u16)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_u32(self.reader.read_u64()? as u32)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_u64(self.reader.read_u64()?)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_f32(self.reader.read_f32()?)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_f64(self.reader.read_f64()?)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        let s = self.reader.read_cow_str()?;
        let mut chars = s.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => visitor.visit_char(c),
            _ => Err(WireError::msg("Expected single char string")),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.reader.with_resolved(|reader, tag| {
            let bytes = reader.read_string_bytes_for_tag(tag)?;
            match std::str::from_utf8(bytes) {
                Ok(s) => visitor.visit_borrowed_str(s),
                Err(_) => visitor.visit_string(String::from_utf8_lossy(bytes).into_owned()),
            }
        })
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.reader.with_resolved(|reader, tag| {
            let bytes = reader.read_string_bytes_for_tag(tag)?;
            visitor.visit_borrowed_bytes(bytes)
        })
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.reader.with_resolved(|reader, tag| match tag {
            TAG_NULL => visitor.visit_none(),
            _ => {
                // Rewind isn't needed if we pass a single resolved tag wrapper; instead
                // handle Option via non-destructive null peek when un-reffed or handle inline.
                let mut single = IgPretaggedDeserializer { reader, tag };
                visitor.visit_some(&mut single)
            }
        })
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.reader.skip_value()?;
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        let Some(count) = self.reader.read_map_len()? else {
            return Err(WireError::msg("Expected sequence, got null"));
        };
        self.reader.depth += 1;
        let res = visitor.visit_seq(IgSeqAccess {
            reader: self.reader,
            remaining: count,
        });
        self.reader.depth -= 1;
        res
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        let Some(count) = self.reader.read_map_len()? else {
            return Err(WireError::msg("Expected map, got null"));
        };
        self.reader.depth += 1;
        let res = visitor.visit_map(IgMapAccess {
            reader: self.reader,
            remaining: count,
        });
        self.reader.depth -= 1;
        res
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, WireError> {
        self.deserialize_map(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, WireError> {
        self.reader.with_resolved(|reader, tag| match tag {
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32 | TAG_STRING8
            | TAG_STRING16 | TAG_STRING32 => {
                let s = String::from_utf8_lossy(reader.read_string_bytes_for_tag(tag)?);
                visitor.visit_enum(s.as_ref().into_deserializer())
            }
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => {
                let count = reader.read_array_count_for_tag(tag)?;
                if count != 1 {
                    return Err(WireError::msg("Expected 1-entry map for enum variant"));
                }
                reader.depth += 1;
                let res = visitor.visit_enum(IgEnumAccess { reader });
                reader.depth -= 1;
                res
            }
            other => Err(WireError::msg(format!(
                "Expected string or 1-entry map for enum, got 0x{other:02x}"
            ))),
        })
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.reader.skip_value()?;
        visitor.visit_unit()
    }
}

/// Deserializer wrapper for a value whose opcode `tag` was already consumed
/// (used cleanly for `deserialize_option` -> `visit_some` without re-reading).
struct IgPretaggedDeserializer<'de, 'r> {
    reader: &'r mut IgReader<'de>,
    tag: u8,
}

impl<'de, 'r> IgPretaggedDeserializer<'de, 'r> {
    fn dispatch_pretagged<'a, V: Visitor<'de>>(
        reader: &mut IgReader<'de>,
        tag: u8,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        match tag {
            TAG_NULL => visitor.visit_unit(),
            TAG_BOOL_FALSE => visitor.visit_bool(false),
            TAG_BOOL_TRUE => visitor.visit_bool(true),
            TAG_LONG8P | TAG_LONG8N | TAG_LONG16P | TAG_LONG16N | TAG_LONG32P | TAG_LONG32N => {
                visitor.visit_i64(reader.read_i64_for_tag(tag)?)
            }
            TAG_LONG64P => {
                let raw = reader.read_u64_be()?;
                if raw <= i64::MAX as u64 {
                    visitor.visit_i64(raw as i64)
                } else {
                    visitor.visit_u64(raw)
                }
            }
            TAG_LONG64N => visitor.visit_i64((reader.read_u64_be()?).wrapping_neg() as i64),
            TAG_DOUBLE => visitor.visit_f64(f64::from_bits(reader.read_u64_be()?)),
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32 | TAG_STRING8
            | TAG_STRING16 | TAG_STRING32 => {
                let bytes = reader.read_string_bytes_for_tag(tag)?;
                match std::str::from_utf8(bytes) {
                    Ok(s) => visitor.visit_borrowed_str(s),
                    Err(_) => visitor.visit_string(String::from_utf8_lossy(bytes).into_owned()),
                }
            }
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => {
                let count = reader.read_array_count_for_tag(tag)?;
                if reader.peek_looks_like_list(count) {
                    reader.depth += 1;
                    let res = visitor.visit_seq(IgSeqAccess {
                        reader,
                        remaining: count,
                    });
                    reader.depth -= 1;
                    res
                } else {
                    reader.depth += 1;
                    let res = visitor.visit_map(IgMapAccess {
                        reader,
                        remaining: count,
                    });
                    reader.depth -= 1;
                    res
                }
            }
            other => Err(WireError::msg(format!(
                "Unsupported igbinary opcode 0x{other:02x}"
            ))),
        }
    }
}

impl<'de, 'r, 's> de::Deserializer<'de> for &'s mut IgPretaggedDeserializer<'de, 'r> {
    type Error = WireError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        IgPretaggedDeserializer::dispatch_pretagged(self.reader, self.tag, visitor)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        match self.tag {
            TAG_BOOL_FALSE => visitor.visit_bool(false),
            TAG_BOOL_TRUE => visitor.visit_bool(true),
            _ => visitor.visit_bool(self.reader.read_i64_for_tag(self.tag)? != 0),
        }
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i8(self.reader.read_i64_for_tag(self.tag)? as i8)
    }
    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i16(self.reader.read_i64_for_tag(self.tag)? as i16)
    }
    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i32(self.reader.read_i64_for_tag(self.tag)? as i32)
    }
    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_i64(self.reader.read_i64_for_tag(self.tag)?)
    }
    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_u8(self.reader.read_i64_for_tag(self.tag)?.max(0) as u8)
    }
    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_u16(self.reader.read_i64_for_tag(self.tag)?.max(0) as u16)
    }
    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_u32(self.reader.read_i64_for_tag(self.tag)?.max(0) as u32)
    }
    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        match self.tag {
            TAG_LONG64P => visitor.visit_u64(self.reader.read_u64_be()?),
            _ => visitor.visit_u64(self.reader.read_i64_for_tag(self.tag)?.max(0) as u64),
        }
    }
    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_f32(self.reader.read_f64_for_tag(self.tag)? as f32)
    }
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        visitor.visit_f64(self.reader.read_f64_for_tag(self.tag)?)
    }
    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        let bytes = self.reader.read_string_bytes_for_tag(self.tag)?;
        match std::str::from_utf8(bytes) {
            Ok(s) => visitor.visit_borrowed_str(s),
            Err(_) => visitor.visit_string(String::from_utf8_lossy(bytes).into_owned()),
        }
    }
    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        self.deserialize_str(visitor)
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        let count = self.reader.read_array_count_for_tag(self.tag)?;
        self.reader.depth += 1;
        let res = visitor.visit_seq(IgSeqAccess {
            reader: self.reader,
            remaining: count,
        });
        self.reader.depth -= 1;
        res
    }
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        let count = self.reader.read_array_count_for_tag(self.tag)?;
        self.reader.depth += 1;
        let res = visitor.visit_map(IgMapAccess {
            reader: self.reader,
            remaining: count,
        });
        self.reader.depth -= 1;
        res
    }
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, WireError> {
        self.deserialize_map(visitor)
    }
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, WireError> {
        // Tag was already consumed; skip payload if any and visit unit.
        IgPretaggedDeserializer::dispatch_pretagged(self.reader, self.tag, visitor)
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        self.deserialize_unit(visitor)
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        visitor.visit_newtype_struct(self)
    }
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, WireError> {
        match self.tag {
            TAG_STRING_EMPTY | TAG_STRING_ID8 | TAG_STRING_ID16 | TAG_STRING_ID32 | TAG_STRING8
            | TAG_STRING16 | TAG_STRING32 => {
                let s = String::from_utf8_lossy(self.reader.read_string_bytes_for_tag(self.tag)?);
                visitor.visit_enum(s.as_ref().into_deserializer())
            }
            TAG_ARRAY8 | TAG_ARRAY16 | TAG_ARRAY32 => {
                let count = self.reader.read_array_count_for_tag(self.tag)?;
                if count != 1 {
                    return Err(WireError::msg("Expected 1-entry map for enum variant"));
                }
                self.reader.depth += 1;
                let res = visitor.visit_enum(IgEnumAccess { reader: self.reader });
                self.reader.depth -= 1;
                res
            }
            other => Err(WireError::msg(format!(
                "Expected string or 1-entry map for enum, got 0x{other:02x}"
            ))),
        }
    }

    serde::forward_to_deserialize_any! {
        char bytes byte_buf option tuple tuple_struct identifier ignored_any
    }
}

struct IgSeqAccess<'de, 'r> {
    reader: &'r mut IgReader<'de>,
    remaining: usize,
}

impl<'de, 'r> SeqAccess<'de> for IgSeqAccess<'de, 'r> {
    type Error = WireError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, WireError> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        // Skip the PHP array key (`0, 1, ...`).
        self.reader.skip_value()?;
        seed.deserialize(IgDeserializer { reader: self.reader }).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.remaining)
    }
}

struct IgMapAccess<'de, 'r> {
    reader: &'r mut IgReader<'de>,
    remaining: usize,
}

impl<'de, 'r> MapAccess<'de> for IgMapAccess<'de, 'r> {
    type Error = WireError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, WireError> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        seed.deserialize(IgDeserializer { reader: self.reader }).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, WireError> {
        seed.deserialize(IgDeserializer { reader: self.reader })
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.remaining)
    }
}

struct IgEnumAccess<'de, 'r> {
    reader: &'r mut IgReader<'de>,
}

impl<'de, 'r> de::EnumAccess<'de> for IgEnumAccess<'de, 'r> {
    type Error = WireError;
    type Variant = IgVariantAccess<'de, 'r>;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), WireError> {
        let val = seed.deserialize(IgDeserializer { reader: self.reader })?;
        Ok((val, IgVariantAccess { reader: self.reader }))
    }
}

struct IgVariantAccess<'de, 'r> {
    reader: &'r mut IgReader<'de>,
}

impl<'de, 'r> VariantAccess<'de> for IgVariantAccess<'de, 'r> {
    type Error = WireError;

    fn unit_variant(self) -> Result<(), WireError> {
        self.reader.skip_value()
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, WireError> {
        seed.deserialize(IgDeserializer { reader: self.reader })
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, WireError> {
        de::Deserializer::deserialize_seq(IgDeserializer { reader: self.reader }, visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, WireError> {
        de::Deserializer::deserialize_map(IgDeserializer { reader: self.reader }, visitor)
    }
}

/// Decodes an `igbinary` `IpcResponse` directly without building a DOM tree
/// for `"event"`. When `"event"` is present, records its byte offset and
/// indexes so the caller can apply mutated fields directly into the Rust event.
pub fn decode_ipc_response_from_frame(
    buf: &mut Vec<u8>,
    keep_binary_event: bool,
) -> Result<IpcResponse, PluginError> {
    let mut response = IpcResponse::default();
    let mut event_offset: Option<usize> = None;
    let tables = {
        let mut reader = IgReader::new(buf.as_slice())?;
        let Some(count) = reader.read_map_len()? else {
            return Err(PluginError::PhpRuntime(
                "IPC response root must be a map".to_string(),
            ));
        };
        for _ in 0..count {
            let key = reader.read_cow_str()?;
            match key.as_ref() {
                "status" => response.status = reader.read_string()?,
                "message" => response.message = reader.read_opt_string()?,
                "cancelled" => response.cancelled = reader.read_bool_opt()?.unwrap_or(false),
                "event" => {
                    if reader.is_next_null()? {
                        // Absent/null event snapshot.
                    } else if keep_binary_event {
                        event_offset = Some(reader.position());
                        reader.skip_value()?;
                    } else {
                        reader.skip_value()?;
                    }
                }
                "actions" => {
                    if !reader.is_next_null()? {
                        response.actions = reader.deserialize::<Vec<PluginAction>>()?;
                    }
                }
                "handled" => response.handled = reader.read_bool_opt()?.unwrap_or(false),
                "plugins" => {
                    if !reader.is_next_null()? {
                        response.plugins = reader.deserialize::<Vec<DiscoveredPluginManifest>>()?;
                    }
                }
                "commands" => {
                    response.commands = reader.read_string_list()?;
                }
                "listener_events" => {
                    response.listener_events = reader.read_string_list()?;
                }
                "listeners" => {
                    if !reader.is_next_null()? {
                        response.listeners = reader.read_u64()? as usize;
                    }
                }
                "tick" => {
                    if !reader.is_next_null()? {
                        response.tick = reader.read_u64()?;
                    }
                }
                "pending_tasks" => {
                    if !reader.is_next_null()? {
                        response.pending_tasks = reader.read_u64()?;
                    }
                }
                "data" => {
                    if !reader.is_next_null()? {
                        response.data = Some(reader.read_value()?);
                    }
                }
                _ => {
                    reader.skip_value()?;
                }
            }
        }
        reader.into_tables()
    };

    if let Some(offset) = event_offset {
        let frame = std::mem::take(buf);
        response.binary_event = Some(BinaryEventData {
            frame,
            event_offset: offset,
            strings: tables.0,
            refs: tables.1,
        });
    }

    Ok(response)
}

/// Decoded incoming PHP -> Rust `host_call` payload (avoids envelope `Value`).
pub struct DecodedHostCall {
    pub id: i64,
    pub method: String,
    pub params: Value,
}

pub fn decode_host_call_igbinary(payload: &[u8]) -> Result<DecodedHostCall, PluginError> {
    let mut reader = IgReader::new(payload)?;
    let Some(count) = reader.read_map_len()? else {
        return Err(PluginError::PhpRuntime(
            "host_call payload must be a map".to_string(),
        ));
    };
    let mut id: i64 = 0;
    let mut method = String::new();
    let mut params = Value::Null;
    for _ in 0..count {
        let key = reader.read_cow_str()?;
        match key.as_ref() {
            "id" => {
                if !reader.is_next_null()? {
                    id = reader.read_i64()?;
                }
            }
            "method" => method = reader.read_string()?,
            "params" => params = reader.read_value()?,
            _ => reader.skip_value()?,
        }
    }
    Ok(DecodedHostCall { id, method, params })
}

/// Encodes a `host_result` frame directly into `out_buf` with zero DOM wrapper.
pub fn encode_host_result_frame(
    out_buf: &mut Vec<u8>,
    id: i64,
    result: &Result<Value, String>,
) -> Result<(), PluginError> {
    begin_frame(out_buf, FRAME_KIND_HOST_RESULT);
    {
        let mut w = IgWriter::new(out_buf);
        w.write_array_header(4);
        w.write_map_entry("type", |w| w.write_str("host_result"));
        w.write_map_entry("id", |w| w.write_i64(id));
        match result {
            Ok(val) => {
                w.write_map_entry("ok", |w| w.write_bool(true));
                w.write_str("result");
                w.write_serde(val)?;
            }
            Err(err) => {
                w.write_map_entry("ok", |w| w.write_bool(false));
                w.write_map_entry("error", |w| w.write_str(err));
            }
        }
    }
    finish_frame(out_buf, FRAME_KIND_HOST_RESULT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::PlayerContext;
    use serde_json::json;

    #[test]
    fn igbinary_roundtrips_primitives_strings_and_serde_structs() {
        let mut buf = Vec::new();
        {
            let mut w = IgWriter::new(&mut buf);
            w.write_version_header();
            w.write_array_header(7);
            w.write_map_entry("null", |w| w.write_null());
            w.write_map_entry("bools", |w| {
                w.write_array_header(2);
                w.write_usize(0);
                w.write_bool(false);
                w.write_usize(1);
                w.write_bool(true);
            });
            w.write_map_entry("ints", |w| {
                w.write_array_header(5);
                for (i, n) in [0i64, -1, 300, -100_000, i64::MIN].into_iter().enumerate() {
                    w.write_usize(i);
                    w.write_i64(n);
                }
            });
            w.write_map_entry("float", |w| w.write_f64(-12.5));
            w.write_map_entry("empty", |w| w.write_str(""));
            w.write_map_entry("text", |w| w.write_str("hola mundo ✓"));
            w.write_map_entry("action", |w| {
                w.write_serde(&PluginAction::SendMessage {
                    target_player: "Steve".to_string(),
                    message: "Hola".to_string(),
                })
                .unwrap();
            });
        }

        let mut reader = IgReader::new(&buf).unwrap();
        let val = reader.read_value().unwrap();
        assert_eq!(val["null"], Value::Null);
        assert_eq!(val["bools"], json!([false, true]));
        assert_eq!(val["ints"], json!([0, -1, 300, -100_000, i64::MIN]));
        assert_eq!(val["float"], json!(-12.5));
        assert_eq!(val["empty"], json!(""));
        assert_eq!(val["text"], json!("hola mundo ✓"));
        let action: PluginAction = serde_json::from_value(val["action"].clone()).unwrap();
        assert_eq!(
            action,
            PluginAction::SendMessage {
                target_player: "Steve".to_string(),
                message: "Hola".to_string(),
            }
        );
    }

    #[test]
    fn igbinary_decodes_string_id_and_ref_backrefs() {
        // Hand-crafted PHP `igbinary_serialize([$a, &$s, $b, &$s, $a])` with string_id backref too.
        // Matches PHP's exact byte sequences observed from PHP 8.2 igbinary.
        let bytes = [
            0x00, 0x00, 0x00, 0x02, // v2
            0x14, 0x04, // root array(4) -> refs[0]
            0x06, 0x00, // key 0
            0x14, 0x01, 0x06, 0x00, 0x11, 0x05, b'S', b't', b'e', b'v', b'e', // ["Steve"] -> refs[1], strings[0]="Steve"
            0x06, 0x01, // key 1
            0x25, 0x11, 0x03, b'x', b'y', b'z', // &"xyz" -> refs[2]="xyz", strings[1]="xyz"
            0x06, 0x02, // key 2
            0x0e, 0x00, // string_id8(0) -> "Steve"
            0x06, 0x03, // key 3
            0x25, 0x01, 0x02, // &refs[2] -> "xyz"
        ];
        let mut reader = IgReader::new(&bytes).unwrap();
        let v = reader.read_value().unwrap();
        assert_eq!(v, json!([["Steve"], "xyz", "Steve", "xyz"]));
    }

    #[test]
    fn response_decoder_captures_binary_event_without_dom() {
        let mut buf = Vec::new();
        {
            let mut w = IgWriter::new(&mut buf);
            w.write_version_header();
            w.write_array_header(4);
            w.write_map_entry("status", |w| w.write_str("ok"));
            w.write_map_entry("cancelled", |w| w.write_bool(true));
            w.write_map_entry("event", |w| {
                w.write_array_header(2);
                w.write_map_entry("message", |w| w.write_str("edited"));
                w.write_map_entry("cancelled", |w| w.write_bool(true));
            });
            w.write_map_entry("actions", |w| w.write_array_header(0));
        }

        let resp = decode_ipc_response_from_frame(&mut buf, true).unwrap();
        assert_eq!(resp.status, "ok");
        assert!(resp.cancelled);
        assert!(resp.event.is_none());
        let raw = resp.binary_event.as_ref().unwrap();
        let mut er = IgReader::from_parts(
            &raw.frame,
            raw.event_offset,
            raw.strings.clone(),
            raw.refs.clone(),
        );
        let len = er.read_map_len().unwrap().unwrap();
        assert_eq!(len, 2);
        assert_eq!(er.read_string().unwrap(), "message");
        assert_eq!(er.read_string().unwrap(), "edited");
        // Verify PlayerContext serializes directly through IgWriter without Value DOM.
        let p = PlayerContext::new("Alex", "127.0.0.1:19132".parse().unwrap());
        let mut pbuf = Vec::new();
        {
            let mut w = IgWriter::new(&mut pbuf);
            w.write_version_header();
            w.write_serde(&p).unwrap();
        }
        let mut pr = IgReader::new(&pbuf).unwrap();
        let decoded: PlayerContext = pr.deserialize().unwrap();
        assert_eq!(decoded, p);
    }
}
