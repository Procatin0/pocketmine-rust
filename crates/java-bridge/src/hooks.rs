//! Server hooks: everything the listener needs from the Rust server core.
//!
//! In PHP these are `JavaServer`'s host calls (`player.register`,
//! `player.update_position`, `player.load`, `player.get`,
//! `player.take_messages`, `world.get_chunk`, `world.get_block`,
//! `world.set_block`, `server.get_players_full`, `world.take_block_changes`,
//! plus the PocketMine `Server`/`World` API). In Rust they are one trait so
//! `java-bridge` compiles without depending on `server-core` (which would
//! be a cycle once `server-core` owns the listener). The production
//! implementation in `server-core` delegates to:
//! - `SessionManager` / `PlayerRegistry` (`registry.all()` is the same
//!   source `sync_virtuals_locked` reads; `take_messages` is the inbox
//!   `deliverPluginMessages` drains),
//! - `WorldState` for spawn / time / blocks / chunks,
//! - chat + command dispatch (`PlayerChatEvent` in PHP).
//!
//! Chunk *bytes* and block-state translation are supplied here too, so the
//! `Protocol` / `ModernChunk` agents own those crates and this crate only
//! frames their output. [`ChatOutcome`] keeps command logic out of the
//! listener: the hook decides, the session only sends/teleports.

use std::net::SocketAddr;
use std::sync::Arc;

/// One online player as the Java listener sees it. Positions, yaw and pitch
/// are canonical Bedrock (the `PlayerContext` / registry convention); the
/// session converts to Java yaw/pitch when it builds packets.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Bedrock yaw.
    pub yaw: f64,
    /// Bedrock pitch.
    pub pitch: f64,
    /// Bedrock head yaw ([0, 360)); Java virtuals report body yaw here.
    pub head_yaw: f64,
    /// Sneak state (Bedrock `is_sneaking` / Java shift), shown to Java
    /// viewers via the entity metadata flags byte (`sneaking = 0x02`).
    pub is_sneaking: bool,
    pub gamemode: i32,
    pub ping: i32,
    /// True for virtual (Java bridge) players, false for Bedrock sessions.
    /// Mirrors `PlayerContext::is_virtual`: a Bedrock snapshot whose name
    /// collides with a virtual one wins for Bedrock viewers in
    /// `sync_virtuals_locked`; here the same rule keeps one body per name.
    pub is_virtual: bool,
}

impl PlayerSnapshot {
    pub fn new(name: impl Into<String>, x: f64, y: f64, z: f64) -> Self {
        Self {
            name: name.into(),
            x,
            y,
            z,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            is_sneaking: false,
            gamemode: 0,
            ping: 0,
            is_virtual: false,
        }
    }
}

/// One live non-player entity (falling block, mob, item, projectile, ...) as
/// the Java listener sees it, Bedrock-canonical (`WorldState::entities_snapshot`).
///
/// Players keep their own [`PlayerSnapshot`] path: they carry a display name,
/// TAB entry and gamemode, while these are plain actors that a Java client
/// only has to spawn, move and destroy.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorSnapshot {
    /// Bedrock runtime id, the key every actor packet uses.
    pub runtime_id: u64,
    /// `Entity::getNetworkTypeId()`, e.g. `minecraft:falling_block`.
    pub type_id: &'static str,
    /// Feet position (`Entity::$location`).
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Velocity in blocks per server tick (`Entity::$motion`).
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    /// Ground contact flag (`Entity::$onGround`).
    pub on_ground: bool,
    /// Bedrock yaw/pitch/head yaw.
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    /// `Entity::getNameTag()`; empty means no custom name.
    pub name_tag: String,
    /// Bedrock network id of the block a `FallingBlock` imitates, so the Java
    /// spawn packet can carry the matching block state. `None` for any other
    /// type.
    pub block_network_id: Option<u32>,
    /// Item stack carried by an `ItemEntity` (`minecraft:item`), sent in Java
    /// `entity_metadata` index `8` (`Slot`) so dropped items render visually.
    pub item: Option<VirtualItem>,
}

