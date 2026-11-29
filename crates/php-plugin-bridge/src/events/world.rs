//! World events of `pocketmine\event\world\*`, ported from PM5.
//!
//! `WorldState` has no plugin manager (the dispatch lives in `SessionManager`),
//! so these events are queued by the world mutation that causes them
//! (`World::setSpawnLocation()`, `World::setDifficulty()`, `World::save()`) and
//! dispatched on the next tick. All three are non-cancellable in PocketMine, so
//! the deferral cannot change the outcome: a listener only observes the change.

use serde_json::{json, Value};

use crate::event::Event;

fn apply_string(field: &mut String, data: &Value, key: &str) {
    if let Some(value) = data.get(key).and_then(Value::as_str) {
        *field = value.to_string();
    }
}

fn apply_f64(field: &mut f64, data: &Value, key: &str) {
    if let Some(value) = data.get(key) {
        if let Some(number) = value.as_f64() {
            *field = number;
        }
    }
}

fn apply_i32(field: &mut i32, data: &Value, key: &str) {
    if let Some(value) = data.get(key) {
        if let Some(number) = value.as_i64() {
            *field = number as i32;
        } else if let Some(number) = value.as_u64() {
            *field = number as i32;
        }
    }
}

fn apply_bool(field: &mut bool, data: &Value, key: &str) {
    if let Some(value) = data.get(key).and_then(Value::as_bool) {
        *field = value;
    }
}

/// `ChunkLoadEvent`: fired when a chunk is loaded or newly created by the world
/// generator. `new_chunk` is `false` when it came from storage; this port has no
/// chunk storage, so every column is generated on demand (`new_chunk = true`).
pub struct ChunkLoadEvent {
    pub world: String,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub new_chunk: bool,
}

impl ChunkLoadEvent {
    pub fn new(world: impl Into<String>, chunk_x: i32, chunk_z: i32, new_chunk: bool) -> Self {
        Self {
            world: world.into(),
            chunk_x,
            chunk_z,
            new_chunk,
        }
    }
}

impl Event for ChunkLoadEvent {
    fn name(&self) -> &str {
        "ChunkLoadEvent"
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "chunk_x": self.chunk_x,
            "chunk_z": self.chunk_z,
            "new_chunk": self.new_chunk,
            "cancelled": false
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_i32(&mut self.chunk_x, value, "chunk_x");
        apply_i32(&mut self.chunk_z, value, "chunk_z");
        if let Some(new_chunk) = value.get("new_chunk").and_then(Value::as_bool) {
            self.new_chunk = new_chunk;
        }
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(5);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("chunk_x", |w| w.write_i32(self.chunk_x));
        w.write_map_entry("chunk_z", |w| w.write_i32(self.chunk_z));
        w.write_map_entry("new_chunk", |w| w.write_bool(self.new_chunk));
        w.write_map_entry("cancelled", |w| w.write_bool(false));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| {
            match key {
                "world" => {
                    if let Some(s) = r.read_opt_string()? {
                        self.world = s;
                    }
                }
                "chunk_x" => {
                    if let Some(v) = r.read_i32_lossy()? {
                        self.chunk_x = v;
                    }
                }
                "chunk_z" => {
                    if let Some(v) = r.read_i32_lossy()? {
                        self.chunk_z = v;
                    }
                }
                "new_chunk" => {
                    if let Some(b) = r.read_bool_opt()? {
                        self.new_chunk = b;
                    }
                }
                _ => r.skip_value()?,
            }
            Ok(())
        })
    }
}

/// `WorldSaveEvent`: fired by `World::save()` before the snapshot is written
/// (manual save, `/save-all` and the autosave pass).
pub struct WorldSaveEvent {
    pub world: String,
}

impl WorldSaveEvent {
    pub fn new(world: impl Into<String>) -> Self {
        Self {
            world: world.into(),
        }
    }
}

