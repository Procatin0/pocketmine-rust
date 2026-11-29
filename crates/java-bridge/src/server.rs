//! `JavaServer`: the TCP listener (port 25565 by default) and the
//! per-tick phases [`JavaServer::tick`] drives.
//!
//! The tick is **not** scheduled here: there is exactly one server clock
//! — the central 20 TPS loop in `server-core::main`. Every 50 ms it calls
//! `SessionManager::tick` (Bedrock) and then `JavaServer::tick_at` with
//! the same tick number (Java), so both platforms mutate state on the
//! same pulse and share `WorldState::time`. `JavaServer::run_arc` only
//! accepts connections and flushes sockets; `handle_stream` feeds bytes
//! with [`JavaSession::poll_bytes`] and drains [`JavaSession::take_out`]
//! (immediate flush + 20 ms drain), exactly like the Bedrock transport
//! drains `pending_outgoing` on its dispatch path. The tick itself only
//! queues envelopes in `out_buf` under a shared deadline — it never
//! writes to a socket.
//!
//! Tick gating (mirrors PHP `JavaServer::tick`):
//! - per-session `tick()` (keep-alive, position push, plugin messages,
//!   gamemode/teleport sync, chunk streaming under a shared deadline),
//! - `tick_tab()` every tick (memory-only diff, no host call),
//! - `tick_time_sync()` every 20 ticks or on a jump,
//! - `tick_entities()` every tick (20 Hz, one snapshots read): remote
//!   players move on `rel_entity_move` / `entity_move_look`, which the
//!   Java client interpolates, so a 5 Hz entity cadence showed up as
//!   stepping. One registry snapshot per tick is a small Vec clone —
//!   the tick budget is spent on chunk bytes, not on this diff,
//! - `tick_block_changes()` every 2 ticks (10 Hz drain). Tail heavy
//!   work — cold chunk builds (~18 ms) — is warmed off the tick by the
//!   `CoreHooks::prefetch_blocking` sidecar in `main.rs`.
//
//! Entity/TAB targets mirror `entityTargetsFor` / `tabTargets` and the
//! reverse of `SessionManager::sync_virtuals_locked`: snapshots from
//! [`ServerHooks::snapshots`] are the source of truth, Bedrock snapshots
//! win over virtual ones with the same name, Java yaw/pitch conversion
//! happens here (snapshots are Bedrock-canonical), and the chunk gate
//! (`has_sent_chunk`) keeps spawns out of unloaded columns.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::display::java_view_display_name;
use crate::hooks::{ActorSnapshot, PlayerSnapshot, ServerHooks};
use crate::profile;
use crate::session::{ActorTarget, EntityTarget, JavaSession, TabEntry, TabTarget};
use crate::wire;

pub const DEFAULT_PORT: u16 = 25565;
pub const TICK_BUDGET: Duration = Duration::from_millis(10);
pub const ENTITY_SYNC_INTERVAL_TICKS: u64 = 1;
pub const BLOCK_CHANGES_INTERVAL_TICKS: u64 = 2;
pub const TIME_SYNC_INTERVAL_TICKS: u64 = 20;
/// Central entity-id registry starts here and never reuses ids.
pub const FIRST_ENTITY_ID: i32 = 1_000_000;

/// `statusJson`: version/players/description for the status ping.
pub fn status_json(hooks: &dyn ServerHooks, protocol: Option<i32>) -> String {
    let (version_name, version_protocol) = match protocol {
        Some(p) if profile::is_modern(p) => (profile::version_name(p).unwrap_or("").to_string(), p),
        Some(p) if p == wire::PROTOCOL_VERSION => (wire::VERSION_NAME.to_string(), p),
        Some(p) => (
            format!(
                "{} / {}",
                wire::VERSION_NAME,
                profile::VERSION_NAMES.join(" / ")
            ),
            p,
        ),
        None => (
            profile::PRIMARY_VERSION_NAME.to_string(),
            profile::PRIMARY_PROTOCOL,
        ),
    };
    let sample: Vec<serde_json::Value> = hooks
        .snapshots()
        .iter()
        .take(10)
        .map(|s| {
            let display = java_view_display_name(&s.name, s.is_virtual);
            serde_json::json!({
                "name": display,
                "id": wire::uuid_string(&wire::offline_uuid(&display)),
            })
        })
        .collect();
    serde_json::json!({
        "version": { "name": version_name, "protocol": version_protocol },
        "players": {
            "max": hooks.max_players(),
            "online": online_count(hooks),
            "sample": sample,
        },
        "description": { "text": hooks.motd() },
    })
    .to_string()
}

pub fn online_count(hooks: &dyn ServerHooks) -> usize {
    hooks.snapshots().len()
}

/// TAB targets: every online player, including the observer itself.
///
/// Names are *display* names for this Java observer (see [`crate::display`]):
/// Bedrock snapshots stay verbatim, Java snapshots already carry their `"."`
/// prefix (`java_player_name`), on Java just like on Bedrock. The lowercase
/// key is also the display name's, so
/// `sync_tab` diffing and `offline_uuid(display)` stay coherent with
/// `spawn_entity` / nametag, which are built from the same `EntityTarget`.
pub fn tab_targets(hooks: &dyn ServerHooks, extra: Option<&[TabTarget]>) -> Vec<TabTarget> {
    let mut targets: HashMap<String, TabTarget> = HashMap::new();
    for snapshot in hooks.snapshots() {
        let display = java_view_display_name(&snapshot.name, snapshot.is_virtual);
        targets.insert(
            display.to_lowercase(),
            TabTarget {
                name: display,
                gamemode: snapshot.gamemode.clamp(0, 3),
                ping: snapshot.ping.max(0),
            },
        );
    }
    if let Some(extra) = extra {
        for target in extra {
            targets
                .entry(target.name.to_lowercase())
                .or_insert_with(|| target.clone());
        }
    }
    targets.into_values().collect()
}

