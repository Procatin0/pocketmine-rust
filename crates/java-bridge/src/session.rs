//! `JavaSession`: one Java Edition TCP connection.
//!
//! Port of `JavaClient.php`, structured as the mirror of
//! `server-core::session::PlayerSession`: same field roles (identity,
//! position, gamemode, sent chunks, viewers/seen entities, tick counters,
//! pending output) plus the Java state machine
//! handshake -> status | login -> configuration -> play (legacy 340 goes
//! login -> play directly; modern 769-775 go through configuration).
//!
//! The session owns no socket: callers feed bytes with [`JavaSession::poll`]
//! (or [`JavaSession::poll_bytes`]) and drain [`JavaSession::take_out`].
//! `server.rs` does that over Tokio; unit tests do it in memory. Periodic
//! work mirrors `JavaClient::tick` + `JavaServer::tick*` gating:
//! keep-alive every 10 s, `maybeUpdatePosition` every tick on change,
//! `deliverPluginMessages` every 5 ticks, gamemode/teleport sync staggered
//! every 10 ticks, chunk streaming under a time budget.
//!
//! Virtual-player visibility mirrors `SessionManager::sync_virtuals_locked`
//! in reverse: there, Bedrock viewers get spawn/move/despawn for registry
//! virtuals; here, a Java session gets `spawn_entity` / move / destroy for
//! every snapshot in [`crate::hooks::ServerHooks::snapshots`] that is not
//! itself and whose chunk has been sent (the `hasReceivedChunk` gate).

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::{Buf, BytesMut};

use crate::hooks::{ChatOutcome, LegacyChunk, ModernChunkData, PlayerSnapshot, ServerHooks};
use crate::profile;
use crate::wire;

pub const KEEP_ALIVE_SECONDS: f64 = 10.0;
pub const TIMEOUT_SECONDS: f64 = 30.0;
/// Per-tick chunk budget (`CHUNK_BUDGET_SECONDS` in PHP).
pub const CHUNK_BUDGET: Duration = Duration::from_millis(12);
/// Columns per batch (`CHUNKS_PER_BATCH`).
pub const CHUNKS_PER_BATCH: usize = 64;
/// Ticks without a single streamed column before the tick pays one generating
/// build. Cold columns never block the queue in the meantime (they rotate to
/// the back and the warm ones keep flowing), so this only bounds the "prefetch
/// is dead" case: 100 ticks ≈ 5 s.
pub const COLD_WAIT_TICKS: u32 = 100;
/// Pause streaming when more than this is queued (`CHUNK_BACKPRESSURE`).
pub const CHUNK_BACKPRESSURE: usize = 262_144;
pub const WORLD_NAME: &str = "minecraft:overworld";
pub const SEA_LEVEL: i32 = 63;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Handshake,
    Status,
    Login,
    Config,
    Play,
    Closed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeenEntity {
    pub name: String,
    pub entity: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Java yaw/pitch (wire convention).
    pub yaw: f64,
    pub pitch: f64,
    /// Java head yaw (wire convention); Bedrock `headYaw`, Java virtuals
    /// report body yaw here.
    pub head_yaw: f64,
    /// Last sneak state sent in the metadata flags byte.
    pub is_sneaking: bool,
    pub gamemode: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TabEntry {
    pub name: String,
    pub gamemode: i32,
    pub ping: i32,
}

/// Entity target computed by the server (`entityTargetsFor`), Java yaw/pitch.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityTarget {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    /// Java head yaw; Bedrock `headYaw`, Java virtuals report body yaw here.
    pub head_yaw: f64,
    /// Sneak state, shown to Java viewers via the metadata flags byte.
    pub is_sneaking: bool,
    pub gamemode: i32,
    pub ping: i32,
}

/// TAB target (`tabTargets`): every online player, no chunk gate.
#[derive(Debug, Clone, PartialEq)]
pub struct TabTarget {
    pub name: String,
    pub gamemode: i32,
    pub ping: i32,
}

/// One non-player entity an observer should see (`server::actor_targets_for`):
/// a Bedrock actor translated to the Java wire, with its entity-type registry
/// id already resolved for the observer's protocol.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorTarget {
    /// Bedrock runtime id; the key this session diff's seen actors by.
    pub runtime_id: u64,
    /// Java entity id ([`ServerHooks::actor_entity_id`]).
    pub entity: i32,
    /// Java `minecraft:entity_type` registry id for the observer's protocol.
    pub entity_type: i32,
    /// True for `minecraft:item` (`ItemEntity`), which runs client gravity and
    /// uses `updateInterval = 20` on modern Java clients.
    pub is_item: bool,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Velocity in blocks per server tick (`Entity::$motion`).
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub on_ground: bool,
    /// Java yaw/pitch/head yaw (wire convention).
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    /// `Entity::getNameTag()`; empty means no custom name.
    pub name_tag: String,
    /// `spawn_entity` `data` field: the Java global block state a falling
    /// block imitates, 0 for every other type.
    pub block_state: i32,
    /// `(java_item_id, count)` for `minecraft:item` entities (`entity_metadata` index 8).
    pub item: Option<(i32, i32)>,
}

/// An actor already spawned for this client (`seenActors`).
#[derive(Debug, Clone, PartialEq)]
pub struct SeenActor {
    pub entity: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    pub on_ground: bool,
    pub sim_x: f64,
    pub sim_y: f64,
    pub sim_z: f64,
    pub sim_vx: f64,
    pub sim_vy: f64,
    pub sim_vz: f64,
    pub ticks_since_sync: u32,
    pub yaw: f64,
    pub pitch: f64,
    pub head_yaw: f64,
    pub name_tag: String,
    pub item: Option<(i32, i32)>,
}

pub struct JavaSession {
    pub session_id: u64,
    pub peer: SocketAddr,
    pub state: SessionState,
    /// Wire protocol (340 legacy, 769-775 modern).
    pub protocol: i32,
    pub username: Option<String>,
    /// Canonical Bedrock position (feet); legacy wire adds +64 itself.
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Java yaw/pitch (wire convention).
    pub yaw: f64,
    pub pitch: f64,
    /// Sneak state (`entity_action` / `player_input` shift bit), forwarded
    /// to the registry so Bedrock viewers see the sneak flag.
    pub is_sneaking: bool,
    /// Sprint state (`entity_action` sprint / `player_input` sprint bit),
    /// forwarded like sneak for Bedrock viewers.
    pub is_sprinting: bool,
    pub gamemode: i32,
    /// Creative hotbar content set by the client (`set_creative_slot`):
    /// Java inventory slot -> item id. The client never reports which item it
    /// is placing, so this is the only source for `place_block`.
    pub creative_slots: HashMap<i16, i32>,
    /// Stack sizes of [`Self::creative_slots`] (same slot keys): a `drop_all`
    /// throws the whole stack, a plain drop only one item.
    pub creative_counts: HashMap<i16, i32>,
    /// Selected hotbar index from `held_item_slot` (0..=8).
    pub held_slot: i16,
    pub health: f32,
    pub food: i32,
    pub saturation: f32,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub xp_total: i32,
    pub fall_distance: f32,
    pub dead: bool,
    pub void_hurt_ticks: i32,
    last_synced_hurt_ticks: i32,
    open_window_kind: Option<String>,
    /// Chunks already sent (`sentChunks`).
    pub sent_chunks: HashSet<(i32, i32)>,
    /// Block coordinates recently broken locally by this session (`handle_block_dig`),
    /// so `JavaServer::tick_block_changes` suppresses the echo (`block_change` +
    /// `world_event 2001`) back to the breaker while still broadcasting to others.
    recent_local_breaks: HashMap<(i32, i32, i32), (u32, Instant)>,
    pub pending_chunks: VecDeque<(i32, i32)>,
    /// Consecutive ticks that streamed no column because everything left was
    /// still generating (`stream_chunks`). Drives the liveness fallback.
    pub cold_stall_ticks: u32,
    pub last_chunk: Option<(i32, i32)>,
    pub chunks_per_tick: Option<f32>,
    pub view_announced: bool,
    pub teleport_id: i32,
    /// Unconfirmed server-initiated teleport `(id, sent_at)`; stale client
    /// movement packets arriving before `teleport_confirm` are ignored.
    pub pending_teleport: Option<(i32, Instant)>,
    pub keep_alive_id: i64,
    pub last_keep_alive: Instant,
    pub last_seen: Instant,
    pub tick_count: u64,
    pub last_pos_update_tick: u64,
    /// Last position shared with the server `[x, y, z, yaw, pitch]` (Java).
    pub last_sent_pos: Option<[f64; 5]>,
    pub own_entity_id: Option<i32>,
    /// True once `joinApi` ran for this TCP session (once per session).
    pub api_joined: bool,
    /// Entities this client has spawned (`seenEntities`).
    pub seen_entities: HashMap<String, SeenEntity>,
    /// Non-player entities this client has spawned, by Bedrock runtime id.
    pub seen_actors: HashMap<u64, SeenActor>,
    /// Players announced in this client's TAB (`tabListed`).
    pub tab_listed: HashMap<String, TabEntry>,
    /// Play packet ids seen but not handled yet: logged once each so parity
    /// gaps (e.g. a `block_dig` id mismatch) are visible in `server.log`
    /// instead of silently dropped.
    pub unhandled_ids: HashSet<i32>,
    in_buf: BytesMut,
    out_buf: Vec<u8>,
    pub closed: bool,
    pub playing: bool,
    spawn_chunks_at: Instant,
    spawn_chunks_logged: bool,
}

impl JavaSession {
    pub fn new(session_id: u64, peer: SocketAddr) -> Self {
        let now = Instant::now();
        Self {
            session_id,
            peer,
            state: SessionState::Handshake,
            protocol: 0,
            username: None,
            x: 0.5,
            y: 4.0,
            z: 0.5,
            yaw: 0.0,
            pitch: 0.0,
            is_sneaking: false,
            is_sprinting: false,
            gamemode: 0,
            creative_slots: HashMap::new(),
            creative_counts: HashMap::new(),
            held_slot: 0,
            health: 20.0,
            food: 20,
            saturation: 5.0,
            xp_level: 0,
            xp_progress: 0.0,
            xp_total: 0,
            fall_distance: 0.0,
            dead: false,
            void_hurt_ticks: 0,
            last_synced_hurt_ticks: 0,
            open_window_kind: None,
            sent_chunks: HashSet::new(),
            recent_local_breaks: HashMap::new(),
            pending_chunks: VecDeque::new(),
            cold_stall_ticks: 0,
            last_chunk: None,
            chunks_per_tick: None,
            view_announced: false,
            teleport_id: 1,
            pending_teleport: None,
            keep_alive_id: 0,
            last_keep_alive: now,
            last_seen: now,
            tick_count: 0,
            last_pos_update_tick: u64::MAX,
            last_sent_pos: None,
            own_entity_id: None,
            api_joined: false,
            seen_entities: HashMap::new(),
            seen_actors: HashMap::new(),
            tab_listed: HashMap::new(),
            unhandled_ids: HashSet::new(),
            in_buf: BytesMut::new(),
            out_buf: Vec::new(),
            closed: false,
            playing: false,
            spawn_chunks_at: now,
            spawn_chunks_logged: false,
        }
    }

    pub fn is_modern(&self) -> bool {
        profile::is_modern(self.protocol)
    }

    pub fn is_playing(&self) -> bool {
        self.playing && !self.closed
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn has_sent_chunk(&self, cx: i32, cz: i32) -> bool {
        self.sent_chunks.contains(&(cx, cz))
    }

    pub(crate) fn record_local_break(&mut self, x: i32, y: i32, z: i32) {
        const TTL: Duration = Duration::from_secs(5);
        let now = Instant::now();
        if self.recent_local_breaks.len() >= 128 {
            self.recent_local_breaks
                .retain(|_, (_, at)| now.duration_since(*at) <= TTL);
        }
        self.recent_local_breaks
            .entry((x, y, z))
            .and_modify(|(count, at)| {
                *count = count.saturating_add(1);
                *at = now;
            })
            .or_insert((1, now));
    }

    pub(crate) fn consume_local_break(&mut self, x: i32, y: i32, z: i32) -> bool {
        const TTL: Duration = Duration::from_secs(5);
        let Some((mut count, at)) = self.recent_local_breaks.remove(&(x, y, z)) else {
            return false;
        };
        if at.elapsed() > TTL || count == 0 {
            return false;
        }
        count -= 1;
        if count > 0 {
            self.recent_local_breaks.insert((x, y, z), (count, at));
        }
        true
    }

    pub fn pending_bytes(&self) -> usize {
        self.out_buf.len()
    }

    pub fn take_out(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out_buf)
    }

    /// Drain the outgoing buffer into `dst` (which must be empty) and keep the
    /// capacity for the next flush.
    ///
    /// `take_out` hands the `Vec` away, so `out_buf` restarts at capacity 0 and
    /// grows again on every 20 ms flush — during chunk streaming that is several
    /// reallocations + copies per tick and a large `free` per connection. The
    /// swap rotates buffers instead: whatever capacity `dst` had stays usable.
    pub fn take_out_into(&mut self, dst: &mut Vec<u8>) {
        std::mem::swap(&mut self.out_buf, dst);
        self.out_buf.clear();
    }

    /// Feed raw socket bytes; returns false when the connection must close.
    pub fn poll_bytes(&mut self, hooks: &dyn ServerHooks, data: &[u8]) -> bool {
        if self.closed {
            return false;
        }
        if !data.is_empty() {
            self.in_buf.extend_from_slice(data);
            self.last_seen = Instant::now();
        }
        while !self.closed {
            let Some((packet_id, payload, consumed)) = wire::try_split_frame(&self.in_buf) else {
                break;
            };
            self.in_buf.advance(consumed);
            self.handle_packet(hooks, packet_id, &payload);
        }
        !self.closed
    }

    /// Periodic work (`JavaClient::tick`): timeout, keep-alive, position
    /// push, plugin messages, gamemode/teleport sync, chunk streaming.
    pub fn tick(&mut self, hooks: &dyn ServerHooks, deadline: Option<Instant>) {
        if self.closed {
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last_seen).as_secs_f64() > TIMEOUT_SECONDS {
            self.kick("Tiempo de espera agotado");
            return;
        }
        if self.playing {
            self.tick_count += 1;
            self.void_hurt_ticks = self.void_hurt_ticks.saturating_sub(1);
            self.keep_alive(now);
            self.ensure_registered(hooks);
            self.maybe_update_position(hooks);
            if self.tick_count % 5 == 1 {
                self.deliver_plugin_messages(hooks);
            }
            // apiBossBar Java side: queued `boss_bar` frames (already
            // framed per protocol) are appended verbatim every tick,
            // like plugin chat lines above.
            self.deliver_bossbar_frames(hooks);
            // Scoreboard Java side: same verbatim-frame drain for
            // `scoreboard_objective`/`scoreboard_score`/
            // `scoreboard_display_objective`/`reset_score`.
            self.deliver_scoreboard_frames(hooks);
            self.sync_virtual_gameplay(hooks);
            if self.tick_count % 10 == 2 {
                self.sync_gamemode(hooks);
            }
            if self.tick_count % 10 == 7 {
                self.sync_teleport(hooks);
            }
            self.stream_chunks(hooks, deadline);
        }
    }

    // ------------------------------------------------------------------
    // Packet dispatch
    // ------------------------------------------------------------------

    fn handle_packet(&mut self, hooks: &dyn ServerHooks, packet_id: i32, payload: &[u8]) {
        // Diagnostic: log every Java packet once per (state, id) to see where
        // the client gets stuck (e.g. never reaching Play).
        if self.unhandled_ids.insert(10000 + self.state as i32 * 1000 + packet_id) {
            // Per-(state, id) diagnostic: debug so a busy proxy cannot fill
            // `server.log` with one line per packet id per connection.
            tracing::debug!(
                "Java {}: state={:?} packet_id={} len={}",
                self.peer, self.state, packet_id, payload.len()
            );
        }
        match self.state {
            SessionState::Handshake => self.handle_handshake(hooks, packet_id, payload),
            SessionState::Status => self.handle_status(hooks, packet_id, payload),
            SessionState::Login => {
                if self.is_modern() {
                    self.handle_modern_login(hooks, packet_id, payload)
                } else {
                    self.handle_login(hooks, packet_id, payload)
                }
            }
            SessionState::Config => self.handle_configuration(hooks, packet_id),
            SessionState::Play => {
                if self.is_modern() {
                    self.handle_modern_play(hooks, packet_id, payload)
                } else {
                    self.handle_play(hooks, packet_id, payload)
                }
            }
            SessionState::Closed => {}
        }
    }

    fn handle_handshake(&mut self, hooks: &dyn ServerHooks, packet_id: i32, payload: &[u8]) {
        if packet_id != wire::C2S_HANDSHAKE {
            self.kick("Se esperaba un handshake");
            return;
        }
        let mut r = wire::Reader::new(payload);
        let (Some(protocol), Some(address), Some(port), Some(next)) = (
            r.read_varint(),
            r.read_string(),
            r.read_u16(),
            r.read_varint(),
        ) else {
            self.kick("Handshake inválido");
            return;
        };
        self.protocol = protocol;
        hooks.log(format!(
            "Handshake de {}: protocolo {protocol}, destino {address}:{port}, estado {next}",
            self.peer
        ));
        if next == 1 {
            self.state = SessionState::Status;
            return;
        }
        if next != 2 {
            self.kick("Estado de handshake desconocido");
            return;
        }
        if profile::is_modern(protocol) || protocol == wire::PROTOCOL_VERSION {
            self.state = SessionState::Login;
            return;
        }
        let supported = format!(
            "Versiones soportadas: Java {} (protocolo {}) y {}. Tu cliente usa el protocolo {protocol}.",
            wire::VERSION_NAME,
            wire::PROTOCOL_VERSION,
            profile::VERSION_NAMES.join(", ")
        );
        self.send(
            wire::S2C_LOGIN_DISCONNECT,
            &wire::string(&wire::chat_json(&supported)),
        );
        self.closed = true;
    }

    fn handle_status(&mut self, hooks: &dyn ServerHooks, packet_id: i32, payload: &[u8]) {
        match packet_id {
            wire::C2S_STATUS_REQUEST => {
                let json = crate::server::status_json(hooks, Some(self.protocol));
                self.send(wire::S2C_STATUS_RESPONSE, &wire::string(&json));
            }
            wire::C2S_STATUS_PING => {
                let mut r = wire::Reader::new(payload);
                let time = r.read_i64().unwrap_or(0);
                self.send(wire::S2C_STATUS_PONG, &wire::long(time));
                self.closed = true;
            }
            _ => {}
        }
    }

    fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 16
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    }

    /// Shared legacy/modern login-start validation. Returns the name when
    /// accepted (and records it); sends login disconnect + closes otherwise.
    fn accept_login_name(&mut self, hooks: &dyn ServerHooks, payload: &[u8]) -> Option<String> {
        let mut r = wire::Reader::new(payload);
        let name = r.read_string().unwrap_or_default().trim().to_string();
        if !Self::valid_name(&name) {
            self.send(
                wire::S2C_LOGIN_DISCONNECT,
                &wire::string(&wire::chat_json("Nombre de jugador inválido.")),
            );
            self.closed = true;
            return None;
        }
        if !hooks.is_name_available(&name, self.session_id) {
            self.send(
                wire::S2C_LOGIN_DISCONNECT,
                &wire::string(&wire::chat_json("Ese nombre ya está conectado.")),
            );
            self.closed = true;
            return None;
        }
        self.username = Some(name.clone());
        Some(name)
    }

    fn handle_login(&mut self, hooks: &dyn ServerHooks, packet_id: i32, payload: &[u8]) {
        if packet_id != wire::C2S_LOGIN_START {
            self.kick("Se esperaba login_start");
            return;
        }
        let Some(name) = self.accept_login_name(hooks, payload) else {
            return;
        };
        let uuid = wire::offline_uuid(&name);
        let mut payload = wire::string(&wire::uuid_string(&uuid));
        payload.extend_from_slice(&wire::string(&name));
        self.send(wire::S2C_LOGIN_SUCCESS, &payload);
        self.enter_play(hooks);
    }

    fn handle_modern_login(&mut self, hooks: &dyn ServerHooks, packet_id: i32, payload: &[u8]) {
        if packet_id == profile::packet_id(self.protocol, "login_acknowledged").unwrap_or(-1) {
            self.begin_configuration(hooks);
            return;
        }
        if packet_id != wire::C2S_LOGIN_START {
            self.kick("Se esperaba login_start");
            return;
        }
        let Some(name) = self.accept_login_name(hooks, payload) else {
            return;
        };
        let mut payload = wire::offline_uuid(&name).to_vec();
        payload.extend_from_slice(&wire::string(&name));
        payload.extend_from_slice(&wire::varint(0));
        if profile::login_success_has_session_id(self.protocol) {
            payload.extend_from_slice(&wire::offline_uuid(&format!("session:{name}")));
        }
        let id = profile::packet_id(self.protocol, "login_success").unwrap_or(2);
        self.send(id, &payload);
    }

    fn begin_configuration(&mut self, hooks: &dyn ServerHooks) {
        self.state = SessionState::Config;
        let registry_id = profile::packet_id(self.protocol, "registry_data").unwrap_or(7);
        for payload in hooks.registry_payloads(self.protocol) {
            self.send(registry_id, &payload);
        }
        let feature_flags = profile::packet_id(self.protocol, "feature_flags").unwrap_or(12);
        let mut flags = wire::varint(1);
        flags.extend_from_slice(&wire::string("minecraft:vanilla"));
        self.send(feature_flags, &flags);
        // Tags (0x0d) must exist before finish_configuration or the client
        // aborts with "Missing tag" building item components.
        let tags_id = profile::packet_id(self.protocol, "update_tags").unwrap_or(13);
        self.send(tags_id, &hooks.tags_payload(self.protocol));
        // Brand (0x01): custom_payload clientbound, channel + brand string.
        let brand_id = profile::packet_id(self.protocol, "config_brand").unwrap_or(1);
        self.send(brand_id, &profile::brand_payload());
        let finish = profile::packet_id(self.protocol, "finish_configuration").unwrap_or(3);
        self.send(finish, &[]);
    }

    fn handle_configuration(&mut self, hooks: &dyn ServerHooks, packet_id: i32) {
        if packet_id == profile::packet_id(self.protocol, "config_finish").unwrap_or(-1) {
            self.enter_play_modern(hooks);
        }
    }

    fn snapshot(&self) -> PlayerSnapshot {
        PlayerSnapshot {
            name: self.username.clone().unwrap_or_default(),
            x: self.x,
            y: self.y,
            z: self.z,
            yaw: wire::java_yaw_to_bedrock(self.yaw),
            pitch: self.pitch,
            head_yaw: wire::java_yaw_to_bedrock(self.yaw),
            is_sneaking: self.is_sneaking,
            gamemode: self.gamemode,
            ping: 0,
            is_virtual: true,
        }
    }

    fn load_or_spawn(&mut self, hooks: &dyn ServerHooks) {
        let spawn = hooks.spawn();
        let loaded = self
            .username
            .as_deref()
            .and_then(|name| hooks.load_player_data(name));
        self.x = loaded.as_ref().map(|d| d.x).unwrap_or(spawn.0);
        self.y = loaded.as_ref().map(|d| d.y).unwrap_or(spawn.1);
        self.z = loaded.as_ref().map(|d| d.z).unwrap_or(spawn.2);
        if let Some(d) = &loaded {
            self.yaw = wire::bedrock_yaw_to_java(d.yaw);
            self.pitch = wire::bedrock_pitch_to_java(d.pitch);
            self.health = d.health;
            self.gamemode = d.gamemode.clamp(0, 3);
        } else {
            self.gamemode = hooks.default_gamemode().clamp(0, 3);
        }
    }

    fn enter_play(&mut self, hooks: &dyn ServerHooks) {
        self.state = SessionState::Play;
        self.playing = true;
        self.load_or_spawn(hooks);
        let spawn = hooks.spawn();
        let gamemode = self.gamemode;
        let health = self.health;
        let difficulty = hooks.difficulty();
        let max_players = hooks.max_players().clamp(1, 255);
        let own_id = self.entity_id(hooks);
        let mut join = Vec::new();
        join.extend_from_slice(&(own_id as u32).to_be_bytes());
        join.extend_from_slice(&wire::ubyte(gamemode));
        join.extend_from_slice(&0u32.to_be_bytes());
        join.extend_from_slice(&wire::ubyte(difficulty));
        join.extend_from_slice(&wire::ubyte(max_players));
        join.extend_from_slice(&wire::string(&hooks.level_type()));
        join.extend_from_slice(&wire::boolean(false));
        self.send(wire::S2C_JOIN_GAME, &join);
        self.send(wire::S2C_DIFFICULTY, &wire::ubyte(difficulty));
        self.send(
            wire::S2C_SPAWN_POSITION,
            &wire::position(spawn.0 as i32, spawn.1 as i32 + 64, spawn.2 as i32),
        );
        self.send(wire::S2C_ABILITIES, &abilities_payload(gamemode));
        let mut health_payload = wire::float(health);
        health_payload.extend_from_slice(&wire::varint(health.round() as i32));
        health_payload.extend_from_slice(&wire::float(5.0));
        self.send(wire::S2C_UPDATE_HEALTH, &health_payload);
        self.send_time(
            hooks.world_age(),
            hooks.world_time(),
            hooks.world_time_running(),
        );
        self.send_position(true);
        self.last_sent_pos = Some([self.x, self.y, self.z, self.yaw, self.pitch]);
        self.last_pos_update_tick = self.tick_count;
        self.join_api(hooks);
        self.deliver_bossbar_frames(hooks);
        self.deliver_scoreboard_frames(hooks);
        let targets = crate::server::tab_targets(hooks, None);
        self.sync_tab(&targets);
        self.send_chat(&format!(
            "Conectado a PocketMine-Rust. {} jugador(es) online.",
            crate::server::online_count(hooks)
        ));
        self.reset_chunk_streaming();
    }

    fn enter_play_modern(&mut self, hooks: &dyn ServerHooks) {
        self.state = SessionState::Play;
        self.playing = true;
        self.load_or_spawn(hooks);
        let gamemode = self.gamemode;
        let view_distance = hooks.view_distance().clamp(2, 32);
        let max_players = hooks.max_players().clamp(1, 255);
        let own_id = self.entity_id(hooks);
        let mut join = Vec::new();
        join.extend_from_slice(&(own_id as u32).to_be_bytes());
        join.extend_from_slice(&wire::boolean(false));
        join.extend_from_slice(&wire::varint(1));
        join.extend_from_slice(&wire::string(WORLD_NAME));
        join.extend_from_slice(&wire::varint(max_players));
        join.extend_from_slice(&wire::varint(view_distance));
        join.extend_from_slice(&wire::varint(view_distance));
        join.extend_from_slice(&wire::boolean(false));
        join.extend_from_slice(&wire::boolean(true));
        join.extend_from_slice(&wire::boolean(false));
        // SpawnInfo
        join.extend_from_slice(&wire::varint(0));
        join.extend_from_slice(&wire::string(WORLD_NAME));
        join.extend_from_slice(&wire::long(0));
        join.push(gamemode as u8);
        join.push(0xFF);
        join.extend_from_slice(&wire::boolean(false));
        join.extend_from_slice(&wire::boolean(true));
        join.extend_from_slice(&wire::boolean(false));
        join.extend_from_slice(&wire::varint(0));
        join.extend_from_slice(&wire::varint(SEA_LEVEL));
        if profile::join_game_has_online_mode(self.protocol) {
            join.extend_from_slice(&wire::boolean(false));
        }
        join.extend_from_slice(&wire::boolean(false));
        let id = profile::packet_id(self.protocol, "join_game").unwrap_or(44);
        self.send(id, &join);
        self.send_time(
            hooks.world_age(),
            hooks.world_time(),
            hooks.world_time_running(),
        );
        self.send_position(true);
        self.last_sent_pos = Some([self.x, self.y, self.z, self.yaw, self.pitch]);
        self.last_pos_update_tick = self.tick_count;
        let gsc = profile::packet_id(self.protocol, "game_state_change").unwrap_or(35);
        self.send(gsc, &[13u8, 0, 0, 0, 0]);
        self.join_api(hooks);
        self.deliver_bossbar_frames(hooks);
        self.deliver_scoreboard_frames(hooks);
        let targets = crate::server::tab_targets(hooks, None);
        self.sync_tab(&targets);
        self.send_chat(&format!(
            "Conectado a PocketMine-Rust. {} jugador(es) online.",
            crate::server::online_count(hooks)
        ));
        self.reset_chunk_streaming();
    }

    fn join_api(&mut self, hooks: &dyn ServerHooks) {
        if self.api_joined {
            return;
        }
        let snapshot = self.snapshot();
        hooks.join_api(self.session_id, self.peer, &snapshot);
        self.api_joined = true;
    }

    pub fn ensure_registered(&mut self, hooks: &dyn ServerHooks) {
        if self.username.is_none() || !self.is_playing() {
            return;
        }
        if !self.api_joined {
            self.join_api(hooks);
        }
    }

    // ------------------------------------------------------------------
    // Play packets
    // ------------------------------------------------------------------

    fn has_unconfirmed_teleport(&mut self) -> bool {
        let Some((_, sent_at)) = self.pending_teleport else {
            return false;
        };
        if sent_at.elapsed() > std::time::Duration::from_secs(3) {
            self.pending_teleport = None;
            return false;
        }
        true
    }

    fn handle_teleport_confirm(&mut self, payload: &[u8]) {
        let mut r = wire::Reader::new(payload);
        let Some(confirmed) = r.read_varint() else {
            return;
        };
        if let Some((expected, _)) = self.pending_teleport {
            if confirmed == expected {
                self.pending_teleport = None;
            }
        }
    }

    fn send_health(&mut self) {
        let payload = wire::update_health_payload(self.health, self.food, self.saturation);
        let packet_id = if self.is_modern() {
            profile::packet_id(self.protocol, "update_health")
        } else {
            Some(wire::S2C_UPDATE_HEALTH)
        };
        if let Some(id) = packet_id {
            self.send(id, &payload);
        }
    }

    fn send_experience(&mut self) {
        let payload = wire::experience_payload(self.xp_progress, self.xp_level, self.xp_total);
        let packet_id = if self.is_modern() {
            profile::packet_id(self.protocol, "experience")
        } else {
            Some(wire::S2C_SET_EXPERIENCE)
        };
        if let Some(id) = packet_id {
            self.send(id, &payload);
        }
    }

    fn send_hurt_self(&mut self, hooks: &dyn ServerHooks) {
        let own_id = self.entity_id(hooks);
        if self.is_modern() {
            let id = self.pid("hurt_animation");
            self.send(id, &wire::hurt_animation_payload(own_id, 0.0));
        } else {
            self.send(
                wire::S2C_ENTITY_STATUS,
                &wire::entity_status_payload(own_id, 2),
            );
        }
    }

    fn send_java_title(&mut self, kind: crate::hooks::VirtualTitleKind, text: &str) {
        use crate::hooks::VirtualTitleKind;
        if self.is_modern() {
            let key = match kind {
                VirtualTitleKind::Title => "set_title_text",
                VirtualTitleKind::Subtitle => "set_title_subtitle",
                VirtualTitleKind::ActionBar => "action_bar",
            };
            let id = self.pid(key);
            if id >= 0 {
                self.send(id, &wire::nbt_text(text));
            }
        } else {
            let action = match kind {
                VirtualTitleKind::Title => 0,
                VirtualTitleKind::Subtitle => 1,
                VirtualTitleKind::ActionBar => 2,
            };
            let mut payload = wire::varint(action);
            payload.extend_from_slice(&wire::string(&wire::chat_json(text)));
            self.send(wire::S2C_TITLE, &payload);
        }
    }

    fn item_to_modern_pair(
        &self,
        hooks: &dyn ServerHooks,
        item: Option<&crate::hooks::VirtualItem>,
    ) -> Option<(i32, i32)> {
        let item = item?;
        let id = hooks.java_item_id(self.protocol, &item.name)?;
        Some((id, item.count.max(1)))
    }

    fn item_to_legacy_triple(
        &self,
        hooks: &dyn ServerHooks,
        item: Option<&crate::hooks::VirtualItem>,
    ) -> Option<(i32, i32, i32)> {
        let item = item?;
        let id = hooks.java_item_id(777, &item.name).or_else(|| {
            // Legacy 340 numeric id fallback via common block/item ids if not tabled.
            hooks.java_item_id(self.protocol, &item.name)
        })?;
        Some((id, item.count.max(1), item.meta))
    }

    fn send_window_items_proto(
        &mut self,
        hooks: &dyn ServerHooks,
        window_id: u8,
        state_id: i32,
        slots: &[Option<crate::hooks::VirtualItem>],
        carried: Option<&crate::hooks::VirtualItem>,
    ) {
        if self.is_modern() {
            let mapped: Vec<Option<(i32, i32)>> = slots
                .iter()
                .map(|s| self.item_to_modern_pair(hooks, s.as_ref()))
                .collect();
            let carried_pair = self.item_to_modern_pair(hooks, carried);
            let id = self.pid("window_items");
            if id >= 0 {
                self.send(
                    id,
                    &wire::window_items_modern(i32::from(window_id), state_id, &mapped, carried_pair),
                );
            }
        } else {
            let mapped: Vec<Option<(i32, i32, i32)>> = slots
                .iter()
                .map(|s| self.item_to_legacy_triple(hooks, s.as_ref()))
                .collect();
            self.send(
                wire::S2C_WINDOW_ITEMS,
                &wire::window_items_legacy(i32::from(window_id), &mapped),
            );
        }
    }

    /// Synchronizes authoritative server vitals, XP, hurt flash, inventory,
    /// containers, pickups, and titles to this Java client.
    pub fn sync_virtual_gameplay(&mut self, hooks: &dyn ServerHooks) {
        if !self.is_playing() {
            return;
        }
        let Some(name) = self.username.clone() else {
            return;
        };

        if let Some(vitals) = hooks.virtual_vitals(&name) {
            if vitals.hurt_ticks > self.last_synced_hurt_ticks && !vitals.is_dead {
                self.send_hurt_self(hooks);
            }
            self.last_synced_hurt_ticks = vitals.hurt_ticks;

            if (vitals.health - self.health).abs() > 0.01
                || vitals.food != self.food
                || (vitals.saturation - self.saturation).abs() > 0.05
                || vitals.is_dead != self.dead
            {
                self.health = vitals.health;
                self.food = vitals.food;
                self.saturation = vitals.saturation;
                self.dead = vitals.is_dead;
                self.send_health();
            }

            if vitals.xp_level != self.xp_level
                || vitals.xp_total != self.xp_total
                || (vitals.xp_progress - self.xp_progress).abs() > 0.005
            {
                self.xp_level = vitals.xp_level;
                self.xp_progress = vitals.xp_progress;
                self.xp_total = vitals.xp_total;
                self.send_experience();
            }
        }

        if let Some(sync) = hooks.take_virtual_inventory_sync(&name) {
            self.held_slot = i16::from(sync.held_slot);
            for idx in 0..9i16 {
                let slot_idx = (36 + idx) as usize;
                if let Some(Some(vitem)) = sync.player_slots.get(slot_idx) {
                    if let Some(id) = hooks.java_item_id(self.protocol, &vitem.name) {
                        self.creative_slots.insert(36 + idx, id);
                        self.creative_counts.insert(36 + idx, vitem.count);
                    }
                } else {
                    self.creative_slots.remove(&(36 + idx));
                    self.creative_counts.remove(&(36 + idx));
                }
            }

            if let Some(closed_id) = sync.closed_window_id {
                self.open_window_kind = None;
                if self.is_modern() {
                    let pid = self.pid("close_window");
                    if pid >= 0 {
                        self.send(pid, &wire::close_window_payload(closed_id, true));
                    }
                } else {
                    self.send(
                        wire::S2C_CLOSE_WINDOW,
                        &wire::close_window_payload(closed_id, false),
                    );
                }
            }

            if sync.player_inv_dirty {
                self.send_window_items_proto(
                    hooks,
                    0,
                    sync.state_id,
                    &sync.player_slots,
                    sync.carried.as_ref(),
                );
            }

            if let Some(win) = sync.open {
                if win.open_screen {
                    self.open_window_kind = Some(win.kind.clone());
                    if self.is_modern() {
                        if let Some(menu_type) = profile::container_type_id(&win.kind) {
                            let pid = self.pid("open_window");
                            if pid >= 0 {
                                self.send(
                                    pid,
                                    &wire::open_window_modern(
                                        i32::from(win.window_id),
                                        menu_type,
                                        &win.title,
                                    ),
                                );
                            }
                        }
                    } else {
                        self.send(
                            wire::S2C_OPEN_WINDOW,
                            &wire::open_window_legacy(win.window_id, &win.kind, &win.title),
                        );
                    }
                }

                let mut full_slots = win.slots;
                if sync.player_slots.len() >= 45 {
                    full_slots.extend_from_slice(&sync.player_slots[9..45]);
                }
                self.send_window_items_proto(
                    hooks,
                    win.window_id,
                    sync.state_id,
                    &full_slots,
                    sync.carried.as_ref(),
                );
                let prop_id = if self.is_modern() {
                    self.pid("craft_progress_bar")
                } else {
                    wire::S2C_CRAFT_PROGRESS_BAR
                };
                if prop_id >= 0 {
                    for (prop, val) in win.properties {
                        self.send(
                            prop_id,
                            &wire::craft_progress_bar_payload(
                                win.window_id,
                                prop,
                                val,
                                self.is_modern(),
                            ),
                        );
                    }
                }
            }
        }

        let pickups = hooks.take_virtual_pickups(&name);
        if !pickups.is_empty() {
            let own_id = self.entity_id(hooks);
            let collect_id = if self.is_modern() {
                self.pid("collect")
            } else {
                wire::S2C_COLLECT
            };
            for (actor_rt, count) in pickups {
                let collected_id = hooks.actor_entity_id(actor_rt);
                if collect_id >= 0 {
                    self.send(collect_id, &wire::collect_payload(collected_id, own_id, count));
                }
                if self.seen_actors.remove(&actor_rt).is_some() {
                    let mut payload = wire::varint(1);
                    payload.extend_from_slice(&wire::varint(collected_id));
                    let destroy_id = if self.is_modern() {
                        self.pid("entity_destroy")
                    } else {
                        wire::S2C_ENTITY_DESTROY
                    };
                    if destroy_id >= 0 {
                        self.send(destroy_id, &payload);
                    }
                }
            }
        }

        for title in hooks.take_virtual_titles(&name) {
            self.send_java_title(title.kind, &title.text);
        }
    }

    pub fn apply_java_damage(&mut self, damage: f32) {
        if damage <= 0.0 || self.dead || self.gamemode == 1 || self.gamemode == 3 {
            return;
        }
        self.health = (self.health - damage).clamp(0.0, 20.0);
        if self.health <= 0.0 {
            self.dead = true;
        }
        self.send_health();
    }

    fn apply_client_move(
        &mut self,
        hooks: &dyn ServerHooks,
        pos: Option<(f64, f64, f64)>,
        rot: Option<(f32, f32)>,
        legacy: bool,
    ) {
        if self.has_unconfirmed_teleport() {
            return;
        }
        let mut dy = 0.0f32;
        let mut pos_changed = false;
        if let Some((x, y, z)) = pos {
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                return;
            }
            let prev_y = self.y;
            let new_y = if legacy { y - 64.0 } else { y };
            dy = (new_y - prev_y) as f32;
            self.x = x;
            self.y = new_y;
            self.z = z;
            pos_changed = true;
        }
        if let Some((yaw, pitch)) = rot {
            if !yaw.is_finite() || !pitch.is_finite() {
                return;
            }
            self.yaw = wire::bedrock_yaw_to_java(yaw as f64);
            self.pitch = wire::bedrock_pitch_to_java(pitch as f64);
        }
        if pos_changed && !self.dead && self.gamemode != 1 && self.gamemode != 3 {
            if dy < 0.0 {
                self.fall_distance += -dy;
            }
            let (on_ground, fall_dmg) = hooks.evaluate_landing(
                self.x,
                self.y,
                self.z,
                self.fall_distance,
                self.gamemode == 1,
            );
            let name_opt = self.username.clone();
            let has_core = name_opt
                .as_deref()
                .and_then(|n| hooks.virtual_vitals(n))
                .is_some();
            if on_ground {
                let fell = self.fall_distance;
                self.fall_distance = 0.0;
                if fall_dmg > 0.0 {
                    if let (true, Some(name)) = (has_core, name_opt.as_deref()) {
                        hooks.apply_virtual_fall_damage(name, fell, fall_dmg);
                        self.sync_virtual_gameplay(hooks);
                    } else {
                        self.apply_java_damage(fall_dmg);
                    }
                }
            }
            if !has_core && self.y < -68.0 && self.void_hurt_ticks == 0 {
                self.void_hurt_ticks = 10;
                self.apply_java_damage(4.0);
            }
        }
        self.request_chunks(hooks);
    }

    fn apply_position_look(&mut self, hooks: &dyn ServerHooks, payload: &[u8], legacy: bool) {
        let mut r = wire::Reader::new(payload);
        let (Some(x), Some(y), Some(z)) = (r.read_f64(), r.read_f64(), r.read_f64()) else {
            return;
        };
        self.apply_client_move(hooks, Some((x, y, z)), None, legacy);
    }

    /// Applies a sneak toggle from `entity_action` / `player_input` and
    /// forwards the edge to the registry (`PlayerContext.is_sneaking`),
    /// so Bedrock viewers receive the `SetActorDataPacket` sneak flag.
    fn set_sneaking(&mut self, hooks: &dyn ServerHooks, sneaking: bool) {
        if self.is_sneaking == sneaking {
            return;
        }
        self.is_sneaking = sneaking;
        if let Some(name) = self.username.clone() {
            hooks.update_virtual_sneak(&name, sneaking);
        }
    }

    /// Applies a sprint toggle the same way as [`Self::set_sneaking`].
    /// Only sneak is rendering-relevant today (`FLAG_SPRINTING` already
    /// rides `PlayerSession::data_flags` for Bedrock players); the local
    /// state is kept so the `player_input` sprint bit never goes stale.
    fn set_sprinting(&mut self, _hooks: &dyn ServerHooks, sprinting: bool) {
        self.is_sprinting = sprinting;
    }

    /// `entity_action` payload (legacy + modern 769/770): entityId +
    /// actionId + jumpBoost as varints. Actions 0=start_sneaking,
    /// 1=stop_sneaking, 3=start_sprinting, 4=stop_sprinting (1.21.9+
    /// removed the sneak actions — there `player_input` shift is the
    /// only sneak signal; the sprint actions are still valid).
    fn handle_entity_action(&mut self, hooks: &dyn ServerHooks, payload: &[u8]) {
        let mut r = wire::Reader::new(payload);
        let (Some(entity_id), Some(action)) = (r.read_varint(), r.read_varint()) else {
            return;
        };
        // The packet names the acting entity: only our own actions count.
        // `entity_id` may not be assigned yet (pre-`enter_play`), in which
        // case there is nothing to forward.
        let own = self.own_entity_id;
        let matches_own = own == Some(entity_id)
            || (own.is_none()
                && self
                    .username
                    .as_deref()
                    .map(|name| hooks.entity_id_for(name) == entity_id)
                    .unwrap_or(false));
        if !matches_own {
            return;
        }
        match action {
            0 => self.set_sneaking(hooks, true),
            1 => self.set_sneaking(hooks, false),
            3 => self.set_sprinting(hooks, true),
            4 => self.set_sprinting(hooks, false),
            _ => {}
        }
    }

    /// `player_input` payload (modern serverbound): one bitflags byte
    /// (forward, backward, left, right, jump, shift, sprint). The shift
    /// bit is the per-tick sneak state (the only sneak signal on
    /// 1.21.9+); the sprint bit mirrors it.
    fn handle_player_input(&mut self, hooks: &dyn ServerHooks, payload: &[u8]) {
        let Some(&inputs) = payload.first() else {
            return;
        };
        self.set_sneaking(hooks, inputs & wire::PLAYER_INPUT_SHIFT != 0);
        self.set_sprinting(hooks, inputs & wire::PLAYER_INPUT_SPRINT != 0);
    }

    fn handle_play(&mut self, hooks: &dyn ServerHooks, packet_id: i32, payload: &[u8]) {
        // Resolve per-protocol ids instead of relying on `wire.rs` constants,
        // which are correct only for one protocol version. On 775,
        // `block_dig`=41 (not 0x14=20), `block_place`=42 (not 0x1F=31),
        // `entity_action`=26 (not 0x1B=27). Using the wrong constant routes a
        // different packet into the dig/place handler, producing garbage
        // coordinates (e.g. z=61513 for a player at z≈19).
        let block_dig_id = self.pid("block_dig");
        let block_place_id = self.pid("block_place");
        let entity_action_id = self.pid("entity_action");
        match packet_id {
            wire::C2S_TELEPORT_CONFIRM => self.handle_teleport_confirm(payload),
            wire::C2S_KEEP_ALIVE | wire::C2S_FLYING | wire::C2S_ARM_ANIMATION => {}
            wire::C2S_CHAT => {
                let mut r = wire::Reader::new(payload);
                if let Some(message) = r.read_string() {
                    if !message.is_empty() {
                        self.route_chat(hooks, &message);
                    }
                }
            }
            wire::C2S_POSITION => self.apply_position_look(hooks, payload, true),
            wire::C2S_LOOK => {
                let mut r = wire::Reader::new(payload);
                if let (Some(yaw), Some(pitch)) = (r.read_f32(), r.read_f32()) {
                    self.apply_client_move(hooks, None, Some((yaw, pitch)), true);
                }
            }
            wire::C2S_POSITION_LOOK => {
                let mut r = wire::Reader::new(payload);
                let pos = (r.read_f64(), r.read_f64(), r.read_f64());
                let rot = (r.read_f32(), r.read_f32());
                if let (Some(x), Some(y), Some(z)) = pos {
                    if let (Some(yaw), Some(pitch)) = rot {
                        self.apply_client_move(hooks, Some((x, y, z)), Some((yaw, pitch)), true);
                    }
                }
            }
            id if id == block_dig_id => self.handle_block_dig(hooks, payload, true),
            id if id == block_place_id => self.handle_block_place(hooks, payload, true),
            id if id == entity_action_id => self.handle_entity_action(hooks, payload),
            wire::C2S_SETTINGS => {
                let mut r = wire::Reader::new(payload);
                let locale = r.read_string().unwrap_or_default();
                hooks.log(format!(
                    "Cliente Java {} configurado (locale {locale})",
                    self.peer
                ));
            }
            wire::C2S_CLIENT_COMMAND => {
                let mut r = wire::Reader::new(payload);
                if r.read_varint() == Some(0) {
                    self.perform_respawn(hooks);
                }
            }
            wire::C2S_HELD_ITEM_SLOT => {
                let mut r = wire::Reader::new(payload);
                if let Some(slot) = r.read_u16() {
                    self.held_slot = (slot as i16).clamp(0, 8);
                    if let Some(name) = self.username.clone() {
                        hooks.select_hotbar_slot(&name, self.held_slot as u8);
                    }
                }
            }
            wire::C2S_WINDOW_CLICK => self.handle_window_click(hooks, payload, true),
            wire::C2S_CLOSE_WINDOW => self.handle_sb_close_window(hooks, payload, true),
            wire::C2S_USE_ITEM => self.handle_use_item(hooks, payload),
            wire::C2S_USE_ENTITY => self.handle_use_entity(hooks, payload),
            _ => {}
        }
    }

    fn pid(&self, key: &str) -> i32 {
        profile::packet_id(self.protocol, key).unwrap_or_else(|| match key {
            "block_dig" => wire::C2S_BLOCK_DIG,
            "block_place" => wire::C2S_BLOCK_PLACE,
            "entity_action" => wire::C2S_ENTITY_ACTION,
            _ => -1,
        })
    }

    fn handle_modern_play(&mut self, hooks: &dyn ServerHooks, packet_id: i32, payload: &[u8]) {
        if packet_id == self.pid("chat_message") {
            let mut r = wire::Reader::new(payload);
            if let Some(message) = r.read_string() {
                if !message.is_empty() {
                    self.route_chat(hooks, &message);
                }
            }
        } else if packet_id == self.pid("chat_command") {
            let mut r = wire::Reader::new(payload);
            if let Some(command) = r.read_string() {
                if !command.is_empty() {
                    self.route_chat(hooks, &format!("/{command}"));
                }
            }
        } else if packet_id == self.pid("teleport_confirm") {
            self.handle_teleport_confirm(payload);
        } else if packet_id == self.pid("sb_position") {
            self.apply_position_look(hooks, payload, false);
        } else if packet_id == self.pid("sb_position_look") {
            let mut r = wire::Reader::new(payload);
            let pos = (r.read_f64(), r.read_f64(), r.read_f64());
            let rot = (r.read_f32(), r.read_f32());
            if let (Some(x), Some(y), Some(z)) = pos {
                if let (Some(yaw), Some(pitch)) = rot {
                    self.apply_client_move(hooks, Some((x, y, z)), Some((yaw, pitch)), false);
                }
            }
        } else if packet_id == self.pid("sb_look") {
            let mut r = wire::Reader::new(payload);
            if let (Some(yaw), Some(pitch)) = (r.read_f32(), r.read_f32()) {
                self.apply_client_move(hooks, None, Some((yaw, pitch)), false);
            }
        } else if packet_id == self.pid("sb_status_only")
            || packet_id == self.pid("sb_keep_alive")
            || packet_id == self.pid("client_tick_end")
            || packet_id == self.pid("player_loaded")
            || packet_id == self.pid("arm_animation")
        {
            // Keep-alive updates `last_seen` on socket read; tick-end, loaded,
            // status-only, and swing carry no server position delta to apply.
        } else if packet_id == self.pid("chunk_batch_received") {
            let mut r = wire::Reader::new(payload);
            if let Some(rate) = r.read_f32() {
                if rate > 0.0 {
                    self.chunks_per_tick = Some(rate);
                }
            }
        } else if packet_id == self.pid("client_command") {
            let mut r = wire::Reader::new(payload);
            if r.read_varint() == Some(0) {
                self.perform_respawn(hooks);
            }
        } else if packet_id == self.pid("block_dig") {
            self.handle_block_dig(hooks, payload, false);
        } else if packet_id == self.pid("block_place") {
            self.handle_block_place(hooks, payload, false);
        } else if packet_id == self.pid("use_item") {
            self.handle_use_item(hooks, payload);
        } else if profile::uses_separate_attack_packet(self.protocol)
            && packet_id == self.pid("attack")
        {
            self.handle_attack(hooks, payload);
        } else if packet_id == self.pid("use_entity") {
            self.handle_use_entity(hooks, payload);
        } else if packet_id == self.pid("window_click") {
            self.handle_window_click(hooks, payload, false);
        } else if packet_id == self.pid("sb_close_window") {
            self.handle_sb_close_window(hooks, payload, false);
        } else if packet_id == self.pid("set_creative_slot") {
            self.handle_creative_slot(hooks, payload);
        } else if packet_id == self.pid("held_item_slot") {
            let mut r = wire::Reader::new(payload);
            if let Some(slot) = r.read_u16() {
                self.held_slot = (slot as i16).clamp(0, 8);
                if let Some(name) = self.username.clone() {
                    hooks.select_hotbar_slot(&name, self.held_slot as u8);
                }
            }
        } else if packet_id == self.pid("entity_action") {
            self.handle_entity_action(hooks, payload);
        } else if packet_id == self.pid("player_input") {
            self.handle_player_input(hooks, payload);
        } else if self.unhandled_ids.insert(packet_id) {
            hooks.log(format!(
                "Java {}: paquete de juego no manejado id={} len={} (protocolo {})",
                self.peer,
                packet_id,
                payload.len(),
                self.protocol
            ));
        }
    }

    fn perform_respawn(&mut self, hooks: &dyn ServerHooks) {
        self.dead = false;
        self.health = 20.0;
        self.food = 20;
        self.saturation = 5.0;
        self.fall_distance = 0.0;
        let spawn = self
            .username
            .as_deref()
            .and_then(|n| hooks.respawn_virtual_player(n))
            .unwrap_or_else(|| hooks.spawn());
        self.send_health();
        self.teleport(hooks, spawn.0, spawn.1, spawn.2, None, None);
        self.sync_virtual_gameplay(hooks);
    }

    fn handle_window_click(&mut self, hooks: &dyn ServerHooks, payload: &[u8], legacy: bool) {
        let Some((window_id, slot, button, mode)) = wire::parse_window_click(payload, legacy)
        else {
            return;
        };
        let Some(name) = self.username.clone() else {
            return;
        };
        hooks.click_virtual_window(&name, window_id, slot, button, mode);
        self.sync_virtual_gameplay(hooks);
    }

    fn handle_sb_close_window(&mut self, hooks: &dyn ServerHooks, payload: &[u8], legacy: bool) {
        let mut r = wire::Reader::new(payload);
        let win = if legacy {
            r.read_i8().map(|v| v as u8)
        } else {
            r.read_varint().map(|v| v as u8)
        };
        self.open_window_kind = None;
        if let (Some(win_id), Some(name)) = (win, self.username.clone()) {
            hooks.close_virtual_window(&name, win_id);
            self.sync_virtual_gameplay(hooks);
        }
    }

    fn handle_use_item(&mut self, hooks: &dyn ServerHooks, payload: &[u8]) {
        let mut r = wire::Reader::new(payload);
        let hand = r.read_varint().unwrap_or(0);
        if let Some(name) = self.username.clone() {
            if hooks.use_held_item(&name, hand) {
                self.sync_virtual_gameplay(hooks);
            }
        }
    }

    fn handle_attack(&mut self, hooks: &dyn ServerHooks, payload: &[u8]) {
        let mut r = wire::Reader::new(payload);
        let Some(target_id) = r.read_varint() else {
            return;
        };
        if let Some(name) = self.username.clone() {
            if hooks.attack_java_entity(&name, target_id) {
                self.sync_virtual_gameplay(hooks);
            }
        }
    }

    fn handle_use_entity(&mut self, hooks: &dyn ServerHooks, payload: &[u8]) {
        let mut r = wire::Reader::new(payload);
        let Some(target_id) = r.read_varint() else {
            return;
        };
        let action = r.read_varint();
        if !profile::uses_separate_attack_packet(self.protocol) && action == Some(1) {
            if let Some(name) = self.username.clone() {
                if hooks.attack_java_entity(&name, target_id) {
                    self.sync_virtual_gameplay(hooks);
                }
            }
        }
    }

    fn route_chat(&mut self, hooks: &dyn ServerHooks, message: &str) {
        let message = message.trim();
        if message.is_empty() {
            return;
        }
        let name = self.username.clone().unwrap_or_default();
        let outcome: ChatOutcome = hooks.handle_chat(self.session_id, &name, message);
        if let Some((x, y, z, yaw, pitch)) = outcome.teleport {
            self.teleport(hooks, x, y, z, yaw, pitch);
        }
        if let Some(gamemode) = outcome.gamemode {
            self.set_gamemode(gamemode);
        }
        for line in outcome.lines {
            if !line.is_empty() {
                self.send_chat(&line);
            }
        }
    }

    fn handle_block_dig(&mut self, hooks: &dyn ServerHooks, payload: &[u8], legacy: bool) {
        let mut r = wire::Reader::new(payload);
        let (Some(status), Some((x, y, z))) = (r.read_varint(), r.read_position()) else {
            tracing::info!(
                "java dig: payload no parseable (len={}, legacy={})",
                payload.len(),
                legacy
            );
            return;
        };
        let name_opt = self.username.clone();
        let has_core = name_opt
            .as_deref()
            .and_then(|n| hooks.virtual_vitals(n))
            .is_some();

        if status == 3 || status == 4 {
            if let (true, Some(name)) = (has_core, name_opt.as_deref()) {
                if hooks.drop_virtual_held_item(
                    name,
                    status == 3,
                    self.x,
                    self.y,
                    self.z,
                    self.yaw as f32,
                    self.pitch as f32,
                ) {
                    self.sync_virtual_gameplay(hooks);
                }
            } else {
                self.drop_held_item(hooks, status == 3);
            }
            return;
        }
        let creative_instant = status == 0 && self.gamemode == 1;
        if status != 2 && !creative_instant {
            tracing::info!(
                "java dig: status={} (ignored) block=({},{},{}) gamemode={}",
                status, x, y, z, self.gamemode
            );
            return;
        }
        let canonical_y = if legacy { y - 64 } else { y };
        if has_core {
            let Some(name) = name_opt.as_deref() else {
                return;
            };
            if hooks.break_block_survival(name, x, canonical_y, z) {
                self.send_block_change(hooks, x, canonical_y, z, "air", None);
                self.record_local_break(x, canonical_y, z);
                self.sync_virtual_gameplay(hooks);
            } else {
                self.send_block_change(hooks, x, canonical_y, z, "", None);
            }
            return;
        }
        if self.gamemode == 2
            || self.gamemode == 3
            || (self.gamemode == 0 && !hooks.is_breakable_block(x, canonical_y, z))
        {
            self.send_block_change(hooks, x, canonical_y, z, "", None);
            return;
        }
        let prev_id = hooks.block_network_id(x, canonical_y, z);
        let broke = hooks.break_block(x, canonical_y, z);
        if broke {
            self.send_block_change(hooks, x, canonical_y, z, "air", None);
            self.record_local_break(x, canonical_y, z);
            if self.gamemode == 0 {
                if let Some(block) = prev_id {
                    let held_slot = 36 + self.held_slot.clamp(0, 8);
                    let held_item_id = self.creative_slots.get(&held_slot).copied();
                    hooks.drop_block_loot_with_item(
                        x,
                        canonical_y,
                        z,
                        block,
                        self.protocol,
                        held_item_id,
                    );
                }
            }
        } else {
            self.send_block_change(hooks, x, canonical_y, z, "", None);
        }
    }

    /// `Player::dropItem()` fallback for mock-hook tests without `VirtualPlayerState`.
    fn drop_held_item(&mut self, hooks: &dyn ServerHooks, drop_all: bool) {
        let slot = 36 + self.held_slot.clamp(0, 8);
        let Some(item_id) = self.creative_slots.get(&slot).copied() else {
            return;
        };
        let count = if drop_all {
            self.creative_counts.get(&slot).copied().unwrap_or(1)
        } else {
            1
        };
        hooks.drop_item(
            self.protocol,
            item_id,
            count.max(1),
            self.x,
            self.y,
            self.z,
            self.yaw as f32,
            self.pitch as f32,
        );
    }

    fn handle_block_place(&mut self, hooks: &dyn ServerHooks, payload: &[u8], legacy: bool) {
        let mut r = wire::Reader::new(payload);
        let (position, face, legacy_block_id) = if !legacy {
            let (Some(_hand), Some(pos), Some(face)) =
                (r.read_varint(), r.read_position(), r.read_varint())
            else {
                return;
            };
            (pos, face, self.held_block_network_id(hooks))
        } else {
            let Some(pos) = r.read_position() else { return };
            let Some(&face_byte) = payload.get(r.pos) else {
                return;
            };
            r.pos += 1;
            let Some(item_id) = r.read_u16() else { return };
            let item_id = item_id as i16 as i32;
            let block_id = (item_id > 0).then_some(item_id as u32);
            (pos, face_byte as i32, block_id)
        };
        let (cx, cy, cz) = if legacy {
            (position.0, position.1 - 64, position.2)
        } else {
            position
        };
        let name_opt = self.username.clone();
        let has_core = name_opt
            .as_deref()
            .and_then(|n| hooks.virtual_vitals(n))
            .is_some();

        if has_core {
            if let Some(name) = name_opt.as_deref() {
                if hooks.interact_or_open_block(name, cx, cy, cz) {
                    self.sync_virtual_gameplay(hooks);
                    return;
                }
            }
        } else if hooks.interact_block(cx, cy, cz) {
            return;
        }

        let offsets = [
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
            (-1, 0, 0),
            (1, 0, 0),
        ];
        let Some(offset) = offsets.get(face as usize) else {
            return;
        };
        let (tx, mut ty, tz) = (
            position.0 + offset.0,
            position.1 + offset.1,
            position.2 + offset.2,
        );
        if legacy {
            ty -= 64;
        }

        if has_core {
            if let Some(name) = name_opt.as_deref() {
                if hooks.place_block_survival(name, tx, ty, tz, face, self.yaw as f32) {
                    self.sync_virtual_gameplay(hooks);
                } else {
                    self.send_block_change(hooks, tx, ty, tz, "", None);
                }
            }
            return;
        }

        let Some(block_id) = legacy_block_id else {
            return;
        };
        if self.gamemode != 1 {
            self.send_chat(
                "Colocar bloques desde Java solo está disponible en modo creativo por ahora (sin inventario). Usa /gamemode creative.",
            );
            return;
        }
        if !hooks.place_block_oriented(tx, ty, tz, block_id, face, self.yaw as f32) {
            self.send_block_change(hooks, tx, ty, tz, "", None);
        }
    }

    /// Records a creative inventory slot (`SetCreativeModeSlot`):
    /// `slot i16`, then a `Slot` (`count` varint, and only when non-zero the
    /// item id varint; the component lists are not read).
    fn handle_creative_slot(&mut self, hooks: &dyn ServerHooks, payload: &[u8]) {
        let mut r = wire::Reader::new(payload);
        let Some(slot) = r.read_u16() else { return };
        let slot = slot as i16;
        let Some(count) = r.read_varint() else { return };
        let item = if count > 0 {
            r.read_varint().unwrap_or(0)
        } else {
            0
        };
        if item == 0 || count <= 0 {
            self.creative_slots.remove(&slot);
            self.creative_counts.remove(&slot);
            if let Some(name) = self.username.clone() {
                hooks.set_creative_slot_item(&name, slot, None);
            }
        } else {
            self.creative_slots.insert(slot, item);
            self.creative_counts.insert(slot, count);
            if let Some(name) = self.username.clone() {
                if let Some(item_name) = hooks.java_item_name(self.protocol, item) {
                    hooks.set_creative_slot_item(
                        &name,
                        slot,
                        Some(crate::hooks::VirtualItem {
                            name: item_name,
                            count,
                            meta: 0,
                        }),
                    );
                }
            }
        }
    }

    /// Bedrock network id of the block the player is holding.
    ///
    /// Java inventory slots 36..=44 are the hotbar, so the selected
    /// `held_item_slot` index picks the creative item that was set there; the
    /// hook translates that item id into a Bedrock block. `None` (empty hand,
    /// or an item without a block) means the click places nothing.
    fn held_block_network_id(&self, hooks: &dyn ServerHooks) -> Option<u32> {
        let index = self.held_slot.clamp(0, 8) as i16;
        let item = self
            .creative_slots
            .get(&(36 + index))
            .or_else(|| self.creative_slots.get(&(36 + self.held_slot)))
            .copied();
        item.and_then(|item_id| hooks.block_network_id_for_item(self.protocol, item_id))
    }

    // ------------------------------------------------------------------
    // Position / teleport / gamemode / time
    // ------------------------------------------------------------------

    fn maybe_update_position(&mut self, hooks: &dyn ServerHooks) {
        let yaw = wire::bedrock_yaw_to_java(self.yaw);
        let pitch = wire::bedrock_pitch_to_java(self.pitch);
        let current = [self.x, self.y, self.z, yaw, pitch];
        let Some(last) = self.last_sent_pos else {
            self.update_player_position(hooks);
            self.last_sent_pos = Some(current);
            self.last_pos_update_tick = self.tick_count;
            return;
        };
        if last == current {
            if self.tick_count.saturating_sub(self.last_pos_update_tick) >= 100
                && !self.has_teleport_pending(hooks)
            {
                self.update_player_position(hooks);
                self.last_pos_update_tick = self.tick_count;
            }
            return;
        }
        // Forward every tick the position changed (20 Hz), not every
        // 2 ticks: Bedrock viewers render a virtual player from the
        // registry via `MoveActorAbsolutePacket` and interpolate
        // between updates, so a 10 Hz registry cadence shows up as
        // visible stepping / 100 ms jumps. The registry write plus
        // `poll_virtual_players` is microseconds (one player), so the
        // extra 10 writes/sec cost nothing measurable.
        let chunk_changed = (last[0] / 16.0).floor() != (current[0] / 16.0).floor()
            || (last[2] / 16.0).floor() != (current[2] / 16.0).floor();
        if chunk_changed || self.tick_count.saturating_sub(self.last_pos_update_tick) >= 1 {
            if self.has_teleport_pending(hooks) {
                return;
            }
            self.update_player_position(hooks);
            self.last_sent_pos = Some(current);
            self.last_pos_update_tick = self.tick_count;
        }
    }

    pub fn update_player_position(&mut self, hooks: &dyn ServerHooks) {
        let Some(name) = self.username.clone() else {
            return;
        };
        hooks.update_virtual_position(
            &name,
            self.x,
            self.y,
            self.z,
            wire::java_yaw_to_bedrock(self.yaw),
            wire::bedrock_pitch_to_java(self.pitch),
        );
    }

    fn angle_diff(a: f64, b: f64) -> f64 {
        ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
    }

    fn pos_differs(x: f64, y: f64, z: f64, yaw: f64, pitch: f64, last: [f64; 5]) -> bool {
        (x - last[0]).abs() > 0.001
            || (y - last[1]).abs() > 0.001
            || (z - last[2]).abs() > 0.001
            || Self::angle_diff(yaw, last[3]) > 0.01
            || Self::angle_diff(pitch, last[4]) > 0.01
    }

    fn has_teleport_pending(&self, hooks: &dyn ServerHooks) -> bool {
        let (Some(name), Some(last)) = (&self.username, self.last_sent_pos) else {
            return false;
        };
        let Some(entry) = hooks.get_snapshot(name) else {
            return false;
        };
        if !entry.is_virtual {
            return false;
        }
        let yaw = wire::bedrock_yaw_to_java(entry.yaw);
        let pitch = wire::bedrock_pitch_to_java(entry.pitch);
        Self::pos_differs(entry.x, entry.y, entry.z, yaw, pitch, last)
    }

    fn sync_teleport(&mut self, hooks: &dyn ServerHooks) {
        if !self.is_playing() {
            return;
        }
        let (Some(name), Some(last)) = (self.username.clone(), self.last_sent_pos) else {
            return;
        };
        let Some(entry) = hooks.get_snapshot(&name) else {
            return;
        };
        if !entry.is_virtual {
            return;
        }
        let yaw = wire::bedrock_yaw_to_java(entry.yaw);
        let pitch = wire::bedrock_pitch_to_java(entry.pitch);
        if Self::pos_differs(entry.x, entry.y, entry.z, yaw, pitch, last) {
            self.teleport(hooks, entry.x, entry.y, entry.z, Some(yaw), Some(pitch));
        }
    }

    fn sync_gamemode(&mut self, hooks: &dyn ServerHooks) {
        if !self.is_playing() {
            return;
        }
        let Some(name) = self.username.clone() else {
            return;
        };
        let Some(entry) = hooks.get_snapshot(&name) else {
            return;
        };
        let mode = entry.gamemode.clamp(0, 3);
        if mode != self.gamemode {
            self.set_gamemode(mode);
        }
    }

    pub fn deliver_plugin_messages(&mut self, hooks: &dyn ServerHooks) {
        let Some(name) = self.username.clone() else {
            return;
        };
        for line in hooks.take_plugin_messages(&name) {
            if !line.is_empty() {
                self.send_chat(&line);
            }
        }
    }

    /// apiBossBar Java side: drain and append queued `boss_bar` frames.
    /// Frames arrive already framed for this session's protocol
    /// (`take_bossbar_frames`), so they are appended verbatim (no
    /// re-framing through `send`).
    pub fn deliver_bossbar_frames(&mut self, hooks: &dyn ServerHooks) {
        if self.closed || !self.playing {
            return;
        }
        let Some(name) = self.username.clone() else {
            return;
        };
        for queued in hooks.take_bossbar_frames(&name, self.protocol) {
            self.out_buf.extend_from_slice(&queued.frame);
        }
    }

    /// Scoreboard Java side: drain and append queued scoreboard
    /// frames (`take_scoreboard_frames`), already framed for this
    /// session's protocol, so they are appended verbatim.
    pub fn deliver_scoreboard_frames(&mut self, hooks: &dyn ServerHooks) {
        if self.closed || !self.playing {
            return;
        }
        let Some(name) = self.username.clone() else {
            return;
        };
        for queued in hooks.take_scoreboard_frames(&name, self.protocol) {
            self.out_buf.extend_from_slice(&queued.frame);
        }
    }

    pub fn teleport(
        &mut self,
        hooks: &dyn ServerHooks,
        x: f64,
        y: f64,
        z: f64,
        yaw: Option<f64>,
        pitch: Option<f64>,
    ) {
        self.x = x;
        self.y = y;
        self.z = z;
        if let Some(yaw) = yaw {
            self.yaw = wire::bedrock_yaw_to_java(yaw);
        }
        if let Some(pitch) = pitch {
            self.pitch = wire::bedrock_pitch_to_java(pitch);
        }
        self.last_chunk = None;
        self.send_position(true);
        self.pending_teleport = Some((self.teleport_id, Instant::now()));
        self.request_chunks(hooks);
        self.last_sent_pos = Some([self.x, self.y, self.z, self.yaw, self.pitch]);
        self.last_pos_update_tick = self.tick_count;
        self.update_player_position(hooks);
    }

    fn send_position(&mut self, _force: bool) {
        if self.is_modern() {
            self.teleport_id += 1;
            let mut payload = wire::varint(self.teleport_id);
            for v in [self.x, self.y, self.z, 0.0, 0.0, 0.0] {
                payload.extend_from_slice(&wire::double(v));
            }
            payload.extend_from_slice(&wire::float(self.yaw as f32));
            payload.extend_from_slice(&wire::float(self.pitch as f32));
            payload.extend_from_slice(&0u32.to_be_bytes());
            let id = self.pid("position");
            self.send(id, &payload);
            return;
        }
        self.teleport_id += 1;
        let teleport_id = self.teleport_id;
        let mut payload = wire::double(self.x);
        payload.extend_from_slice(&wire::double(self.y + 64.0));
        payload.extend_from_slice(&wire::double(self.z));
        payload.extend_from_slice(&wire::float(self.yaw as f32));
        payload.extend_from_slice(&wire::float(self.pitch as f32));
        payload.push(0);
        payload.extend_from_slice(&wire::varint(teleport_id));
        self.send(wire::S2C_POSITION, &payload);
    }

    /// `set_time`: world age + time of day + whether the day cycle runs.
    ///
    /// The world age must keep growing: the client draws the clouds from it
    /// (`CloudRenderer`), so a fixed `0` made the cloud layer snap back to its
    /// origin on every broadcast — it drifted one way and teleported the other.
    pub fn send_time(&mut self, world_age: i64, time: i64, tick_day_time: bool) {
        if !self.is_playing() {
            return;
        }
        if self.is_modern() {
            let payload = if self.protocol >= 775 {
                let mut p = wire::long(world_age);
                p.extend_from_slice(&wire::varint(1));
                p.extend_from_slice(&wire::varint(0));
                p.extend_from_slice(&wire::var_long(time));
                p.extend_from_slice(&wire::float(0.0));
                p.extend_from_slice(&wire::float(if tick_day_time { 1.0 } else { 0.0 }));
                p
            } else {
                let mut p = wire::long(world_age);
                p.extend_from_slice(&wire::long(time));
                p.extend_from_slice(&wire::boolean(tick_day_time));
                p
            };
            let id = self.pid("update_time");
            self.send(id, &payload);
        } else {
            let mut p = wire::long(world_age);
            p.extend_from_slice(&wire::long(time));
            self.send(wire::S2C_UPDATE_TIME, &p);
        }
    }

    pub fn set_gamemode(&mut self, gamemode: i32) {
        let gamemode = gamemode.clamp(0, 3);
        if gamemode == self.gamemode {
            return;
        }
        self.gamemode = gamemode;
        // The Java player's name already carries its `.` prefix
        // (`crate::display::java_player_name`), so both the TAB entry this
        // client holds for itself and the `player_info` entry must use that
        // same name: the wire UUID derives from it (`offline_uuid(name)`), and
        // a mismatched UUID is silently ignored by the client.
        let display = self
            .username
            .as_deref()
            .map(|name| crate::display::java_player_name(name));
        if let Some(display) = &display {
            if let Some(entry) = self.tab_listed.get_mut(&lower(display)) {
                entry.gamemode = gamemode;
            }
        }
        if !self.is_playing() {
            return;
        }
        if self.is_modern() {
            let id = self.pid("player_info_update");
            self.send(
                id,
                &self.modern_player_info_gamemode(gamemode, display.as_deref()),
            );
            // `game_state_change` carries the gamemode as the packet's
            // **float** parameter (survival 0.0, creative 1.0, ...). Sending
            // it as a byte + 0.0 made the client drop back to survival, so
            // `/gamemode creative` never showed up on the Java client.
            let gsc = self.pid("game_state_change");
            let mut payload = vec![wire::GAME_EVENT_CHANGE_GAMEMODE];
            payload.extend_from_slice(&wire::float(gamemode as f32));
            self.send(gsc, &payload);
            let abilities = self.pid("abilities");
            self.send(abilities, &abilities_payload(gamemode));
        } else {
            self.send(
                wire::S2C_PLAYER_INFO,
                &self.legacy_player_info_gamemode(gamemode, display.as_deref()),
            );
            self.send(wire::S2C_ABILITIES, &abilities_payload(gamemode));
        }
    }

    // ------------------------------------------------------------------
    // TAB (player_info)
    // Entries carry the Java-view *display* name (`crate::display`):
    // Bedrock -> "." + raw (Floodgate `BedrockPrefix`), Java verbatim.
    // The wire UUID (`offline_uuid(display)`), the `spawn_entity` UUID and
    // the `entity_metadata` nametag all derive from this same display name.
    // ------------------------------------------------------------------

    fn modern_player_info_add_batch(entries: &[TabEntry]) -> Vec<u8> {
        let flags = wire::PLAYER_INFO_ADD_PLAYER
            | wire::PLAYER_INFO_UPDATE_GAME_MODE
            | wire::PLAYER_INFO_UPDATE_LISTED
            | wire::PLAYER_INFO_UPDATE_LATENCY;
        let mut payload = vec![flags];
        payload.extend_from_slice(&wire::varint(entries.len() as i32));
        for entry in entries {
            payload.extend_from_slice(&wire::offline_uuid(&entry.name));
            payload.extend_from_slice(&wire::string(&entry.name));
            payload.extend_from_slice(&wire::varint(0));
            payload.extend_from_slice(&wire::varint(entry.gamemode.clamp(0, 3)));
            payload.extend_from_slice(&wire::varint(1));
            payload.extend_from_slice(&wire::varint(entry.ping.max(0)));
        }
        payload
    }

    fn legacy_player_info_add_batch(entries: &[TabEntry]) -> Vec<u8> {
        let mut payload = wire::varint(0);
        payload.extend_from_slice(&wire::varint(entries.len() as i32));
        for entry in entries {
            payload.extend_from_slice(&wire::offline_uuid(&entry.name));
            payload.extend_from_slice(&wire::string(&entry.name));
            payload.extend_from_slice(&wire::varint(0));
            payload.extend_from_slice(&wire::varint(entry.gamemode.clamp(0, 3)));
            payload.extend_from_slice(&wire::varint(entry.ping.max(0)));
            payload.extend_from_slice(&wire::boolean(true));
            payload.extend_from_slice(&wire::string(&entry.name));
        }
        payload
    }

    fn modern_player_info_gamemode_batch(entries: &[TabEntry]) -> Vec<u8> {
        let mut payload = vec![wire::PLAYER_INFO_UPDATE_GAME_MODE];
        payload.extend_from_slice(&wire::varint(entries.len() as i32));
        for entry in entries {
            payload.extend_from_slice(&wire::offline_uuid(&entry.name));
            payload.extend_from_slice(&wire::varint(entry.gamemode.clamp(0, 3)));
        }
        payload
    }

    fn legacy_player_info_gamemode_batch(entries: &[TabEntry]) -> Vec<u8> {
        let mut payload = wire::varint(3);
        payload.extend_from_slice(&wire::varint(entries.len() as i32));
        for entry in entries {
            payload.extend_from_slice(&wire::offline_uuid(&entry.name));
            payload.extend_from_slice(&wire::varint(entry.gamemode.clamp(0, 3)));
        }
        payload
    }

    fn modern_player_info_gamemode(&self, gamemode: i32, name: Option<&str>) -> Vec<u8> {
        let name = name.unwrap_or_else(|| self.username.as_deref().unwrap_or(""));
        let mut payload = vec![wire::PLAYER_INFO_UPDATE_GAME_MODE];
        payload.extend_from_slice(&wire::varint(1));
        payload.extend_from_slice(&wire::offline_uuid(name));
        payload.extend_from_slice(&wire::varint(gamemode));
        payload
    }

    fn legacy_player_info_gamemode(&self, gamemode: i32, name: Option<&str>) -> Vec<u8> {
        let name = name.unwrap_or_else(|| self.username.as_deref().unwrap_or(""));
        let mut payload = wire::varint(3);
        payload.extend_from_slice(&wire::varint(1));
        payload.extend_from_slice(&wire::offline_uuid(name));
        payload.extend_from_slice(&wire::varint(gamemode));
        payload
    }

    /// Diff `targets` against `tab_listed` (modern_test: add uses
    /// `player_info_update` 0x01+0x04+0x08+0x10, gamemode change uses the
    /// 0x04-only form; removals use `player_remove` / legacy action 4).
    ///
    /// Normalizes once and delegates to [`Self::sync_tab_normalized`]; the tick
    /// path passes a list already normalized once per tick.
    pub fn sync_tab(&mut self, targets: &[TabTarget]) {
        let normalized: Vec<(String, TabEntry)> = targets
            .iter()
            .map(|target| {
                (
                    lower(&target.name),
                    TabEntry {
                        name: target.name.clone(),
                        gamemode: target.gamemode.clamp(0, 3),
                        ping: target.ping.max(0),
                    },
                )
            })
            .collect();
        self.sync_tab_normalized(&normalized);
    }

    /// [`Self::sync_tab`] over a target list normalized once per tick.
    ///
    /// Every session used to rebuild the `HashMap` and clone every
    /// `TabEntry`/lowercased name, so P players cost P² allocations per tick.
    pub fn sync_tab_normalized(&mut self, normalized: &[(String, TabEntry)]) {
        if !self.is_playing() {
            return;
        }
        let wanted: HashSet<&str> = normalized.iter().map(|(key, _)| key.as_str()).collect();
        let mut removed: Vec<TabEntry> = Vec::new();
        self.tab_listed.retain(|key, entry| {
            if wanted.contains(key.as_str()) {
                true
            } else {
                removed.push(entry.clone());
                false
            }
        });
        if !removed.is_empty() {
            if self.is_modern() {
                let mut payload = wire::varint(removed.len() as i32);
                for entry in &removed {
                    payload.extend_from_slice(&wire::offline_uuid(&entry.name));
                }
                let id = self.pid("player_remove");
                self.send(id, &payload);
            } else {
                let mut payload = wire::varint(4);
                payload.extend_from_slice(&wire::varint(removed.len() as i32));
                for entry in &removed {
                    payload.extend_from_slice(&wire::offline_uuid(&entry.name));
                }
                self.send(wire::S2C_PLAYER_INFO, &payload);
            }
        }
        let mut added: Vec<TabEntry> = Vec::new();
        let mut added_keys: Vec<String> = Vec::new();
        let mut gamemode_changed: Vec<TabEntry> = Vec::new();
        for (key, target) in normalized {
            match self.tab_listed.get_mut(key) {
                None => {
                    added.push(target.clone());
                    added_keys.push(key.clone());
                }
                Some(current) => {
                    if current.gamemode != target.gamemode {
                        gamemode_changed.push(target.clone());
                    }
                    current.gamemode = target.gamemode;
                    current.ping = target.ping;
                }
            }
        }
        if !added.is_empty() {
            if self.is_modern() {
                let id = self.pid("player_info_update");
                self.send(id, &Self::modern_player_info_add_batch(&added));
            } else {
                self.send(
                    wire::S2C_PLAYER_INFO,
                    &Self::legacy_player_info_add_batch(&added),
                );
            }
            for (key, entry) in added_keys.into_iter().zip(added.iter()) {
                self.tab_listed.insert(key, entry.clone());
            }
        }
        if !gamemode_changed.is_empty() {
            if self.is_modern() {
                let id = self.pid("player_info_update");
                self.send(
                    id,
                    &Self::modern_player_info_gamemode_batch(&gamemode_changed),
                );
            } else {
                self.send(
                    wire::S2C_PLAYER_INFO,
                    &Self::legacy_player_info_gamemode_batch(&gamemode_changed),
                );
            }
        }
    }

    // ------------------------------------------------------------------
    // Chunks
    // ------------------------------------------------------------------

    fn reset_chunk_streaming(&mut self) {
        self.sent_chunks.clear();
        self.pending_chunks.clear();
        self.cold_stall_ticks = 0;
        self.last_chunk = None;
        self.view_announced = false;
        self.spawn_chunks_at = Instant::now();
        self.spawn_chunks_logged = false;
    }

    fn request_chunks(&mut self, hooks: &dyn ServerHooks) {
        let cx = (self.x / 16.0).floor() as i32;
        let cz = (self.z / 16.0).floor() as i32;
        if self.last_chunk == Some((cx, cz)) {
            return;
        }
        self.last_chunk = Some((cx, cz));
        let radius = if self.is_modern() {
            hooks.view_distance().clamp(2, 32)
        } else {
            hooks.view_distance()
        };
        self.pending_chunks.clear();
        let mut wanted: HashSet<(i32, i32)> = HashSet::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                wanted.insert((cx + dx, cz + dz));
                if !self.sent_chunks.contains(&(cx + dx, cz + dz)) {
                    self.pending_chunks.push_back((cx + dx, cz + dz));
                }
            }
        }
        let mut decorated: Vec<(i32, i32, i32)> = self
            .pending_chunks
            .iter()
            .map(|(px, pz)| ((px - cx) * (px - cx) + (pz - cz) * (pz - cz), *px, *pz))
            .collect();
        decorated.sort_unstable();
        self.pending_chunks = decorated.into_iter().map(|(_, px, pz)| (px, pz)).collect();
        let outside: Vec<(i32, i32)> = self
            .sent_chunks
            .iter()
            .copied()
            .filter(|(sx, sz)| {
                !wanted.contains(&(*sx, *sz))
                    && ((*sx - cx).abs() > radius + 1 || (*sz - cz).abs() > radius + 1)
            })
            .collect();
        for (sx, sz) in outside {
            self.sent_chunks.remove(&(sx, sz));
            self.send_unload_chunk(sx, sz);
        }
        if self.is_modern() {
            let id = self.pid("update_view_position");
            let mut payload = wire::varint(cx);
            payload.extend_from_slice(&wire::varint(cz));
            self.send(id, &payload);
            if !self.view_announced {
                let id = self.pid("update_view_distance");
                self.send(id, &wire::varint(radius));
                self.view_announced = true;
            }
        }
    }

    fn send_unload_chunk(&mut self, cx: i32, cz: i32) {
        if self.is_modern() {
            let id = self.pid("unload_chunk");
            let mut payload = (cz as u32).to_be_bytes().to_vec();
            payload.extend_from_slice(&(cx as u32).to_be_bytes());
            self.send(id, &payload);
        } else {
            let mut payload = (cx as u32).to_be_bytes().to_vec();
            payload.extend_from_slice(&(cz as u32).to_be_bytes());
            self.send(wire::S2C_UNLOAD_CHUNK, &payload);
        }
    }

    /// Send pending columns until the per-tick budget (`CHUNK_BUDGET` or the
    /// shared `deadline` from `JavaServer::tick`), backpressure, or the
    /// client ceiling (`chunk_batch_received`) is hit. A modern batch is
    /// opened lazily so a `chunk_batch_start` never lacks its
    /// `chunk_batch_finished`.
    ///
    /// The tick path only ever consumes cache-warmed payloads
    /// ([`ServerHooks::try_modern_chunk`] / `try_legacy_chunk`): a cold
    /// column costs the generator (~18-150 ms), which must never run inside
    /// this loop. A cold column is therefore rotated to the back of the queue
    /// and the warm columns behind it keep streaming: behind the front of the
    /// queue are exactly the columns already warm from the previous center,
    /// and during fast flight the nearest column is the one still being
    /// generated. The old code requeued it at the *front* and `break`ed, so a
    /// single cold column stalled the whole batch until the prefetch caught up
    /// — the terrain appeared under the player.
    ///
    /// Only after [`COLD_WAIT_TICKS`] consecutive ticks without streaming a
    /// single column (~5 s, e.g. a dead prefetch task) does the tick fall back
    /// to one generating build, so the player can never stall forever on an
    /// unwarmable column.
    pub fn stream_chunks(&mut self, hooks: &dyn ServerHooks, deadline: Option<Instant>) {
        if self.last_chunk.is_none() {
            self.request_chunks(hooks);
        }
        if self.pending_chunks.is_empty() {
            return;
        }
        let ceiling = self
            .chunks_per_tick
            .map(|rate| (rate.floor() as usize).max(1))
            .unwrap_or(CHUNKS_PER_BATCH);
        let per_tick = ceiling.min(CHUNKS_PER_BATCH);
        let deadline = deadline.unwrap_or_else(|| Instant::now() + CHUNK_BUDGET);
        let mut sent = 0usize;
        let mut batch_open = false;
        // Bounds how many queued columns one tick may inspect when they are all
        // cold, so the loop cannot spin.
        let queue_len = self.pending_chunks.len();
        let mut cold_skipped = 0usize;
        let mut hit_cold = false;
        while let Some((cx, cz)) = self.pending_chunks.pop_front() {
            if self.pending_bytes() > CHUNK_BACKPRESSURE {
                self.pending_chunks.push_front((cx, cz));
                break;
            }
            if sent >= per_tick || Instant::now() > deadline {
                self.pending_chunks.push_front((cx, cz));
                break;
            }
            if self.sent_chunks.contains(&(cx, cz)) {
                continue;
            }
            let built = match self.build_chunk_cached_only(hooks, cx, cz) {
                Some(built) => built,
                None => {
                    hit_cold = true;
                    if self.cold_stall_ticks >= COLD_WAIT_TICKS {
                        // Liveness fallback: no column warmed for ~5 s
                        // (e.g. a dead prefetch task). Pay one generating
                        // build instead of leaving the view empty forever;
                        // it rotates to the back on failure.
                        self.cold_stall_ticks = 0;
                        match self.build_chunk(hooks, cx, cz) {
                            Some(built) => built,
                            None => {
                                self.pending_chunks.push_back((cx, cz));
                                break;
                            }
                        }
                    } else {
                        // Not warm yet: let the columns behind it stream and
                        // retry this one on a later tick (never at the head).
                        self.pending_chunks.push_back((cx, cz));
                        cold_skipped += 1;
                        if cold_skipped >= queue_len {
                            break;
                        }
                        continue;
                    }
                }
            };
            if self.is_modern() {
                if !batch_open {
                    let id = self.pid("chunk_batch_start");
                    self.send(id, &[]);
                    batch_open = true;
                }
                self.send_modern_chunk(cx, cz, &built);
            } else {
                self.send_legacy_chunk(cx, cz, &built);
            }
            self.sent_chunks.insert((cx, cz));
            sent += 1;
        }
        if batch_open && self.is_modern() {
            let id = self.pid("chunk_batch_finished");
            self.send(id, &wire::varint(sent as i32));
        }
        if !self.spawn_chunks_logged && self.pending_chunks.is_empty() {
            self.spawn_chunks_logged = true;
        }
        // A tick that sent nothing because everything left is still generating
        // is a stall tick; sending anything proves the prefetch is alive and
        // resets the fallback timer.
        if sent == 0 && hit_cold {
            self.cold_stall_ticks = self.cold_stall_ticks.saturating_add(1);
        } else {
            self.cold_stall_ticks = 0;
        }
    }

    /// Cache-only variant of [`Self::build_chunk`] for the tick path:
    /// never runs the generator, so a cold column costs a cache lookup
    /// instead of ~18 ms. See [`ServerHooks::try_modern_chunk`].
    fn build_chunk_cached_only(
        &self,
        hooks: &dyn ServerHooks,
        cx: i32,
        cz: i32,
    ) -> Option<BuiltChunk> {
        if self.is_modern() {
            let data = hooks.try_modern_chunk_shared(self.protocol, cx, cz)?;
            Some(BuiltChunk::Modern(data))
        } else {
            let chunk = hooks.try_legacy_chunk_shared(cx, cz)?;
            Some(BuiltChunk::Legacy(chunk))
        }
    }

    /// Unified chunk build result (legacy bitmap/data or modern column).
    /// Generating: only used as the stream_chunks liveness fallback.
    fn build_chunk(&self, hooks: &dyn ServerHooks, cx: i32, cz: i32) -> Option<BuiltChunk> {
        if self.is_modern() {
            let data = hooks.modern_chunk(self.protocol, cx, cz)?;
            Some(BuiltChunk::Modern(Arc::new(data)))
        } else {
            let chunk = hooks.legacy_chunk(cx, cz)?;
            Some(BuiltChunk::Legacy(Arc::new(chunk)))
        }
    }

    // ------------------------------------------------------------------
    // Entities (mirror of sync_virtuals_locked, Java observer side)
    // ------------------------------------------------------------------

    pub fn sync_entities(&mut self, hooks: &dyn ServerHooks, targets: &[EntityTarget]) {
        let wanted: HashMap<String, &EntityTarget> =
            targets.iter().map(|t| (lower(&t.name), t)).collect();
        let stale: Vec<String> = self
            .seen_entities
            .keys()
            .filter(|key| !wanted.contains_key(*key))
            .cloned()
            .collect();
        for key in stale {
            self.despawn_entity(hooks, &key);
        }
        for target in targets {
            let key = lower(&target.name);
            if self.is_modern() {
                self.sync_modern_entity(hooks, &key, target);
            } else {
                self.sync_legacy_entity(hooks, &key, target);
            }
        }
    }

    fn announce_in_tab(&mut self, target: &EntityTarget) {
        let key = lower(&target.name);
        if self.tab_listed.contains_key(&key) {
            return;
        }
        let entry = TabEntry {
            name: target.name.clone(),
            gamemode: target.gamemode,
            ping: target.ping,
        };
        if self.is_modern() {
            let id = self.pid("player_info_update");
            self.send(
                id,
                &Self::modern_player_info_add_batch(std::slice::from_ref(&entry)),
            );
        } else {
            self.send(
                wire::S2C_PLAYER_INFO,
                &Self::legacy_player_info_add_batch(std::slice::from_ref(&entry)),
            );
        }
        self.tab_listed.insert(key, entry);
    }

    fn sync_modern_entity(&mut self, hooks: &dyn ServerHooks, key: &str, target: &EntityTarget) {
        let entity = self.entity_id_for(hooks, &target.name);
        if !self.seen_entities.contains_key(key) {
            self.announce_in_tab(target);
            let id = self.pid("spawn_entity");
            self.send(id, &self.modern_spawn_payload(entity, target));
            let id = self.pid("entity_metadata");
            self.send(id, &modern_nametag_payload(entity, &target.name));
            if target.is_sneaking {
                let id = self.pid("entity_metadata");
                self.send(id, &modern_flags_payload(entity, true));
            }
            self.seen_entities.insert(
                key.to_string(),
                SeenEntity {
                    name: target.name.clone(),
                    entity,
                    x: target.x,
                    y: target.y,
                    z: target.z,
                    yaw: target.yaw,
                    pitch: target.pitch,
                    head_yaw: target.head_yaw,
                    is_sneaking: target.is_sneaking,
                    gamemode: target.gamemode,
                },
            );
            return;
        }
        let prev = self.seen_entities[key].clone();
        let (sx, sy, sz) = self.send_entity_motion(
            false,
            entity,
            (prev.x, prev.y, prev.z, prev.yaw, prev.pitch),
            (target.x, target.y, target.z, target.yaw, target.pitch),
            false,
            false,
        );
        if Self::angle_diff(target.yaw, prev.yaw) > 0.01
            || Self::angle_diff(target.head_yaw, prev.head_yaw) > 0.01
        {
            let id = self.pid("entity_head_rotation");
            let mut payload = wire::varint(entity);
            payload.push(wire::angle(target.head_yaw) as u8);
            self.send(id, &payload);
        }
        if target.is_sneaking != prev.is_sneaking {
            let id = self.pid("entity_metadata");
            self.send(id, &modern_flags_payload(entity, target.is_sneaking));
        }
        self.seen_entities.insert(
            key.to_string(),
            SeenEntity {
                name: target.name.clone(),
                entity,
                x: sx,
                y: sy,
                z: sz,
                yaw: target.yaw,
                pitch: target.pitch,
                head_yaw: target.head_yaw,
                is_sneaking: target.is_sneaking,
                gamemode: target.gamemode,
            },
        );
    }

    fn sync_legacy_entity(&mut self, hooks: &dyn ServerHooks, key: &str, target: &EntityTarget) {
        let entity = self.entity_id_for(hooks, &target.name);
        if !self.seen_entities.contains_key(key) {
            self.announce_in_tab(target);
            self.send(
                wire::S2C_NAMED_ENTITY_SPAWN,
                &legacy_spawn_payload(entity, target),
            );
            self.send(
                wire::S2C_ENTITY_METADATA,
                &legacy_nametag_payload(entity, &target.name),
            );
            if target.is_sneaking {
                self.send(
                    wire::S2C_ENTITY_METADATA,
                    &legacy_flags_payload(entity, true),
                );
            }
            self.seen_entities.insert(
                key.to_string(),
                SeenEntity {
                    name: target.name.clone(),
                    entity,
                    x: target.x,
                    y: target.y,
                    z: target.z,
                    yaw: target.yaw,
                    pitch: target.pitch,
                    head_yaw: target.head_yaw,
                    is_sneaking: target.is_sneaking,
                    gamemode: target.gamemode,
                },
            );
            return;
        }
        let prev = self.seen_entities[key].clone();
        let (sx, sy, sz) = self.send_entity_motion(
            true,
            entity,
            (prev.x, prev.y, prev.z, prev.yaw, prev.pitch),
            (target.x, target.y, target.z, target.yaw, target.pitch),
            false,
            false,
        );
        if Self::angle_diff(target.yaw, prev.yaw) > 0.01
            || Self::angle_diff(target.head_yaw, prev.head_yaw) > 0.01
        {
            let mut payload = wire::varint(entity);
            payload.push(wire::angle(target.head_yaw) as u8);
            self.send(wire::S2C_ENTITY_HEAD_ROTATION, &payload);
        }
        if target.is_sneaking != prev.is_sneaking {
            self.send(
                wire::S2C_ENTITY_METADATA,
                &legacy_flags_payload(entity, target.is_sneaking),
            );
        }
        self.seen_entities.insert(
            key.to_string(),
            SeenEntity {
                name: target.name.clone(),
                entity,
                x: sx,
                y: sy,
                z: sz,
                yaw: target.yaw,
                pitch: target.pitch,
                head_yaw: target.head_yaw,
                is_sneaking: target.is_sneaking,
                gamemode: target.gamemode,
            },
        );
    }

    // ------------------------------------------------------------------
    // Actors (non-player entities: falling blocks, mobs, items, ...)
    // ------------------------------------------------------------------

    /// Spawn / move / destroy the non-player entities the server reports, the
    /// actor half of [`Self::sync_entities`] (which only handles players).
    ///
    /// Java entity ids are allocated by the server
    /// ([`ServerHooks::actor_entity_id`]) so every observer of the same actor
    /// uses the same id, and `spawn_entity.entity_type` is the per-protocol
    /// `minecraft:entity_type` registry id resolved by
    /// [`crate::entity_ids`]. Legacy (340) clients keep their old behaviour:
    /// mobs there use `spawn_mob`, which this listener does not frame.
    pub fn sync_actors(&mut self, targets: &[ActorTarget]) {
        if !self.is_modern() {
            return;
        }
        let wanted: HashSet<u64> = targets.iter().map(|t| t.runtime_id).collect();
        let stale: Vec<u64> = self
            .seen_actors
            .keys()
            .filter(|runtime_id| !wanted.contains(*runtime_id))
            .copied()
            .collect();
        for runtime_id in stale {
            self.despawn_actor(runtime_id);
        }
        for target in targets {
            let seen = match self.seen_actors.get(&target.runtime_id) {
                None => {
                    self.spawn_actor(target);
                    continue;
                }
                Some(seen) => seen.clone(),
            };
            self.move_actor(target, &seen);
        }
    }

    fn spawn_actor(&mut self, target: &ActorTarget) {
        let uuid = wire::offline_uuid(&format!("actor/{}", target.runtime_id));
        let id = self.pid("spawn_entity");
        self.send(id, &actor_spawn_payload(self.protocol, target, &uuid));
        if let Some(meta_payload) =
            modern_actor_metadata_payload(target.entity, &target.name_tag, target.item)
        {
            let id = self.pid("entity_metadata");
            self.send(id, &meta_payload);
        }
        if target.on_ground {
            let id = self.pid("rel_entity_move");
            self.send(
                id,
                &rel_move_payload(self.protocol, target.entity, 0, 0, 0, true),
            );
        }
        self.seen_actors.insert(
            target.runtime_id,
            SeenActor {
                entity: target.entity,
                x: target.x,
                y: target.y,
                z: target.z,
                vx: target.vx,
                vy: target.vy,
                vz: target.vz,
                on_ground: target.on_ground,
                sim_x: target.x,
                sim_y: target.y,
                sim_z: target.z,
                sim_vx: target.vx,
                sim_vy: target.vy,
                sim_vz: target.vz,
                ticks_since_sync: 0,
                yaw: target.yaw,
                pitch: target.pitch,
                head_yaw: target.head_yaw,
                name_tag: target.name_tag.clone(),
                item: target.item,
            },
        );
    }

    fn send_actor_velocity(&mut self, entity: i32, vx: f64, vy: f64, vz: f64) {
        let id = self.pid("entity_velocity");
        let mut payload = wire::varint(entity);
        if profile::spawn_velocity_is_lp_vec3(self.protocol) {
            payload.extend_from_slice(&wire::lp_vec3(vx, vy, vz));
        } else {
            for v in [vx, vy, vz] {
                payload.extend_from_slice(&wire::short(velocity_short(v)));
            }
        }
        self.send(id, &payload);
    }

    /// Emits `entity_teleport`, `entity_move_look`, `rel_entity_move`, or
    /// `entity_look` using fixed-point `1/4096` deltas matching Java's
    /// `VecDeltaCodec`, returning the exact `(x, y, z)` known to the client so
    /// sub-quantization movement never drifts or gets discarded.
    fn send_entity_motion(
        &mut self,
        legacy: bool,
        entity: i32,
        prev: (f64, f64, f64, f64, f64),
        next: (f64, f64, f64, f64, f64),
        on_ground: bool,
        force_pos: bool,
    ) -> (f64, f64, f64) {
        let fixed = |v: f64| (v * 4096.0).floor() as i64;
        let (px, py, pz) = (fixed(prev.0), fixed(prev.1), fixed(prev.2));
        let (nx, ny, nz) = (fixed(next.0), fixed(next.1), fixed(next.2));
        let (dx, dy, dz) = (nx - px, ny - py, nz - pz);
        let fits_rel = (i16::MIN as i64..=i16::MAX as i64).contains(&dx)
            && (i16::MIN as i64..=i16::MAX as i64).contains(&dy)
            && (i16::MIN as i64..=i16::MAX as i64).contains(&dz);
        let rot_changed =
            Self::angle_diff(next.3, prev.3) > 0.01 || Self::angle_diff(next.4, prev.4) > 0.01;
        if !fits_rel {
            if legacy {
                let mut payload = wire::varint(entity);
                payload.extend_from_slice(&wire::double(next.0));
                payload.extend_from_slice(&wire::double(next.1 + 64.0));
                payload.extend_from_slice(&wire::double(next.2));
                payload.push(wire::angle(next.3) as u8);
                payload.push(wire::angle(next.4) as u8);
                payload.extend_from_slice(&wire::boolean(on_ground));
                self.send(wire::S2C_ENTITY_TELEPORT, &payload);
            } else {
                let id = self.pid("entity_teleport");
                self.send(
                    id,
                    &modern_teleport_payload(
                        entity, next.0, next.1, next.2, next.3, next.4, on_ground,
                    ),
                );
            }
            return (next.0, next.1, next.2);
        }
        if dx != 0 || dy != 0 || dz != 0 || (force_pos && !rot_changed) {
            if rot_changed {
                let id = if legacy {
                    wire::S2C_ENTITY_MOVE_LOOK
                } else {
                    self.pid("entity_move_look")
                };
                self.send(
                    id,
                    &move_look_payload(
                        self.protocol,
                        entity,
                        dx as i32,
                        dy as i32,
                        dz as i32,
                        next.3,
                        next.4,
                        on_ground,
                    ),
                );
            } else {
                let id = if legacy {
                    wire::S2C_REL_ENTITY_MOVE
                } else {
                    self.pid("rel_entity_move")
                };
                self.send(
                    id,
                    &rel_move_payload(
                        self.protocol,
                        entity,
                        dx as i32,
                        dy as i32,
                        dz as i32,
                        on_ground,
                    ),
                );
            }
            let decode = |orig: f64, p_fixed: i64, d: i64| {
                if d != 0 {
                    (p_fixed + d) as f64 / 4096.0
                } else {
                    orig
                }
            };
            return (
                decode(prev.0, px, dx),
                decode(prev.1, py, dy),
                decode(prev.2, pz, dz),
            );
        }
        if rot_changed {
            let id = if legacy {
                wire::S2C_ENTITY_LOOK
            } else {
                self.pid("entity_look")
            };
            self.send(
                id,
                &look_payload(self.protocol, entity, next.3, next.4, on_ground),
            );
        }
        (prev.0, prev.1, prev.2)
    }

    fn move_actor(&mut self, target: &ActorTarget, prev: &SeenActor) {
        let entity = target.entity;
        let ground_changed = target.on_ground != prev.on_ground;
        let stopped_moving = (target.vx == 0.0 && target.vy == 0.0 && target.vz == 0.0)
            && (prev.vx != 0.0 || prev.vy != 0.0 || prev.vz != 0.0);
        let vel_diff_sq = (target.vx - prev.vx).powi(2)
            + (target.vy - prev.vy).powi(2)
            + (target.vz - prev.vz).powi(2);

        let (sx, sy, sz, vx, vy, vz, sim_x, sim_y, sim_z, sim_vx, sim_vy, sim_vz, ticks_since_sync) =
            if target.is_item {
                // `ItemEntity` runs gravity (0.04) and air drag (0.98) locally on
                // the Java client and uses `updateInterval = 20` in `InterpolationHandler`:
                // sending `rel_entity_move` on every flight tick resets its 20-step
                // lerp every tick so it stalls behind in mid-air and snaps. Sync on
                // ground transitions, velocity discontinuities (bounces/pushes), or
                // every 20 ticks while in motion.
                let (pred_vx, pred_vy, pred_vz) = if !prev.on_ground {
                    (prev.sim_vx * 0.98, prev.sim_vy * 0.98 - 0.04, prev.sim_vz * 0.98)
                } else {
                    (prev.sim_vx * (0.98 * 0.6), 0.0, prev.sim_vz * (0.98 * 0.6))
                };
                let pred_x = prev.sim_x + pred_vx;
                let pred_y = prev.sim_y + pred_vy;
                let pred_z = prev.sim_z + pred_vz;
                let pos_err_sq = (target.x - pred_x).powi(2)
                    + (target.y - pred_y).powi(2)
                    + (target.z - pred_z).powi(2);
                let vel_err_sq = (target.vx - pred_vx).powi(2)
                    + (target.vy - pred_vy).powi(2)
                    + (target.vz - pred_vz).powi(2);
                let delta_near_limit = (target.x - prev.x).abs() >= 5.0
                    || (target.y - prev.y).abs() >= 5.0
                    || (target.z - prev.z).abs() >= 5.0;
                let moved = (target.x - prev.x).abs() > 1e-4
                    || (target.y - prev.y).abs() > 1e-4
                    || (target.z - prev.z).abs() > 1e-4;
                let periodic = prev.ticks_since_sync >= 20 && (moved || vel_diff_sq > 1e-4);
                let rot_changed = Self::angle_diff(target.yaw, prev.yaw) > 0.01
                    || Self::angle_diff(target.pitch, prev.pitch) > 0.01;
                let needs_sync = ground_changed
                    || stopped_moving
                    || pos_err_sq > 0.08 * 0.08
                    || vel_err_sq > 0.03 * 0.03
                    || delta_near_limit
                    || periodic
                    || rot_changed;
                if needs_sync {
                    let (sx, sy, sz) = self.send_entity_motion(
                        false,
                        entity,
                        (prev.x, prev.y, prev.z, prev.yaw, prev.pitch),
                        (target.x, target.y, target.z, target.yaw, target.pitch),
                        target.on_ground,
                        ground_changed,
                    );
                    if stopped_moving || vel_err_sq > 0.02 * 0.02 || ground_changed || periodic {
                        self.send_actor_velocity(entity, target.vx, target.vy, target.vz);
                    }
                    (
                        sx,
                        sy,
                        sz,
                        target.vx,
                        target.vy,
                        target.vz,
                        target.x,
                        target.y,
                        target.z,
                        target.vx,
                        target.vy,
                        target.vz,
                        0,
                    )
                } else {
                    (
                        prev.x,
                        prev.y,
                        prev.z,
                        prev.vx,
                        prev.vy,
                        prev.vz,
                        pred_x,
                        pred_y,
                        pred_z,
                        pred_vx,
                        pred_vy,
                        pred_vz,
                        prev.ticks_since_sync.saturating_add(1),
                    )
                }
            } else {
                let (sx, sy, sz) = self.send_entity_motion(
                    false,
                    entity,
                    (prev.x, prev.y, prev.z, prev.yaw, prev.pitch),
                    (target.x, target.y, target.z, target.yaw, target.pitch),
                    target.on_ground,
                    ground_changed,
                );
                if vel_diff_sq > 1e-4 || stopped_moving {
                    self.send_actor_velocity(entity, target.vx, target.vy, target.vz);
                }
                (
                    sx,
                    sy,
                    sz,
                    target.vx,
                    target.vy,
                    target.vz,
                    target.x,
                    target.y,
                    target.z,
                    target.vx,
                    target.vy,
                    target.vz,
                    0,
                )
            };

        if Self::angle_diff(target.head_yaw, prev.head_yaw) > 0.01 {
            let id = self.pid("entity_head_rotation");
            let mut payload = wire::varint(entity);
            payload.push(wire::angle(target.head_yaw) as u8);
            self.send(id, &payload);
        }
        if target.name_tag != prev.name_tag || target.item != prev.item {
            if let Some(meta_payload) =
                modern_actor_metadata_payload(entity, &target.name_tag, target.item)
            {
                let id = self.pid("entity_metadata");
                self.send(id, &meta_payload);
            }
        }
        self.seen_actors.insert(
            target.runtime_id,
            SeenActor {
                entity,
                x: sx,
                y: sy,
                z: sz,
                vx,
                vy,
                vz,
                on_ground: target.on_ground,
                sim_x,
                sim_y,
                sim_z,
                sim_vx,
                sim_vy,
                sim_vz,
                ticks_since_sync,
                yaw: target.yaw,
                pitch: target.pitch,
                head_yaw: target.head_yaw,
                name_tag: target.name_tag.clone(),
                item: target.item,
            },
        );
    }

    fn despawn_actor(&mut self, runtime_id: u64) {
        let Some(seen) = self.seen_actors.remove(&runtime_id) else {
            return;
        };
        let id = self.pid("entity_destroy");
        let mut payload = wire::varint(1);
        payload.extend_from_slice(&wire::varint(seen.entity));
        self.send(id, &payload);
    }

    fn despawn_entity(&mut self, hooks: &dyn ServerHooks, key: &str) {
        let Some(seen) = self.seen_entities.remove(key) else {
            return;
        };
        let in_tab = self.tab_listed.contains_key(key);
        if self.is_modern() {
            let id = self.pid("entity_destroy");
            let mut payload = wire::varint(1);
            payload.extend_from_slice(&wire::varint(seen.entity));
            self.send(id, &payload);
            if !in_tab {
                let mut payload = wire::varint(1);
                payload.extend_from_slice(&wire::offline_uuid(&seen.name));
                let id = self.pid("player_remove");
                self.send(id, &payload);
            }
        } else {
            let mut payload = wire::varint(1);
            payload.extend_from_slice(&wire::varint(seen.entity));
            self.send(wire::S2C_ENTITY_DESTROY, &payload);
            if !in_tab {
                let mut payload = wire::varint(4);
                payload.extend_from_slice(&wire::varint(1));
                payload.extend_from_slice(&wire::offline_uuid(&seen.name));
                self.send(wire::S2C_PLAYER_INFO, &payload);
            }
        }
        let _ = hooks;
    }

    fn modern_spawn_payload(&self, entity: i32, target: &EntityTarget) -> Vec<u8> {
        let mut payload = wire::varint(entity);
        payload.extend_from_slice(&wire::offline_uuid(&target.name));
        payload.extend_from_slice(&wire::varint(profile::player_entity_type(self.protocol)));
        for v in [target.x, target.y, target.z] {
            payload.extend_from_slice(&wire::double(v));
        }
        let angles = [
            wire::angle(target.pitch) as u8,
            wire::angle(target.yaw) as u8,
            wire::angle(target.head_yaw) as u8,
        ];
        if profile::spawn_velocity_is_lp_vec3(self.protocol) {
            payload.extend_from_slice(&wire::lp_vec3(0.0, 0.0, 0.0));
            payload.extend_from_slice(&angles);
            payload.extend_from_slice(&wire::varint(0));
        } else {
            payload.extend_from_slice(&angles);
            payload.extend_from_slice(&wire::varint(0));
            for _ in 0..3 {
                payload.extend_from_slice(&wire::short(0));
            }
        }
        payload
    }

    // ------------------------------------------------------------------
    // Chat / blocks / misc sends
    // ------------------------------------------------------------------

    pub fn send_chat(&mut self, message: &str) {
        if self.closed {
            return;
        }
        if self.is_modern() {
            let id = self.pid("system_chat");
            let mut payload = wire::nbt_text(message);
            payload.extend_from_slice(&wire::boolean(false));
            self.send(id, &payload);
        } else {
            let mut payload = wire::string(&wire::chat_json(message));
            payload.push(0);
            self.send(wire::S2C_CHAT, &payload);
        }
    }

    pub fn send_block_change(
        &mut self,
        hooks: &dyn ServerHooks,
        x: i32,
        y: i32,
        z: i32,
        kind: &str,
        network_id: Option<u32>,
    ) {
        let state = if self.is_modern() {
            match network_id {
                Some(id) => hooks.modern_block_state(id, self.protocol),
                None => {
                    if kind.is_empty() || kind == "air" {
                        0
                    } else {
                        1
                    }
                }
            }
        } else {
            match network_id {
                Some(id) => hooks.legacy_block_state(id),
                None => {
                    if kind == "air" {
                        0
                    } else {
                        1
                    }
                }
            }
        };
        let id = if self.is_modern() {
            self.pid("block_change")
        } else {
            wire::S2C_BLOCK_CHANGE
        };
        let mut payload = if self.is_modern() {
            wire::position(x, y, z)
        } else {
            wire::position(x, y + 64, z)
        };
        payload.extend_from_slice(&wire::varint(state));
        tracing::info!(
            "send_block_change: session={} ({},{},{}) state={} kind={} id={} modern={}",
            self.session_id, x, y, z, state, kind, id, self.is_modern()
        );
        self.send(id, &payload);
    }

    pub fn send_world_event(
        &mut self,
        _hooks: &dyn ServerHooks,
        effect_id: i32,
        x: i32,
        y: i32,
        z: i32,
        data: i32,
        global: bool,
    ) {
        let (id, payload) = if self.is_modern() {
            let Some(id) = profile::packet_id(self.protocol, "world_event") else {
                return;
            };
            let mut payload = Vec::with_capacity(18);
            payload.extend_from_slice(&(effect_id as i32).to_be_bytes());
            payload.extend_from_slice(&wire::position_modern(x, y, z));
            payload.extend_from_slice(&(data as i32).to_be_bytes());
            payload.push(u8::from(global));
            (id, payload)
        } else {
            let mut payload = Vec::with_capacity(18);
            payload.extend_from_slice(&(effect_id as i32).to_be_bytes());
            wire::write_position_legacy(&mut payload, x, y + 64, z);
            payload.extend_from_slice(&(data as i32).to_be_bytes());
            payload.push(u8::from(global));
            (wire::S2C_WORLD_EVENT, payload)
        };
        self.send(id, &payload);
    }

    fn keep_alive(&mut self, now: Instant) {
        if now.duration_since(self.last_keep_alive).as_secs_f64() < KEEP_ALIVE_SECONDS {
            return;
        }
        self.last_keep_alive = now;
        self.keep_alive_id += 1;
        let id = if self.is_modern() {
            self.pid("keep_alive")
        } else {
            wire::S2C_KEEP_ALIVE
        };
        self.send(id, &wire::long(self.keep_alive_id));
    }

    pub fn entity_id(&mut self, hooks: &dyn ServerHooks) -> i32 {
        if let Some(id) = self.own_entity_id {
            return id;
        }
        if let Some(name) = self.username.clone() {
            let id = hooks.entity_id_for(&name);
            self.own_entity_id = Some(id);
            return id;
        }
        1000 + ((self.peer.to_string().len() as i32) % 100_000)
    }

    pub fn entity_id_for(&mut self, hooks: &dyn ServerHooks, name: &str) -> i32 {
        hooks.entity_id_for(name)
    }

    pub fn kick(&mut self, reason: &str) {
        if self.closed {
            return;
        }
        if self.is_modern() && self.playing {
            let id = self.pid("kick");
            self.send(id, &wire::nbt_text(reason));
        } else if self.state == SessionState::Login {
            self.send(
                wire::S2C_LOGIN_DISCONNECT,
                &wire::string(&wire::chat_json(reason)),
            );
        } else if self.playing {
            self.send(wire::S2C_KICK, &wire::string(&wire::chat_json(reason)));
        }
        self.close();
    }

    pub fn close(&mut self) {
        self.out_buf.clear();
        self.closed = true;
        self.playing = false;
    }

    /// Frame `packet_id` + `payload` straight into `out_buf`.
    ///
    /// `wire::frame` allocated a `body` and a `frame` `Vec` and then copied the
    /// result into `out_buf`: three copies of every payload (a chunk column is
    /// ~80 KB) and two short-lived allocations per packet.
    fn send(&mut self, packet_id: i32, payload: &[u8]) {
        if self.closed {
            return;
        }
        let body_len = wire::varint_len(packet_id) + payload.len();
        wire::write_varint(&mut self.out_buf, body_len as i32);
        wire::write_varint(&mut self.out_buf, packet_id);
        self.out_buf.extend_from_slice(payload);
    }

    /// `map_chunk` for modern clients, written directly into `out_buf` (the
    /// header, the data length and the payload used to be five small `Vec`s).
    fn send_modern_chunk(&mut self, cx: i32, cz: i32, built: &BuiltChunk) {
        if self.closed {
            return;
        }
        let id = self.pid("map_chunk");
        let data = built.data();
        let heightmaps = built.heightmaps();
        let light = built.light();
        let body_len = wire::varint_len(id)
            + 8
            + heightmaps.len()
            + wire::varint_len(data.len() as i32)
            + data.len()
            + 1
            + light.len();
        wire::write_varint(&mut self.out_buf, body_len as i32);
        wire::write_varint(&mut self.out_buf, id);
        self.out_buf.extend_from_slice(&(cx as u32).to_be_bytes());
        self.out_buf.extend_from_slice(&(cz as u32).to_be_bytes());
        self.out_buf.extend_from_slice(heightmaps);
        wire::write_varint(&mut self.out_buf, data.len() as i32);
        self.out_buf.extend_from_slice(data);
        self.out_buf.push(0); // varint(0): no block entities
        self.out_buf.extend_from_slice(light);
    }

    /// `map_chunk` (1.12.2 layout) written directly into `out_buf`.
    fn send_legacy_chunk(&mut self, cx: i32, cz: i32, built: &BuiltChunk) {
        if self.closed {
            return;
        }
        let id = wire::S2C_MAP_CHUNK;
        let data = built.data();
        let bitmap = built.bitmap();
        let body_len = wire::varint_len(id)
            + 8
            + 1
            + wire::varint_len(bitmap)
            + wire::varint_len(data.len() as i32)
            + data.len()
            + 1;
        wire::write_varint(&mut self.out_buf, body_len as i32);
        wire::write_varint(&mut self.out_buf, id);
        self.out_buf.extend_from_slice(&(cx as u32).to_be_bytes());
        self.out_buf.extend_from_slice(&(cz as u32).to_be_bytes());
        self.out_buf.push(1); // ground-up continuous
        wire::write_varint(&mut self.out_buf, bitmap);
        wire::write_varint(&mut self.out_buf, data.len() as i32);
        self.out_buf.extend_from_slice(data);
        self.out_buf.push(0);
    }
}

