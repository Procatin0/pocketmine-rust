//! Production [`ServerHooks`](java_bridge::ServerHooks) implementation.
//!
//! The Java listener (`java-bridge`'s `JavaServer`) owns frames, ids and
//! tick pacing; everything stateful is delegated here to the canonical
//! store: [`SessionManager`] (sessions + [`PlayerRegistry`]) and its
//! [`WorldState`]. This replaces the PHP `plugins/JavaBridge` server:
//! chat routes through [`crate::chat::handle_java_chat`], chunk bytes are
//! produced by [`bedrock_world::java_chunk`] over the shared chunk column,
//! and block edits enqueue in the same `WorldState` queues that already
//! feed Bedrock (`poll_block_changes`) — so one edit reaches both
//! platforms without any new IPC.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::SocketAddr;
use std::sync::Arc;

use bedrock_protocol::types::Vector3f;
use bedrock_world::block_id;
use bedrock_world::java_chunk::{ChunkBuilder, ModernChunk, ModernProfile};
use java_bridge::{
    ActorSnapshot, BlockChange, BossBarFrame, ChatOutcome, LegacyChunk, LoadedData,
    ModernChunkData, PlayerSnapshot, ScoreboardFrame, ServerHooks,
};
use java_bridge::display::bedrock_view_display_name;
use parking_lot::Mutex;
use php_plugin_bridge::{PlayerContext, PlayerJoinEvent, PlayerQuitEvent};

use crate::session::SessionManager;

/// `ServerHooks` backed by the live server core.
pub struct CoreHooks {
    manager: Arc<SessionManager>,
    motd: String,
    view_distance: i32,
    default_gamemode: i32,
    level_type: String,
    /// Converted legacy columns keyed by `(cx, cz, world version)`.
    legacy_cache: Mutex<PayloadCache<(i32, i32, u64), Arc<LegacyChunk>>>,
    /// Converted modern columns keyed by `(protocol, cx, cz, version)`.
    ///
    /// Values are `Arc`s: `streamChunks` fans one column out to every observer,
    /// and returning an owned payload made each observer copy ~80 KB.
    modern_cache: Mutex<PayloadCache<(i32, i32, i32, u64), Arc<ModernChunkData>>>,
    /// Java entity ids for Bedrock runtime ids ([`Self::actor_entity_id`]).
    actor_ids: Mutex<HashMap<u64, i32>>,
    next_actor_id: Mutex<i32>,
    /// Java entity ids mapped back to player names for cross-play combat (`attack` / `use_entity`).
    player_ids: Mutex<HashMap<i32, String>>,
}

/// Java actor entity ids start here, above `entity_id_for`'s player range
/// (`1_000_000+`), so a mob can never collide with a player body.
const FIRST_ACTOR_ENTITY_ID: i32 = 2_000_000;

/// Bound for converted Java chunk payloads. One modern payload is
/// ~62 KB (measured: 8.4 KB data + 53 KB light + heightmaps); at
/// `view-distance: 16` a player holds 1,089 columns, so 2,560 covers
/// two full view areas without FIFO eviction thrashing.
const JAVA_PAYLOAD_CACHE_CAP: usize = 2560;
/// Cold columns one `prefetch_blocking` call generates at most. Warm
/// columns are skipped with a cache lookup, so a pass over the whole
/// view area (441 columns) is cheap; the budget bounds the blocking
/// job (~48 x ~20 ms / cores) and the next 500 ms pass continues with
/// the following batch instead of re-warming the nearest columns.
const PREFETCH_COLD_BUDGET: usize = 48;

/// FIFO cache of converted Java chunk bytes. First miss pays the
/// generator + conversion; afterwards `streamChunks` serves a memory
/// clone, so two Java players (and every re-stream) never regenerate a
/// column. A [`WorldState::set_block`] bumps the column version, so a
/// stale payload is never served after an edit.
struct PayloadCache<K, V> {
    entries: HashMap<K, V>,
    order: VecDeque<K>,
}

impl<K, V> PayloadCache<K, V>
where
    K: Eq + Hash + Clone,
{
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&self, key: &K) -> Option<V>
    where
        V: Clone,
    {
        self.entries.get(key).cloned()
    }

    fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    fn insert(&mut self, key: K, value: V) {
        if !self.entries.contains_key(&key) {
            self.order.push_back(key.clone());
            while self.order.len() > JAVA_PAYLOAD_CACHE_CAP {
                if let Some(oldest) = self.order.pop_front() {
                    self.entries.remove(&oldest);
                }
            }
        }
        self.entries.insert(key, value);
    }
}

impl CoreHooks {
    pub fn new(
        manager: Arc<SessionManager>,
        motd: String,
        view_distance: i32,
        default_gamemode: i32,
        level_type: String,
    ) -> Self {
        Self {
            manager,
            motd,
            view_distance,
            default_gamemode,
            level_type,
            legacy_cache: Mutex::new(PayloadCache::new()),
            modern_cache: Mutex::new(PayloadCache::new()),
            actor_ids: Mutex::new(HashMap::new()),
            next_actor_id: Mutex::new(FIRST_ACTOR_ENTITY_ID),
            player_ids: Mutex::new(HashMap::new()),
        }
    }

    /// Generates (off the tick path) the chunk columns around the
    /// current players and the converted Java bytes for `protocols`, so
    /// `streamChunks` only ever consumes already-generated cache.
    ///
    /// Must run on the blocking pool (`spawn_blocking`): a cold column
    /// costs the generator (~18 ms). Columns are processed in the
    /// caller's (nearest-first) order; already-warm columns are
    /// skipped with cache lookups and at most
    /// [`PREFETCH_COLD_BUDGET`] cold columns are generated per call —
    /// the next pass continues with the following batch. The old
    /// caller-side `truncate(32)` after sorting nearest-first meant
    /// the prefetch re-warmed the same nearest 32 columns forever and
    /// outer columns stayed cold, so the Java tick kept paying one
    /// ~18 ms generation per tick for the entire initial load.
    /// Cold generation + conversion run in parallel (rayon): the
    /// generator and converters hold no lock while working, the
    /// caches are only locked for the lookup/insert.
    /// Returns how many cold columns were generated.
    pub fn prefetch_blocking(&self, columns: &[(i32, i32)], protocols: &[i32]) -> usize {
        use rayon::prelude::*;
        // Cold = object missing, or a payload for a requested protocol
        // missing. Warm columns cost only the `contains` lookups.
        let mut cold: Vec<(i32, i32)> = Vec::new();
        for &(cx, cz) in columns {
            let world = self.manager.world();
            let version = world.chunk_version(cx, cz);
            let object_warm = world.has_chunk_cached(cx, cz);
            let legacy_warm = self.legacy_cache.lock().contains(&(cx, cz, version));
            let modern_warm = protocols.iter().all(|&protocol| {
                ModernProfile::for_protocol(protocol).is_none()
                    || self
                        .modern_cache
                        .lock()
                        .contains(&(protocol, cx, cz, version))
            });
            if !(object_warm && legacy_warm && modern_warm) {
                cold.push((cx, cz));
                if cold.len() >= PREFETCH_COLD_BUDGET {
                    break;
                }
            }
        }
        let generated = cold.len();
        // Run on the generation pool (every core but one), so warming Java
        // chunks can never take the core the central tick needs: with the whole
        // machine busy, the tick was being descheduled for hundreds of ms.
        crate::chunk_pipeline::generation_pool_ref().install(|| {
            cold.par_iter().for_each(|&(cx, cz)| {
                let world = self.manager.world();
                if !world.has_chunk_cached(cx, cz) {
                    let _ = world.get_chunk_cached(cx, cz);
                }
                self.warm_payloads(cx, cz, protocols);
            });
        });
        generated
    }

