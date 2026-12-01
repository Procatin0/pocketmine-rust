//! Packet ID 0x8A (138): EmotePacket.
//!
//! Bidirectional. The client sends the emote it played; the server rebroadcasts
//! it to the player's viewers with `FLAG_SERVER` and
//! `FLAG_MUTE_ANNOUNCEMENT` (PM `StandardEntityEventBroadcaster::onEmote()`),
//! always with `emoteLengthTicks = 0` and empty Xbox/platform ids so client
//! supplied values are never trusted.
//!
//! Payload layout:
//! - `actor_runtime_id`: unsigned varlong.
//! - `emote_id`: string.
//! - `emote_length_ticks`: unsigned varint.
//! - `xbox_user_id`: string.
//! - `platform_chat_id`: string.
//! - `flags`: unsigned byte.

use crate::binary::{CodecError, Reader, Writer};

pub const FLAG_SERVER: u8 = 1 << 0;
pub const FLAG_MUTE_ANNOUNCEMENT: u8 = 1 << 1;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmotePacket {
    pub actor_runtime_id: u64,
    pub emote_id: String,
    pub emote_length_ticks: u32,
    pub xbox_user_id: String,
    pub platform_chat_id: String,
    pub flags: u8,
}

impl EmotePacket {
    pub const PACKET_ID: u32 = 0x8A;

    pub fn new(
        actor_runtime_id: u64,
        emote_id: impl Into<String>,
        emote_length_ticks: u32,
        xbox_user_id: impl Into<String>,
        platform_chat_id: impl Into<String>,
        flags: u8,
    ) -> Self {
        Self {
            actor_runtime_id,
            emote_id: emote_id.into(),
            emote_length_ticks,
            xbox_user_id: xbox_user_id.into(),
            platform_chat_id: platform_chat_id.into(),
            flags,
        }
    }

    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_var_u64(self.actor_runtime_id);
        writer.write_string(&self.emote_id);
        writer.write_var_u32(self.emote_length_ticks);
        writer.write_string(&self.xbox_user_id);
        writer.write_string(&self.platform_chat_id);
        writer.write_byte(self.flags);
    }

    pub fn decode_payload(reader: &mut Reader) -> Result<Self, CodecError> {
        Ok(Self {
            actor_runtime_id: reader.read_var_u64()?,
            emote_id: reader.read_string()?,
            emote_length_ticks: reader.read_var_u32()?,
            xbox_user_id: reader.read_string()?,
            platform_chat_id: reader.read_string()?,
            flags: reader.read_byte()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_an_emote() {
        let packet = EmotePacket::new(7, "emote:wave", 0, "", "", FLAG_SERVER);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            EmotePacket::decode_payload(&mut reader).expect("decode"),
            packet
        );
        assert_eq!(reader.remaining(), 0);
    }
}