/// One column ready to stream, sharing the converted payload when the cache
/// supplied it (`try_*_chunk_shared`).
enum BuiltChunk {
    Modern(Arc<ModernChunkData>),
    Legacy(Arc<LegacyChunk>),
}

impl BuiltChunk {
    fn data(&self) -> &[u8] {
        match self {
            Self::Modern(chunk) => &chunk.data,
            Self::Legacy(chunk) => &chunk.data,
        }
    }

    fn heightmaps(&self) -> &[u8] {
        match self {
            Self::Modern(chunk) => &chunk.heightmaps,
            Self::Legacy(_) => &[],
        }
    }

    fn light(&self) -> &[u8] {
        match self {
            Self::Modern(chunk) => &chunk.light,
            Self::Legacy(_) => &[],
        }
    }

    fn bitmap(&self) -> i32 {
        match self {
            Self::Modern(_) => 0,
            Self::Legacy(chunk) => chunk.bitmap,
        }
    }
}

fn lower(name: &str) -> String {
    name.to_lowercase()
}

fn ability_flags(gamemode: i32) -> i32 {
    match gamemode {
        1 => 0x01 | 0x04 | 0x08,
        3 => 0x01 | 0x04,
        _ => 0,
    }
}

fn abilities_payload(gamemode: i32) -> Vec<u8> {
    let mut payload = vec![ability_flags(gamemode) as u8];
    payload.extend_from_slice(&wire::float(0.05));
    payload.extend_from_slice(&wire::float(0.1));
    payload
}