/// Deduplicate snapshots by lowercase name for one tick, keeping the Bedrock
/// snapshot when a virtual one shares its name (same rule as
/// `sync_virtuals_locked`).
///
/// The tick calls this once and hands the result to every observer:
/// [`entity_targets_for`] used to rebuild this map and clone every
/// `PlayerSnapshot` per session, i.e. O(P²) `String` clones per tick.
pub fn dedup_snapshots(snapshots: &[PlayerSnapshot]) -> Vec<PlayerSnapshot> {
    let mut by_name: HashMap<String, PlayerSnapshot> = HashMap::with_capacity(snapshots.len());
    for snapshot in snapshots {
        if snapshot.name.is_empty() {
            continue;
        }
        let key = snapshot.name.to_lowercase();
        let replace = match by_name.get(&key) {
            None => true,
            Some(existing) => existing.is_virtual && !snapshot.is_virtual,
        };
        if replace {
            by_name.insert(key, snapshot.clone());
        }
    }
    by_name.into_values().collect()
}

/// Entity targets for one observer: everyone but itself, chunk-gated,
/// Bedrock yaw/pitch converted to Java.
///
/// `snapshots` must already be name-deduplicated for this tick (see
/// [`dedup_snapshots`]); deduplicating here again was O(P) clones **per
/// observer**. `name` is the Java-view display name (Bedrock verbatim, Java
/// players keep their `"."` prefix), so `spawn_entity` UUID, TAB UUID and
/// nametag all derive from one string.
pub fn entity_targets_for(
    _hooks: &dyn ServerHooks,
    observer: &JavaSession,
    snapshots: &[PlayerSnapshot],
) -> Vec<EntityTarget> {
    let self_name = observer.username.as_deref().unwrap_or("");
    let mut targets = Vec::with_capacity(snapshots.len());
    for snapshot in snapshots {
        if snapshot.name.is_empty() || snapshot.name.eq_ignore_ascii_case(self_name) {
            continue;
        }
        let cx = (snapshot.x / 16.0).floor() as i32;
        let cz = (snapshot.z / 16.0).floor() as i32;
        if !observer.has_sent_chunk(cx, cz) {
            continue;
        }
        targets.push(EntityTarget {
            name: java_view_display_name(&snapshot.name, snapshot.is_virtual),
            x: snapshot.x,
            y: snapshot.y,
            z: snapshot.z,
            yaw: wire::bedrock_yaw_to_java(snapshot.yaw),
            pitch: wire::bedrock_pitch_to_java(snapshot.pitch),
            head_yaw: wire::bedrock_yaw_to_java(snapshot.head_yaw),
            is_sneaking: snapshot.is_sneaking,
            gamemode: snapshot.gamemode,
            ping: snapshot.ping,
        });
    }
    targets
}

/// Actor targets for one observer: every live non-player entity
/// ([`ServerHooks::actor_snapshots`]) whose chunk has been sent, translated
/// to Java entity-type ids and yaw/pitch.
///
/// The `minecraft:entity_type` registry id is resolved per observer protocol
/// ([`crate::entity_ids::entity_type_id`]): a type this version cannot render
/// — or a legacy 340 client — is skipped instead of spawning a wrong entity.
/// A falling block carries its Java global block state in `spawn_entity.data`.
pub fn actor_targets_for(
    hooks: &dyn ServerHooks,
    observer: &JavaSession,
    actors: &[ActorSnapshot],
) -> Vec<ActorTarget> {
    if !observer.is_modern() {
        return Vec::new();
    }
    let mut targets = Vec::new();
    for actor in actors {
        let Some(entity_type) = crate::entity_ids::entity_type_id(observer.protocol, actor.type_id)
        else {
            continue;
        };
        let cx = (actor.x / 16.0).floor() as i32;
        let cz = (actor.z / 16.0).floor() as i32;
        if !observer.has_sent_chunk(cx, cz) {
            continue;
        }
        let block_state = actor.block_network_id.map_or(0, |network_id| {
            hooks.modern_block_state(network_id, observer.protocol)
        });
        let item = actor.item.as_ref().and_then(|v| {
            hooks
                .java_item_id(observer.protocol, &v.name)
                .map(|id| (id, v.count.max(1)))
        });
        targets.push(ActorTarget {
            runtime_id: actor.runtime_id,
            entity: hooks.actor_entity_id(actor.runtime_id),
            entity_type,
            is_item: actor.type_id == "minecraft:item",
            x: actor.x,
            y: actor.y,
            z: actor.z,
            vx: actor.vx,
            vy: actor.vy,
            vz: actor.vz,
            on_ground: actor.on_ground,
            yaw: wire::bedrock_yaw_to_java(actor.yaw),
            pitch: wire::bedrock_pitch_to_java(actor.pitch),
            head_yaw: wire::bedrock_yaw_to_java(actor.head_yaw),
            name_tag: actor.name_tag.clone(),
            block_state,
            item,
        });
    }
    targets
}