    /// Converts and caches only the legacy payload for one column
    /// whose object is already cached (no-op when warm). Split out
    /// of [`Self::warm_payloads`] so the cache-only tick lookups
    /// (`try_legacy_chunk`) do not pay for a modern conversion they
    /// will never send (and vice versa).
    fn warm_legacy_payload(&self, cx: i32, cz: i32) {
        let world = self.manager.world();
        let version = world.chunk_version(cx, cz);
        if !self.legacy_cache.lock().contains(&(cx, cz, version)) {
            let chunk = world.get_chunk_cached(cx, cz);
            let (bitmap, data) = ChunkBuilder::from_chunk(&chunk);
            self.legacy_cache.lock().insert(
                (cx, cz, version),
                Arc::new(LegacyChunk {
                    bitmap: bitmap as i32,
                    data,
                }),
            );
        }
    }

    /// Converts and caches only the modern payload for `protocol`
    /// (no-op when warm or the protocol is unknown).
    fn warm_modern_payload(&self, protocol: i32, cx: i32, cz: i32) {
        let Some(profile) = ModernProfile::for_protocol(protocol) else {
            return;
        };
        let world = self.manager.world();
        let version = world.chunk_version(cx, cz);
        let key = (protocol, cx, cz, version);
        if !self.modern_cache.lock().contains(&key) {
            let chunk = world.get_chunk_cached(cx, cz);
            let data = ModernChunk::from_chunk(&chunk, &profile);
            let heights = ModernChunk::heights_from_chunk(&chunk);
            self.modern_cache.lock().insert(
                key,
                Arc::new(ModernChunkData {
                    heightmaps: ModernChunk::heightmaps(&heights, &profile),
                    light: ModernChunk::light(),
                    data,
                }),
            );
        }
    }

    /// Converts and caches the legacy + modern payloads for one column
    /// whose object is already cached, without cloning anything out.
    fn warm_payloads(&self, cx: i32, cz: i32, protocols: &[i32]) {
        self.warm_legacy_payload(cx, cz);
        for &protocol in protocols {
            self.warm_modern_payload(protocol, cx, cz);
        }
    }
}

impl ServerHooks for CoreHooks {
    fn log(&self, message: String) {
        tracing::info!("Java bridge: {message}");
    }

    fn view_distance(&self) -> i32 {
        self.view_distance
    }

    fn spawn(&self) -> (f64, f64, f64) {
        let (x, y, z) = self.manager.world().spawn();
        (x as f64, y as f64, z as f64)
    }

    fn default_gamemode(&self) -> i32 {
        self.default_gamemode
    }

    fn difficulty(&self) -> i32 {
        self.manager.world().difficulty()
    }

    fn level_type(&self) -> String {
        self.level_type.clone()
    }

    fn motd(&self) -> String {
        self.motd.clone()
    }

    fn max_players(&self) -> i32 {
        self.manager.max_players()
    }

    fn world_time(&self) -> i64 {
        i64::from(self.manager.world().time())
    }

    /// `World::getTick()`: the game time (ticks since load), which Java's
    /// `set_time` carries as the world age and uses to animate the clouds.
    fn world_age(&self) -> i64 {
        i64::from(self.manager.world().game_time())
    }

    fn world_time_running(&self) -> bool {
        self.manager.world().is_time_running()
    }

    fn load_player_data(&self, name: &str) -> Option<LoadedData> {
        // Same canonical `players/<name>.json` (JSON v2, 27 fields) that
        // `PlayerSession::save_player_data` writes.
        let path = std::path::Path::new("players").join(format!("{}.json", name.to_lowercase()));
        let bytes = std::fs::read(path).ok()?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let number = |key: &str| value.get(key).and_then(serde_json::Value::as_f64);
        let (x, y, z) = (number("x")?, number("y")?, number("z")?);
        value_get(&value, "gamemode").map(|gamemode| LoadedData {
            x,
            y,
            z,
            yaw: number("yaw").unwrap_or(0.0),
            pitch: number("pitch").unwrap_or(0.0),
            gamemode: gamemode as i32,
            health: number("health").unwrap_or(20.0) as f32,
        })
    }

    fn is_name_available(&self, name: &str, _except_session: u64) -> bool {
        // A live Bedrock entry wins; Java-vs-Java duplicates are rejected
        // by the listener's own session registry before this hook.
        !matches!(
            self.manager.registry().get(name),
            Some(player) if !player.is_virtual
        )
    }

    fn snapshots(&self) -> Vec<PlayerSnapshot> {
        self.manager
            .registry()
            .all()
            .into_iter()
            .map(|player| PlayerSnapshot {
                name: player.name.clone(),
                x: player.x,
                y: player.y,
                z: player.z,
                yaw: player.yaw,
                pitch: player.pitch,
                head_yaw: player.head_yaw,
                is_sneaking: player.is_sneaking,
                gamemode: player.gamemode as i32,
                ping: player.ping as i32,
                is_virtual: player.is_virtual,
            })
            .collect()
    }

    fn get_snapshot(&self, name: &str) -> Option<PlayerSnapshot> {
        // Single registry lookup instead of the trait default
        // (`snapshots()` + linear scan): the Java tick calls this on
        // the position-forwarding path (`has_teleport_pending`) and
        // in `sync_teleport`/`sync_gamemode`, so the full clone used
        // to run several times per tick per player.
        self.manager.registry().get(name).map(|player| PlayerSnapshot {
            name: player.name.clone(),
            x: player.x,
            y: player.y,
            z: player.z,
            yaw: player.yaw,
            pitch: player.pitch,
            head_yaw: player.head_yaw,
            is_sneaking: player.is_sneaking,
            gamemode: player.gamemode as i32,
            ping: player.ping as i32,
            is_virtual: player.is_virtual,
        })
    }