fn velocity_short(v: f64) -> i32 {
    (v.clamp(-3.9, 3.9) * 8000.0).round() as i32
}

fn rel_move_payload(
    protocol: i32,
    entity: i32,
    dx: i32,
    dy: i32,
    dz: i32,
    on_ground: bool,
) -> Vec<u8> {
    let mut payload = wire::varint(entity);
    if profile::entity_move_uses_vec_delta(protocol) {
        // 26.3: packProperties(onGround, stepCount=0) = onGround as bit 0, followed by VecDelta$Linear.
        payload.extend_from_slice(&wire::varint(i32::from(on_ground)));
        for d in [dx, dy, dz] {
            payload.extend_from_slice(&wire::short(d));
        }
    } else {
        for d in [dx, dy, dz] {
            payload.extend_from_slice(&wire::short(d));
        }
        payload.extend_from_slice(&wire::boolean(on_ground));
    }
    payload
}

fn move_look_payload(
    protocol: i32,
    entity: i32,
    dx: i32,
    dy: i32,
    dz: i32,
    yaw: f64,
    pitch: f64,
    on_ground: bool,
) -> Vec<u8> {
    if profile::entity_move_uses_vec_delta(protocol) {
        let mut payload = rel_move_payload(protocol, entity, dx, dy, dz, on_ground);
        payload.push(wire::angle(yaw) as u8);
        payload.push(wire::angle(pitch) as u8);
        payload
    } else {
        let mut payload = rel_move_payload(protocol, entity, dx, dy, dz, on_ground);
        // rel_move ends with on_ground; move_look inserts angles before it.
        payload.truncate(payload.len() - 1);
        payload.push(wire::angle(yaw) as u8);
        payload.push(wire::angle(pitch) as u8);
        payload.extend_from_slice(&wire::boolean(on_ground));
        payload
    }
}