impl Event for WorldSaveEvent {
    fn name(&self) -> &str {
        "WorldSaveEvent"
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "cancelled": false
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(2);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("cancelled", |w| w.write_bool(false));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

/// `SpawnChangeEvent`: fired after `World::setSpawnLocation()` moved the spawn,
/// carrying the previous one.
pub struct SpawnChangeEvent {
    pub world: String,
    pub previous_x: f64,
    pub previous_y: f64,
    pub previous_z: f64,
}

impl SpawnChangeEvent {
    pub fn new(world: impl Into<String>, previous_x: f64, previous_y: f64, previous_z: f64) -> Self {
        Self {
            world: world.into(),
            previous_x,
            previous_y,
            previous_z,
        }
    }
}

impl Event for SpawnChangeEvent {
    fn name(&self) -> &str {
        "SpawnChangeEvent"
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "previous_x": self.previous_x,
            "previous_y": self.previous_y,
            "previous_z": self.previous_z,
            "cancelled": false
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_f64(&mut self.previous_x, value, "previous_x");
        apply_f64(&mut self.previous_y, value, "previous_y");
        apply_f64(&mut self.previous_z, value, "previous_z");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(5);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("previous_x", |w| w.write_f64(self.previous_x));
        w.write_map_entry("previous_y", |w| w.write_f64(self.previous_y));
        w.write_map_entry("previous_z", |w| w.write_f64(self.previous_z));
        w.write_map_entry("cancelled", |w| w.write_bool(false));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            "previous_x" => crate::events::apply_wire_f64(&mut self.previous_x, r),
            "previous_y" => crate::events::apply_wire_f64(&mut self.previous_y, r),
            "previous_z" => crate::events::apply_wire_f64(&mut self.previous_z, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

/// `WorldDifficultyChangeEvent`: fired by `World::setDifficulty()` with the old
/// and the requested difficulty.
pub struct WorldDifficultyChangeEvent {
    pub world: String,
    pub old_difficulty: i32,
    pub new_difficulty: i32,
}

impl WorldDifficultyChangeEvent {
    pub fn new(world: impl Into<String>, old_difficulty: i32, new_difficulty: i32) -> Self {
        Self {
            world: world.into(),
            old_difficulty,
            new_difficulty,
        }
    }
}

impl Event for WorldDifficultyChangeEvent {
    fn name(&self) -> &str {
        "WorldDifficultyChangeEvent"
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "old_difficulty": self.old_difficulty,
            "new_difficulty": self.new_difficulty,
            "cancelled": false
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_i32(&mut self.old_difficulty, value, "old_difficulty");
        apply_i32(&mut self.new_difficulty, value, "new_difficulty");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(4);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("old_difficulty", |w| w.write_i32(self.old_difficulty));
        w.write_map_entry("new_difficulty", |w| w.write_i32(self.new_difficulty));
        w.write_map_entry("cancelled", |w| w.write_bool(false));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            "old_difficulty" => crate::events::apply_wire_i32(&mut self.old_difficulty, r),
            "new_difficulty" => crate::events::apply_wire_i32(&mut self.new_difficulty, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

fn apply_recipients(field: &mut Vec<String>, data: &Value) {
    if let Some(values) = data.get("recipients").and_then(Value::as_array) {
        *field = values
            .iter()
            .filter_map(|value| value.as_str())
            .map(str::to_string)
            .collect();
    }
}

/// `WorldSoundEvent`: `World::addSound()` is about to play a sound.
///
/// A PHP host call cannot dispatch events (the runtime is already inside the
/// call), so `world.add_sound` queues the effect and `SessionManager` fires
/// this event on the next tick, before broadcasting. Cancelling drops the
/// packet; `setSound()`/`setRecipients()` change what is sent.
///
/// The sound travels as its wire description (`sound` name or `event_id`)
/// because a PHP `Sound` object cannot cross the IPC boundary.
pub struct WorldSoundEvent {
    pub world: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// `LevelSoundEvent` name (`"place"`, ...), when the sound is one.
    pub sound: Option<String>,
    /// `LevelEvent` id (`ClickSound`, ...), when the sound is one.
    pub event_id: Option<i32>,
    /// Block runtime id (level sound) or `pitch * 1000` (level event).
    pub extra_data: i32,
    /// Lower-case player names; empty means every viewer of the chunk.
    pub recipients: Vec<String>,
    pub cancelled: bool,
}

impl WorldSoundEvent {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        world: impl Into<String>,
        sound: Option<String>,
        event_id: Option<i32>,
        extra_data: i32,
        x: f64,
        y: f64,
        z: f64,
        recipients: Vec<String>,
    ) -> Self {
        Self {
            world: world.into(),
            x,
            y,
            z,
            sound,
            event_id,
            extra_data,
            recipients,
            cancelled: false,
        }
    }
}

impl Event for WorldSoundEvent {
    fn name(&self) -> &str {
        "WorldSoundEvent"
    }

    fn is_cancellable(&self) -> bool {
        true
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "x": self.x,
            "y": self.y,
            "z": self.z,
            "sound": self.sound,
            "event_id": self.event_id,
            "extra_data": self.extra_data,
            "recipients": self.recipients,
            "cancelled": self.cancelled
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_f64(&mut self.x, value, "x");
        apply_f64(&mut self.y, value, "y");
        apply_f64(&mut self.z, value, "z");
        if value.get("sound").is_some() {
            self.sound = value
                .get("sound")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if value.get("event_id").is_some() {
            self.event_id = value
                .get("event_id")
                .and_then(Value::as_i64)
                .map(|id| id as i32);
        }
        apply_i32(&mut self.extra_data, value, "extra_data");
        apply_recipients(&mut self.recipients, value);
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(9);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("x", |w| w.write_f64(self.x));
        w.write_map_entry("y", |w| w.write_f64(self.y));
        w.write_map_entry("z", |w| w.write_f64(self.z));
        w.write_map_entry("sound", |w| match &self.sound {
            Some(s) => w.write_str(s),
            None => w.write_null(),
        });
        w.write_map_entry("event_id", |w| match self.event_id {
            Some(id) => w.write_i32(id),
            None => w.write_null(),
        });
        w.write_map_entry("extra_data", |w| w.write_i32(self.extra_data));
        w.write_map_entry("recipients", |w| w.write_str_slice(&self.recipients));
        w.write_map_entry("cancelled", |w| w.write_bool(self.cancelled));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            "x" => crate::events::apply_wire_f64(&mut self.x, r),
            "y" => crate::events::apply_wire_f64(&mut self.y, r),
            "z" => crate::events::apply_wire_f64(&mut self.z, r),
            "sound" => {
                self.sound = r.read_opt_string()?;
                Ok(())
            }
            "event_id" => {
                self.event_id = r.read_i32_lossy()?;
                Ok(())
            }
            "extra_data" => crate::events::apply_wire_i32(&mut self.extra_data, r),
            "recipients" => crate::events::apply_wire_recipients(&mut self.recipients, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

/// `WorldParticleEvent`: `World::addParticle()` is about to spawn particles.
///
/// Same deferral as [`WorldSoundEvent`]. The particle travels as its
/// `LevelEventPacket` id/data pair; `event_id == 0` means the listener replaced
/// it with a particle the bridge cannot encode and the packet is dropped
/// (PM would send nothing for an empty `encode()`).
pub struct WorldParticleEvent {
    pub world: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// `LevelEventPacket` event id (already masked for standard particles).
    pub event_id: i32,
    pub event_data: i32,
    pub recipients: Vec<String>,
    pub cancelled: bool,
}

impl WorldParticleEvent {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        world: impl Into<String>,
        event_id: i32,
        event_data: i32,
        x: f64,
        y: f64,
        z: f64,
        recipients: Vec<String>,
    ) -> Self {
        Self {
            world: world.into(),
            x,
            y,
            z,
            event_id,
            event_data,
            recipients,
            cancelled: false,
        }
    }
}

impl Event for WorldParticleEvent {
    fn name(&self) -> &str {
        "WorldParticleEvent"
    }

    fn is_cancellable(&self) -> bool {
        true
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "x": self.x,
            "y": self.y,
            "z": self.z,
            "event_id": self.event_id,
            "event_data": self.event_data,
            "recipients": self.recipients,
            "cancelled": self.cancelled
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_f64(&mut self.x, value, "x");
        apply_f64(&mut self.y, value, "y");
        apply_f64(&mut self.z, value, "z");
        apply_i32(&mut self.event_id, value, "event_id");
        apply_i32(&mut self.event_data, value, "event_data");
        apply_recipients(&mut self.recipients, value);
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(8);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("x", |w| w.write_f64(self.x));
        w.write_map_entry("y", |w| w.write_f64(self.y));
        w.write_map_entry("z", |w| w.write_f64(self.z));
        w.write_map_entry("event_id", |w| w.write_i32(self.event_id));
        w.write_map_entry("event_data", |w| w.write_i32(self.event_data));
        w.write_map_entry("recipients", |w| w.write_str_slice(&self.recipients));
        w.write_map_entry("cancelled", |w| w.write_bool(self.cancelled));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            "x" => crate::events::apply_wire_f64(&mut self.x, r),
            "y" => crate::events::apply_wire_f64(&mut self.y, r),
            "z" => crate::events::apply_wire_f64(&mut self.z, r),
            "event_id" => crate::events::apply_wire_i32(&mut self.event_id, r),
            "event_data" => crate::events::apply_wire_i32(&mut self.event_data, r),
            "recipients" => crate::events::apply_wire_recipients(&mut self.recipients, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

fn encode_world_only_wire(
    world: &str,
    cancelled: bool,
    w: &mut crate::runtime::wire::IgWriter<'_>,
) -> Result<(), crate::error::PluginError> {
    w.write_array_header(2);
    w.write_map_entry("world", |w| w.write_str(world));
    w.write_map_entry("cancelled", |w| w.write_bool(cancelled));
    Ok(())
}

/// `ChunkPopulateEvent`: fired after a chunk finishes population. Non-cancellable.
pub struct ChunkPopulateEvent {
    pub world: String,
    pub chunk_x: i32,
    pub chunk_z: i32,
}

impl ChunkPopulateEvent {
    pub fn new(world: impl Into<String>, chunk_x: i32, chunk_z: i32) -> Self {
        Self {
            world: world.into(),
            chunk_x,
            chunk_z,
        }
    }
}

impl Event for ChunkPopulateEvent {
    fn name(&self) -> &str {
        "ChunkPopulateEvent"
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "chunk_x": self.chunk_x,
            "chunk_z": self.chunk_z,
            "cancelled": false
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_i32(&mut self.chunk_x, value, "chunk_x");
        apply_i32(&mut self.chunk_z, value, "chunk_z");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(4);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("chunk_x", |w| w.write_i32(self.chunk_x));
        w.write_map_entry("chunk_z", |w| w.write_i32(self.chunk_z));
        w.write_map_entry("cancelled", |w| w.write_bool(false));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            "chunk_x" => crate::events::apply_wire_i32(&mut self.chunk_x, r),
            "chunk_z" => crate::events::apply_wire_i32(&mut self.chunk_z, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

/// `ChunkUnloadEvent`: fired before a chunk is unloaded from memory. Cancellable.
pub struct ChunkUnloadEvent {
    pub world: String,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub save: bool,
    pub cancelled: bool,
}

impl ChunkUnloadEvent {
    pub fn new(world: impl Into<String>, chunk_x: i32, chunk_z: i32, save: bool) -> Self {
        Self {
            world: world.into(),
            chunk_x,
            chunk_z,
            save,
            cancelled: false,
        }
    }
}

impl Event for ChunkUnloadEvent {
    fn name(&self) -> &str {
        "ChunkUnloadEvent"
    }

    fn is_cancellable(&self) -> bool {
        true
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "chunk_x": self.chunk_x,
            "chunk_z": self.chunk_z,
            "save": self.save,
            "cancelled": self.cancelled
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_i32(&mut self.chunk_x, value, "chunk_x");
        apply_i32(&mut self.chunk_z, value, "chunk_z");
        apply_bool(&mut self.save, value, "save");
        apply_bool(&mut self.cancelled, value, "cancelled");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        w.write_array_header(5);
        w.write_map_entry("world", |w| w.write_str(&self.world));
        w.write_map_entry("chunk_x", |w| w.write_i32(self.chunk_x));
        w.write_map_entry("chunk_z", |w| w.write_i32(self.chunk_z));
        w.write_map_entry("save", |w| w.write_bool(self.save));
        w.write_map_entry("cancelled", |w| w.write_bool(self.cancelled));
        Ok(())
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            "chunk_x" => crate::events::apply_wire_i32(&mut self.chunk_x, r),
            "chunk_z" => crate::events::apply_wire_i32(&mut self.chunk_z, r),
            "save" => crate::events::apply_wire_bool(&mut self.save, r),
            "cancelled" => crate::events::apply_wire_bool(&mut self.cancelled, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

/// `WorldInitEvent`: fired when a world is initialized. Non-cancellable.
pub struct WorldInitEvent {
    pub world: String,
}

impl WorldInitEvent {
    pub fn new(world: impl Into<String>) -> Self {
        Self {
            world: world.into(),
        }
    }
}

impl Event for WorldInitEvent {
    fn name(&self) -> &str {
        "WorldInitEvent"
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "cancelled": false
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        encode_world_only_wire(&self.world, false, w)
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

/// `WorldLoadEvent`: fired when a world is loaded. Non-cancellable.
pub struct WorldLoadEvent {
    pub world: String,
}

impl WorldLoadEvent {
    pub fn new(world: impl Into<String>) -> Self {
        Self {
            world: world.into(),
        }
    }
}

impl Event for WorldLoadEvent {
    fn name(&self) -> &str {
        "WorldLoadEvent"
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "cancelled": false
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        encode_world_only_wire(&self.world, false, w)
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

/// `WorldUnloadEvent`: fired before a world is unloaded. Cancellable.
pub struct WorldUnloadEvent {
    pub world: String,
    pub cancelled: bool,
}

impl WorldUnloadEvent {
    pub fn new(world: impl Into<String>) -> Self {
        Self {
            world: world.into(),
            cancelled: false,
        }
    }
}

impl Event for WorldUnloadEvent {
    fn name(&self) -> &str {
        "WorldUnloadEvent"
    }

    fn is_cancellable(&self) -> bool {
        true
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    fn set_cancelled(&mut self, cancelled: bool) {
        self.cancelled = cancelled;
    }

    fn to_json(&self) -> Value {
        json!({
            "world": self.world,
            "cancelled": self.cancelled
        })
    }

    fn apply_json(&mut self, value: &Value) {
        apply_string(&mut self.world, value, "world");
        apply_bool(&mut self.cancelled, value, "cancelled");
    }

    fn encode_wire(
        &self,
        w: &mut crate::runtime::wire::IgWriter<'_>,
    ) -> Result<(), crate::error::PluginError> {
        encode_world_only_wire(&self.world, self.cancelled, w)
    }

    fn apply_wire(
        &mut self,
        reader: &mut crate::runtime::wire::IgReader<'_>,
    ) -> Result<(), crate::error::PluginError> {
        crate::events::apply_wire_map(reader, |key, r| match key {
            "world" => crate::events::apply_wire_string(&mut self.world, r),
            "cancelled" => crate::events::apply_wire_bool(&mut self.cancelled, r),
            _ => r.skip_value().map_err(Into::into),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip_wire(src: &dyn Event, dst: &mut dyn Event) {
        let mut buf = Vec::new();
        let mut writer = crate::runtime::wire::IgWriter::new(&mut buf);
        writer.write_version_header();
        src.encode_wire(&mut writer).expect("encode_wire");
        let mut reader = crate::runtime::wire::IgReader::new(&buf).expect("IgReader::new");
        dst.apply_wire(&mut reader).expect("apply_wire");
    }

    #[test]
    fn chunk_load_keeps_coordinates_and_the_generated_flag() {
        let event = ChunkLoadEvent::new("world", -3, 12, true);
        assert_eq!(event.name(), "ChunkLoadEvent");
        assert!(!event.is_cancellable());
        let mut copy = ChunkLoadEvent::new("", 0, 0, false);
        copy.apply_json(&event.to_json());
        assert_eq!((copy.chunk_x, copy.chunk_z), (-3, 12));
        assert!(copy.new_chunk);
    }

    #[test]
    fn world_save_roundtrips() {
        let event = WorldSaveEvent::new("world");
        assert_eq!(event.name(), "WorldSaveEvent");
        assert!(!event.is_cancellable());
        let mut copy = WorldSaveEvent::new("");
        copy.apply_json(&event.to_json());
        assert_eq!(copy.world, "world");
    }

    #[test]
    fn spawn_change_keeps_the_previous_spawn() {
        let event = SpawnChangeEvent::new("nether", 1.5, 70.0, -8.25);
        let json = event.to_json();
        assert_eq!(json["previous_x"], json!(1.5));
        assert_eq!(json["previous_y"], json!(70.0));
        assert_eq!(json["previous_z"], json!(-8.25));

        let mut copy = SpawnChangeEvent::new("", 0.0, 0.0, 0.0);
        copy.apply_json(&json);
        assert_eq!(copy.world, "nether");
        assert_eq!(copy.previous_z, -8.25);
    }

    #[test]
    fn difficulty_change_keeps_both_values() {
        let event = WorldDifficultyChangeEvent::new("world", 2, 3);
        assert!(!event.is_cancellable());
        let mut copy = WorldDifficultyChangeEvent::new("", 0, 0);
        copy.apply_json(&event.to_json());
        assert_eq!(copy.old_difficulty, 2);
        assert_eq!(copy.new_difficulty, 3);
    }

    #[test]
    fn world_sound_event_roundtrips_and_applies_listener_changes() {
        let event = WorldSoundEvent::new(
            "world",
            Some("place".to_string()),
            None,
            42,
            1.5,
            64.25,
            -2.5,
            vec!["steve".to_string()],
        );
        assert_eq!(event.name(), "WorldSoundEvent");
        assert!(event.is_cancellable());

        let mut copy = WorldSoundEvent::new("", None, None, 0, 0.0, 0.0, 0.0, vec![]);
        copy.apply_json(&event.to_json());
        assert_eq!(copy.world, "world");
        assert_eq!(copy.sound.as_deref(), Some("place"));
        assert_eq!(copy.event_id, None);
        assert_eq!(copy.extra_data, 42);
        assert_eq!(copy.x, 1.5);
        assert_eq!(copy.recipients, vec!["steve".to_string()]);

        // A listener switching to a level-event sound and cancelling.
        copy.apply_json(&json!({
            "sound": null,
            "event_id": 1000,
            "extra_data": 500
        }));
        assert_eq!(copy.sound, None);
        assert_eq!(copy.event_id, Some(1000));

        // La cancelación llega por `response.cancelled`, no en el snapshot.
        copy.set_cancelled(true);
        assert!(copy.is_cancelled());
    }

    #[test]
    fn world_particle_event_roundtrips() {
        let event = WorldParticleEvent::new(
            "world",
            0x4000 | 8,
            0,
            3.25,
            65.5,
            4.0,
            vec!["alex".to_string()],
        );
        assert_eq!(event.name(), "WorldParticleEvent");
        assert!(event.is_cancellable());
        let mut copy = WorldParticleEvent::new("", 0, 0, 0.0, 0.0, 0.0, vec![]);
        copy.apply_json(&event.to_json());
        assert_eq!(copy.event_id, 0x4000 | 8);
        assert_eq!(copy.x, 3.25);
        assert_eq!(copy.recipients, vec!["alex".to_string()]);

        copy.apply_json(&json!({ "event_id": 0 }));
        assert_eq!(copy.event_id, 0);
        copy.set_cancelled(true);
        assert!(copy.is_cancelled());
    }

    #[test]
    fn chunk_populate_roundtrips_json_and_wire() {
        let event = ChunkPopulateEvent::new("nether", 7, -9);
        assert_eq!(event.name(), "ChunkPopulateEvent");
        assert!(!event.is_cancellable());
        assert!(!event.is_cancelled());

        let mut json_copy = ChunkPopulateEvent::new("", 0, 0);
        json_copy.apply_json(&event.to_json());
        assert_eq!(json_copy.world, "nether");
        assert_eq!((json_copy.chunk_x, json_copy.chunk_z), (7, -9));

        let mut wire_copy = ChunkPopulateEvent::new("", 0, 0);
        roundtrip_wire(&event, &mut wire_copy);
        assert_eq!(wire_copy.world, "nether");
        assert_eq!((wire_copy.chunk_x, wire_copy.chunk_z), (7, -9));
    }

    #[test]
    fn chunk_unload_roundtrips_and_supports_cancellation() {
        let mut event = ChunkUnloadEvent::new("end", -4, 15, true);
        assert_eq!(event.name(), "ChunkUnloadEvent");
        assert!(event.is_cancellable());
        assert!(!event.is_cancelled());

        event.set_cancelled(true);
        event.save = false;
        assert!(event.is_cancelled());

        let mut json_copy = ChunkUnloadEvent::new("", 0, 0, true);
        json_copy.apply_json(&event.to_json());
        assert_eq!(json_copy.world, "end");
        assert_eq!((json_copy.chunk_x, json_copy.chunk_z), (-4, 15));
        assert!(!json_copy.save);
        assert!(json_copy.is_cancelled());

        let mut wire_copy = ChunkUnloadEvent::new("", 0, 0, true);
        roundtrip_wire(&event, &mut wire_copy);
        assert_eq!(wire_copy.world, "end");
        assert_eq!((wire_copy.chunk_x, wire_copy.chunk_z), (-4, 15));
        assert!(!wire_copy.save);
        assert!(wire_copy.is_cancelled());
    }

    #[test]
    fn world_init_and_load_roundtrip_json_and_wire() {
        let init = WorldInitEvent::new("lobby");
        assert_eq!(init.name(), "WorldInitEvent");
        assert!(!init.is_cancellable());
        let mut init_json = WorldInitEvent::new("");
        init_json.apply_json(&init.to_json());
        assert_eq!(init_json.world, "lobby");
        let mut init_wire = WorldInitEvent::new("");
        roundtrip_wire(&init, &mut init_wire);
        assert_eq!(init_wire.world, "lobby");

        let load = WorldLoadEvent::new("skyblock");
        assert_eq!(load.name(), "WorldLoadEvent");
        assert!(!load.is_cancellable());
        let mut load_json = WorldLoadEvent::new("");
        load_json.apply_json(&load.to_json());
        assert_eq!(load_json.world, "skyblock");
        let mut load_wire = WorldLoadEvent::new("");
        roundtrip_wire(&load, &mut load_wire);
        assert_eq!(load_wire.world, "skyblock");
    }

    #[test]
    fn world_unload_roundtrips_and_supports_cancellation() {
        let mut event = WorldUnloadEvent::new("arena");
        assert_eq!(event.name(), "WorldUnloadEvent");
        assert!(event.is_cancellable());
        assert!(!event.is_cancelled());

        event.set_cancelled(true);
        assert!(event.is_cancelled());

        let mut json_copy = WorldUnloadEvent::new("");
        json_copy.apply_json(&event.to_json());
        assert_eq!(json_copy.world, "arena");
        assert!(json_copy.is_cancelled());

        let mut wire_copy = WorldUnloadEvent::new("");
        roundtrip_wire(&event, &mut wire_copy);
        assert_eq!(wire_copy.world, "arena");
        assert!(wire_copy.is_cancelled());
    }
}