/// Deterministic entity id for direct session tests (from 1_000_000).
/// Production sessions allocate through `JavaServer::entity_id_for` /
/// `ServerHooks::entity_id_for`; this helper never allocates.
pub fn entity_id_for(hooks: &dyn ServerHooks, name: &str) -> i32 {
    let _ = hooks;
    let mut hash: u32 = 0;
    for byte in name.to_lowercase().as_bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(*byte as u32);
    }
    FIRST_ENTITY_ID + (hash % 900_000) as i32
}

pub struct JavaServer {
    hooks: Arc<dyn ServerHooks>,
    sessions: Mutex<HashMap<u64, Arc<Mutex<JavaSession>>>>,
    next_session_id: AtomicU64,
    entity_ids: Mutex<HashMap<String, i32>>,
    next_entity_id: Mutex<i32>,
    tick_count: AtomicU64,
    ticks_since_time_sync: Mutex<u64>,
    last_broadcast_time: Mutex<Option<i64>>,
    last_broadcast_time_running: Mutex<Option<bool>>,
    last_known_blocks: Mutex<HashMap<(i32, i32, i32), Option<u32>>>,
    slow_tick_log_at: Mutex<Option<Instant>>,
    /// Shared 20 ms flush pulse for every connection, so a server with N Java
    /// players owns one timer instead of N. Started lazily by the first
    /// [`JavaServer::handle_stream`] (tests drive that directly, not `run_arc`).
    flush_tick: Arc<tokio::sync::Notify>,
    flush_started: AtomicBool,
}

impl JavaServer {
    pub fn new(hooks: Arc<dyn ServerHooks>) -> Self {
        Self {
            hooks,
            sessions: Mutex::new(HashMap::new()),
            next_session_id: AtomicU64::new(1),
            entity_ids: Mutex::new(HashMap::new()),
            next_entity_id: Mutex::new(FIRST_ENTITY_ID),
            tick_count: AtomicU64::new(0),
            ticks_since_time_sync: Mutex::new(0),
            last_broadcast_time: Mutex::new(None),
            last_broadcast_time_running: Mutex::new(None),
            last_known_blocks: Mutex::new(HashMap::new()),
            slow_tick_log_at: Mutex::new(None),
            flush_tick: Arc::new(tokio::sync::Notify::new()),
            flush_started: AtomicBool::new(false),
        }
    }

    pub fn hooks(&self) -> &dyn ServerHooks {
        self.hooks.as_ref()
    }

    pub fn session_count(&self) -> usize {
        self.sessions.lock().len()
    }

    pub fn is_playing(&self, session_id: u64) -> bool {
        let session = self.sessions.lock().get(&session_id).cloned();
        session.map(|s| s.lock().is_playing()).unwrap_or(false)
    }

    /// Allocating entity id (`JavaServer::entityIdFor`).
    pub fn entity_id_for(&self, name: &str) -> i32 {
        let key = name.to_lowercase();
        let mut ids = self.entity_ids.lock();
        if let Some(id) = ids.get(&key) {
            return *id;
        }
        let mut next = self.next_entity_id.lock();
        let id = *next;
        *next += 1;
        ids.insert(key, id);
        id
    }

    /// Insert a session (Tokio accept loop + tests). Returns its id.
    pub fn add_session(&self, peer: SocketAddr) -> u64 {
        let id = self.next_session_id.fetch_add(1, Ordering::SeqCst);
        self.sessions
            .lock()
            .insert(id, Arc::new(Mutex::new(JavaSession::new(id, peer))));
        id
    }

    pub fn remove_session(&self, session_id: u64) -> Option<JavaSession> {
        self.sessions
            .lock()
            .remove(&session_id)
            .and_then(Arc::into_inner)
            .map(Mutex::into_inner)
    }

    fn snapshot_sessions(&self) -> Vec<Arc<Mutex<JavaSession>>> {
        self.sessions.lock().values().cloned().collect()
    }

    /// One Java tick with the central clock's tick number.
    ///
    /// This is the entry point the single server tick in
    /// `server-core::main` calls right after
    /// `SessionManager::tick` (same `tick` number, so Java sees the
    /// world time Bedrock just advanced). Tests that drive their own
    /// clock may call [`JavaServer::tick`] instead, which increments
    /// the local counter.
    pub fn tick_at(&self, tick_count: u64) {
        // Keep the stored counter in sync with the central clock so
        // entity/time/block gating is anchored to the unified tick,
        // never to a drifting local interval.
        self.tick_count.fetch_max(tick_count, Ordering::SeqCst);
        self.tick_inner(tick_count)
    }

    /// Current central tick number (0 before the first tick).
    pub fn current_tick(&self) -> u64 {
        self.tick_count.load(Ordering::SeqCst)
    }

    /// One bridge tick: same gating as [`JavaServer::tick_at`] but with
    /// a locally-incremented tick number. Production uses `tick_at`
    /// from the central clock; this stays for tests / standalone use.
    pub fn tick(&self) {
        let tick_count = self.tick_count.fetch_add(1, Ordering::SeqCst) + 1;
        self.tick_inner(tick_count)
    }