fn look_payload(protocol: i32, entity: i32, yaw: f64, pitch: f64, on_ground: bool) -> Vec<u8> {
    let mut payload = wire::varint(entity);
    if profile::entity_move_uses_vec_delta(protocol) {
        // 26.3: onGround precedes yRot and xRot.
        payload.extend_from_slice(&wire::boolean(on_ground));
        payload.push(wire::angle(yaw) as u8);
        payload.push(wire::angle(pitch) as u8);
    } else {
        payload.push(wire::angle(yaw) as u8);
        payload.push(wire::angle(pitch) as u8);
        payload.extend_from_slice(&wire::boolean(on_ground));
    }
    payload
}

fn modern_teleport_payload(
    entity: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f64,
    pitch: f64,
    on_ground: bool,
) -> Vec<u8> {
    let mut payload = wire::varint(entity);
    for v in [x, y, z, 0.0, 0.0, 0.0] {
        payload.extend_from_slice(&wire::double(v));
    }
    payload.extend_from_slice(&wire::float(yaw as f32));
    payload.extend_from_slice(&wire::float(pitch as f32));
    payload.extend_from_slice(&0u32.to_be_bytes());
    payload.extend_from_slice(&wire::boolean(on_ground));
    payload
}

/// `spawn_entity` for a non-player entity: same layout as the player spawn
/// (`modern_spawn_payload`), but the type comes from the resolved Java
/// registry id and the trailing `data` field carries the falling block's
/// block state (`FallingBlockEntity::getAddEntityPacket` sends
/// `Block.getId(blockState)` there; every other type sends 0).
fn actor_spawn_payload(protocol: i32, target: &ActorTarget, uuid: &[u8; 16]) -> Vec<u8> {
    let mut payload = wire::varint(target.entity);
    payload.extend_from_slice(uuid);
    payload.extend_from_slice(&wire::varint(target.entity_type));
    for v in [target.x, target.y, target.z] {
        payload.extend_from_slice(&wire::double(v));
    }
    let angles = [
        wire::angle(target.pitch) as u8,
        wire::angle(target.yaw) as u8,
        wire::angle(target.head_yaw) as u8,
    ];
    if profile::spawn_velocity_is_lp_vec3(protocol) {
        payload.extend_from_slice(&wire::lp_vec3(target.vx, target.vy, target.vz));
        payload.extend_from_slice(&angles);
        payload.extend_from_slice(&wire::varint(target.block_state));
    } else {
        payload.extend_from_slice(&angles);
        payload.extend_from_slice(&wire::varint(target.block_state));
        for v in [target.vx, target.vy, target.vz] {
            payload.extend_from_slice(&wire::short(velocity_short(v)));
        }
    }
    payload
}

