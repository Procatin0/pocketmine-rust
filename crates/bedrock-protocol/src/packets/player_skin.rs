//! Packet ID 0x5D (93): PlayerSkinPacket.
//!
//! Bidirectional. The client sends the skin it is currently wearing; the
//! server validates it and rebroadcasts `PlayerSkinPacket` to every online
//! player (PM `Human::sendSkin()`). The `newSkinName`/`oldSkinName` fields
//! are sent empty by PM, so client-supplied names are ignored on relay.
//!
//! Payload layout:
//! - `uuid`: 16 raw bytes.
//! - `skin`: `SkinData` (see `player_list`).
//! - `new_skin_name`: string.
//! - `old_skin_name`: string.

use super::player_list::SkinData;
use crate::binary::{CodecError, Reader, Writer};

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSkinPacket {
    pub uuid: [u8; 16],
    pub skin: SkinData,
    pub new_skin_name: String,
    pub old_skin_name: String,
}

impl PlayerSkinPacket {
    pub const PACKET_ID: u32 = 0x5D;

    pub fn new(uuid: [u8; 16], skin: SkinData) -> Self {
        Self {
            uuid,
            skin,
            new_skin_name: String::new(),
            old_skin_name: String::new(),
        }
    }

    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_bytes(&self.uuid);
        self.skin.encode(writer);
        writer.write_string(&self.new_skin_name);
        writer.write_string(&self.old_skin_name);
    }

    pub fn decode_payload(reader: &mut Reader) -> Result<Self, CodecError> {
        let uuid = reader.read_bytes(16)?;
        let mut uuid_bytes = [0u8; 16];
        uuid_bytes.copy_from_slice(uuid);
        Ok(Self {
            uuid: uuid_bytes,
            skin: SkinData::decode(reader)?,
            new_skin_name: reader.read_string()?,
            old_skin_name: reader.read_string()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_a_skin_update() {
        let uuid = [7u8; 16];
        let packet = PlayerSkinPacket::new(uuid, SkinData::default_for(&uuid));
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        let decoded = PlayerSkinPacket::decode_payload(&mut reader).expect("decode");
        assert_eq!(decoded.uuid, uuid);
        assert_eq!(decoded.skin, packet.skin);
        assert_eq!(reader.remaining(), 0);
    }
}