/// Saved position/gamemode/health (`player.load`), Bedrock-canonical.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedData {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub gamemode: i32,
    pub health: f32,
}

/// Legacy 1.12 chunk column as `ChunkBuilder::fromChunk` returns it:
/// `[bitMap, data]` (data is the already-serialized section bytes).
#[derive(Debug, Clone, PartialEq)]
pub struct LegacyChunk {
    pub bitmap: i32,
    pub data: Vec<u8>,
}

/// Modern 1.18+ chunk column as `ModernChunk::fromChunk` returns it.
#[derive(Debug, Clone, PartialEq)]
pub struct ModernChunkData {
    pub data: Vec<u8>,
    pub heightmaps: Vec<u8>,
    pub light: Vec<u8>,
}

/// One Bedrock -> Java block edit (`world.take_block_changes`).
#[derive(Debug, Clone, PartialEq)]
pub struct BlockChange {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    /// Bedrock network id, when the queue carries one.
    pub network_id: Option<u32>,
    /// Fallback kind (`"air"`, ...) when there is no network id.
    pub kind: String,
    /// Bedrock network id of the previous block before this edit.
    pub previous_network_id: Option<u32>,
}

/// One queued Java boss-bar frame for a player (apiBossBar Java side).
/// Produced by the server core (`SessionManager::take_bossbar_java_frames`,
/// encoded with this crate's [`crate::bossbar`]) and drained by the
/// session every tick, exactly like chat lines (`take_plugin_messages`).
/// `protocol` is the target client's wire protocol so codecs stay
/// per-version (340 string vs 769+ NBT titles); frames are already
/// length-prefixed and can be appended verbatim.
#[derive(Debug, Clone, PartialEq)]
pub struct BossBarFrame {
    pub frame: Vec<u8>,
}

/// One queued Java scoreboard frame for a player (scoreboard Java
/// side). Produced by the server core
/// (`SessionManager::take_scoreboard_java_frames`, encoded with
/// `java-protocol::scoreboard`) and drained by the session every tick,
/// exactly like boss-bar frames. Frames are already length-prefixed
/// for the target `protocol` and can be appended verbatim.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoreboardFrame {
    pub frame: Vec<u8>,
}

/// Result of routing a Java chat line/command through the server.
/// The listener only sends `lines` and applies `teleport`/`gamemode` to
/// the sender session; everything else (events, broadcasts) stays in core.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatOutcome {
    pub lines: Vec<String>,
    pub teleport: Option<(f64, f64, f64, Option<f64>, Option<f64>)>,
    pub gamemode: Option<i32>,
}

impl ChatOutcome {
    pub fn lines(lines: Vec<String>) -> Self {
        Self {
            lines,
            ..Default::default()
        }
    }
}

pub trait ServerHooks: Send + Sync {
    fn log(&self, _message: String) {}

    fn view_distance(&self) -> i32;
    /// Bedrock spawn point (`World::getPlayerSpawnLocation`).
    fn spawn(&self) -> (f64, f64, f64);
    fn default_gamemode(&self) -> i32 {
        0
    }
    fn difficulty(&self) -> i32 {
        2
    }
    fn level_type(&self) -> String {
        "flat".to_string()
    }
    fn motd(&self) -> String {
        "PocketMine-Rust".to_string()
    }
    fn max_players(&self) -> i32 {
        1000
    }
    fn world_time(&self) -> i64 {
        6000
    }
    /// World age in ticks (`World::getTick()`), **not** the time of day:
    /// Java's `set_time` sends it as the world age and the client animates the
    /// clouds from it. A constant value here made the cloud layer snap back
    /// every time the clock was broadcast.
    fn world_age(&self) -> i64 {
        0
    }
    fn world_time_running(&self) -> bool {
        true
    }

    fn load_player_data(&self, _name: &str) -> Option<LoadedData> {
        None
    }

    /// Name reservation (`JavaServer::registerPlayer`): false when another
    /// Java session or a live Bedrock player already owns the name.
    fn is_name_available(&self, _name: &str, _except_session: u64) -> bool {
        true
    }