fn legacy_spawn_payload(entity: i32, target: &EntityTarget) -> Vec<u8> {
    let mut payload = wire::varint(entity);
    payload.extend_from_slice(&wire::offline_uuid(&target.name));
    payload.extend_from_slice(&wire::double(target.x));
    payload.extend_from_slice(&wire::double(target.y + 64.0));
    payload.extend_from_slice(&wire::double(target.z));
    payload.push(wire::angle(target.yaw) as u8);
    payload.push(wire::angle(target.pitch) as u8);
    payload.push(0xFF);
    payload
}

fn write_modern_nametag_entries(metadata: &mut Vec<u8>, name: &str) {
    metadata.push(2);
    metadata.extend_from_slice(&wire::varint(6));
    metadata.extend_from_slice(&wire::boolean(true));
    metadata.extend_from_slice(&wire::nbt_text(name));
    metadata.push(3);
    metadata.extend_from_slice(&wire::varint(8));
    metadata.extend_from_slice(&wire::boolean(true));
}

/// Modern nametag: `custom_name` (index 2, `optional_component` type 6)
/// with the presence byte `0x01` before the anonymous NBT, plus
/// `custom_name_visible` (3, boolean type 8). Sending type 5 (direct
/// component) instead makes 26.1 abort with IllegalStateException.
fn modern_nametag_payload(entity: i32, name: &str) -> Vec<u8> {
    let mut metadata = Vec::new();
    write_modern_nametag_entries(&mut metadata, name);
    metadata.push(0xFF);
    let mut payload = wire::varint(entity);
    payload.extend_from_slice(&metadata);
    payload
}

/// Combined actor metadata: nametag (if non-empty) + `ItemEntity` slot stack
/// (index 8, serializer type `7 = Slot`) so dropped items render visually.
fn modern_actor_metadata_payload(
    entity: i32,
    name_tag: &str,
    item: Option<(i32, i32)>,
) -> Option<Vec<u8>> {
    if name_tag.is_empty() && item.is_none() {
        return None;
    }
    let mut metadata = Vec::new();
    if !name_tag.is_empty() {
        write_modern_nametag_entries(&mut metadata, name_tag);
    }
    if let Some((item_id, count)) = item {
        if item_id > 0 && count > 0 {
            metadata.push(8);
            metadata.extend_from_slice(&wire::varint(7));
            wire::write_slot_modern(&mut metadata, Some((item_id, count)));
        }
    }
    if metadata.is_empty() {
        return None;
    }
    metadata.push(0xFF);
    let mut payload = wire::varint(entity);
    payload.extend_from_slice(&metadata);
    Some(payload)
}

/// Flags-only metadata (`entity_metadata` index 0, `byte` type 0):
/// sneaking is `0x02` (see [`wire::ENTITY_FLAG_SNEAKING`]). Sent as its
/// own packet so the nametag payloads keep their exact byte layout.
fn modern_flags_payload(entity: i32, sneaking: bool) -> Vec<u8> {
    let flags = if sneaking {
        wire::ENTITY_FLAG_SNEAKING
    } else {
        0
    };
    let mut metadata = vec![0u8];
    metadata.extend_from_slice(&wire::varint(0));
    metadata.push(flags);
    metadata.push(0xFF);
    let mut payload = wire::varint(entity);
    payload.extend_from_slice(&metadata);
    payload
}

/// Legacy flags-only metadata (`entity_metadata` index 0, type 0 =
/// byte, same `0x02` sneak bit as modern).
fn legacy_flags_payload(entity: i32, sneaking: bool) -> Vec<u8> {
    let flags = if sneaking {
        wire::ENTITY_FLAG_SNEAKING
    } else {
        0
    };
    let metadata = vec![0u8, 0u8, flags, 0xFF];
    let mut payload = wire::varint(entity);
    payload.extend_from_slice(&metadata);
    payload
}