    /// Non-player entities as the Java listener sees them: every live actor in
    /// `WorldState` (falling blocks, mobs, items, projectiles, TNT, XP orbs).
    /// Positions and rotations are Bedrock-canonical; `java-bridge` converts
    /// yaw/pitch and resolves the per-version Java entity-type id.
    fn actor_snapshots(&self) -> Vec<ActorSnapshot> {
        let world = self.manager.world();
        world
            .entities_snapshot()
            .into_iter()
            .filter(|entity| !entity.closed)
            .map(|entity| ActorSnapshot {
                runtime_id: entity.runtime_id,
                type_id: entity.network_type_id(),
                x: f64::from(entity.position.x),
                y: f64::from(entity.position.y),
                z: f64::from(entity.position.z),
                vx: f64::from(entity.motion.x),
                vy: f64::from(entity.motion.y),
                vz: f64::from(entity.motion.z),
                on_ground: entity.on_ground,
                yaw: f64::from(entity.yaw),
                pitch: f64::from(entity.pitch),
                head_yaw: f64::from(entity.head_yaw),
                name_tag: entity.name_tag.clone(),
                block_network_id: match entity.kind {
                    crate::entity::EntityKind::FallingBlock { block_id } => Some(block_id),
                    _ => None,
                },
                item: match &entity.kind {
                    crate::entity::EntityKind::Item { item, .. } => {
                        crate::virtual_player::bedrock_item_to_virtual(item)
                    }
                    _ => None,
                },
            })
            .collect()
    }

    /// Stable Java entity id per Bedrock runtime id, allocated from
    /// [`FIRST_ACTOR_ENTITY_ID`] so every Java observer of an actor uses the
    /// same id (and none collides with a player body).
    fn actor_entity_id(&self, runtime_id: u64) -> i32 {
        let mut ids = self.actor_ids.lock();
        if let Some(id) = ids.get(&runtime_id) {
            return *id;
        }
        let mut next = self.next_actor_id.lock();
        let id = *next;
        *next += 1;
        ids.insert(runtime_id, id);
        id
    }