    /// Central entity id for a player (`JavaServer::entityIdFor`, from
    /// 1_000_000, never reused). The default is a deterministic hash for
    /// in-memory tests; production delegates to the `JavaServer` counter.
    fn entity_id_for(&self, name: &str) -> i32 {
        let mut hash: u32 = 0;
        for byte in name.to_lowercase().as_bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(*byte as u32);
        }
        1_000_000 + (hash % 900_000) as i32
    }

    /// All online players (Bedrock + Java), `server.get_players_full`.
    fn snapshots(&self) -> Vec<PlayerSnapshot>;
    fn get_snapshot(&self, name: &str) -> Option<PlayerSnapshot> {
        self.snapshots()
            .into_iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// `player.register` + `Server::addPlayer` + join announce (`joinApi`).
    fn join_api(&self, _session_id: u64, _peer: SocketAddr, _snapshot: &PlayerSnapshot) {}
    /// `player.unregister` + quit announce + save (`leaveApi`).
    fn leave_api(&self, _name: &str) {}
    /// `player.update_position` (yaw already converted to Bedrock).
    fn update_virtual_position(
        &self,
        _name: &str,
        _x: f64,
        _y: f64,
        _z: f64,
        _yaw: f64,
        _pitch: f64,
    ) {
    }
    /// Java sneak/sprint toggle (`entity_action` / `player_input` shift bit):
    /// flips `PlayerContext.is_sneaking` in the registry so Bedrock viewers
    /// receive the `SetActorDataPacket` sneak flag for this virtual player.
    fn update_virtual_sneak(&self, _name: &str, _sneaking: bool) {}
    /// `player.take_messages`, drained by `deliverPluginMessages`.
    fn take_plugin_messages(&self, _name: &str) -> Vec<String> {
        Vec::new()
    }

    /// Queued Java `boss_bar` frames for `name` on `protocol`
    /// (apiBossBar Java side), drained by the session every tick and
    /// appended verbatim to the output buffer (already framed). Default
    /// (in-memory test hooks) is empty — no bars.
    fn take_bossbar_frames(&self, _name: &str, _protocol: i32) -> Vec<BossBarFrame> {
        Vec::new()
    }

    /// Queued Java scoreboard frames for `name` on `protocol`
    /// (`scoreboard_objective` / `scoreboard_score` /
    /// `scoreboard_display_objective` / `reset_score`), drained by the
    /// session every tick and appended verbatim (already framed).
    /// Default (in-memory test hooks) is empty — no objectives.
    fn take_scoreboard_frames(&self, _name: &str, _protocol: i32) -> Vec<ScoreboardFrame> {
        Vec::new()
    }

    /// Every live non-player entity (`WorldState::entities_snapshot`), for
    /// `JavaSession::sync_actors`. Default (in-memory test hooks) is empty.
    fn actor_snapshots(&self) -> Vec<ActorSnapshot> {
        Vec::new()
    }

    /// Java entity id for a Bedrock runtime id. Java ids are distinct from
    /// [`Self::entity_id_for`]'s player range (1_000_000+); the default is a
    /// deterministic hash for in-memory tests, production allocates from
    /// 2_000_000 in `CoreHooks`.
    fn actor_entity_id(&self, runtime_id: u64) -> i32 {
        2_000_000 + (runtime_id % 900_000) as i32
    }

    fn handle_chat(&self, _session_id: u64, _name: &str, _message: &str) -> ChatOutcome {
        ChatOutcome::default()
    }

    fn break_block(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }
    /// Place a block (`JavaServer::placeBlock`). Implementations must
    /// enqueue the edit in [`ServerHooks::drain_block_changes`] (as PHP
    /// `broadcastBlockChange` did inline) so every Java client with the
    /// chunk sent receives `block_change`; the session itself only
    /// re-sends the real state on failure to undo client prediction.
    fn place_block(&self, _x: i32, _y: i32, _z: i32, _network_id: u32) -> bool {
        false
    }
    /// [`ServerHooks::place_block`] with the placement context PocketMine's
    /// `Block::place()` needs: the clicked face and the player's yaw
    /// (`Door::place()`, `Trapdoor::place()`, `FenceGate::place()`,
    /// `Piston::place()`). Defaults to the plain placement.
    fn place_block_oriented(
        &self,
        x: i32,
        y: i32,
        z: i32,
        network_id: u32,
        _face: i32,
        _yaw: f32,
    ) -> bool {
        self.place_block(x, y, z, network_id)
    }
    /// `Block::onInteract()` for the block a Java player right-clicked
    /// (`World::useItemOn`): buttons, levers and fence gates. Returning true
    /// consumes the click, so no block is placed.
    fn interact_block(&self, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }
    fn block_network_id(&self, _x: i32, _y: i32, _z: i32) -> Option<u32> {
        None
    }
    /// Bedrock network id for the block a Java creative item id carries
    /// (`placeBlock` uses it instead of the old hardcoded stone).
    ///
    /// The Java client never sends the item it places, so the session
    /// remembers the creative hotbar slots (`set_creative_slot`) and asks
    /// this hook to translate the held item id into a Bedrock block.
    /// `None` (no held item, or an item that is not a block) places nothing.
    fn block_network_id_for_item(&self, _protocol: i32, _item_id: i32) -> Option<u32> {
        None
    }
    /// `World::useBreakOn()` item drops for a Java break
    /// (`STOP_DESTROY_BLOCK`): implementations spawn one `ItemEntity` per
    /// `$block->getDrops()` entry when the breaker is in survival. The Java
    /// bridge does not model the survival inventory, so implementations
    /// resolve the harvest as "correct tool, no enchantments" instead of
    /// dropping nothing from stone and ores. Returns true when drops were
    /// rolled; the default (in-memory test hooks) drops nothing.
    fn drop_block_loot(&self, _x: i32, _y: i32, _z: i32, _block_network_id: u32) -> bool {
        false
    }
    /// Survival block break helper with held Java item info (`held_item_id`).
    fn drop_block_loot_with_item(
        &self,
        x: i32,
        y: i32,
        z: i32,
        block_network_id: u32,
        _protocol: i32,
        _held_item_id: Option<i32>,
    ) -> bool {
        self.drop_block_loot(x, y, z, block_network_id)
    }
    /// Returns `false` for bedrock, barrier, end portals, liquids, and air in survival.
    fn is_breakable_block(&self, _x: i32, _y: i32, _z: i32) -> bool {
        true
    }
    /// Checks ground landing for a falling Java player: returns `(on_ground, fall_damage)`.
    fn evaluate_landing(
        &self,
        _x: f64,
        _y: f64,
        _z: f64,
        _fall_distance: f32,
        _is_flying: bool,
    ) -> (bool, f32) {
        (false, 0.0)
    }
    /// A Java player threw the held stack (`PlayerAction` `DROP_ITEM` /
    /// `DROP_ALL_ITEMS`, Q key). Implementations spawn the `ItemEntity` in
    /// front of the player (`Player::dropItem()`), translating the Java item
    /// id into the shared world; the default (in-memory test hooks) ignores
    /// it. Returns true when the item left the hand.
    fn drop_item(
        &self,
        _protocol: i32,
        _item_id: i32,
        _count: i32,
        _x: f64,
        _y: f64,
        _z: f64,
        _yaw: f32,
        _pitch: f32,
    ) -> bool {
        false
    }
    /// Bedrock network id of stone (default creative placement).
    fn stone_network_id(&self) -> u32 {
        2_150_698_529
    }
    /// Java global block state for a Bedrock network id
    /// (`ModernChunk::bedrockState`); default is stone/air only.
    fn modern_block_state(&self, network_id: u32, _protocol: i32) -> i32 {
        if network_id == 3_690_217_760 {
            0
        } else {
            1
        }
    }
    /// Legacy Java state for a Bedrock network id (`ChunkBuilder::javaState`).
    fn legacy_block_state(&self, network_id: u32) -> i32 {
        if network_id == 3_690_217_760 {
            0
        } else {
            1
        }
    }

    fn legacy_chunk(&self, _cx: i32, _cz: i32) -> Option<LegacyChunk> {
        None
    }
    fn modern_chunk(&self, _protocol: i32, _cx: i32, _cz: i32) -> Option<ModernChunkData> {
        None
    }
    /// Cache-only chunk lookup for the tick path (`stream_chunks`).
    ///
    /// Unlike [`Self::modern_chunk`] / [`Self::legacy_chunk`], this must
    /// never run the world generator: a cold column costs ~18 ms, which
    /// blows the whole Java tick budget (the "17 ms tick" report). It
    /// returns the already-converted payload when one is cached — or
    /// converts one from an already-generated chunk object (sub-ms) —
    /// and `None` when the column is not warm yet, so the session can
    /// wait for the background prefetch instead of generating inline.
    /// The default (in-memory test hooks) delegates to the generating
    /// lookups, preserving their on-demand behaviour.
    fn try_modern_chunk(&self, protocol: i32, cx: i32, cz: i32) -> Option<ModernChunkData> {
        self.modern_chunk(protocol, cx, cz)
    }
    fn try_legacy_chunk(&self, cx: i32, cz: i32) -> Option<LegacyChunk> {
        self.legacy_chunk(cx, cz)
    }
    /// Shared-cache variant of [`Self::try_modern_chunk`].
    ///
    /// The chunk streaming path fans one converted column out to every Java
    /// observer; returning owned `ModernChunkData` made each observer pay a
    /// full ~80 KB copy of `data`/`heightmaps`/`light`. Implementations that
    /// keep converted payloads behind an `Arc` return the handle here; the
    /// default keeps the owned behaviour (one copy) for simple test hooks.
    fn try_modern_chunk_shared(
        &self,
        protocol: i32,
        cx: i32,
        cz: i32,
    ) -> Option<Arc<ModernChunkData>> {
        self.try_modern_chunk(protocol, cx, cz).map(Arc::new)
    }
    /// Shared-cache variant of [`Self::try_legacy_chunk`].
    fn try_legacy_chunk_shared(&self, cx: i32, cz: i32) -> Option<Arc<LegacyChunk>> {
        self.try_legacy_chunk(cx, cz).map(Arc::new)
    }
    /// `registry_data` payloads for configuration, one per registry.
    fn registry_payloads(&self, _protocol: i32) -> Vec<Vec<u8>> {
        Vec::new()
    }
    /// `update_tags` payload (tags 0x0d) for configuration.
    fn tags_payload(&self, _protocol: i32) -> Vec<u8> {
        Vec::new()
    }
/// Bedrock -> Java block edits since the last drain
    /// (`SessionManager::poll_block_changes` / `world.take_block_changes`).
    fn drain_block_changes(&self) -> Vec<BlockChange> {
        Vec::new()
    }

    // ------------------------------------------------------------------
    // Cross-play survival, inventory & container hooks (unified backend)
    // ------------------------------------------------------------------

    /// Numeric Java item id for canonical item `name` on `protocol`.
    fn java_item_id(&self, _protocol: i32, _name: &str) -> Option<i32> {
        None
    }

    /// Canonical item name (`"diamond_sword"`, ...) for numeric Java item `id` on `protocol`.
    fn java_item_name(&self, _protocol: i32, _id: i32) -> Option<String> {
        None
    }

    /// Current authoritative survival vitals + XP snapshot for virtual player `name`.
    fn virtual_vitals(&self, _name: &str) -> Option<VirtualVitals> {
        None
    }

    /// Returns any dirty inventory, held-slot, or container window state changes to sync to Java.
    fn take_virtual_inventory_sync(&self, _name: &str) -> Option<VirtualWindowSync> {
        None
    }

    /// Selects hotbar slot `0..=8` in the authoritative virtual inventory.
    fn select_hotbar_slot(&self, _name: &str, _slot: u8) -> bool {
        false
    }

    /// Applies a Creative `set_creative_slot` update onto virtual player's inventory (Java slot 0..=45).
    fn set_creative_slot_item(&self, _name: &str, _java_slot: i16, _item: Option<VirtualItem>) -> bool {
        false
    }

    /// Executes an authoritative Java `window_click` (modes 0..=6) and marks dirty state for resync.
    fn click_virtual_window(
        &self,
        _name: &str,
        _window_id: u8,
        _slot: i16,
        _button: i8,
        _mode: i32,
    ) -> bool {
        false
    }

    /// Closes an open virtual container window (`sb_close_window`).
    fn close_virtual_window(&self, _name: &str, _window_id: u8) {}

    /// Drops 1 or the whole held stack from the authoritative virtual inventory.
    fn drop_virtual_held_item(
        &self,
        _name: &str,
        _all: bool,
        _x: f64,
        _y: f64,
        _z: f64,
        _yaw: f32,
        _pitch: f32,
    ) -> bool {
        false
    }

    /// Authoritative survival/creative block break for virtual player `name` using held tool + durability.
    fn break_block_survival(&self, _name: &str, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }

    /// Authoritative survival/creative block placement using held item + decrementing survival count.
    fn place_block_survival(
        &self,
        _name: &str,
        _x: i32,
        _y: i32,
        _z: i32,
        _face: i32,
        _yaw: f32,
    ) -> bool {
        false
    }

    /// Toggles doors/buttons/levers/gates or opens an interactive container (`chest`/`furnace`/`crafting_table`/`anvil`...).
    fn interact_or_open_block(&self, _name: &str, _x: i32, _y: i32, _z: i32) -> bool {
        false
    }

    /// Uses the held item (food consumption, bow shooting, snowball/egg/pearl throw).
    fn use_held_item(&self, _name: &str, _hand: i32) -> bool {
        false
    }

    /// Attacks another player or world actor resolved by Java entity id.
    fn attack_java_entity(&self, _attacker_name: &str, _target_java_id: i32) -> bool {
        false
    }

    /// Applies fall damage computed from virtual player landing physics.
    fn apply_virtual_fall_damage(&self, _name: &str, _fall_distance: f32, _damage: f32) {}

    /// Resets virtual player health/food/saturation/fire after `client_command` respawn.
    fn respawn_virtual_player(&self, _name: &str) -> Option<(f64, f64, f64)> {
        None
    }

    /// Drains queued pickup animations (`(actor_runtime_id, item_count)`) for `collect`.
    fn take_virtual_pickups(&self, _name: &str) -> Vec<(u64, i32)> {
        Vec::new()
    }

    /// Drains queued titles/subtitles/action-bar messages for virtual player `name`.
    fn take_virtual_titles(&self, _name: &str) -> Vec<VirtualTitle> {
        Vec::new()
    }
}

