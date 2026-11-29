use crate::binary::{CodecError, Reader, Writer};
use crate::Packet;

/// Packet ID 28 (0x1C): MobEffectPacket.
///
/// Port of the Bedrock 1.26.60 layout:
/// target runtime id, event id (u8), effect id (varint32), amplifier
/// (varint32), show particles (bool), duration (varint32), input tick
/// (varuint64) and ambient (bool).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobEffectPacket {
    pub target_runtime_id: u64,
    pub event_id: u8,
    pub effect_id: i32,
    pub amplifier: i32,
    pub particles: bool,
    pub duration: i32,
    pub tick: u64,
    pub ambient: bool,
}

impl MobEffectPacket {
    pub const PACKET_ID: u32 = 0x1C;

    pub const EVENT_ADD: u8 = 1;
    pub const EVENT_UPDATE: u8 = 2;
    pub const EVENT_REMOVE: u8 = 3;

    pub fn add(
        target_runtime_id: u64,
        effect_id: i32,
        amplifier: i32,
        duration: i32,
        particles: bool,
        ambient: bool,
    ) -> Self {
        Self {
            target_runtime_id,
            event_id: Self::EVENT_ADD,
            effect_id,
            amplifier,
            particles,
            duration,
            tick: 0,
            ambient,
        }
    }

    pub fn update(
        target_runtime_id: u64,
        effect_id: i32,
        amplifier: i32,
        duration: i32,
        particles: bool,
        ambient: bool,
    ) -> Self {
        Self {
            target_runtime_id,
            event_id: Self::EVENT_UPDATE,
            effect_id,
            amplifier,
            particles,
            duration,
            tick: 0,
            ambient,
        }
    }

    pub fn remove(target_runtime_id: u64, effect_id: i32) -> Self {
        Self {
            target_runtime_id,
            event_id: Self::EVENT_REMOVE,
            effect_id,
            amplifier: 0,
            particles: false,
            duration: 0,
            tick: 0,
            ambient: false,
        }
    }
}

impl Packet for MobEffectPacket {
    fn packet_id(&self) -> u32 {
        Self::PACKET_ID
    }

    fn encode(&self, writer: &mut Writer) -> Result<(), CodecError> {
        self.encode_payload(writer);
        Ok(())
    }

    fn decode(reader: &mut Reader) -> Result<Self, CodecError> {
        Ok(Self {
            target_runtime_id: reader.read_var_u64()?,
            event_id: reader.read_i8()? as u8,
            effect_id: reader.read_var_u32()? as i32,
            amplifier: reader.read_var_u32()? as i32,
            particles: reader.read_bool()?,
            duration: reader.read_var_u32()? as i32,
            tick: reader.read_var_u64()?,
            ambient: reader.read_bool()?,
        })
    }
}

impl MobEffectPacket {
    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_var_u64(self.target_runtime_id);
        writer.write_i8(self.event_id as i8);
        writer.write_var_u32(self.effect_id as u32);
        writer.write_var_u32(self.amplifier as u32);
        writer.write_bool(self.particles);
        writer.write_var_u32(self.duration as u32);
        writer.write_var_u64(self.tick);
        writer.write_bool(self.ambient);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_round_trip_and_wire_layout() {
        let packet = MobEffectPacket::add(1, 1, 0, 200, true, false);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        assert_eq!(bytes, vec![1, 1, 1, 0, 1, 200, 1, 0, 0]);
        let mut reader = Reader::new(&bytes);
        assert_eq!(MobEffectPacket::decode(&mut reader).unwrap(), packet);
    }

    #[test]
    fn remove_round_trip() {
        let packet = MobEffectPacket::remove(70, 2);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(MobEffectPacket::decode(&mut reader).unwrap(), packet);
    }
}