    fn tick_inner(&self, tick_count: u64) {
        let started = Instant::now();
        let deadline = started + TICK_BUDGET;
        // Per-session locks: a cold chunk build (~18 ms) under a global
        // sessions lock starves the connection tasks of every other
        // player, so each session ticks under its own lock. The central
        // 20 TPS clock (server-core::main) is the only thing pacing us —
        // `run_arc` runs no interval of its own.
        // `streamChunks` consumes the background-warmed payload cache,
        // so a warm tick never pays generation at all.
        // One map lock snapshot: `sessions` contains `Arc<Mutex<JavaSession>>`,
        // so ticking one session never blocks other connection tasks or map
        // reads.
        let sessions = self.snapshot_sessions();
        if sessions.is_empty() {
            return;
        }
        let playing = sessions.iter().any(|session| session.lock().is_playing());
        for session in &sessions {
            session.lock().tick(self.hooks.as_ref(), Some(deadline));
        }
        let after_sessions = Instant::now();
        self.tick_tab(playing);
        let after_tab = Instant::now();
        if Instant::now() <= deadline {
            self.tick_time_sync(playing);
        }
        // Keep entity positions and block edits moving even when a cold
        // chunk-streaming pass exhausts the 10 ms budget: otherwise a slow
        // chunk build skips `tick_entities` and freezes Bedrock players at
        // stale coordinates on Java viewers.
        if tick_count.is_multiple_of(ENTITY_SYNC_INTERVAL_TICKS) {
            self.tick_entities(playing);
        }
        // `tick_block_changes` (Bedrock -> Java block sync) is a bounded
        // queue drain (512 entries max), so it must not depend on the
        // session-tick deadline: a slow chunk-streaming pass used to skip
        // it entirely, and with the queue capped the oldest edits were
        // then dropped by `push_capped` without ever reaching Java
        // viewers. It mirrors the Bedrock side, where `poll_block_changes`
        // runs first in `SessionManager::tick`.
        if tick_count.is_multiple_of(BLOCK_CHANGES_INTERVAL_TICKS) {
            self.tick_block_changes(playing);
        }
        // Wake socket flush tasks immediately after each 50 ms server tick so
        // entity motion and block deltas do not wait on the 20 ms fallback
        // timer (40/60 ms aliasing jitter).
        self.flush_tick.notify_waiters();
        let elapsed = started.elapsed();
        if elapsed > Duration::from_millis(10) {
            // Phase profile: sessions = streamChunks/keepAlive/position
            // push, tab = player_info diff, rest = time/entities/blocks.
            tracing::debug!(
                "Java bridge tick {tick_count}: total={elapsed:?} sessions={:?} tab={:?} rest={:?} deadline_exceeded={}",
                after_sessions - started,
                after_tab - after_sessions,
                after_tab.elapsed(),
                Instant::now() > deadline,
            );
        }
        if elapsed > Duration::from_millis(15) {
            let mut last = self.slow_tick_log_at.lock();
            let quiet = last
                .map(|t| t.elapsed() > Duration::from_secs(10))
                .unwrap_or(true);
            if quiet {
                *last = Some(Instant::now());
                self.hooks.log(format!(
                    "Tick del puente Java lento: {} ms (sessions={:?} tab={:?} rest={:?})",
                    elapsed.as_millis(),
                    after_sessions - started,
                    after_tab - after_sessions,
                    after_tab.elapsed(),
                ));
            }
        }
    }

    /// Distinct wire protocols of the Java clients currently in play.
    /// The chunk prefetch (main.rs) warms converted payloads only for
    /// these — warming all five modern protocols per column cost
    /// ~5x the conversion CPU and thrashed the shared FIFO payload
    /// cache during the initial load.
    pub fn active_protocols(&self) -> Vec<i32> {
        let mut protocols: Vec<i32> = self
            .snapshot_sessions()
            .into_iter()
            .filter_map(|s| {
                let s = s.lock();
                (s.is_playing() && s.protocol != 0).then_some(s.protocol)
            })
            .collect();
        protocols.sort_unstable();
        protocols.dedup();
        protocols
    }

    fn tick_tab(&self, playing: bool) {
        if !playing {
            return;
        }
        // Normalized once per tick: `sync_tab` used to rebuild this map and
        // clone every name once per session (P² allocations per tick).
        let targets = tab_targets(self.hooks.as_ref(), None);
        let normalized: Vec<(String, TabEntry)> = targets
            .iter()
            .map(|target| {
                (
                    target.name.to_lowercase(),
                    TabEntry {
                        name: target.name.clone(),
                        gamemode: target.gamemode.clamp(0, 3),
                        ping: target.ping.max(0),
                    },
                )
            })
            .collect();
        for session in self.snapshot_sessions() {
            session.lock().sync_tab_normalized(&normalized);
        }
    }

    fn tick_entities(&self, playing: bool) {
        if !playing {
            return;
        }
        // Deduplicated once per tick instead of once per observer.
        let snapshots = dedup_snapshots(&self.hooks.snapshots());
        let actors = self.hooks.actor_snapshots();
        for session in self.snapshot_sessions() {
            let mut session = session.lock();
            if !session.is_playing() {
                continue;
            }
            let targets = entity_targets_for(self.hooks.as_ref(), &session, &snapshots);
            session.sync_entities(self.hooks.as_ref(), &targets);
            let actor_targets = actor_targets_for(self.hooks.as_ref(), &session, &actors);
            session.sync_actors(&actor_targets);
        }
    }

    fn tick_time_sync(&self, playing: bool) {
        if !playing {
            return;
        }
        let mut since = self.ticks_since_time_sync.lock();
        *since += 1;
        let last = *self.last_broadcast_time.lock();
        if last.is_some() && *since < TIME_SYNC_INTERVAL_TICKS && !(*since).is_multiple_of(5) {
            return;
        }
        let time = self.hooks.world_time();
        let world_age = self.hooks.world_age();
        let running = self.hooks.world_time_running();
        let jumped = last
            .map(|prev| (time - prev).abs() > TIME_SYNC_INTERVAL_TICKS as i64)
            .unwrap_or(false);
        let previous_running = *self.last_broadcast_time_running.lock();
        let running_changed = previous_running != Some(running) && previous_running.is_some();
        if last.is_some() && !jumped && !running_changed && *since < TIME_SYNC_INTERVAL_TICKS {
            return;
        }
        for session in self.snapshot_sessions() {
            session.lock().send_time(world_age, time, running);
        }
        *self.last_broadcast_time.lock() = Some(time);
        *self.last_broadcast_time_running.lock() = Some(running);
        *since = 0;
    }