fn legacy_nametag_payload(entity: i32, name: &str) -> Vec<u8> {
    let mut metadata = vec![2u8, 3u8];
    metadata.extend_from_slice(&wire::string(name));
    metadata.push(3);
    metadata.push(6);
    metadata.extend_from_slice(&wire::boolean(true));
    metadata.push(0xFF);
    let mut payload = wire::varint(entity);
    payload.extend_from_slice(&metadata);
    payload
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Reader;

    pub(crate) struct StubHooks {
        pub snapshots: Vec<PlayerSnapshot>,
    }

    impl ServerHooks for StubHooks {
        fn view_distance(&self) -> i32 {
            1
        }
        fn spawn(&self) -> (f64, f64, f64) {
            (0.5, 5.62, 0.5)
        }
        fn snapshots(&self) -> Vec<PlayerSnapshot> {
            self.snapshots.clone()
        }
        fn block_network_id_for_item(&self, _protocol: i32, item_id: i32) -> Option<u32> {
            // Any creative item id doubles as a block id here; the real hooks
            // translate the Java item registry.
            (item_id > 0).then_some(item_id as u32)
        }
    }

    fn modern_session(protocol: i32) -> JavaSession {
        let mut session = JavaSession::new(1, "127.0.0.1:25565".parse().unwrap());
        session.protocol = protocol;
        session.username = Some("Steve".to_string());
        session.state = SessionState::Play;
        session.playing = true;
        session
    }

    fn frames(session: &mut JavaSession) -> Vec<(i32, Vec<u8>)> {
        let bytes = session.take_out();
        let mut out = Vec::new();
        let mut rest = bytes.as_slice();
        while let Some((id, payload, consumed)) = wire::try_split_frame(rest) {
            out.push((id, payload));
            rest = &rest[consumed..];
        }
        out
    }

    /// `World::useItemOn()` only reaches `Block::place()` with a block in
    /// hand: an empty right click must not drop the old stone fallback.
    #[test]
    fn an_empty_hand_places_no_block() {
        let hooks = StubHooks { snapshots: vec![] };
        let mut session = modern_session(769);
        session.gamemode = 1;
        let mut payload = Vec::new();
        wire::write_varint(&mut payload, 0); // hand
        wire::write_position(&mut payload, 0, 4, 0);
        wire::write_varint(&mut payload, 1); // face up
        let _ = frames(&mut session);

        session.handle_block_place(&hooks, &payload, false);
        assert!(
            frames(&mut session).is_empty(),
            "an empty hand must not place a block"
        );

        // Creative hotbar slot 0 is inventory slot 36: with a block there the
        // same click still places it.
        session.creative_slots.insert(36, 1);
        session.handle_block_place(&hooks, &payload, false);
        assert!(
            !frames(&mut session).is_empty(),
            "the held block is still placed"
        );
    }

    #[test]
    fn modern_spawn_uses_lp_vec3_on_775_and_vec3i16_on_769() {
        let hooks = StubHooks { snapshots: vec![] };
        for (protocol, lp) in [(769, false), (775, true)] {
            let mut session = modern_session(protocol);
            let target = EntityTarget {
                name: "Alex".to_string(),
                x: 1.0,
                y: 64.0,
                z: 2.0,
                yaw: 0.0,
                pitch: 0.0,
                head_yaw: 0.0,
                is_sneaking: false,
                gamemode: 0,
                ping: 0,
            };
            session.sync_entities(&hooks, &[target]);
            let sent = frames(&mut session);
            let spawn = sent
                .iter()
                .find(|(id, _)| *id == profile::packet_id(protocol, "spawn_entity").unwrap())
                .expect("spawn_entity sent");
            let payload = &spawn.1;
            if lp {
                // After entityId+uuid+type+xyz comes lpVec3(0,0,0) = 0x00,
                // then pitch/yaw/headPitch bytes.
                let offset = wire::varint(1_000_000).len() + 16 + 1 + 24;
                assert_eq!(payload[offset], 0x00, "lpVec3 zero byte at {offset}");
            } else {
                // Trailing vec3i16 zeros after angles + objectData.
                assert!(payload.ends_with(&[0, 0, 0, 0, 0, 0]), "vec3i16 tail");
            }
        }
    }

    #[test]
    fn entity_move_packets_encode_vec_delta_on_777_and_legacy_layout_on_775() {
        // 775 rel_entity_move: varint(id) + 3*i16 + bool(on_ground).
        let rel775 = rel_move_payload(775, 10, 100, -200, 300, false);
        let mut r775 = Reader::new(&rel775);
        assert_eq!(r775.read_varint(), Some(10));
        assert_eq!(r775.remaining(), 7);
        assert_eq!(r775.data[r775.pos + 6], 0);

        // 777 rel_entity_move: varint(id) + varint(packProperties) + VecDelta$Linear(3*i16).
        let rel777 = rel_move_payload(777, 10, 100, -200, 300, false);
        let mut r777 = Reader::new(&rel777);
        assert_eq!(r777.read_varint(), Some(10));
        assert_eq!(r777.read_varint(), Some(0));
        assert_eq!(r777.remaining(), 6);
        assert_eq!(&rel777[2..4], &100i16.to_be_bytes());
        assert_eq!(&rel777[4..6], &(-200i16).to_be_bytes());
        assert_eq!(&rel777[6..8], &300i16.to_be_bytes());
        let rel777_ground = rel_move_payload(777, 10, 0, -10, 0, true);
        let mut rg = Reader::new(&rel777_ground);
        assert_eq!(rg.read_varint(), Some(10));
        assert_eq!(rg.read_varint(), Some(1));

        // 777 entity_move_look: varint(id) + varint(0) + 3*i16 + yRot + xRot.
        let ml777 = move_look_payload(777, 10, 10, 20, 30, 90.0, 0.0, false);
        let mut rml = Reader::new(&ml777);
        assert_eq!(rml.read_varint(), Some(10));
        assert_eq!(rml.read_varint(), Some(0));
        assert_eq!(rml.remaining(), 8);
        assert_eq!(ml777[ml777.len() - 2], wire::angle(90.0) as u8);
        assert_eq!(ml777[ml777.len() - 1], 0);

        // 775 entity_look: varint(id) + yRot + xRot + onGround;
        // 777 entity_look: varint(id) + onGround + yRot + xRot.
        let l775 = look_payload(775, 10, 90.0, 0.0, false);
        assert_eq!(l775, vec![10, wire::angle(90.0) as u8, 0, 0]);
        let l777 = look_payload(777, 10, 90.0, 0.0, false);
        assert_eq!(l777, vec![10, 0, wire::angle(90.0) as u8, 0]);
    }

    /// A falling block reaches the Java client as `falling_block` with its
    /// block state in the spawn `data` field, then moves and despawns.
    #[test]
    fn falling_block_spawns_with_block_state_then_moves_and_despawns() {
        let mut session = modern_session(775);
        let target = ActorTarget {
            runtime_id: 42,
            entity: 2_000_000,
            entity_type: crate::entity_ids::entity_type_id(775, "minecraft:falling_block")
                .expect("falling_block id"),
            is_item: false,
            x: 1.5,
            y: 64.0,
            z: 2.5,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            on_ground: false,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            name_tag: String::new(),
            block_state: 12,
            item: None,
        };
        session.sync_actors(std::slice::from_ref(&target));
        let sent = frames(&mut session);
        assert_eq!(sent.len(), 1, "one spawn, no nametag: {sent:?}");
        assert_eq!(
            sent[0].0,
            profile::packet_id(775, "spawn_entity").expect("spawn_entity")
        );
        let mut r = Reader::new(&sent[0].1);
        assert_eq!(r.read_varint(), Some(2_000_000), "java entity id");
        r.pos += 16; // uuid
        assert_eq!(r.read_varint(), Some(51), "falling_block registry id on 26.1");
        r.pos += 24; // x/y/z doubles
        r.pos += 1; // lpVec3(0,0,0) is a single 0x00 byte (773+)
        r.pos += 3; // pitch, yaw, head yaw
        assert_eq!(r.read_varint(), Some(12), "block state in spawn data");
        assert_eq!(session.seen_actors.len(), 1);

        // Falling one block is a relative move, not a teleport.
        session.sync_actors(&[ActorTarget {
            y: 63.0,
            ..target.clone()
        }]);
        let sent = frames(&mut session);
        assert_eq!(
            sent[0].0,
            profile::packet_id(775, "rel_entity_move").expect("rel_entity_move")
        );

        // Gone from the world: one entity_destroy for it.
        session.sync_actors(&[]);
        let sent = frames(&mut session);
        assert_eq!(
            sent[0].0,
            profile::packet_id(775, "entity_destroy").expect("entity_destroy")
        );
        assert!(session.seen_actors.is_empty());
        // A legacy client is never sent actor packets (spawn_mob is not framed).
        let mut legacy = JavaSession::new(2, "127.0.0.1:25565".parse().unwrap());
        legacy.protocol = 340;
        legacy.state = SessionState::Play;
        legacy.playing = true;
        legacy.sync_actors(std::slice::from_ref(&target));
        assert!(legacy.take_out().is_empty());
    }

    #[test]
    fn item_entity_carries_spawn_velocity_and_settles_on_ground() {
        // 769 uses trailing vec3i16 velocity on spawn; 777 uses lpVec3.
        let legacy_spawn = ActorTarget {
            runtime_id: 99,
            entity: 2_000_099,
            entity_type: crate::entity_ids::entity_type_id(769, "minecraft:item").unwrap(),
            is_item: true,
            x: 0.5,
            y: 65.32,
            z: 0.5,
            vx: 0.25,
            vy: 0.1,
            vz: -0.1,
            on_ground: false,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            name_tag: String::new(),
            block_state: 0,
            item: Some((1, 1)),
        };
        let payload769 = actor_spawn_payload(
            769,
            &legacy_spawn,
            &wire::offline_uuid("actor/99"),
        );
        let tail = &payload769[payload769.len() - 6..];
        assert_eq!(&tail[0..2], &(2000i16).to_be_bytes());
        assert_eq!(&tail[2..4], &(800i16).to_be_bytes());
        assert_eq!(&tail[4..6], &(-800i16).to_be_bytes());

        let mut session = modern_session(777);
        let mut target = ActorTarget {
            entity_type: crate::entity_ids::entity_type_id(777, "minecraft:item").unwrap(),
            ..legacy_spawn
        };
        session.sync_actors(std::slice::from_ref(&target));
        let spawn_frames = frames(&mut session);
        let spawn_id = profile::packet_id(777, "spawn_entity").unwrap();
        let sp = spawn_frames.iter().find(|(id, _)| *id == spawn_id).unwrap();
        // After entity varint + uuid(16) + type varint + xyz(24) sits lpVec3: non-zero is >1 byte before angles+data.
        let mut r = Reader::new(&sp.1);
        let _e = r.read_varint();
        r.pos += 16;
        let _t = r.read_varint();
        r.pos += 24;
        assert_ne!(sp.1[r.pos], 0x00, "non-zero spawn velocity must encode lpVec3");

        // Freefall under matching 0.98 drag and -0.04 gravity: no per-tick rel_entity_move jitter.
        let rel_id = profile::packet_id(777, "rel_entity_move").unwrap();
        let vel_id = profile::packet_id(777, "entity_velocity").unwrap();
        for _ in 0..4 {
            target.vx *= 0.98;
            target.vy = target.vy * 0.98 - 0.04;
            target.vz *= 0.98;
            target.x += target.vx;
            target.y += target.vy;
            target.z += target.vz;
            session.sync_actors(std::slice::from_ref(&target));
            assert!(
                frames(&mut session).is_empty(),
                "matching parabolic flight should not spam rel_entity_move"
            );
        }

        // Landing on ground emits onGround=true in rel_entity_move and zeros entity_velocity.
        target.on_ground = true;
        target.vx = 0.0;
        target.vy = 0.0;
        target.vz = 0.0;
        target.y = 65.0;
        session.sync_actors(std::slice::from_ref(&target));
        let settled = frames(&mut session);
        let rel = settled
            .iter()
            .find(|(id, _)| *id == rel_id)
            .expect("landing rel_entity_move");
        let mut rr = Reader::new(&rel.1);
        let _e = rr.read_varint();
        assert_eq!(rr.read_varint(), Some(1), "packProperties onGround bit must be 1");
        let vel = settled
            .iter()
            .find(|(id, _)| *id == vel_id)
            .expect("landing entity_velocity(0,0,0)");
        let mut vr = Reader::new(&vel.1);
        let _e = vr.read_varint();
        assert_eq!(vel.1[vr.pos..], [0x00], "zero velocity lpVec3 is 0x00");

        // Resting item stays silent on following ticks.
        session.sync_actors(std::slice::from_ref(&target));
        assert!(frames(&mut session).is_empty());

        // Sudden airborne bounce / push immediately syncs velocity and position.
        target.on_ground = false;
        target.vy = 0.3;
        target.y += 0.3;
        session.sync_actors(std::slice::from_ref(&target));
        let bounced = frames(&mut session);
        assert!(bounced.iter().any(|(id, _)| *id == rel_id));
        assert!(bounced.iter().any(|(id, _)| *id == vel_id));
    }

    #[test]
    fn modern_nametag_uses_optional_component() {
        let hooks = StubHooks { snapshots: vec![] };
        let mut session = modern_session(775);
        session.sync_entities(
            &hooks,
            &[EntityTarget {
                name: "Alex".to_string(),
                x: 0.0,
                y: 64.0,
                z: 0.0,
                yaw: 0.0,
                pitch: 0.0,
                head_yaw: 0.0,
                is_sneaking: false,
                gamemode: 0,
                ping: 0,
            }],
        );
        let sent = frames(&mut session);
        let meta = sent
            .iter()
            .find(|(id, _)| *id == profile::packet_id(775, "entity_metadata").unwrap())
            .expect("entity_metadata sent");
        let mut r = Reader::new(&meta.1);
        let _entity = r.read_varint();
        assert_eq!(r.data[r.pos], 2, "custom_name index");
        r.pos += 1;
        assert_eq!(r.read_varint(), Some(6), "optional_component type, not 5");
        assert_eq!(r.data[r.pos], 1, "Optional presence byte");
    }

    #[test]
    fn player_info_update_gamemode_bitflag_is_0x04() {
        let mut session = modern_session(769);
        session.tab_listed.insert(
            lower("Steve"),
            TabEntry {
                name: "Steve".to_string(),
                gamemode: 0,
                ping: 0,
            },
        );
        session.set_gamemode(1);
        let sent = frames(&mut session);
        let info = sent
            .iter()
            .find(|(id, _)| *id == profile::packet_id(769, "player_info").unwrap())
            .expect("player_info_update sent");
        assert_eq!(info.1[0], wire::PLAYER_INFO_UPDATE_GAME_MODE);
        assert_eq!(info.1[0], 0x04);
        // game_state_change reason 3 follows.
        let gsc = sent
            .iter()
            .find(|(id, _)| *id == profile::packet_id(769, "game_state_change").unwrap())
            .expect("game_state_change sent");
        assert_eq!(gsc.1[0], 3);
    }

    #[test]
    fn legacy_spawn_and_nametag() {
        let hooks = StubHooks { snapshots: vec![] };
        let mut session = JavaSession::new(1, "127.0.0.1:25565".parse().unwrap());
        session.protocol = 340;
        session.username = Some("Steve".to_string());
        session.state = SessionState::Play;
        session.playing = true;
        session.sync_entities(
            &hooks,
            &[EntityTarget {
                name: "Alex".to_string(),
                x: 0.0,
                y: 64.0,
                z: 0.0,
                yaw: 0.0,
                pitch: 0.0,
                head_yaw: 0.0,
                is_sneaking: false,
                gamemode: 0,
                ping: 0,
            }],
        );
        let sent = frames(&mut session);
        assert!(sent
            .iter()
            .any(|(id, _)| *id == wire::S2C_NAMED_ENTITY_SPAWN));
        let meta = sent
            .iter()
            .find(|(id, _)| *id == wire::S2C_ENTITY_METADATA)
            .expect("legacy entity_metadata");
        // Legacy: index 2, type 3 (string), name...
        assert_eq!(meta.1[wire::varint(1_000_000).len()], 2);
        assert_eq!(meta.1[wire::varint(1_000_000).len() + 1], 3);
    }

    /// Hooks that record position forwards and count generating chunk
    /// builds, with cache-only lookups that report "not warm yet".
    struct RecordingHooks {
        snapshots: Vec<PlayerSnapshot>,
        recorded: std::sync::Mutex<Vec<(String, f64, f64, f64)>>,
        generating: std::sync::Mutex<usize>,
        /// Columns the fake prefetch already warmed.
        warm: std::sync::Mutex<HashSet<(i32, i32)>>,
    }

    impl ServerHooks for RecordingHooks {
        fn view_distance(&self) -> i32 {
            1
        }
        fn spawn(&self) -> (f64, f64, f64) {
            (0.5, 5.62, 0.5)
        }
        fn snapshots(&self) -> Vec<PlayerSnapshot> {
            self.snapshots.clone()
        }
        fn update_virtual_position(
            &self,
            name: &str,
            x: f64,
            y: f64,
            z: f64,
            _yaw: f64,
            _pitch: f64,
        ) {
            self.recorded
                .lock()
                .unwrap()
                .push((name.to_string(), x, y, z));
        }
        fn modern_chunk(
            &self,
            _protocol: i32,
            _cx: i32,
            _cz: i32,
        ) -> Option<crate::hooks::ModernChunkData> {
            *self.generating.lock().unwrap() += 1;
            Some(crate::hooks::ModernChunkData {
                data: vec![1u8; 8],
                heightmaps: Vec::new(),
                light: Vec::new(),
            })
        }
        fn try_modern_chunk(
            &self,
            _protocol: i32,
            cx: i32,
            cz: i32,
        ) -> Option<crate::hooks::ModernChunkData> {
            self.warm
                .lock()
                .unwrap()
                .contains(&(cx, cz))
                .then(|| crate::hooks::ModernChunkData {
                    data: vec![2u8; 8],
                    heightmaps: Vec::new(),
                    light: Vec::new(),
                })
        }
    }

    #[test]
    fn position_forwards_on_the_first_tick_after_a_move() {
        // Bedrock viewers interpolate between registry updates, so a
        // Java move must reach the registry on the next tick, not
        // after a 2-tick throttle (which showed up as 100 ms steps).
        let hooks = RecordingHooks {
            snapshots: vec![PlayerSnapshot {
                name: "Steve".to_string(),
                x: 0.5,
                y: 64.0,
                z: 0.5,
                yaw: wire::java_yaw_to_bedrock(0.0),
                pitch: 0.0,
                head_yaw: wire::java_yaw_to_bedrock(0.0),
                is_sneaking: false,
                gamemode: 0,
                ping: 0,
                is_virtual: true,
            }],
            recorded: Default::default(),
            generating: Default::default(),
            warm: Default::default(),
        };
        let mut session = modern_session(775);
        session.api_joined = true;
        session.last_chunk = Some((0, 0));
        session.last_sent_pos = Some([0.5, 64.0, 0.5, 0.0, 0.0]);
        session.tick_count = 10;
        session.last_pos_update_tick = 10;
        session.x = 2.5; // walked 2 blocks since last forward
        session.tick(&hooks, None);
        let recorded = hooks.recorded.lock().unwrap();
        assert_eq!(recorded.len(), 1, "one forward on the first tick");
        assert_eq!(recorded[0].1, 2.5);
    }

    #[test]
    fn stream_chunks_waits_for_warm_payload_instead_of_generating() {
        let hooks = RecordingHooks {
            snapshots: vec![],
            recorded: Default::default(),
            generating: Default::default(),
            warm: Default::default(),
        };
        let mut session = modern_session(775);
        session.api_joined = true;
        session.last_chunk = Some((0, 0));
        session.pending_chunks.push_back((1, 1));
        let deadline = Instant::now() + Duration::from_millis(10);
        session.stream_chunks(&hooks, Some(deadline));
        assert_eq!(*hooks.generating.lock().unwrap(), 0, "no generation on tick");
        assert!(session.sent_chunks.is_empty());
        assert_eq!(
            session.pending_chunks.front(),
            Some(&(1, 1)),
            "cold column stays queued for the prefetch"
        );
        // Liveness: after `COLD_WAIT_TICKS` waits the session falls back to one
        // generating build instead of stalling forever.
        for _ in 0..COLD_WAIT_TICKS + 5 {
            session.stream_chunks(&hooks, Some(Instant::now() + Duration::from_millis(10)));
        }
        assert_eq!(*hooks.generating.lock().unwrap(), 1);
        assert!(session.sent_chunks.contains(&(1, 1)));
    }

    /// Fast flight makes the nearest column the cold one (it is the terrain the
    /// player is flying into). It must not hold back the warm columns behind
    /// it: the old code requeued it at the head and `break`ed, so the whole
    /// batch waited for the prefetch and terrain appeared under the player.
    #[test]
    fn a_cold_column_does_not_block_the_warm_columns_behind_it() {
        let hooks = RecordingHooks {
            snapshots: vec![],
            recorded: Default::default(),
            generating: Default::default(),
            warm: Default::default(),
        };
        hooks.warm.lock().unwrap().insert((1, 0));
        let mut session = modern_session(775);
        session.api_joined = true;
        session.last_chunk = Some((0, 0));
        session.pending_chunks.push_back((0, 0)); // cold, nearest
        session.pending_chunks.push_back((1, 0)); // warm, behind it
        session.stream_chunks(&hooks, Some(Instant::now() + Duration::from_millis(50)));
        assert_eq!(*hooks.generating.lock().unwrap(), 0, "no generation on tick");
        assert!(
            session.sent_chunks.contains(&(1, 0)),
            "the warm column behind the cold one is streamed"
        );
        assert!(!session.sent_chunks.contains(&(0, 0)));
        assert_eq!(
            session.pending_chunks.front(),
            Some(&(0, 0)),
            "the cold column is retried on a later tick"
        );
    }

    #[test]
    fn sync_tab_adds_once_and_removes() {
        let mut session = modern_session(769);
        let targets = vec![TabTarget {
            name: "Steve".to_string(),
            gamemode: 0,
            ping: 0,
        }];
        session.sync_tab(&targets);
        let first = frames(&mut session);
        assert_eq!(first.len(), 1, "one player_info_update add");
        assert_eq!(first[0].1[0], 0x01 | 0x04 | 0x08 | 0x10);
        session.sync_tab(&targets);
        assert!(frames(&mut session).is_empty(), "no duplicate add");
        session.sync_tab(&[]);
        let removed = frames(&mut session);
        assert_eq!(removed.len(), 1);
        assert_eq!(
            removed[0].0,
            profile::packet_id(769, "player_remove").unwrap()
        );
    }

    #[test]
    fn bedrock_display_is_coherent_across_tab_spawn_uuid_and_nametag() {
        // Production flow (`crate::server`): raw Bedrock snapshot ->
        // display ".Alex" -> TAB + spawn + nametag all derive from that
        // display name. UUIDs must match between `player_info_update`
        // and `spawn_entity`, and the nametag must carry the same string.
        use crate::server::{entity_targets_for, tab_targets};
        let hooks = StubHooks {
            snapshots: vec![PlayerSnapshot {
                name: "Alex".to_string(),
                x: 0.5,
                y: 64.0,
                z: 0.5,
                yaw: 0.0,
                pitch: 0.0,
                head_yaw: 0.0,
                is_sneaking: false,
                gamemode: 0,
                ping: 0,
                is_virtual: false, // Bedrock
            }],
        };
        let mut session = modern_session(775);
        session.sent_chunks.insert((0, 0));
        // TAB via `tab_targets`, entity via `entity_targets_for`.
        let tabs = tab_targets(&hooks, None);
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].name, "Alex");
        session.sync_tab(&tabs);
        let entities = entity_targets_for(&hooks, &session, &hooks.snapshots());
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].name, "Alex");
        session.sync_entities(&hooks, &entities);
        let sent = frames(&mut session);
        let expected_uuid = wire::offline_uuid("Alex");
        // player_info_update: flags + count + uuid + name + ...
        let tab = sent
            .iter()
            .find(|(id, _)| *id == profile::packet_id(775, "player_info").unwrap())
            .expect("player_info_update add");
        let mut r = Reader::new(&tab.1);
        let _flags = r.data[r.pos];
        r.pos += 1;
        let _count = r.read_varint();
        let mut tab_uuid = [0u8; 16];
        tab_uuid.copy_from_slice(&r.data[r.pos..r.pos + 16]);
        r.pos += 16;
        assert_eq!(tab_uuid, expected_uuid, "TAB UUID must be offline_uuid(Alex)");
        assert_eq!(r.read_string().as_deref(), Some("Alex"));
        // spawn_entity carries the same UUID.
        let spawn = sent
            .iter()
            .find(|(id, _)| *id == profile::packet_id(775, "spawn_entity").unwrap())
            .expect("spawn_entity");
        let mut sr = Reader::new(&spawn.1);
        let _entity = sr.read_varint();
        let mut spawn_uuid = [0u8; 16];
        spawn_uuid.copy_from_slice(&sr.data[sr.pos..sr.pos + 16]);
        assert_eq!(spawn_uuid, expected_uuid, "spawn UUID must match TAB UUID");
        assert_eq!(spawn_uuid, tab_uuid);
        // Nametag carries the same display string.
        let meta = sent
            .iter()
            .find(|(id, _)| *id == profile::packet_id(775, "entity_metadata").unwrap())
            .expect("entity_metadata nametag");
        assert!(
            meta.1.windows(4).any(|w| w == b"Alex"),
            "nametag must contain Alex: {:?}",
            meta.1
        );
        assert!(
            session.seen_entities.contains_key("alex"),
            "seen key is the display name"
        );
        // A Java snapshot keeps its `.` prefix in the Java view too.
        let hooks_java = StubHooks {
            snapshots: vec![PlayerSnapshot {
                name: "Procatin0".to_string(),
                x: 0.5,
                y: 64.0,
                z: 0.5,
                yaw: 0.0,
                pitch: 0.0,
                head_yaw: 0.0,
                is_sneaking: false,
                gamemode: 0,
                ping: 0,
                is_virtual: true, // Java
            }],
        };
        let tabs = tab_targets(&hooks_java, None);
        assert_eq!(tabs[0].name, ".Procatin0");
        // Observer is Steve, so Procatin0 is a visible target here.
        session.username = Some("Steve".to_string());
        let entities = entity_targets_for(&hooks_java, &session, &hooks_java.snapshots());
        assert_eq!(entities.len(), 1);
        assert_eq!(entities[0].name, ".Procatin0");
    }

    /// Snapshots carry sneak for the Bedrock -> Java flags byte: a
    /// sneaking target spawns with the flags packet and toggling emits
    /// an `entity_metadata` frame carrying `0x02` / `0x00`.
    #[test]
    fn sneaking_target_emits_flags_metadata_modern() {
        let hooks = StubHooks { snapshots: vec![] };
        let mut session = modern_session(775);
        let target = EntityTarget {
            name: "Alex".to_string(),
            x: 0.5,
            y: 64.0,
            z: 0.5,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            is_sneaking: true,
            gamemode: 0,
            ping: 0,
        };
        session.sync_entities(&hooks, &[target.clone()]);
        let sent = frames(&mut session);
        let meta_id = profile::packet_id(775, "entity_metadata").unwrap();
        let metas: Vec<_> = sent
            .iter()
            .filter(|(id, _)| *id == meta_id)
            .collect();
        // Nametag + flags-at-spawn.
        assert_eq!(metas.len(), 2, "nametag + flags: {sent:?}");
        let flags_payload = &metas[1].1;
        let mut r = Reader::new(flags_payload);
        let _entity = r.read_varint();
        assert_eq!(r.data[r.pos], 0, "flags index 0");
        r.pos += 1;
        assert_eq!(r.read_varint(), Some(0), "byte type");
        assert_eq!(r.data[r.pos], 0x02, "sneaking bit");

        // Standing up: one flags packet with 0x00.
        session.sync_entities(
            &hooks,
            &[EntityTarget {
                is_sneaking: false,
                ..target
            }],
        );
        let sent = frames(&mut session);
        assert_eq!(sent.len(), 1, "one flags update: {sent:?}");
        assert_eq!(sent[0].0, meta_id);
        let mut r = Reader::new(&sent[0].1);
        let _entity = r.read_varint();
        r.pos += 1;
        let _type = r.read_varint();
        assert_eq!(r.data[r.pos], 0x00);
    }

    /// Independent head yaw reaches the Java client as `EntityHeadRotation`.
    #[test]
    fn head_yaw_only_change_emits_head_rotation() {
        let hooks = StubHooks { snapshots: vec![] };
        let mut session = modern_session(775);
        let base = EntityTarget {
            name: "Alex".to_string(),
            x: 0.5,
            y: 64.0,
            z: 0.5,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            is_sneaking: false,
            gamemode: 0,
            ping: 0,
        };
        session.sync_entities(&hooks, &[base.clone()]);
        session.take_out();
        session.sync_entities(
            &hooks,
            &[EntityTarget {
                head_yaw: 90.0,
                ..base
            }],
        );
        let sent = frames(&mut session);
        assert_eq!(sent.len(), 1, "one head packet: {sent:?}");
        assert_eq!(
            sent[0].0,
            profile::packet_id(775, "entity_head_rotation").unwrap()
        );
        let mut r = Reader::new(&sent[0].1);
        let _entity = r.read_varint();
        assert_eq!(r.data[r.pos] as i8, 64, "90 degrees -> step 64");
    }

    /// `player_input` shift bit (the 1.21.9+ sneak signal) and
    /// `entity_action` start/stop sneaking (769/770) forward the edge to
    /// the registry hook.
    #[test]
    fn player_input_shift_and_entity_action_forward_sneak() {
        struct SneakHooks {
            sneaks: std::sync::Mutex<Vec<(String, bool)>>,
        }
        impl ServerHooks for SneakHooks {
            fn view_distance(&self) -> i32 {
                1
            }
            fn spawn(&self) -> (f64, f64, f64) {
                (0.5, 5.62, 0.5)
            }
            fn snapshots(&self) -> Vec<PlayerSnapshot> {
                vec![]
            }
            fn update_virtual_sneak(&self, name: &str, sneaking: bool) {
                self.sneaks
                    .lock()
                    .unwrap()
                    .push((name.to_string(), sneaking));
            }
        }
        let hooks = SneakHooks {
            sneaks: Default::default(),
        };

        let mut session = modern_session(775);
        session.own_entity_id = Some(1_000_001);
        // player_input: shift bit set -> sneak on; clear -> sneak off.
        session.handle_player_input(&hooks, &[wire::PLAYER_INPUT_SHIFT]);
        session.handle_player_input(&hooks, &[0x00]);
        assert!(session.is_sneaking == false, "shift cleared last");
        assert_eq!(
            *hooks.sneaks.lock().unwrap(),
            vec![
                ("Steve".to_string(), true),
                ("Steve".to_string(), false),
            ]
        );

        let mut session = modern_session(769);
        session.own_entity_id = Some(1_000_001);
        let mut payload = wire::varint(1_000_001);
        payload.extend_from_slice(&wire::varint(0)); // start_sneaking
        payload.extend_from_slice(&wire::varint(0)); // jumpBoost
        session.handle_entity_action(&hooks, &payload);
        assert!(session.is_sneaking);
    }

    /// The block a Java creative player places comes from the creative slot
    /// they set (`set_creative_slot`) plus the selected hotbar index
    /// (`held_item_slot`): the client never sends the item itself. Before this
    /// the bridge always placed stone.
    #[test]
    fn creative_slot_item_decides_the_placed_block() {
        struct PlaceHooks {
            placed: std::sync::Mutex<Vec<u32>>,
        }
        impl ServerHooks for PlaceHooks {
            fn view_distance(&self) -> i32 {
                1
            }
            fn spawn(&self) -> (f64, f64, f64) {
                (0.5, 5.62, 0.5)
            }
            fn snapshots(&self) -> Vec<PlayerSnapshot> {
                vec![]
            }
            fn block_network_id_for_item(&self, _protocol: i32, item_id: i32) -> Option<u32> {
                (item_id == 5).then_some(0xC0F6_8F2A)
            }
            fn place_block(&self, _x: i32, _y: i32, _z: i32, network_id: u32) -> bool {
                self.placed.lock().unwrap().push(network_id);
                true
            }
        }
        let hooks = PlaceHooks {
            placed: Default::default(),
        };
        let mut session = modern_session(775);
        session.gamemode = 1;

        // set_creative_slot: hotbar slot 36, one item, item id 5.
        let mut creative = wire::short(36);
        creative.extend_from_slice(&wire::varint(1));
        creative.extend_from_slice(&wire::varint(5));
        session.handle_creative_slot(&hooks, &creative);
        session.held_slot = 0;

        // block_place: hand, clicked position (0,0,0), face 1 (top).
        let mut place = wire::varint(0);
        place.extend_from_slice(&wire::position(0, 0, 0));
        place.extend_from_slice(&wire::varint(1));
        session.handle_block_place(&hooks, &place, false);

        assert_eq!(*hooks.placed.lock().unwrap(), vec![0xC0F6_8F2A]);
    }

    /// Q in Java (`PlayerAction` `DROP_ALL_ITEMS` / `DROP_ITEM`): the held
    /// creative stack leaves the hand through the hook, which spawns the
    /// shared item entity, so Java players throw blocks exactly like Bedrock.
    #[test]
    fn drop_action_throws_the_held_block() {
        struct DropHooks {
            dropped: std::sync::Mutex<Vec<(i32, i32)>>,
        }
        impl ServerHooks for DropHooks {
            fn view_distance(&self) -> i32 {
                1
            }
            fn spawn(&self) -> (f64, f64, f64) {
                (0.5, 5.62, 0.5)
            }
            fn snapshots(&self) -> Vec<PlayerSnapshot> {
                vec![]
            }
            fn drop_item(
                &self,
                _protocol: i32,
                item_id: i32,
                count: i32,
                _x: f64,
                _y: f64,
                _z: f64,
                _yaw: f32,
                _pitch: f32,
            ) -> bool {
                self.dropped.lock().unwrap().push((item_id, count));
                true
            }
        }
        let hooks = DropHooks {
            dropped: Default::default(),
        };
        let mut session = modern_session(775);
        session.gamemode = 1;

        // set_creative_slot: hotbar slot 36, a stack of three items, id 5.
        let mut creative = wire::short(36);
        creative.extend_from_slice(&wire::varint(3));
        creative.extend_from_slice(&wire::varint(5));
        session.handle_creative_slot(&hooks, &creative);
        session.held_slot = 0;

        // block_dig: status 3 (DROP_ALL_ITEMS) then 4 (DROP_ITEM).
        for status in [3, 4] {
            let mut drop = wire::varint(status);
            drop.extend_from_slice(&wire::position(0, 0, 0));
            drop.push(0);
            session.handle_block_dig(&hooks, &drop, false);
        }

        assert_eq!(*hooks.dropped.lock().unwrap(), vec![(5, 3), (5, 1)]);
        assert!(session.creative_slots.contains_key(&36));
    }

    /// Vanilla creative breaking sends `START_DESTROY_BLOCK` (status 0) and
    /// never a stop: the server must break immediately. Survival uses
    /// status 2. Requiring status 2 dropped every creative break.
    #[test]
    fn creative_start_dig_breaks_immediately() {
        struct DigHooks {
            digs: std::sync::Mutex<Vec<(i32, i32, i32)>>,
        }
        impl ServerHooks for DigHooks {
            fn view_distance(&self) -> i32 {
                4
            }
            fn spawn(&self) -> (f64, f64, f64) {
                (0.5, 5.62, 0.5)
            }
            fn snapshots(&self) -> Vec<PlayerSnapshot> {
                Vec::new()
            }
            fn break_block(&self, x: i32, y: i32, z: i32) -> bool {
                self.digs.lock().unwrap().push((x, y, z));
                true
            }
            fn drain_block_changes(&self) -> Vec<crate::hooks::BlockChange> {
                Vec::new()
            }
        }

        for (gamemode, status, expected) in [(1, 0, 1usize), (1, 1, 0), (0, 0, 0), (0, 2, 1)] {
            let hooks = DigHooks {
                digs: std::sync::Mutex::new(Vec::new()),
            };
            let mut session = modern_session(775);
            session.gamemode = gamemode;
            session.x = 0.5;
            session.y = 4.62;
            session.z = 0.5;
            let mut payload = wire::varint(status);
            // Modern wire carries canonical block Y (no +64 offset).
            payload.extend_from_slice(&wire::position(0, 4, 0));
            payload.extend_from_slice(&[1u8]); // face
            payload.extend_from_slice(&wire::varint(0)); // sequence
            session.handle_block_dig(&hooks, &payload, false);
            assert_eq!(
                hooks.digs.lock().unwrap().len(),
                expected,
                "gamemode={gamemode} status={status}"
            );
        }
    }

    #[test]
    fn yaw_wrap_does_not_freeze_movement_or_rubberband() {
        struct SyncHooks {
            snapshot: std::sync::Mutex<PlayerSnapshot>,
        }
        impl ServerHooks for SyncHooks {
            fn view_distance(&self) -> i32 {
                4
            }
            fn spawn(&self) -> (f64, f64, f64) {
                (0.5, 64.0, 0.5)
            }
            fn snapshots(&self) -> Vec<PlayerSnapshot> {
                vec![self.snapshot.lock().unwrap().clone()]
            }
            fn get_snapshot(&self, name: &str) -> Option<PlayerSnapshot> {
                let s = self.snapshot.lock().unwrap();
                s.name.eq_ignore_ascii_case(name).then(|| s.clone())
            }
            fn update_virtual_position(
                &self,
                _name: &str,
                x: f64,
                y: f64,
                z: f64,
                yaw: f64,
                pitch: f64,
            ) {
                let mut s = self.snapshot.lock().unwrap();
                s.x = x;
                s.y = y;
                s.z = z;
                s.yaw = yaw;
                s.pitch = pitch;
                s.head_yaw = yaw;
            }
        }

        let hooks = SyncHooks {
            snapshot: std::sync::Mutex::new(PlayerSnapshot {
                name: "Steve".to_string(),
                x: 0.5,
                y: 64.0,
                z: 0.5,
                yaw: 0.0,
                pitch: 0.0,
                head_yaw: 0.0,
                is_sneaking: false,
                gamemode: 0,
                ping: 0,
                is_virtual: true,
            }),
        };
        let mut session = modern_session(775);
        session.api_joined = true;
        session.last_chunk = Some((0, 0));
        session.last_sent_pos = Some([0.5, 64.0, 0.5, 0.0, 0.0]);
        session.last_pos_update_tick = 0;

        // Turn across ±180 and beyond into cumulative Java angles (-180, 190, 405, -270).
        let pos_look_id = profile::packet_id(775, "sb_position_look").unwrap();
        let position_id = profile::packet_id(775, "position").unwrap();
        for (step, raw_yaw) in [-180.0f32, 190.0, 405.0, -270.0].into_iter().enumerate() {
            let x = 0.5 + (step + 1) as f64;
            let mut payload = Vec::new();
            payload.extend_from_slice(&wire::double(x));
            payload.extend_from_slice(&wire::double(64.0));
            payload.extend_from_slice(&wire::double(0.5));
            payload.extend_from_slice(&wire::float(raw_yaw));
            payload.extend_from_slice(&wire::float(0.0));
            session.handle_modern_play(&hooks, pos_look_id, &payload);
            // Step through ticks including `tick_count % 10 == 7` where sync_teleport runs.
            for _ in 0..10 {
                session.tick(&hooks, None);
            }
            assert!((session.x - x).abs() < 0.001, "step {step} rubberbanded");
            assert!(
                (hooks.snapshot.lock().unwrap().x - x).abs() < 0.001,
                "step {step} movement frozen by false pending teleport"
            );
            let sent = frames(&mut session);
            assert!(
                !sent.iter().any(|(id, _)| *id == position_id),
                "unexpected backwards teleport packet at yaw {raw_yaw}: {sent:?}"
            );
        }
    }

    #[test]
    fn teleport_ignores_stale_moves_until_confirmed() {
        struct TpHooks;
        impl ServerHooks for TpHooks {
            fn view_distance(&self) -> i32 {
                4
            }
            fn spawn(&self) -> (f64, f64, f64) {
                (0.5, 64.0, 0.5)
            }
            fn snapshots(&self) -> Vec<PlayerSnapshot> {
                Vec::new()
            }
        }
        let hooks = TpHooks;
        let mut session = modern_session(775);
        session.last_chunk = Some((0, 0));
        session.teleport(&hooks, 100.5, 70.0, -50.5, Some(90.0), Some(15.0));
        let expected_tp = session.teleport_id;

        let pos_look_id = profile::packet_id(775, "sb_position_look").unwrap();
        let mut stale = Vec::new();
        stale.extend_from_slice(&wire::double(1.5));
        stale.extend_from_slice(&wire::double(64.0));
        stale.extend_from_slice(&wire::double(2.5));
        stale.extend_from_slice(&wire::float(0.0));
        stale.extend_from_slice(&wire::float(0.0));
        session.handle_modern_play(&hooks, pos_look_id, &stale);
        assert_eq!((session.x, session.y, session.z), (100.5, 70.0, -50.5));

        let confirm_id = profile::packet_id(775, "teleport_confirm").unwrap();
        session.handle_modern_play(&hooks, confirm_id, &wire::varint(expected_tp));
        assert!(session.pending_teleport.is_none());

        let mut after = Vec::new();
        after.extend_from_slice(&wire::double(101.0));
        after.extend_from_slice(&wire::double(70.0));
        after.extend_from_slice(&wire::double(-50.5));
        after.extend_from_slice(&wire::float(90.0));
        after.extend_from_slice(&wire::float(15.0));
        session.handle_modern_play(&hooks, pos_look_id, &after);
        assert_eq!(session.x, 101.0);
    }

    #[test]
    fn unloading_chunk_despawns_entity_instead_of_orphaning_client() {
        let hooks = StubHooks { snapshots: vec![] };
        let mut session = modern_session(775);
        session.sent_chunks.insert((0, 0));
        session.sent_chunks.insert((3, 0));
        session.last_chunk = Some((0, 0));
        let target = EntityTarget {
            name: "Procatin0".to_string(),
            x: 50.5,
            y: 64.0,
            z: 2.5,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 90.0,
            is_sneaking: false,
            gamemode: 0,
            ping: 0,
        };
        session.sync_entities(&hooks, std::slice::from_ref(&target));
        let spawn = frames(&mut session);
        // Spawn packet carries independent head_yaw (90 deg -> byte 64).
        let spawn_id = profile::packet_id(775, "spawn_entity").unwrap();
        let sp = spawn.iter().find(|(id, _)| *id == spawn_id).unwrap();
        let mut r = Reader::new(&sp.1);
        let _entity = r.read_varint();
        r.pos += 16; // uuid
        r.read_varint(); // type
        r.pos += 24 + 1; // xyz + lp_vec3(0)
        assert_eq!(r.data[r.pos + 2] as i8, wire::angle(90.0) as i8);

        // Move far enough to unload chunk (3, 0): seen_entities must keep it
        // until sync_entities emits entity_destroy.
        session.x = -128.0;
        session.z = 0.0;
        session.request_chunks(&hooks);
        assert!(session.seen_entities.contains_key("procatin0"));
        assert!(!session.has_sent_chunk(3, 0));
        session.sync_entities(&hooks, &[]);
        let sent = frames(&mut session);
        let destroy_id = profile::packet_id(775, "entity_destroy").unwrap();
        assert!(
            sent.iter().any(|(id, _)| *id == destroy_id),
            "expected entity_destroy after chunk unload: {sent:?}"
        );
        assert!(!session.seen_entities.contains_key("procatin0"));
    }

    #[test]
    fn bedrock_slow_moves_accumulate_without_quantization_drift() {
        let hooks = StubHooks { snapshots: vec![] };
        let mut session = modern_session(775);
        let rel_id = profile::packet_id(775, "rel_entity_move").unwrap();
        let tp_id = profile::packet_id(775, "entity_teleport").unwrap();
        let mut target = EntityTarget {
            name: "Procatin0".to_string(),
            x: 10.0,
            y: 64.0,
            z: 10.0,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            is_sneaking: false,
            gamemode: 0,
            ping: 0,
        };
        session.sync_entities(&hooks, std::slice::from_ref(&target));
        session.take_out();

        // 4096 tiny steps of 1e-4 blocks = 0.4096 blocks total.
        // Old code discarded every step <= 0.0001 and left the entity at 10.0!
        for i in 1..=4096 {
            target.x = 10.0 + (i as f64) * 0.0001;
            session.sync_entities(&hooks, std::slice::from_ref(&target));
        }
        let sent = frames(&mut session);
        let mut client_x = 10.0;
        for (id, payload) in &sent {
            if *id == rel_id {
                let mut r = Reader::new(payload);
                let _e = r.read_varint();
                let dx = i16::from_be_bytes([r.data[r.pos], r.data[r.pos + 1]]);
                client_x += (dx as f64) / 4096.0;
            }
        }
        assert!(
            (client_x - target.x).abs() < 1.0 / 4096.0,
            "client_x={client_x} drifted from target.x={}",
            target.x
        );

        // Moving exactly +8.0 on X would overflow i16::MAX (+32767); must teleport.
        target.x += 8.0;
        session.sync_entities(&hooks, std::slice::from_ref(&target));
        let tp = frames(&mut session);
        assert!(
            tp.iter().any(|(id, _)| *id == tp_id),
            "expected entity_teleport for 8.0-block jump: {tp:?}"
        );
    }
}
