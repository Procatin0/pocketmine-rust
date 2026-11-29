pub mod block;
pub mod entity;
pub mod player;
pub mod server;
pub mod world;

use crate::context::PlayerContext;
use crate::error::PluginError;
use crate::runtime::wire::IgReader;

pub(crate) fn apply_wire_map(
    reader: &mut IgReader<'_>,
    mut on_field: impl FnMut(&str, &mut IgReader<'_>) -> Result<(), PluginError>,
) -> Result<(), PluginError> {
    let Some(count) = reader.read_map_len()? else {
        return Ok(());
    };
    for _ in 0..count {
        let key = reader.read_cow_str()?;
        on_field(key.as_ref(), reader)?;
    }
    Ok(())
}

pub(crate) fn apply_wire_player(
    field: &mut PlayerContext,
    reader: &mut IgReader<'_>,
) -> Result<(), PluginError> {
    field.apply_wire(reader)
}

pub(crate) fn apply_wire_recipients(
    field: &mut Vec<String>,
    reader: &mut IgReader<'_>,
) -> Result<(), PluginError> {
    let Some(count) = reader.read_map_len()? else {
        return Ok(());
    };
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        reader.skip_value()?; // index key
        if let Some(name) = reader.read_recipient_name()? {
            out.push(name);
        }
    }
    *field = out;
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_string(field: &mut String, reader: &mut IgReader<'_>) -> Result<(), PluginError> {
    if let Some(s) = reader.read_opt_string()? {
        *field = s;
    }
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_i32(field: &mut i32, reader: &mut IgReader<'_>) -> Result<(), PluginError> {
    if let Some(v) = reader.read_i32_lossy()? {
        *field = v;
    }
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_u32(field: &mut u32, reader: &mut IgReader<'_>) -> Result<(), PluginError> {
    if let Some(v) = reader.read_u32_lossy()? {
        *field = v;
    }
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_u8(field: &mut u8, reader: &mut IgReader<'_>) -> Result<(), PluginError> {
    if let Some(v) = reader.read_u32_lossy()? {
        *field = v as u8;
    }
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_f64(field: &mut f64, reader: &mut IgReader<'_>) -> Result<(), PluginError> {
    if let Some(v) = reader.read_f64_opt()? {
        *field = v;
    }
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_f32(field: &mut f32, reader: &mut IgReader<'_>) -> Result<(), PluginError> {
    if let Some(v) = reader.read_f64_opt()? {
        *field = v as f32;
    }
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_bool(field: &mut bool, reader: &mut IgReader<'_>) -> Result<(), PluginError> {
    if let Some(v) = reader.read_bool_opt()? {
        *field = v;
    }
    Ok(())
}

#[inline]
pub(crate) fn apply_wire_entity(
    field: &mut serde_json::Value,
    reader: &mut IgReader<'_>,
) -> Result<(), PluginError> {
    let val = reader.read_value()?;
    if val.is_object() {
        *field = val;
    }
    Ok(())
}

pub(crate) fn read_wire_position(reader: &mut IgReader<'_>) -> Result<Option<(f64, f64, f64)>, PluginError> {
    let Some(count) = reader.read_map_len()? else {
        return Ok(None);
    };
    let mut coords = [0.0f64; 3];
    let mut got_xyz = [false; 3];
    for _ in 0..count {
        let key = reader.read_cow_str()?;
        match key.as_ref() {
            "x" => {
                if let Some(v) = reader.read_f64_opt()? {
                    coords[0] = v;
                    got_xyz[0] = true;
                }
            }
            "y" => {
                if let Some(v) = reader.read_f64_opt()? {
                    coords[1] = v;
                    got_xyz[1] = true;
                }
            }
            "z" => {
                if let Some(v) = reader.read_f64_opt()? {
                    coords[2] = v;
                    got_xyz[2] = true;
                }
            }
            // Also handles integer list indices `[x, y, z]`.
            _ => {
                if let Some(idx) = key.as_ref().parse::<usize>().ok().filter(|&i| i < 3) {
                    if let Some(v) = reader.read_f64_opt()? {
                        coords[idx] = v;
                        got_xyz[idx] = true;
                    }
                } else {
                    reader.skip_value()?;
                }
            }
        }
    }
    if got_xyz == [true, true, true] {
        Ok(Some((coords[0], coords[1], coords[2])))
    } else {
        Ok(None)
    }
}

pub use block::{
    AnvilDamageEvent, BlockBreakEvent, BlockFormEvent, BlockPlaceEvent, BlockSpreadEvent,
    PlayerInteractEvent,
};
pub use entity::{
    AffectedBlock, EntityDamageByChildEntityEvent, EntityDamageByEntityEvent, EntityDamageEvent,
    EntityDeathEvent, EntityDespawnEvent, EntityExplodeEvent, EntitySpawnEvent,
    CAUSE_BLOCK_EXPLOSION, CAUSE_CONTACT,
    CAUSE_CUSTOM, CAUSE_DROWNING, CAUSE_ENTITY_ATTACK, CAUSE_ENTITY_EXPLOSION, CAUSE_FALL,
    CAUSE_FIRE, CAUSE_FIRE_TICK, CAUSE_LAVA, CAUSE_MAGIC, CAUSE_PROJECTILE, CAUSE_STARVATION,
    CAUSE_SUFFOCATION, CAUSE_SUICIDE, CAUSE_VOID,
};
pub use player::{
    MoveLocation, PlayerChatEvent, PlayerCommandPreprocessEvent, PlayerDeathEvent,
    PlayerJoinEvent, PlayerMoveEvent, PlayerQuitEvent, PlayerRespawnEvent,
};
pub use server::ServerCommandEvent;
pub use world::{
    ChunkLoadEvent, ChunkPopulateEvent, ChunkUnloadEvent, SpawnChangeEvent,
    WorldDifficultyChangeEvent, WorldInitEvent, WorldLoadEvent, WorldParticleEvent,
    WorldSaveEvent, WorldSoundEvent, WorldUnloadEvent,
};
