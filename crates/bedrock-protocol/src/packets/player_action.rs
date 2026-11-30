//! Packet ID 0x24 (36): PlayerActionPacket.
//!
//! Client -> server. Used by the death handler for `RESPAWN` (the button on
//! the death screen); `PlayerAuthInput` carries block actions separately.
//!
//! Payload layout:
//! - `runtime_entity_id`: unsigned varlong.
//! - `action`: signed varint (`PlayerAction::RESPAWN` = 7, zigzag encoded).
//! - `block_position`: block position (three signed zigzag varints).
//! - `result_position`: block position (three signed zigzag varints).
//! - `face`: signed varint (zigzag encoded).

use crate::binary::{CodecError, Reader, Writer};

/// `PlayerAction::RESPAWN`: the client accepted the death screen respawn.
pub const ACTION_RESPAWN: i32 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerActionPacket {
    pub runtime_entity_id: u64,
    pub action: i32,
    pub block_position: (i32, i32, i32),
    pub result_position: (i32, i32, i32),
    pub face: i32,
}

impl PlayerActionPacket {
    pub const PACKET_ID: u32 = 0x24;

    pub fn new(
        runtime_entity_id: u64,
        action: i32,
        block_position: (i32, i32, i32),
        result_position: (i32, i32, i32),
        face: i32,
    ) -> Self {
        Self {
            runtime_entity_id,
            action,
            block_position,
            result_position,
            face,
        }
    }

    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_var_u64(self.runtime_entity_id);
        writer.write_var_i32(self.action);
        writer.write_var_i32(self.block_position.0);
        writer.write_var_i32(self.block_position.1);
        writer.write_var_i32(self.block_position.2);
        writer.write_var_i32(self.result_position.0);
        writer.write_var_i32(self.result_position.1);
        writer.write_var_i32(self.result_position.2);
        writer.write_var_i32(self.face);
    }

    pub fn decode_payload(reader: &mut Reader) -> Result<Self, CodecError> {
        Ok(Self {
            runtime_entity_id: reader.read_var_u64()?,
            action: reader.read_var_i32()?,
            block_position: (
                reader.read_var_i32()?,
                reader.read_var_i32()?,
                reader.read_var_i32()?,
            ),
            result_position: (
                reader.read_var_i32()?,
                reader.read_var_i32()?,
                reader.read_var_i32()?,
            ),
            face: reader.read_var_i32()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_respawn_button_payload() {
        // runtime id 1, action 7 zigzag -> 14, block position (0, 0, 0),
        // result position (0, 0, 0), face 0.
        let bytes = [
            0x01, 0x0E, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let packet = PlayerActionPacket::decode_payload(&mut Reader::new(&bytes))
            .expect("decode player action");
        assert_eq!(packet.runtime_entity_id, 1);
        assert_eq!(packet.action, ACTION_RESPAWN);
        assert_eq!(packet.block_position, (0, 0, 0));
        assert_eq!(packet.result_position, (0, 0, 0));
        assert_eq!(packet.face, 0);
    }

    #[test]
    fn roundtrips_negative_block_positions() {
        let packet = PlayerActionPacket::new(42, ACTION_RESPAWN, (-16, 70, 31), (-15, 70, 31), 2);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            PlayerActionPacket::decode_payload(&mut reader).expect("decode"),
            packet
        );
        assert_eq!(reader.remaining(), 0);
    }
}