/// Canonical item entry shared across Bedrock `server-core` and `java-bridge`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualItem {
    pub name: String,
    pub count: i32,
    pub meta: i32,
}

/// Authoritative survival vitals and experience state for a virtual player.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualVitals {
    pub health: f32,
    pub max_health: f32,
    pub food: i32,
    pub saturation: f32,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub xp_total: i32,
    pub is_dead: bool,
    pub gamemode: i32,
    pub hurt_ticks: i32,
    pub air: i16,
}

/// Open container UI state sent via `open_window` + `window_items` + `craft_progress_bar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualWindowState {
    pub window_id: u8,
    /// True only on the first sync after opening so Java sends `open_window` once.
    pub open_screen: bool,
    pub kind: String,
    pub title: String,
    pub slots: Vec<Option<VirtualItem>>,
    pub properties: Vec<(i16, i16)>,
}

/// Delta/snapshot returned once per tick when inventory or container state changed.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualWindowSync {
    pub state_id: i32,
    pub held_slot: u8,
    pub player_inv_dirty: bool,
    pub player_slots: Vec<Option<VirtualItem>>,
    pub carried: Option<VirtualItem>,
    pub open: Option<VirtualWindowState>,
    pub closed_window_id: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualTitleKind {
    Title,
    Subtitle,
    ActionBar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualTitle {
    pub kind: VirtualTitleKind,
    pub text: String,
}
