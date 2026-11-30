//! Packet ID 0x22 (34): BlockPickRequestPacket.
//!
//! Client -> server. The player middle-clicked a block in creative: vanilla
//! asks the server to put that block's item in the inventory. PocketMine
//! handles it in `InGamePacketHandler::handleBlockPickRequest()`, which
//! delegates to `Player::pickBlock()`.
//!
//! Payload layout:
//! - `block_position`: block position (three signed zigzag varints).
//! - `add_user_data`: bool (one byte).
//! - `hotbar_slot`: unsigned byte. PocketMine ignores it and chooses the slot
//!   through the inventory pick/equip logic, but it is part of the packet.

use crate::binary::{CodecError, Reader, Writer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BlockPickRequestPacket {
    pub block_position: (i32, i32, i32),
    pub add_user_data: bool,
    pub hotbar_slot: u8,
}

impl BlockPickRequestPacket {
    pub const PACKET_ID: u32 = 0x22;

    pub fn new(block_position: (i32, i32, i32), add_user_data: bool, hotbar_slot: u8) -> Self {
        Self {
            block_position,
            add_user_data,
            hotbar_slot,
        }
    }

    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_var_i32(self.block_position.0);
        writer.write_var_i32(self.block_position.1);
        writer.write_var_i32(self.block_position.2);
        writer.write_bool(self.add_user_data);
        writer.write_byte(self.hotbar_slot);
    }

    pub fn decode_payload(reader: &mut Reader) -> Result<Self, CodecError> {
        Ok(Self {
            block_position: (
                reader.read_var_i32()?,
                reader.read_var_i32()?,
                reader.read_var_i32()?,
            ),
            add_user_data: reader.read_bool()?,
            hotbar_slot: reader.read_byte()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_a_pick_with_tile_data() {
        // (1, 64, -2) zigzag -> 2, 128, 3; addUserData = true; slot 4.
        let bytes = [0x02, 0x80, 0x01, 0x03, 0x01, 0x04];
        let packet = BlockPickRequestPacket::decode_payload(&mut Reader::new(&bytes))
            .expect("decode block pick");
        assert_eq!(packet.block_position, (1, 64, -2));
        assert!(packet.add_user_data);
        assert_eq!(packet.hotbar_slot, 4);
    }

    #[test]
    fn roundtrips_a_plain_pick() {
        let packet = BlockPickRequestPacket::new((-16, 70, 31), false, 8);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            BlockPickRequestPacket::decode_payload(&mut reader).expect("decode"),
            packet
        );
        assert_eq!(reader.remaining(), 0);
    }
}