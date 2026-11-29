//! Packet ID 0x33 (51): ContainerSetDataPacket.
//! Sends integer container properties (e.g. furnace cook progress / remaining
//! burn fuel, brewing stand brew time / fuel amount) to open viewers.
//!
//! Layout: window_id u8, property var_i32, value var_i32.

use crate::binary::{CodecError, Reader, Writer};

pub const PROPERTY_FURNACE_SMELT_PROGRESS: i32 = 0;
pub const PROPERTY_FURNACE_REMAINING_FUEL: i32 = 1;
pub const PROPERTY_FURNACE_TOTAL_FUEL: i32 = 2;
pub const PROPERTY_FURNACE_STORED_XP: i32 = 3;

pub const PROPERTY_BREWING_BREW_TIME: i32 = 0;
pub const PROPERTY_BREWING_FUEL_AMOUNT: i32 = 1;
pub const PROPERTY_BREWING_FUEL_TOTAL: i32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContainerSetDataPacket {
    pub window_id: u8,
    pub property: i32,
    pub value: i32,
}

impl ContainerSetDataPacket {
    pub const PACKET_ID: u32 = 0x33;

    pub fn new(window_id: u8, property: i32, value: i32) -> Self {
        Self {
            window_id,
            property,
            value,
        }
    }

    pub fn encode_payload(&self, writer: &mut Writer) {
        writer.write_byte(self.window_id);
        writer.write_var_i32(self.property);
        writer.write_var_i32(self.value);
    }

    pub fn decode_payload(reader: &mut Reader) -> Result<Self, CodecError> {
        Ok(Self {
            window_id: reader.read_byte()?,
            property: reader.read_var_i32()?,
            value: reader.read_var_i32()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips() {
        let packet = ContainerSetDataPacket::new(15, PROPERTY_FURNACE_SMELT_PROGRESS, 125);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(ContainerSetDataPacket::decode_payload(&mut reader).unwrap(), packet);
        assert_eq!(reader.remaining(), 0);
    }
}