    fn tick_block_changes(&self, playing: bool) {
        if !playing {
            return;
        }
        let changes: Vec<_> = self.hooks.drain_block_changes();
        if !changes.is_empty() {
            tracing::debug!("tick_block_changes: drained {} changes", changes.len());
        }
        for change in changes {
            let key = (change.x, change.y, change.z);
            let known = self
                .last_known_blocks
                .lock()
                .get(&key)
                .copied()
                .unwrap_or(None);
            if change.network_id.is_some() && known == change.network_id {
                tracing::debug!("tick_block_changes: echo suppressed at ({},{},{})", change.x, change.y, change.z);
                continue; // echo of our own place/break
            }
            self.broadcast_block_change_with_prev(
                change.x,
                change.y,
                change.z,
                &change.kind,
                change.network_id,
                change.previous_network_id,
            );
        }
    }

    /// Send a chat line to every Java client in play (`broadcastChat`).
    pub fn broadcast_chat(&self, line: &str) {
        for session in self.snapshot_sessions() {
            let mut session = session.lock();
            if session.is_playing() {
                session.send_chat(line);
            }
        }
    }

    /// Forward a real block state to Java clients that already have the
    /// chunk (`broadcastBlockChange`); records it as the known state so
    /// the drain above suppresses our own echo.
    pub fn broadcast_block_change(
        &self,
        x: i32,
        y: i32,
        z: i32,
        kind: &str,
        network_id: Option<u32>,
    ) {
        self.broadcast_block_change_with_prev(x, y, z, kind, network_id, None);
    }

    pub fn broadcast_block_change_with_prev(
        &self,
        x: i32,
        y: i32,
        z: i32,
        kind: &str,
        network_id: Option<u32>,
        prev_network_id: Option<u32>,
    ) {
        let network_id = network_id.or_else(|| self.hooks.block_network_id(x, y, z));
        let known_before = {
            let mut known = self.last_known_blocks.lock();
            let old = known.insert((x, y, z), network_id);
            if known.len() > 8192 {
                if let Some(first) = known.keys().next().copied() {
                    known.remove(&first);
                }
            }
            old.flatten()
        };
        let prev_id = prev_network_id.or(known_before);
        let is_break = kind == "air" || network_id == Some(3_690_217_760);
        let (cx, cz) = (
            (x as f64 / 16.0).floor() as i32,
            (z as f64 / 16.0).floor() as i32,
        );
        let mut recipients = 0usize;
        // The world-event state depends only on (protocol, prev_id): resolve it
        // once per protocol instead of once per recipient.
        let mut prev_states: HashMap<i32, i32> = HashMap::new();
        for session in self.snapshot_sessions() {
            let mut session = session.lock();
            if session.is_playing() && session.has_sent_chunk(cx, cz) {
                if is_break && session.consume_local_break(x, y, z) {
                    continue;
                }
                session.send_block_change(self.hooks.as_ref(), x, y, z, kind, network_id);
                if is_break {
                    let protocol = session.protocol;
                    let modern = session.is_modern();
                    let prev_state = *prev_states.entry(protocol).or_insert_with(|| match prev_id {
                        Some(pid) if modern => self.hooks.modern_block_state(pid, protocol),
                        Some(pid) => self.hooks.legacy_block_state(pid),
                        None if modern => 1,
                        None => 1 << 4,
                    });
                    session.send_world_event(self.hooks.as_ref(), 2001, x, y, z, prev_state, false);
                }
                recipients += 1;
            }
        }
        tracing::debug!(
            "broadcast_block_change: ({},{},{}) kind={} chunk=({},{}) recipients={}",
            x, y, z, kind, cx, cz, recipients
        );
    }

