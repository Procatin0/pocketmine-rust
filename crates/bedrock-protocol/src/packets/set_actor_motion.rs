use crate::binary::{CodecError, Reader, Writer};
use crate::types::Vector3f;
use crate::Packet;

/// Packet ID 0x28 (40): SetActorMotionPacket.
///
/// `PlayerAuthInputPacket`/`InventoryTransactionPacket` attacks only carry the
/// target runtime id. Bedrock applies knockback on the client, so the server
/// has to push the new velocity itself with this packet; the client integrates
/// it into the next movement tick.
#[derive(Debug, Clone, PartialEq)]
pub struct SetActorMotionPacket {
    pub actor_runtime_id: u64,
    pub velocity: Vector3f,
}

impl SetActorMotionPacket {
    pub const PACKET_ID: u32 = 0x28;

    pub fn new(actor_runtime_id: u64, velocity: Vector3f) -> Self {
        Self {
            actor_runtime_id,
            velocity,
        }
    }
}

impl Packet for SetActorMotionPacket {
    fn packet_id(&self) -> u32 {
        Self::PACKET_ID
    }

    fn encode(&self, writer: &mut Writer) -> Result<(), CodecError> {
        self.encode_payload(writer);
        Ok(())
    }

    fn decode(reader: &mut Reader) -> Result<Self, CodecError> {
        Ok(Self {
            actor_runtime_id: reader.read_var_u64()?,
            velocity: Vector3f::read(reader)?,
        })
    }
}

impl SetActorMotionPacket {
    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_var_u64(self.actor_runtime_id);
        self.velocity.write(writer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let packet = SetActorMotionPacket::new(70, Vector3f::new(0.25, 0.4, -0.25));
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        let decoded = SetActorMotionPacket::decode(&mut reader).unwrap();
        assert_eq!(decoded, packet);
    }
}
