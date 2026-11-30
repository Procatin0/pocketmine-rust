//! Packet ID 0x23 (35): ActorPickRequestPacket.
//!
//! Client -> server. The player middle-clicked an entity in creative;
//! PocketMine answers through `Player::pickEntity()`. Only a few entity
//! classes override `getPickedItem()`, so most targets are a silent no-op.
//!
//! Payload layout:
//! - `actor_unique_id`: signed 64-bit little-endian (`LE::writeSignedLong`).
//! - `hotbar_slot`: unsigned byte.
//! - `add_user_data`: bool (one byte).

use crate::binary::{CodecError, Reader, Writer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActorPickRequestPacket {
    pub actor_unique_id: i64,
    pub hotbar_slot: u8,
    pub add_user_data: bool,
}

impl ActorPickRequestPacket {
    pub const PACKET_ID: u32 = 0x23;

    pub fn new(actor_unique_id: i64, hotbar_slot: u8, add_user_data: bool) -> Self {
        Self {
            actor_unique_id,
            hotbar_slot,
            add_user_data,
        }
    }

    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_i64_le(self.actor_unique_id);
        writer.write_byte(self.hotbar_slot);
        writer.write_bool(self.add_user_data);
    }

    pub fn decode_payload(reader: &mut Reader) -> Result<Self, CodecError> {
        Ok(Self {
            actor_unique_id: reader.read_i64_le()?,
            hotbar_slot: reader.read_byte()?,
            add_user_data: reader.read_bool()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_an_entity_pick() {
        // Actor id 2 as little-endian i64, slot 3, addUserData = false.
        let bytes = [0x02, 0, 0, 0, 0, 0, 0, 0, 0x03, 0x00];
        let packet = ActorPickRequestPacket::decode_payload(&mut Reader::new(&bytes))
            .expect("decode actor pick");
        assert_eq!(packet.actor_unique_id, 2);
        assert_eq!(packet.hotbar_slot, 3);
        assert!(!packet.add_user_data);
    }

    #[test]
    fn roundtrips_a_negative_actor_id() {
        let packet = ActorPickRequestPacket::new(-42, 0, true);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            ActorPickRequestPacket::decode_payload(&mut reader).expect("decode"),
            packet
        );
        assert_eq!(reader.remaining(), 0);
    }
}