    /// Start the shared 20 ms flush pulse once per server.
    ///
    /// A per-connection `tokio::time::interval` was one timer + one wakeup
    /// every 20 ms for every player; one pulse per server wakes all connections
    /// through [`tokio::sync::Notify::notify_waiters`] instead. The task holds a
    /// `Weak` to the notify so it exits when the server is dropped.
    fn ensure_flush_pulse(&self) {
        if self.flush_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(&self.flush_tick);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(20));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                let Some(flush_tick) = weak.upgrade() else {
                    break;
                };
                flush_tick.notify_waiters();
            }
        });
    }

    /// Names of Java players currently in play (`javaPlayerNames`).
    pub fn java_player_names(&self) -> Vec<String> {
        self.snapshot_sessions()
            .into_iter()
            .filter_map(|s| {
                let s = s.lock();
                if s.is_playing() {
                    s.username.clone()
                } else {
                    None
                }
            })
            .collect()
    }

    fn on_disconnect_parts(&self, session_id: u64, username: Option<&str>, active: bool) {
        let Some(name) = username else {
            return;
        };
        if !active {
            return;
        }
        let still_playing = self.snapshot_sessions().into_iter().any(|other| {
            let other = other.lock();
            other.session_id != session_id
                && other.is_playing()
                && other
                    .username
                    .as_deref()
                    .map(|n| n.eq_ignore_ascii_case(name))
                    .unwrap_or(false)
        });
        if !still_playing {
            self.hooks.leave_api(name);
        }
    }

    /// Cleanup after a TCP disconnect (`onDisconnect`): leave the API
    /// unless another Java session with the same name is still playing.
    pub fn on_disconnect(&self, session: &JavaSession) {
        self.on_disconnect_parts(
            session.session_id,
            session.username.as_deref(),
            session.api_joined || session.is_playing(),
        );
    }

    /// Serve one accepted TCP stream until it closes.
    pub async fn handle_stream(&self, stream: TcpStream) {
        let peer = stream
            .peer_addr()
            .unwrap_or_else(|_| "127.0.0.1:0".parse().unwrap());
        let session_id = self.add_session(peer);
        self.ensure_flush_pulse();
        let (mut read, mut write) = stream.into_split();
        let mut buffer = [0u8; 65536];
        // One outgoing buffer per connection, reused across flushes:
        // `take_out()` handed the `Vec` away, so `out_buf` restarted at
        // capacity 0 every 20 ms and chunk streaming re-grew it from scratch.
        let mut out = Vec::with_capacity(8 * 1024);
        loop {
            // Shared 20 ms pulse (`run_arc`): a per-connection `interval` was
            // one timer + one wakeup every 20 ms for every Java player.
            let pulse = self.flush_tick.notified();
            tokio::pin!(pulse);
            tokio::select! {
                result = read.read(&mut buffer) => {
                    match result {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let session = self.sessions.lock().get(&session_id).cloned();
                            let Some(session) = session else {
                                break;
                            };
                            let alive = {
                                let mut session = session.lock();
                                let alive = session.poll_bytes(self.hooks.as_ref(), &buffer[..n]);
                                session.take_out_into(&mut out);
                                alive
                            };
                            if !out.is_empty() {
                                let _ = write.write_all(&out).await;
                                let _ = write.flush().await;
                                out.clear();
                            }
                            if !alive {
                                break;
                            }
                        }
                    }
                }
                _ = &mut pulse => {
                    // Flush sidecar: drain envelopes queued by the central
                    // tick (chunks, TAB, entities) without a client write.
                    // This is socket flush only — no logical tick runs here.
                    let session = self.sessions.lock().get(&session_id).cloned();
                    if let Some(session) = session {
                        session.lock().take_out_into(&mut out);
                    }
                    if !out.is_empty() {
                        if write.write_all(&out).await.is_err() {
                            break;
                        }
                        out.clear();
                    }
                }
            }
        }
        let removed = self.sessions.lock().remove(&session_id);
        if let Some(session) = removed {
            let (username, active) = {
                let s = session.lock();
                (s.username.clone(), s.api_joined || s.is_playing())
            };
            self.on_disconnect_parts(session_id, username.as_deref(), active);
        }
    }

    /// Production entry: bind 25565 (or `addr`), accept + flush forever.
    ///
    /// There is deliberately **no tick interval here**: the single server
    /// clock in `server-core::main` (20 TPS) calls `SessionManager::tick`
    /// (Bedrock) and then `JavaServer::tick_at` with the same tick number
    /// (Java). Keeping a second 50 ms `tokio::time::interval` here with
    /// `MissedTickBehavior::Skip` lost ticks after a slow chunk build and
    /// let Java drift from Bedrock time. Tokio's only jobs in this loop
    /// are `accept` + per-connection `handle_stream` (poll_bytes +
    /// take_out + 20 ms drain flush), so network stalls never block the
    /// logical clock, and the logical clock never blocks network I/O.
    /// Tests drive `tick()` / `tick_at()` directly and use
    /// `handle_stream` instead of this loop.
    pub async fn run_arc(self: Arc<Self>, addr: &str) -> std::io::Result<()> {
        let listener = TcpListener::bind(addr).await?;
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let server = Arc::clone(&self);
                    tokio::spawn(async move {
                        server.handle_stream(stream).await;
                    });
                }
                Err(_) => break,
            }
        }
        Ok(())
    }
}