    /// Stable Java entity id per player name (`1_000_000..1_999_999`), recorded
    /// so [`Self::attack_java_entity`] can resolve Java <-> Bedrock player targets.
    fn entity_id_for(&self, name: &str) -> i32 {
        let mut map = self.player_ids.lock();
        if let Some((&id, _)) = map.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) {
            return id;
        }
        let mut hash: u32 = 0;
        for byte in name.to_lowercase().as_bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(*byte as u32);
        }
        let mut id = 1_000_000 + (hash % 900_000) as i32;
        while map.contains_key(&id) {
            id = if id >= 1_899_999 { 1_000_000 } else { id + 1 };
        }
        map.insert(id, name.to_string());
        id
    }

    fn join_api(&self, _session_id: u64, peer: SocketAddr, snapshot: &PlayerSnapshot) {
        self.manager.clear_java_scoreboard_sent(&snapshot.name);
        self.entity_id_for(&snapshot.name);
        self.manager.join_virtual_player(
            &snapshot.name,
            snapshot.x,
            snapshot.y,
            snapshot.z,
            snapshot.gamemode,
            20.0,
        );
        let mut player = PlayerContext::new(snapshot.name.clone(), peer);
        player.x = snapshot.x;
        player.y = snapshot.y;
        player.z = snapshot.z;
        player.yaw = snapshot.yaw;
        player.pitch = snapshot.pitch;
        player.gamemode = snapshot.gamemode.max(0) as u32;
        player.is_virtual = true;
        // The Java player's name already includes its `.` prefix
        // (`java_bridge::display`), so every announce/feedback line uses the
        // same name the client sees in TAB, chat and nametags.
        let display_name = bedrock_view_display_name(&snapshot.name, true);
        player.display_name = display_name.clone();
        self.manager.registry().upsert(player.clone());
        // Let Bedrock viewers see the join immediately (spawn packet).
        self.manager.poll_virtual_players();
        if let Some(plugins) = self.manager.plugin_manager() {
            let mut event =
                PlayerJoinEvent::new(player, format!("{display_name} joined the game"));
            match plugins.dispatch_event_sync(&mut event) {
                Ok(actions) => {
                    self.manager.apply_actions(&actions, 0);
                }
                Err(error) => tracing::warn!("Java PlayerJoinEvent failed: {error}"),
            }
        }
    }

    fn leave_api(&self, name: &str) {
        self.manager.leave_virtual_player(name);
        self.player_ids
            .lock()
            .retain(|_, existing| !existing.eq_ignore_ascii_case(name));
        self.manager.cleanup_transient_scoreboard(name);
        let player = self.manager.registry().get(name);
        self.manager.registry().remove_if_virtual(name);
        if let Some(player) = player {
            let display_name = bedrock_view_display_name(name, true);
            if let Some(plugins) = self.manager.plugin_manager() {
                let mut event =
                    PlayerQuitEvent::new(player, format!("{display_name} left the game"), "left");
                if let Err(error) = plugins.dispatch_event_sync(&mut event) {
                    tracing::warn!("Java PlayerQuitEvent failed: {error}");
                }
            }
        }
        self.manager.poll_virtual_players();
    }

    fn update_virtual_position(&self, name: &str, x: f64, y: f64, z: f64, yaw: f64, pitch: f64) {
        self.manager
            .update_virtual_position(name, x, y, z, yaw, pitch);
        if let Some(mut player) = self.manager.registry().get(name) {
            player.apply_position(x, y, z, yaw, pitch);
            player.head_yaw = yaw;
            self.manager.registry().upsert(player);
            self.manager.poll_virtual_players();
        }
    }

    fn update_virtual_sneak(&self, name: &str, sneaking: bool) {
        if let Some(mut player) = self.manager.registry().get(name) {
            if player.is_sneaking == sneaking {
                return;
            }
            player.is_sneaking = sneaking;
            self.manager.registry().upsert(player);
            self.manager.poll_virtual_players();
        }
    }

    fn take_plugin_messages(&self, name: &str) -> Vec<String> {
        self.manager.registry().take_messages(name)
    }

    /// apiBossBar Java side: ADD/UPDATE/REMOVE deltas for one virtual
    /// player, produced on demand by the manager (per-protocol).
    fn take_bossbar_frames(&self, name: &str, protocol: i32) -> Vec<BossBarFrame> {
        self.manager.take_bossbar_java_frames(name, protocol)
    }

    /// Scoreboard Java side: objective/score/display deltas for one
    /// virtual player, diffed by the manager against the last state
    /// sent to that client (per-protocol framing).
    fn take_scoreboard_frames(&self, name: &str, protocol: i32) -> Vec<ScoreboardFrame> {
        self.manager
            .take_scoreboard_java_frames(name, protocol)
            .into_iter()
            .map(|frame| ScoreboardFrame { frame })
            .collect()
    }

    fn handle_chat(&self, _session_id: u64, name: &str, message: &str) -> ChatOutcome {
        let sender = self.manager.registry().get(name).unwrap_or_else(|| {
            PlayerContext::new(
                name,
                "0.0.0.0:0"
                    .parse()
                    .unwrap_or(SocketAddr::from(([0, 0, 0, 0], 0))),
            )
        });
        let _outcome = crate::chat::handle_java_chat(&self.manager, &sender, message);
        // `handle_java_chat` already queued `feedback` into the sender's
        // registry inbox (drained once by `take_plugin_messages` via the
        // session's 5-tick `deliver_plugin_messages`). Returning the same
        // lines here would make the session send them immediately too,
        // so every Java command appeared twice. Keep single delivery.
        ChatOutcome {
            lines: Vec::new(),
            teleport: None,
            gamemode: None,
        }
    }

    fn break_block(&self, x: i32, y: i32, z: i32) -> bool {
        let previous = self.manager.world().block_at(x, y, z);
        // PM `World::useBreakOn`: `broadcastPacketToViewers(new
        // LevelEventPacket(PARTICLE_DESTROY_BLOCK, $block->getTypeId()))`
        // before the edit, so Bedrock viewers see a Java break's particles.
        // The `changedBlocks` flush only carries the `UpdateBlock`.
        self.manager.broadcast_level_event(
            bedrock_protocol::packets::level_event::LEVEL_EVENT_PARTICLE_DESTROY_BLOCK,
            previous as i32,
            x,
            y,
            z,
        );
        self.manager.world().set_block(x, y, z, block_id::AIR)
    }

    fn place_block(&self, x: i32, y: i32, z: i32, network_id: u32) -> bool {
        if !self.manager.world().set_block(x, y, z, network_id) {
            return false;
        }
        // PM `World::useItemOn` ends with `addSound(new BlockPlaceSound($placed))`:
        // Bedrock viewers must hear a block placed by a Java player too.
        self.manager.broadcast_sound(
            bedrock_protocol::packets::level_sound_event::LEVEL_SOUND_PLACE,
            network_id as i32,
            x,
            y,
            z,
        );
        true
    }

    /// `World::useItemOn()` -> `Block::getStateForPlacement()` for a Java
    /// placement: the block faces the player (`Door::place()`,
    /// `Trapdoor::place()`, `FenceGate::place()`, `Piston::place()`) and a door
    /// also fills the cell above, exactly like the Bedrock path.
    fn place_block_oriented(
        &self,
        x: i32,
        y: i32,
        z: i32,
        network_id: u32,
        face: i32,
        yaw: f32,
    ) -> bool {
        use bedrock_world::block_states;

        let world = self.manager.world();
        let Some(state) = crate::physics::state_for_placement_oriented(
            network_id,
            face,
            yaw,
            |dx, dy, dz| world.block_at(x + dx, y + dy, z + dz),
        ) else {
            return false;
        };
        let Some(name) = block_states::state_name(state) else {
            return false;
        };
        if name.ends_with("_door") {
            // `Door::place()`: only on the top face, with a block underneath
            // (`canBeSupportedAt`) and a replaceable cell above.
            let below = block_states::state_name(world.block_at(x, y - 1, z)).unwrap_or("air");
            let above = block_states::state_name(world.block_at(x, y + 1, z)).unwrap_or("air");
            if face != 1
                || crate::physics::is_replaceable(below)
                || !crate::physics::is_replaceable(above)
            {
                return false;
            }
            let Some(state) = crate::physics::orient_door(state, yaw, |dx, dy, dz| {
                world.block_at(x + dx, y + dy, z + dz)
            }) else {
                return false;
            };
            let Some(upper) = block_states::with_property(state, "upper_block_bit", "true") else {
                return false;
            };
            if !world.set_block(x, y, z, state) {
                return false;
            }
            world.set_block(x, y + 1, z, upper);
        } else if !world.set_block(x, y, z, state) {
            return false;
        }
        self.manager.broadcast_sound(
            bedrock_protocol::packets::level_sound_event::LEVEL_SOUND_PLACE,
            network_id as i32,
            x,
            y,
            z,
        );
        true
    }

    /// `World::useItemOn()` for a Java right click: `Block::onInteract()` runs
    /// before placement, so a lever toggles (and a door or trapdoor swings)
    /// instead of getting a block placed against it. The state change reaches
    /// every Java viewer through `drain_block_changes`. A consumed click
    /// returns true and the session stops there.
    fn interact_block(&self, x: i32, y: i32, z: i32) -> bool {
        let world = self.manager.world();
        let current = world.block_at(x, y, z);
        let Some(interaction) = world.interact_block(x, y, z) else {
            return false;
        };
        // A container block consumes the click too. The Java bridge has no
        // container windows yet, so no screen is sent; without this return the
        // held block would be placed against the chest/anvil/crafting table.
        if interaction.open_container.is_some() {
            tracing::debug!(
                "Java: container block at ({x},{y},{z}) has no modelled window yet"
            );
            return true;
        }
        if interaction.new_state != current {
            if interaction.door_sound {
                // PM `FenceGate::onInteract` -> `DoorSound` ->
                // `LevelEventPacket(SOUND_DOOR)`.
                self.manager.broadcast_level_event(
                    bedrock_protocol::packets::level_event::LEVEL_EVENT_SOUND_DOOR,
                    0,
                    x,
                    y,
                    z,
                );
            } else {
                let sound = if interaction.powered {
                    bedrock_protocol::packets::level_sound_event::LEVEL_SOUND_POWER_ON
                } else {
                    bedrock_protocol::packets::level_sound_event::LEVEL_SOUND_POWER_OFF
                };
                self.manager.broadcast_sound(sound, -1, x, y, z);
            }
        }
        true
    }

    fn block_network_id(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        Some(self.manager.world().block_at(x, y, z))
    }

    /// Bedrock block for a Java creative item: item id -> item name (the
    /// per-version `items.json` table) -> canonical block state -> network id
    /// (`block_states`). Before this, `placeBlock` always sent stone, so every
    /// Java placement reached Bedrock players as stone.
    /// `World::useBreakOn()`: a survival Java break leaves one `ItemEntity`
    /// per `$block->getDrops($item)` entry on the ground. The bridge does not
    /// model the survival inventory, so the harvest resolves as "correct tool,
    /// no enchantments" ([`crate::block_info::BreakTool::HARVESTING`]).
    fn drop_block_loot(&self, x: i32, y: i32, z: i32, block_network_id: u32) -> bool {
        if block_network_id == block_id::AIR {
            return false;
        }
        self.manager.world().drop_block_item(
            x,
            y,
            z,
            block_network_id,
            &crate::block_info::BreakTool::HARVESTING,
            "",
        );
        true
    }

    fn drop_block_loot_with_item(
        &self,
        x: i32,
        y: i32,
        z: i32,
        block_network_id: u32,
        protocol: i32,
        held_item_id: Option<i32>,
    ) -> bool {
        if block_network_id == block_id::AIR {
            return false;
        }
        let held_stack = held_item_id
            .and_then(|id| bedrock_world::block_states::java_item_name(protocol, id))
            .and_then(|name| {
                let full = if name.starts_with("minecraft:") {
                    name
                } else {
                    format!("minecraft:{name}")
                };
                crate::inventory::item_network_id(&full)
                    .map(|net| bedrock_protocol::packets::item_stack::ItemStack::new(net, 1))
            })
            .unwrap_or_else(bedrock_protocol::packets::item_stack::ItemStack::empty);
        let tool = crate::block_info::BreakTool::from_item(&held_stack);
        let world = self.manager.world();
        world.drop_block_item(x, y, z, block_network_id, &tool, "");
        let seed = ((x as u64).wrapping_mul(0x9E37_79B1))
            ^ ((y as u64).wrapping_mul(0x85EB_CA77))
            ^ (z as u64);
        let xp = crate::survival::ore_break_xp(block_network_id, &held_stack, seed);
        if xp > 0 {
            world.spawn_experience_orb(
                Vector3f::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5),
                xp,
            );
        }
        true
    }

    fn is_breakable_block(&self, x: i32, y: i32, z: i32) -> bool {
        let id = self.manager.world().block_at(x, y, z);
        crate::survival::block_hardness(id).is_some()
    }

    fn evaluate_landing(
        &self,
        x: f64,
        y: f64,
        z: f64,
        fall_distance: f32,
        is_flying: bool,
    ) -> (bool, f32) {
        use bedrock_world::block_states;
        use crate::physics;

        let world = self.manager.world();
        let bx = x.floor() as i32;
        let by = y.floor() as i32;
        let bz = z.floor() as i32;
        let feet_id = world.block_at(bx, by, bz);
        if block_states::state_name(feet_id).is_some_and(physics::resets_fall_distance) {
            return (true, 0.0);
        }
        let on_ground =
            physics::is_on_ground(x as f32, y as f32, z as f32, |gx, gy, gz| world.block_at(gx, gy, gz));
        if !on_ground || fall_distance <= 0.0 {
            return (on_ground, 0.0);
        }
        let mut landing_id = feet_id;
        let mut landing_name = block_states::state_name(landing_id);
        if landing_name.map_or(true, |name| !block_states::has_collision(name)) {
            landing_id = world.block_at(bx, by - 1, bz);
            landing_name = block_states::state_name(landing_id);
        }
        let mut distance = fall_distance;
        if let Some(name) = landing_name {
            match physics::on_entity_land(name) {
                physics::LandingEffect::Reset => distance = 0.0,
                physics::LandingEffect::Multiply(factor) => distance *= factor,
                physics::LandingEffect::None => {}
            }
        }
        let damage = physics::calculate_fall_damage(distance, is_flying, 0);
        (true, damage)
    }

    /// A Java player dropped a block (`PlayerAction` `DROP_ITEM` /
    /// `DROP_ALL_ITEMS`): the shared world gets the same `ItemEntity` a
    /// Bedrock Q drop creates, thrown from the player's eye along the look
    /// direction, so both editions see and pick up the same block.
    fn drop_item(
        &self,
        protocol: i32,
        item_id: i32,
        count: i32,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) -> bool {
        use bedrock_world::block_states;

        let Some(name) = block_states::java_item_block_name(protocol, item_id) else {
            return false;
        };
        let Some(name) = block_states::java_to_bedrock_block_name(&name) else {
            return false;
        };
        let Some(block_id) = block_states::network_id(&name) else {
            return false;
        };
        let Some(item) = crate::entity::block_item(block_id) else {
            return false;
        };
        let item = bedrock_protocol::ItemStack {
            count: count.clamp(1, 64) as u16,
            ..item
        };
        let yaw = yaw.to_radians();
        let pitch = pitch.to_radians();
        let motion = Vector3f::new(
            -yaw.sin() * pitch.cos() * 0.3,
            -pitch.sin() * 0.3 + 0.1,
            yaw.cos() * pitch.cos() * 0.3,
        );
        self.manager.world().spawn_item(
            Vector3f::new(x as f32, y as f32 + 1.62, z as f32),
            item,
            Some(motion),
            "",
        );
        true
    }

    fn block_network_id_for_item(&self, protocol: i32, item_id: i32) -> Option<u32> {
        let name = bedrock_world::block_states::java_item_block_name(protocol, item_id)?;
        // Bedrock kept legacy names for several families (`wooden_door` for
        // `oak_door`, `brick_block` for `bricks`, `web` for `cobweb`, ...).
        let name = bedrock_world::block_states::java_to_bedrock_block_name(&name)?;
        bedrock_world::java_chunk::ModernChunk::bedrock_network_id_for_name(name.as_ref())
    }

    fn stone_network_id(&self) -> u32 {
        block_id::STONE
    }

    fn modern_block_state(&self, network_id: u32, protocol: i32) -> i32 {
        match ModernProfile::for_protocol(protocol) {
            Some(profile) => ModernChunk::bedrock_state(network_id, &profile),
            None => {
                if network_id == block_id::AIR {
                    0
                } else {
                    1
                }
            }
        }
    }

    fn legacy_block_state(&self, network_id: u32) -> i32 {
        ChunkBuilder::java_state(network_id)
    }

    fn legacy_chunk(&self, cx: i32, cz: i32) -> Option<LegacyChunk> {
        let world = self.manager.world();
        let key = (cx, cz, world.chunk_version(cx, cz));
        if let Some(cached) = self.legacy_cache.lock().get(&key) {
            return Some((*cached).clone());
        }
        self.warm_legacy_payload(cx, cz);
        self.legacy_cache
            .lock()
            .get(&key)
            .map(|chunk| (*chunk).clone())
    }

    fn try_legacy_chunk(&self, cx: i32, cz: i32) -> Option<LegacyChunk> {
        self.try_legacy_chunk_shared(cx, cz)
            .map(|chunk| (*chunk).clone())
    }

    fn try_legacy_chunk_shared(&self, cx: i32, cz: i32) -> Option<Arc<LegacyChunk>> {
        // Cache-only (tick path): never run the generator here.
        let world = self.manager.world();
        let key = (cx, cz, world.chunk_version(cx, cz));
        if let Some(cached) = self.legacy_cache.lock().get(&key) {
            return Some(cached);
        }
        if !world.has_chunk_cached(cx, cz) {
            return None; // not warm yet: wait for the prefetch
        }
        self.warm_legacy_payload(cx, cz);
        self.legacy_cache.lock().get(&key)
    }

    fn registry_payloads(&self, protocol: i32) -> Vec<Vec<u8>> {
        // Real `registry_data` payloads from the embedded per-protocol
        // JSON (byte-parity with PHP `ModernProfile::registryPayloads`).
        // The `java-bridge` trait default is empty, which made
        // `beginConfiguration` send zero `registry_data` packets.
        match java_protocol::ModernProfile::for_protocol(protocol) {
            Some(profile) => profile.registry_payloads().unwrap_or_else(|error| {
                tracing::warn!("Java registry_payloads({protocol}) failed: {error}");
                Vec::new()
            }),
            None => {
                tracing::warn!(
                    "Java registry_payloads: protocolo moderno no soportado: {protocol}"
                );
                Vec::new()
            }
        }
    }

    fn tags_payload(&self, protocol: i32) -> Vec<u8> {
        // Real `update_tags` payload (minecraft-data `packet_tags`:
        // varInt registry count + identifier tagType + varInt tag
        // count + identifier tagName + varIntArray member ids).
        // Without this override the session sent a 0-byte payload and
        // the 775 client aborted with
        // `DecoderException: Failed to decode packet
        // 'clientbound/minecraft:update_tags'`.
        match java_protocol::ModernProfile::for_protocol(protocol) {
            Some(profile) => profile.tags_payload().unwrap_or_else(|error| {
                tracing::warn!("Java tags_payload({protocol}) failed: {error}");
                Vec::new()
            }),
            None => {
                tracing::warn!("Java tags_payload: protocolo moderno no soportado: {protocol}");
                Vec::new()
            }
        }
    }

    fn modern_chunk(&self, protocol: i32, cx: i32, cz: i32) -> Option<ModernChunkData> {
        // Unknown protocol: no payload, and never generate for nothing.
        let _ = ModernProfile::for_protocol(protocol)?;
        let world = self.manager.world();
        let key = (protocol, cx, cz, world.chunk_version(cx, cz));
        if let Some(cached) = self.modern_cache.lock().get(&key) {
            return Some((*cached).clone());
        }
        self.warm_modern_payload(protocol, cx, cz);
        self.modern_cache
            .lock()
            .get(&key)
            .map(|chunk| (*chunk).clone())
    }

    fn try_modern_chunk(&self, protocol: i32, cx: i32, cz: i32) -> Option<ModernChunkData> {
        self.try_modern_chunk_shared(protocol, cx, cz)
            .map(|chunk| (*chunk).clone())
    }

    fn try_modern_chunk_shared(
        &self,
        protocol: i32,
        cx: i32,
        cz: i32,
    ) -> Option<Arc<ModernChunkData>> {
        // Cache-only (tick path): never run the generator here.
        let _ = ModernProfile::for_protocol(protocol)?;
        let world = self.manager.world();
        let key = (protocol, cx, cz, world.chunk_version(cx, cz));
        if let Some(cached) = self.modern_cache.lock().get(&key) {
            return Some(cached);
        }
        if !world.has_chunk_cached(cx, cz) {
            return None; // not warm yet: wait for the prefetch
        }
        self.warm_modern_payload(protocol, cx, cz);
        self.modern_cache.lock().get(&key)
    }

    fn drain_block_changes(&self) -> Vec<BlockChange> {
        // Fase 1 queue (Bedrock -> Java); the Bedrock-facing duplicate
        // (`take_broadcast_changes`) is drained separately by
        // `poll_block_changes`, so draining here starves nobody.
        self.manager
            .world()
            .take_changes()
            .into_iter()
            .map(|change| BlockChange {
                x: change.x,
                y: change.y,
                z: change.z,
                network_id: Some(change.block_id),
                kind: ModernChunk::block_name(change.block_id)
                    .unwrap_or("block")
                    .to_string(),
                previous_network_id: change.previous_block_id,
            })
            .collect()
    }

    fn java_item_id(&self, protocol: i32, name: &str) -> Option<i32> {
        bedrock_world::block_states::java_item_id(protocol, name)
    }

    fn java_item_name(&self, protocol: i32, id: i32) -> Option<String> {
        bedrock_world::block_states::java_item_name(protocol, id)
    }

    fn virtual_vitals(&self, name: &str) -> Option<java_bridge::VirtualVitals> {
        self.manager.virtual_player_vitals(name)
    }

    fn take_virtual_inventory_sync(&self, name: &str) -> Option<java_bridge::VirtualWindowSync> {
        self.manager.take_virtual_inventory_sync(name)
    }

    fn select_hotbar_slot(&self, name: &str, slot: u8) -> bool {
        self.manager.select_virtual_hotbar_slot(name, slot)
    }

    fn set_creative_slot_item(
        &self,
        name: &str,
        java_slot: i16,
        item: Option<java_bridge::VirtualItem>,
    ) -> bool {
        self.manager
            .set_virtual_creative_slot(name, java_slot, item)
    }

    fn click_virtual_window(
        &self,
        name: &str,
        window_id: u8,
        slot: i16,
        button: i8,
        mode: i32,
    ) -> bool {
        self.manager
            .click_virtual_window(name, window_id, slot, button, mode)
    }

    fn close_virtual_window(&self, name: &str, window_id: u8) {
        self.manager.close_virtual_window(name, window_id);
    }

    fn drop_virtual_held_item(
        &self,
        name: &str,
        all: bool,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) -> bool {
        self.manager
            .drop_virtual_held_item(name, all, x, y, z, yaw, pitch)
    }

    fn break_block_survival(&self, name: &str, x: i32, y: i32, z: i32) -> bool {
        self.manager.break_block_virtual(name, x, y, z)
    }

    fn place_block_survival(
        &self,
        name: &str,
        x: i32,
        y: i32,
        z: i32,
        face: i32,
        yaw: f32,
    ) -> bool {
        let Some((gamemode, held)) = self.manager.virtual_held_item_state(name) else {
            return false;
        };
        if gamemode == 2 || gamemode == 3 || held.is_empty() {
            return false;
        }
        let Some(raw) = crate::inventory::item_canonical_name(held.network_id) else {
            return false;
        };
        let bare = raw.strip_prefix("minecraft:").unwrap_or(raw);
        let Some(bedrock_name) = bedrock_world::block_states::java_to_bedrock_block_name(bare)
        else {
            return false;
        };
        let Some(block_net_id) =
            bedrock_world::java_chunk::ModernChunk::bedrock_network_id_for_name(
                bedrock_name.as_ref(),
            )
        else {
            return false;
        };
        if !self.place_block_oriented(x, y, z, block_net_id, face, yaw) {
            return false;
        }
        if gamemode == 0 {
            self.manager.consume_virtual_held_item(name);
        }
        true
    }

    fn interact_or_open_block(&self, name: &str, x: i32, y: i32, z: i32) -> bool {
        let current = self.manager.world().block_at(x, y, z);
        if let Some(kind) =
            bedrock_world::block_states::interact(current).and_then(|i| i.open_container)
        {
            self.manager.open_virtual_container(name, kind, (x, y, z));
            return true;
        }
        self.interact_block(x, y, z)
    }

    fn use_held_item(&self, name: &str, hand: i32) -> bool {
        self.manager.use_held_item_virtual(name, hand)
    }

    fn attack_java_entity(&self, attacker_name: &str, target_java_id: i32) -> bool {
        let target_player = self.player_ids.lock().get(&target_java_id).cloned();
        if let Some(target_name) = target_player {
            return self.manager.attack_entity_from_virtual(
                attacker_name,
                Some(&target_name),
                None,
            );
        }
        let target_actor = self
            .actor_ids
            .lock()
            .iter()
            .find_map(|(&runtime_id, &java_id)| (java_id == target_java_id).then_some(runtime_id));
        if let Some(runtime_id) = target_actor {
            return self
                .manager
                .attack_entity_from_virtual(attacker_name, None, Some(runtime_id));
        }
        false
    }

    fn apply_virtual_fall_damage(&self, name: &str, _fall_distance: f32, damage: f32) {
        self.manager.apply_virtual_fall_damage(name, damage);
    }

    fn respawn_virtual_player(&self, name: &str) -> Option<(f64, f64, f64)> {
        self.manager.respawn_virtual_player(name)
    }

    fn take_virtual_pickups(&self, name: &str) -> Vec<(u64, i32)> {
        self.manager.take_virtual_pickups(name)
    }

    fn take_virtual_titles(&self, name: &str) -> Vec<java_bridge::VirtualTitle> {
        self.manager.take_virtual_titles(name)
    }
}