/// Names currently reserved by playing Java sessions (test helper).
pub fn java_names(sessions: &HashMap<u64, Arc<Mutex<JavaSession>>>) -> HashSet<String> {
    sessions
        .values()
        .filter_map(|s| {
            let s = s.lock();
            if s.is_playing() {
                s.username.clone().map(|n| n.to_lowercase())
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{BlockChange, ServerHooks};

    struct Stub {
        snapshots: Vec<PlayerSnapshot>,
        changes: Mutex<Vec<BlockChange>>,
    }

    impl ServerHooks for Stub {
        fn view_distance(&self) -> i32 {
            1
        }
        fn spawn(&self) -> (f64, f64, f64) {
            (0.5, 5.62, 0.5)
        }
        fn snapshots(&self) -> Vec<PlayerSnapshot> {
            self.snapshots.clone()
        }
        fn break_block(&self, x: i32, y: i32, z: i32) -> bool {
            // Mirrors CoreHooks -> WorldState::set_block: a real break
            // enqueues the AIR edit for the next tick drain.
            self.changes.lock().push(BlockChange {
                x,
                y,
                z,
                network_id: Some(3_690_217_760), // AIR
                kind: "air".to_string(),
                previous_network_id: None,
            });
            true
        }
        fn drain_block_changes(&self) -> Vec<BlockChange> {
            std::mem::take(&mut *self.changes.lock())
        }
    }

    #[test]
    fn entity_targets_skip_self_and_chunk_gate() {
        let hooks = Stub {
            changes: Mutex::new(vec![]),
            snapshots: vec![
                PlayerSnapshot::new("Steve", 0.5, 5.0, 0.5),
                PlayerSnapshot {
                    name: "Alex".to_string(),
                    x: 100.0,
                    y: 64.0,
                    z: 100.0,
                    yaw: 90.0,
                    pitch: 0.0,
                    head_yaw: 90.0,
                    is_sneaking: false,
                    gamemode: 1,
                    ping: 0,
                    is_virtual: false,
                },
            ],
        };
        let mut observer = JavaSession::new(1, "127.0.0.1:1".parse().unwrap());
        observer.username = Some("Steve".to_string());
        observer.sent_chunks.insert((0, 0));
        let targets = entity_targets_for(&hooks, &observer, &hooks.snapshots());
        assert!(targets.is_empty(), "Alex is outside the sent chunk");
        observer.sent_chunks.insert((6, 6));
        let targets = entity_targets_for(&hooks, &observer, &hooks.snapshots());
        assert_eq!(targets.len(), 1);
        // Bedrock player (is_virtual == false) appears in Java view verbatim (no dot).
        assert_eq!(targets[0].name, "Alex");
        // Bedrock yaw 90 (west) -> Java 90 (same compass).
        assert!((targets[0].yaw - 90.0).abs() < 0.001);
    }

    #[test]
    fn tab_targets_keep_bedrock_verbatim_and_java_prefixed() {
        let hooks = Stub {
            changes: Mutex::new(vec![]),
            snapshots: vec![
                PlayerSnapshot {
                    name: "Steve".to_string(),
                    x: 0.5,
                    y: 64.0,
                    z: 0.5,
                    yaw: 0.0,
                    pitch: 0.0,
                    head_yaw: 0.0,
                    is_sneaking: false,
                    gamemode: 0,
                    ping: 7,
                    is_virtual: false, // Bedrock
                },
                PlayerSnapshot {
                    name: "Procatin0".to_string(),
                    x: 1.5,
                    y: 64.0,
                    z: 1.5,
                    yaw: 0.0,
                    pitch: 0.0,
                    head_yaw: 0.0,
                    is_sneaking: false,
                    gamemode: 1,
                    ping: 3,
                    is_virtual: true, // Java
                },
            ],
        };
        let targets = tab_targets(&hooks, None);
        let mut names: Vec<String> = targets.iter().map(|t| t.name.clone()).collect();
        names.sort();
        // Java players are named with their `.` prefix everywhere (TAB,
        // nametags, chat); Bedrock players stay verbatim.
        assert_eq!(names, vec![".Procatin0".to_string(), "Steve".to_string()]);
    }

    #[test]
    fn entity_id_registry_allocates_from_million() {
        let server = JavaServer::new(Arc::new(Stub {
            changes: Mutex::new(vec![]),
            snapshots: vec![],
        }));
        assert_eq!(server.entity_id_for("Steve"), FIRST_ENTITY_ID);
        assert_eq!(server.entity_id_for("steve"), FIRST_ENTITY_ID);
        assert_eq!(server.entity_id_for("Alex"), FIRST_ENTITY_ID + 1);
    }

    #[test]
    fn status_json_shape() {
        let hooks = Stub {
            changes: Mutex::new(vec![]),
            snapshots: vec![PlayerSnapshot::new("Steve", 0.0, 64.0, 0.0)],
        };
        let json = status_json(&hooks, Some(340));
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["version"]["protocol"], 340);
        assert_eq!(value["players"]["online"], 1);
        let modern = status_json(&hooks, Some(775));
        let value: serde_json::Value = serde_json::from_str(&modern).unwrap();
        assert_eq!(value["version"]["name"], "26.1");
        assert_eq!(value["version"]["protocol"], 775);
        let p777 = status_json(&hooks, Some(777));
        let value: serde_json::Value = serde_json::from_str(&p777).unwrap();
        assert_eq!(value["version"]["name"], "26.3");
        assert_eq!(value["version"]["protocol"], 777);
        let default_ping = status_json(&hooks, None);
        let value: serde_json::Value = serde_json::from_str(&default_ping).unwrap();
        assert_eq!(value["version"]["name"], "26.3");
        assert_eq!(value["version"]["protocol"], 777);
    }

    #[test]
    fn tick_at_anchors_to_central_clock() {
        // The central clock (server-core main.rs) is the single source:
        // it calls SessionManager::tick() then JavaServer::tick_at(n)
        // with the same n, so Java gating (entities every 4, blocks
        // every 2, time every 20) follows Bedrock time. A stray local
        // tick() must not rewind it.
        let server = JavaServer::new(Arc::new(Stub {
            changes: Mutex::new(vec![]),
            snapshots: vec![],
        }));
        assert_eq!(server.current_tick(), 0);
        server.tick_at(42);
        assert_eq!(server.current_tick(), 42);
        server.tick();
        assert_eq!(server.current_tick(), 43);
        server.tick_at(10);
        assert_eq!(server.current_tick(), 43, "stale tick number must not rewind");
        server.tick_at(100);
        assert_eq!(server.current_tick(), 100);
        assert_eq!(server.session_count(), 0);
    }

    #[test]
    fn tick_block_changes_broadcasts_break_to_chunk_viewers() {
        // Bedrock -> Java block sync: a break enqueued through the hooks
        // (what `handle_block_dig` calls) is broadcast by the 10 Hz drain
        // to every playing session that already has the chunk.
        let hooks: Arc<dyn ServerHooks> = Arc::new(Stub {
            changes: Mutex::new(vec![]),
            snapshots: vec![],
        });
        let server = JavaServer::new(Arc::clone(&hooks));
        let id = server.add_session("127.0.0.1:1".parse().unwrap());
        {
            let sessions = server.sessions.lock();
            let mut session = sessions.get(&id).unwrap().lock();
            session.protocol = 775; // modern
            session.username = Some("Steve".to_string());
            session.playing = true;
            session.sent_chunks.insert((0, 0));
        }

        assert!(hooks.break_block(1, 64, 2));
        // Tick 2 is a multiple of BLOCK_CHANGES_INTERVAL_TICKS.
        server.tick_at(2);

        let out = {
            let session = server.sessions.lock().get(&id).unwrap().clone();
            let mut guard = session.lock();
            guard.take_out()
        };
        let change_id = profile::packet_id(775, "block_change").unwrap();
        let mut frames = Vec::new();
        let mut rest = out.as_slice();
        while let Some((packet_id, payload, consumed)) = wire::try_split_frame(rest) {
            frames.push((packet_id, payload));
            rest = &rest[consumed..];
        }
        assert!(
            frames.iter().any(|(packet_id, payload)| {
                *packet_id == change_id
                    && {
                        let mut r = wire::Reader::new(payload);
                        r.read_position() == Some((1, 64, 2)) && r.read_varint() == Some(0)
                    }
            }),
            "expected block_change(1, 64, 2, air), got {frames:?}"
        );

        // Drained: the next drain tick sends nothing new.
        server.tick_at(4);
        let out = {
            let session = server.sessions.lock().get(&id).unwrap().clone();
            let mut guard = session.lock();
            guard.take_out()
        };
        assert!(out.is_empty());
    }

    #[test]
    fn java_break_never_duplicates_world_event_2001_to_breaker() {
        let hooks: Arc<dyn ServerHooks> = Arc::new(Stub {
            changes: Mutex::new(vec![]),
            snapshots: vec![],
        });
        let server = JavaServer::new(Arc::clone(&hooks));
        let breaker_id = server.add_session("127.0.0.1:1".parse().unwrap());
        let viewer_id = server.add_session("127.0.0.1:2".parse().unwrap());
        for (sid, name) in [(breaker_id, "Steve"), (viewer_id, "Alex")] {
            let sessions = server.sessions.lock();
            let mut session = sessions.get(&sid).unwrap().lock();
            session.state = crate::session::SessionState::Play;
            session.protocol = 775;
            session.username = Some(name.to_string());
            session.playing = true;
            session.gamemode = 1; // creative instant break
            session.sent_chunks.insert((0, 0));
        }

        // Send C2S block_dig (status=0 creative start break at (2, 64, 3)).
        let dig_id = profile::packet_id(775, "block_dig").unwrap();
        let mut payload = wire::varint(0);
        payload.extend_from_slice(&wire::position(2, 64, 3));
        payload.push(1);
        payload.extend_from_slice(&wire::varint(0));
        let dig_frame = wire::frame(dig_id, &payload);
        {
            let breaker = server.sessions.lock().get(&breaker_id).unwrap().clone();
            assert!(breaker.lock().poll_bytes(hooks.as_ref(), &dig_frame));
        }

        let decode_frames = |sid: u64| -> Vec<(i32, Vec<u8>)> {
            let session = server.sessions.lock().get(&sid).unwrap().clone();
            let out = session.lock().take_out();
            let mut frames = Vec::new();
            let mut rest = out.as_slice();
            while let Some((packet_id, payload, consumed)) = wire::try_split_frame(rest) {
                frames.push((packet_id, payload));
                rest = &rest[consumed..];
            }
            frames
        };

        let change_id = profile::packet_id(775, "block_change").unwrap();
        let world_event_id = profile::packet_id(775, "world_event").unwrap();
        let is_2001 = |frames: &[(i32, Vec<u8>)]| -> usize {
            frames
                .iter()
                .filter(|(pid, p)| {
                    *pid == world_event_id
                        && p.len() >= 4
                        && i32::from_be_bytes([p[0], p[1], p[2], p[3]]) == 2001
                })
                .count()
        };

        // Immediately on dig: breaker gets 1 air confirmation and NO 2001
        // (vanilla Java client already plays its own break particles & sound).
        let breaker_now = decode_frames(breaker_id);
        assert_eq!(
            breaker_now.iter().filter(|(pid, _)| *pid == change_id).count(),
            1
        );
        assert_eq!(is_2001(&breaker_now), 0);

        // On the next block-change drain: breaker gets neither an echoed
        // block_change nor world_event(2001); other Java viewers get both once.
        server.tick_at(2);
        let breaker_tick = decode_frames(breaker_id);
        assert_eq!(
            breaker_tick.iter().filter(|(pid, _)| *pid == change_id).count(),
            0
        );
        assert_eq!(is_2001(&breaker_tick), 0);

        let viewer_tick = decode_frames(viewer_id);
        assert_eq!(
            viewer_tick.iter().filter(|(pid, _)| *pid == change_id).count(),
            1
        );
        assert_eq!(is_2001(&viewer_tick), 1);

        // Independent (Bedrock/server) break reaches BOTH Java players once.
        assert!(hooks.break_block(5, 64, 6));
        server.tick_at(4);
        assert_eq!(is_2001(&decode_frames(breaker_id)), 1);
        assert_eq!(is_2001(&decode_frames(viewer_id)), 1);
    }
}