fn value_get(value: &serde_json::Value, key: &str) -> Option<i64> {
    value.get(key).and_then(serde_json::Value::as_i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionManager;

    fn core_hooks() -> CoreHooks {
        CoreHooks::new(
            Arc::new(SessionManager::new()),
            "test".to_string(),
            12,
            0,
            "flat".to_string(),
        )
    }

    /// A Java right click goes through `Block::onInteract()` first: the lever
    /// toggles and consumes the click, plain blocks are not interactive.
    #[test]
    fn a_java_right_click_toggles_a_lever() {
        let hooks = core_hooks();
        let world = hooks.manager.world().clone();
        let lever = bedrock_world::block_states::with_property(
            bedrock_world::block_states::network_id("lever").unwrap(),
            "lever_direction",
            "up_north_south",
        )
        .unwrap();
        world.set_block(2, 79, 3, bedrock_world::block_states::network_id("stone").unwrap());
        assert!(world.set_block(2, 80, 3, lever));

        assert!(hooks.interact_block(2, 80, 3));
        let on = bedrock_world::block_states::with_property(lever, "open_bit", "true").unwrap();
        assert_eq!(world.block_at(2, 80, 3), on);

        // A second click switches it back off.
        assert!(hooks.interact_block(2, 80, 3));
        assert_eq!(world.block_at(2, 80, 3), lever);

        // Stone has no `onInteract()`: the click falls through to placement.
        assert!(world.set_block(5, 80, 5, block_id::STONE));
        assert!(!hooks.interact_block(5, 80, 5));
    }

    /// A Java right click swings a door on both halves (`Door::onInteract`)
    /// and consumes a container click, since the Java bridge still has no
    /// container windows.
    #[test]
    fn a_java_right_click_swings_a_door_and_consumes_a_container() {
        use bedrock_world::block_states;

        let hooks = core_hooks();
        let world = hooks.manager.world().clone();
        let lower = block_states::network_id("spruce_door").unwrap();
        let upper = block_states::with_property(lower, "upper_block_bit", "true").unwrap();
        assert!(world.set_block(2, 80, 3, lower));
        assert!(world.set_block(2, 81, 3, upper));

        assert!(hooks.interact_block(2, 80, 3));
        assert_eq!(block_states::bool_property(world.block_at(2, 80, 3), "open_bit"), Some(true));
        assert_eq!(block_states::bool_property(world.block_at(2, 81, 3), "open_bit"), Some(true));

        // A crafting table is interactive even without a Java window: the
        // click must not place the held block against it.
        let table = block_states::network_id("crafting_table").unwrap();
        assert!(world.set_block(5, 80, 5, table));
        assert!(hooks.interact_block(5, 80, 5));
        assert_eq!(world.block_at(5, 80, 5), table);
    }

    /// A Java creative placement carries the player yaw: the door faces it
    /// (instead of always keeping the default direction) and the upper half
    /// lands in the cell above.
    #[test]
    fn a_java_door_placement_uses_the_player_facing() {
        use bedrock_world::block_states;

        let hooks = core_hooks();
        let world = hooks.manager.world().clone();
        assert!(world.set_block(
            2,
            79,
            3,
            block_states::network_id("stone").unwrap()
        ));
        let door = block_states::network_id("spruce_door").unwrap();

        // Yaw 90 = west (Bedrock yaw grows clockwise from south); the door
        // state sits a quarter turn clockwise from that facing.
        assert!(hooks.place_block_oriented(2, 80, 3, door, 1, 90.0));
        assert_eq!(
            block_states::string_property(world.block_at(2, 80, 3), "minecraft:cardinal_direction"),
            Some("north")
        );
        assert_eq!(
            block_states::bool_property(world.block_at(2, 81, 3), "upper_block_bit"),
            Some(true)
        );
        assert_eq!(
            block_states::string_property(world.block_at(2, 81, 3), "minecraft:cardinal_direction"),
            Some("north")
        );

        // `Trapdoor::place()`: `direction` is the opposite of the player facing,
        // turned a quarter turn counter-clockwise, and reads 0 south, 1 west,
        // 2 north, 3 east.
        let trapdoor = block_states::network_id("trapdoor").unwrap();
        assert!(hooks.place_block_oriented(5, 80, 5, trapdoor, 1, 90.0));
        assert_eq!(
            block_states::int_property(world.block_at(5, 80, 5), "direction"),
            Some(2)
        );

        // `Stairs::place()`: `weirdo_direction` is the player facing
        // (0 east, 1 west, 2 south, 3 north).
        let stairs = block_states::network_id("spruce_stairs").unwrap();
        assert!(hooks.place_block_oriented(8, 80, 8, stairs, 1, 90.0));
        assert_eq!(
            block_states::int_property(world.block_at(8, 80, 8), "weirdo_direction"),
            Some(1)
        );
    }

    /// A Java `oak_door` item resolves through the Bedrock legacy names and
    /// places a whole door, not only through the hook called directly above.
    #[test]
    fn a_java_oak_door_item_places_a_full_door() {
        use bedrock_world::block_states;

        let hooks = core_hooks();
        let world = hooks.manager.world().clone();
        assert!(world.set_block(
            2,
            79,
            3,
            block_states::network_id("stone").unwrap()
        ));

        let door = hooks
            .block_network_id_for_item(775, 781)
            .expect("oak_door item should resolve to a Bedrock door");
        assert_eq!(block_states::state_name(door), Some("wooden_door"));
        assert!(hooks.place_block_oriented(2, 80, 3, door, 1, 90.0));
        assert_eq!(
            block_states::state_name(world.block_at(2, 80, 3)),
            Some("wooden_door")
        );
        assert_eq!(
            block_states::bool_property(world.block_at(2, 81, 3), "upper_block_bit"),
            Some(true)
        );

        // Other families whose Bedrock name differs resolve too.
        for (item_id, name) in [
            (305, "brick_block"),
            (284, "normal_stone_slab"),
            (201, "web"),
            (989, "standing_sign"),
            (1087, "bed"),
        ] {
            let block = hooks
                .block_network_id_for_item(775, item_id)
                .unwrap_or_else(|| panic!("item {item_id} should resolve"));
            assert_eq!(block_states::state_name(block), Some(name), "item {item_id}");
        }
    }

    /// Converted Java payloads are cached per column + world version:
    /// a second request (e.g. a second Java player) serves the clone
    /// without regenerating, and a block edit bumps the version so the
    /// next build carries the new block instead of serving stale bytes.
    #[test]
    fn modern_and_legacy_chunks_are_cached_and_invalidated_by_edits() {
        let hooks = core_hooks();
        let first = hooks.modern_chunk(775, 2, -1).expect("modern build");
        let second = hooks.modern_chunk(775, 2, -1).expect("modern cache hit");
        assert_eq!(first, second);
        // Legacy is cached under its own key.
        let legacy = hooks.legacy_chunk(2, -1).expect("legacy build");
        assert_eq!(hooks.legacy_chunk(2, -1), Some(legacy.clone()));

        // Breaking a block in the column bumps its version: both payloads
        // must be rebuilt and must differ from the stale ones.
        let world = hooks.manager.world().clone();
        let before = world.block_at(2 * 16 + 3, 64, -1 * 16 + 5);
        // A block with a 1.12.2 translation: an unmapped id renders as air in
        // both payloads, so the legacy bytes would rightly stay identical.
        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        let placed = if before == stone {
            bedrock_world::block_states::network_id("dirt").unwrap()
        } else {
            stone
        };
        assert!(world.set_block(2 * 16 + 3, 64, -1 * 16 + 5, placed));
        assert_ne!(before, placed);
        let rebuilt = hooks.modern_chunk(775, 2, -1).expect("modern rebuild");
        assert_ne!(rebuilt, first);
        assert_ne!(hooks.legacy_chunk(2, -1).expect("legacy rebuild"), legacy);

        // Unknown protocol still builds nothing.
        assert!(hooks.modern_chunk(999, 2, -1).is_none());
    }

    /// The background prefetch warms a column off the tick path:
    /// afterwards `modern_chunk`/`legacy_chunk` hit cache and the warm
    /// payloads are identical to on-demand builds.
    #[test]
    fn prefetch_warms_cache_for_stream_chunks() {
        let hooks = core_hooks();
        assert_eq!(hooks.prefetch_blocking(&[(5, 5)], &[775]), 1);
        // Second pass generates nothing (all warm).
        assert_eq!(hooks.prefetch_blocking(&[(5, 5)], &[775]), 0);
        let on_demand = hooks.modern_chunk(775, 5, 5).expect("warm hit");
        assert!(!on_demand.data.is_empty());
        assert!(hooks.legacy_chunk(5, 5).is_some());
    }

    /// Regression for the persistent "17 ms Java tick": the cache-only
    /// tick lookups must never run the generator. A cold column
    /// returns `None` (and stays cold — no generation happened), a
    /// prefetched column is served, and a block edit makes the column
    /// cold again until the prefetch re-warms it.
    #[test]
    fn try_chunks_never_generate_and_wait_for_prefetch() {
        let hooks = core_hooks();
        assert!(
            hooks.try_modern_chunk(775, 7, 7).is_none(),
            "cold column: tick must wait, not generate"
        );
        assert!(
            hooks.try_legacy_chunk(7, 7).is_none(),
            "cold column: tick must wait, not generate"
        );
        assert!(
            !hooks.manager.world().has_chunk_cached(7, 7),
            "try_* must not have generated the column"
        );
        assert_eq!(hooks.prefetch_blocking(&[(7, 7)], &[775]), 1);
        let warm = hooks.try_modern_chunk(775, 7, 7).expect("warm hit");
        assert!(!warm.data.is_empty());
        assert!(hooks.try_legacy_chunk(7, 7).is_some());
        // A block edit invalidates the object: try_* goes cold again
        // instead of serving a stale payload or generating inline.
        let world = hooks.manager.world().clone();
        assert!(world.set_block(7 * 16 + 1, 64, 7 * 16 + 1, 4242));
        assert!(hooks.try_modern_chunk(775, 7, 7).is_none());
        assert_eq!(hooks.prefetch_blocking(&[(7, 7)], &[775]), 1);
        assert!(hooks.try_modern_chunk(775, 7, 7).is_some());
    }

    /// Regression for the prefetch progression bug: with more cold
    /// columns than one pass generates, the next pass must continue
    /// with the following batch — not re-warm the same nearest
    /// columns forever (the old caller-side `truncate(32)`).
    #[test]
    fn prefetch_progresses_through_batches_instead_of_repeating_nearest() {
        let hooks = core_hooks();
        let columns: Vec<(i32, i32)> = (0..60).map(|i| (100 + i, 100)).collect();
        let first = hooks.prefetch_blocking(&columns, &[775]);
        assert_eq!(first, PREFETCH_COLD_BUDGET, "first pass bounded");
        let second = hooks.prefetch_blocking(&columns, &[775]);
        assert_eq!(second, 60 - PREFETCH_COLD_BUDGET, "second pass continues");
        let third = hooks.prefetch_blocking(&columns, &[775]);
        assert_eq!(third, 0, "all warm now");
        // And the warmed payloads are servable from the tick path.
        assert!(hooks.try_modern_chunk(775, 100, 100).is_some());
        assert!(hooks.try_modern_chunk(775, 159, 100).is_some());
    }

    /// Regression: `beginConfiguration` (775) used to send an EMPTY
    /// `update_tags` payload because `CoreHooks` never overrode the
    /// trait defaults in `java-bridge` (`Vec::new()`). The 26.1 client
    /// aborts with `DecoderException: Failed to decode packet
    /// 'clientbound/minecraft:update_tags'`. The payload must be the
    /// real `ModernProfile::tags_payload` bytes (per-protocol JSON).
    #[test]
    fn core_hooks_tags_payload_775_is_decodable_and_non_empty() {
        let hooks = core_hooks();
        let regs = hooks.registry_payloads(775);
        assert_eq!(regs.len(), 26, "registry count 775: {regs:?}");
        assert_eq!(regs[0].len(), 19840, "first registry len 775");
        let tags = hooks.tags_payload(775);
        assert_eq!(tags.len(), 20152, "tags len 775");
        let regs777 = hooks.registry_payloads(777);
        assert_eq!(regs777.len(), 32, "registry count 777");
        let tags777 = hooks.tags_payload(777);
        assert!(!tags777.is_empty(), "tags len 777");
        // Full decode must consume every byte (minecraft-data
        // packet_tags schema: varInt(count) + per-registry
        // identifier(tagType) + varInt(count) + identifier(tagName)
        // + varIntArray(entries)).
        let mut offset = 0;
        let registry_count = java_protocol::protocol::read_var_int(&tags, &mut offset).unwrap();
        assert!(registry_count > 0);
        for _ in 0..registry_count {
            java_protocol::protocol::read_string(&tags, &mut offset).unwrap();
            let tag_count = java_protocol::protocol::read_var_int(&tags, &mut offset).unwrap();
            for _ in 0..tag_count {
                java_protocol::protocol::read_string(&tags, &mut offset).unwrap();
                java_protocol::protocol::read_var_int_array(&tags, &mut offset).unwrap();
            }
        }
        assert_eq!(offset, tags.len(), "tags payload must be fully consumed");
        // Fluid ids are stable (empty=0, flowing_water=1, water=2,
        // flowing_lava=3, lava=4) for every protocol.
        for proto in [769, 770, 773, 774, 775, 777] {
            let profile = java_protocol::ModernProfile::for_protocol(proto).unwrap();
            assert_eq!(
                profile.tag_members("fluid", "water"),
                vec![1, 2],
                "water {proto}"
            );
            assert_eq!(
                profile.tag_members("fluid", "lava"),
                vec![3, 4],
                "lava {proto}"
            );
        }
    }
}
