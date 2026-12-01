use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use bedrock_protocol::binary::{CodecError, Reader, Writer};
use bedrock_protocol::{
    AddActorPacket, AddItemActorPacket, AddPlayerPacket, AvailableCommandsPacket, BlockPos,
    BossBarColor, BossBarOverlay, BossEventPacket, ChunkRadiusUpdatedPacket, TakeItemActorPacket,
    CommandRequestPacket, CommandSpec, DisconnectPacket, LevelChunkPacket, LoginPacket,
    MetadataEntry, MetadataValue, MoveActorAbsolutePacket, MoveActorDeltaPacket, MovePlayerPacket,
    NetworkChunkPublisherUpdatePacket,
    NetworkSettingsPacket, Packet, PacketBatch, PacketViolationWarningPacket, PlayStatusPacket,
    PlayerAuthInputPacket, PlayerListEntry, PlayerListPacket, RemoveActorPacket,
    RequestAbilityPacket, RequestChunkRadiusPacket, RequestNetworkSettingsPacket,
    ResourcePackClientResponsePacket, ResourcePackStackPacket, ResourcePacksInfoPacket,
    SetActorDataPacket, SetPlayerGameTypePacket, SetSpawnPositionPacket, SkinData,
    StartGamePacket, ActorEventPacket, InventoryContentPacket, InventorySlotPacket,
    InventoryTransactionPacket, ItemStack, RemoveObjectivePacket, PlayerActionPacket,
    BlockPickRequestPacket, ActorPickRequestPacket, EmotePacket, PlayerSkinPacket,
    RespawnPacket, ACTION_RESPAWN,
    SetDifficultyPacket, SetDisplayObjectivePacket, SetHealthPacket,
    ModalFormRequestPacket, ModalFormResponsePacket,
    SetScorePacket, SetScoreboardIdentityPacket, SetTitlePacket, TextPacket, TransactionData, TransferPacket, UpdateAbilitiesPacket,
    UpdatePlayerGameTypePacket, Vector3f,
};
use bedrock_protocol::packets::actor_event::{EVENT_DEATH_ANIMATION, EVENT_HURT};
use bedrock_protocol::packets::inventory_transaction::{
    ACTION_CLICK_AIR, ACTION_CLICK_BLOCK, UseItemData,
};
use bedrock_protocol::packets::player_auth_input::{
    has_input_flag, parse_block_actions_result, parse_input_flags, PlayerBlockAction,
    BLOCK_ACTION_ABORT_BREAK,
    BLOCK_ACTION_CONTINUE_DESTROY, BLOCK_ACTION_CRACK_BREAK, BLOCK_ACTION_PREDICT_DESTROY,
    BLOCK_ACTION_START_BREAK, BLOCK_ACTION_STOP_BREAK, INPUT_FLAG_MISSED_SWING,
    INPUT_FLAG_PERFORM_BLOCK_ACTIONS,
    INPUT_FLAG_START_FLYING, INPUT_FLAG_START_GLIDING, INPUT_FLAG_START_JUMPING,
    INPUT_FLAG_START_SNEAKING, INPUT_FLAG_START_SPRINTING, INPUT_FLAG_START_SWIMMING,
    INPUT_FLAG_STOP_FLYING, INPUT_FLAG_STOP_GLIDING, INPUT_FLAG_STOP_SNEAKING,
    INPUT_FLAG_STOP_SPRINTING, INPUT_FLAG_STOP_SWIMMING,
};
use bedrock_protocol::packets::level_event::{
    level_event_wire_at as level_packet_wire_at, LEVEL_EVENT_BLOCK_START_BREAK,
    LEVEL_EVENT_BLOCK_STOP_BREAK, LEVEL_EVENT_PACKET_ID, LEVEL_EVENT_PARTICLE_DESTROY_BLOCK,
    LEVEL_EVENT_SOUND_DOOR,
};
use bedrock_protocol::packets::level_sound_event::{
    level_sound_actor_event_wire, level_sound_event_wire, LEVEL_SOUND_EVENT_PACKET_ID,
    LEVEL_SOUND_FALL_BIG,
    LEVEL_SOUND_FALL_SMALL, LEVEL_SOUND_LAND, LEVEL_SOUND_PLACE, LEVEL_SOUND_POWER_OFF,
    LEVEL_SOUND_POWER_ON,
};
use bedrock_protocol::packets::player_list::uuid_from_str;
use bedrock_world::{block_id::AIR, FlatGenerator, WorldGenerator};
use parking_lot::{Mutex, RwLock};
use php_plugin_bridge::{
    BlockBreakEvent, BlockPlaceEvent, BossBarData, CommandSender, EntityDamageByChildEntityEvent,
    EntityDamageByEntityEvent, EntityDamageEvent, Event, MoveLocation, PlayerChatEvent,
    PlayerCommandPreprocessEvent, PlayerContext, PlayerDeathEvent, PlayerInteractEvent,
    PlayerJoinEvent, PlayerMoveEvent, PlayerQuitEvent, PlayerRespawnEvent, PhpCommandInfo,
    PluginAction, PluginManager, CAUSE_BLOCK_EXPLOSION, CAUSE_CUSTOM, CAUSE_ENTITY_ATTACK,
    CAUSE_ENTITY_EXPLOSION, CAUSE_FALL, CAUSE_PROJECTILE,
};
use thiserror::Error;
use tracing::{debug, error, info, warn};

use crate::bossbar::{BossBar, BossBarManager, DiverseBossBar};
use crate::command::{
    CommandAction, CommandSource, OnlinePlayer, TitleAction, WeatherState, DEFAULT_WEATHER_TICKS,
};
use crate::effects::{self, PotionEffect};
use crate::identity::parse_login_identity;
use crate::inventory::{
    PlayerInventory, WINDOW_ID_ARMOR, WINDOW_ID_CURSOR, WINDOW_ID_INVENTORY, WINDOW_ID_OFFHAND,
};
use crate::fluid;
use crate::physics;
use crate::plugin_host::PlayerRegistry;
use crate::scoreboard::{PacketBytes as ScoreboardPacketBytes, Scoreboard};
use crate::static_packets::StaticPackets;
use crate::world_state::{BlockChange, WorldState, WORLD_MAX_Y, WORLD_MIN_Y};
use java_bridge::display::bedrock_view_display_name;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("Protocol codec error: {0}")]
    Codec(#[from] CodecError),
    #[error("Unexpected packet for state {state:?}: packet_id=0x{packet_id:02X}")]
    UnexpectedPacket {
        state: SessionState,
        packet_id: u32,
    },
    #[error("Unsupported client protocol: {0}")]
    UnsupportedProtocol(u32),
    #[error("Session is disconnected")]
    Disconnected,
}

/// Player eye height above the feet (Human::getOffsetPosition, 1.62 in InGamePacketHandler).
pub const EYE_HEIGHT: f32 = 1.62;
/// Entity metadata flags (bits of DATA_FLAGS long).
pub const FLAG_SNEAKING: i64 = 1 << 1;
pub const FLAG_SPRINTING: i64 = 1 << 3;
pub const FLAG_GLIDING: i64 = 1 << 32;
pub const FLAG_SWIMMING: i64 = 1 << 57;
pub const FLAG_CAN_CLIMB: i64 = 1 << 19;
pub const FLAG_HAS_COLLISION: i64 = 1 << 48;
pub const FLAG_AFFECTED_BY_GRAVITY: i64 = 1 << 49;

/// How long a session may sit in PreSpawn without `0x71` before the server
/// forces `PLAYER_SPAWN` anyway (Bedrock 1.26 clients that only send
/// `RequestChunkRadius` / `PlayerAuthInput`).
///
/// Kept for diagnostics only (`is_prespawn_timed_out`): PocketMine has no
/// prespawn-timeout spawn — a Bedrock session simply awaits
/// `RequestChunkRadius`, the chunk-streaming terrain threshold
/// (`notifyTerrainReady`), then `0x71`. No forcing path uses this any more.
pub const PRESPAWN_SPAWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// `YmlServerProperties::CHUNK_SENDING_PER_TICK` (default 4): how many
/// `LevelChunk` packets one `Player::doChunkRequests()` pass sends.
pub const CHUNK_SENDING_PER_TICK: usize = 4;

/// Columns requested from the generation pipeline per session per tick, ahead
/// of the [`CHUNK_SENDING_PER_TICK`] that can be sent. Keeps the pipeline ahead
/// of the stream without flooding it after a teleport.
pub const CHUNK_PREFETCH_PER_TICK: usize = 24;

/// One `Player::doChunkRequests()` pass, split so the tick can build packets
/// outside the sessions lock and never generate terrain on its thread.
#[derive(Default)]
pub struct ChunkRequestPlan {
    /// `NetworkChunkPublisherUpdate` for an ordering pass that changed the
    /// loaded window.
    pub publisher_update: Option<OutgoingPacket>,
    /// Columns this pass would stream (at most [`CHUNK_SENDING_PER_TICK`]).
    pub columns: Vec<(i32, i32)>,
    /// Columns to hand to the generation pipeline: `columns` plus lookahead.
    pub prefetch: Vec<(i32, i32)>,
    /// Packets built from already-generated columns (filled by the manager,
    /// or synchronously by [`PlayerSession::do_chunk_requests`]).
    pub ready: Vec<(i32, i32, LevelChunkPacket)>,
}

/// `YmlServerProperties::CHUNK_SENDING_SPAWN_RADIUS` (default 4): the
/// chunk radius feeding the terrain-ready spawn threshold
/// (`min(viewDistance, radius) ** 2 * pi`).
pub const CHUNK_SENDING_SPAWN_RADIUS: i32 = 4;

/// `UpdateBlockPacket` id (Fase 2, Java -> Bedrock).
///
/// NOTE: this is `0x15` (21), *not* `0x0B`. `0x0B` is `StartGamePacket`
/// (see `data/protocol_info.json`: `"UpdateBlockPacket": 21`,
/// `"StartGamePacket": 11`); sending `0x0B` here would make the client
/// try to parse a StartGame. The plan's "0x0B" label is that mix-up.
pub const UPDATE_BLOCK_PACKET_ID: u32 = 0x15;
/// Update flags for `UpdateBlockPacket` as sent by PocketMine's
/// `World::createBlockUpdatePackets` (`UpdateBlockPacket::FLAG_NETWORK`).
pub const UPDATE_BLOCK_FLAGS_NETWORK: u32 = 0b0010;
/// Data layer as sent by PocketMine (`UpdateBlockPacket::DATA_LAYER_NORMAL`).
pub const UPDATE_BLOCK_DATA_LAYER_NORMAL: u32 = 0;

/// `World::actuallyDoTick()`'s `$changedBlocks` flush threshold: above this
/// many edits in a single chunk, PocketMine stops sending per-block
/// `UpdateBlockPacket`s and resends the whole `LevelChunk`
/// (`Player::onChunkChanged`) instead. Same resulting world, far fewer packets.
pub const CHUNK_RESEND_THRESHOLD: usize = 512;

/// An actor sound: a `LevelSoundEventPacket` carrying the actor's network type
/// and runtime id (`EntityShortFallSound`, `EntityLongFallSound`, ...).
///
/// PocketMine's `Entity::broadcastSound()` sends to `$this->hasSpawned`, i.e.
/// the entity's **viewers** and not the entity itself (a player hears their own
/// landing through the client's local prediction). `SessionManager` reproduces
/// that recipient rule when it flushes these.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorSound {
    pub sound: String,
    pub extra_data: i32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// `$entity::getNetworkTypeId()`.
    pub entity_type: &'static str,
    /// `Entity::getId()`: the runtime id the viewers know.
    pub actor_unique_id: i64,
}

/// Ticks between periodic `SetTimePacket` broadcasts to Bedrock
/// clients (20 ticks = 1 second at 20 TPS). Clients advance the sun
/// locally between packets, so 1 Hz keeps them in lock-step with the
/// server clock without a packet per tick; jumps (`/time set`) are
/// broadcast immediately instead of waiting for this interval.
pub const TIME_BROADCAST_INTERVAL_TICKS: i32 = 20;

/// `UpdateBlockPacket` (0x15) wire bytes for one block.
///
/// Layout mirrors PocketMine's `UpdateBlockPacket::encodePayload`
/// (`target/BedrockProtocol/src/UpdateBlockPacket.php`): packet id (var_u32),
/// `BlockPosition` (signed var_i32 x/y/z), runtime block id (**unsigned**
/// var_u32 — unlike the LevelChunk palette, which uses zigzag var_i32),
/// flags (unsigned var_u32, [`UPDATE_BLOCK_FLAGS_NETWORK`]) and data layer
/// (unsigned var_u32, [`UPDATE_BLOCK_DATA_LAYER_NORMAL`]).
///
/// The previous layout used a zigzag id plus a single flags byte and no data
/// layer, so a real Bedrock client could not decode the packet (wrong block
/// id, truncated tail) and the break was invisible to every other Bedrock
/// viewer. `World::createBlockUpdatePackets` additionally sends a
/// `BlockActorDataPacket` for container tiles; this port has no tiles, so
/// there is nothing to add here.
pub fn update_block_wire(x: i32, y: i32, z: i32, block_id: u32) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(UPDATE_BLOCK_PACKET_ID);
    BlockPos::new(x, y, z).write(&mut writer);
    writer.write_var_u32(block_id);
    writer.write_var_u32(UPDATE_BLOCK_FLAGS_NETWORK);
    writer.write_var_u32(UPDATE_BLOCK_DATA_LAYER_NORMAL);
    writer.into_bytes().to_vec()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Connected,
    ResourcePacks,
    ResourcePackStack,
    PreSpawn,
    InGame,
    Disconnected,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OutgoingPacket {
    NetworkSettings(NetworkSettingsPacket),
    PlayStatus(PlayStatusPacket),
    ResourcePacksInfo(ResourcePacksInfoPacket),
    ResourcePackStack(ResourcePackStackPacket),
    StartGame(StartGamePacket),
    SetSpawnPosition(SetSpawnPositionPacket),
    NetworkChunkPublisherUpdate(NetworkChunkPublisherUpdatePacket),
    ChunkRadiusUpdated(ChunkRadiusUpdatedPacket),
    LevelChunk(LevelChunkPacket),
    Disconnect(DisconnectPacket),
    SetPlayerGameType(SetPlayerGameTypePacket),
    UpdatePlayerGameType(UpdatePlayerGameTypePacket),
    UpdateAbilities(UpdateAbilitiesPacket),
    Text(TextPacket),
    SetTitle(SetTitlePacket),
    Transfer(TransferPacket),
    AddPlayer(AddPlayerPacket),
    /// `Entity::sendSpawnPacket()` for non-player actors (falling blocks).
    AddActor(AddActorPacket),
    /// `ItemEntity::sendSpawnPacket()` (`AddItemActorPacket`).
    AddItemActor(AddItemActorPacket),
    /// `onPickUpItem`: the taker consumed an item entity.
    TakeItemActor(TakeItemActorPacket),
    PlayerList(PlayerListPacket),
    SetActorData(SetActorDataPacket),
    MoveActorAbsolute(MoveActorAbsolutePacket),
    MoveActorDelta(MoveActorDeltaPacket),
    RemoveActor(RemoveActorPacket),
    RemoveObjective(RemoveObjectivePacket),
    SetDisplayObjective(SetDisplayObjectivePacket),
    SetScore(SetScorePacket),
    SetScoreboardIdentity(SetScoreboardIdentityPacket),
    /// `BossEventPacket` (0x4A): Bedrock boss bars (apiBossBar).
    BossEvent(BossEventPacket),
    /// `ModalFormRequestPacket` (0x64): `Player::sendForm()`.
    ModalFormRequest(ModalFormRequestPacket),
    RawWire(Vec<u8>),
}

impl OutgoingPacket {
    pub fn packet_id(&self) -> u32 {
        match self {
            Self::NetworkSettings(p) => p.packet_id(),
            Self::PlayStatus(p) => p.packet_id(),
            Self::ResourcePacksInfo(p) => p.packet_id(),
            Self::ResourcePackStack(p) => p.packet_id(),
            Self::StartGame(p) => p.packet_id(),
            Self::SetSpawnPosition(p) => p.packet_id(),
            Self::NetworkChunkPublisherUpdate(p) => p.packet_id(),
            Self::ChunkRadiusUpdated(p) => p.packet_id(),
            Self::LevelChunk(p) => p.packet_id(),
            Self::Disconnect(p) => p.packet_id(),
            Self::SetPlayerGameType(p) => p.packet_id(),
            Self::UpdatePlayerGameType(p) => p.packet_id(),
            Self::UpdateAbilities(p) => p.packet_id(),
            Self::Text(p) => p.packet_id(),
            Self::SetTitle(p) => p.packet_id(),
            Self::Transfer(p) => p.packet_id(),
            Self::AddPlayer(p) => p.packet_id(),
            Self::AddActor(p) => p.packet_id(),
            Self::AddItemActor(p) => p.packet_id(),
            Self::TakeItemActor(p) => p.packet_id(),
            Self::PlayerList(p) => p.packet_id(),
            Self::SetActorData(p) => p.packet_id(),
            Self::MoveActorAbsolute(p) => p.packet_id(),
            Self::MoveActorDelta(p) => p.packet_id(),
            Self::RemoveActor(p) => p.packet_id(),
            Self::RemoveObjective(p) => p.packet_id(),
            Self::SetDisplayObjective(p) => p.packet_id(),
            Self::SetScore(p) => p.packet_id(),
            Self::SetScoreboardIdentity(p) => p.packet_id(),
            Self::BossEvent(p) => p.packet_id(),
            Self::ModalFormRequest(p) => p.packet_id(),
            Self::RawWire(bytes) => {
                let mut reader = Reader::new(bytes);
                reader.read_var_u32().unwrap_or(0) & 0x3FF
            }
        }
    }

    pub fn encode(&self, writer: &mut Writer) -> Result<(), CodecError> {
        match self {
            Self::NetworkSettings(p) => p.encode(writer),
            Self::PlayStatus(p) => p.encode(writer),
            Self::ResourcePacksInfo(p) => p.encode(writer),
            Self::ResourcePackStack(p) => p.encode(writer),
            Self::StartGame(p) => p.encode(writer),
            Self::SetSpawnPosition(p) => p.encode(writer),
            Self::NetworkChunkPublisherUpdate(p) => p.encode(writer),
            Self::ChunkRadiusUpdated(p) => p.encode(writer),
            Self::LevelChunk(p) => p.encode(writer),
            Self::Disconnect(p) => p.encode(writer),
            Self::SetPlayerGameType(p) => p.encode(writer),
            Self::UpdatePlayerGameType(p) => p.encode(writer),
            Self::UpdateAbilities(p) => p.encode(writer),
            Self::Text(p) => p.encode(writer),
            Self::SetTitle(p) => p.encode(writer),
            Self::Transfer(p) => p.encode(writer),
            Self::AddPlayer(p) => p.encode(writer),
            Self::AddActor(p) => p.encode(writer),
            Self::AddItemActor(p) => p.encode(writer),
            Self::TakeItemActor(p) => p.encode(writer),
            Self::PlayerList(p) => p.encode(writer),
            Self::SetActorData(p) => p.encode(writer),
            Self::MoveActorAbsolute(p) => p.encode(writer),
            Self::MoveActorDelta(p) => p.encode(writer),
            Self::RemoveActor(p) => p.encode(writer),
            Self::RemoveObjective(p) => p.encode(writer),
            Self::SetDisplayObjective(p) => p.encode(writer),
            Self::SetScore(p) => p.encode(writer),
            Self::SetScoreboardIdentity(p) => p.encode(writer),
            Self::BossEvent(p) => p.encode(writer),
            Self::ModalFormRequest(p) => p.encode(writer),
            Self::RawWire(bytes) => {
                writer.write_bytes(bytes);
                Ok(())
            }
        }
    }

    pub fn to_bytes(&self) -> Result<bytes::Bytes, CodecError> {
        let mut writer = Writer::new();
        self.encode(&mut writer)?;
        Ok(writer.into_bytes())
    }
}

impl From<ScoreboardPacketBytes> for OutgoingPacket {
    fn from(packet: ScoreboardPacketBytes) -> Self {
        match packet {
            ScoreboardPacketBytes::RemoveObjective(p) => Self::RemoveObjective(p),
            ScoreboardPacketBytes::SetDisplayObjective(p) => Self::SetDisplayObjective(p),
            ScoreboardPacketBytes::SetScore(p) => Self::SetScore(p),
            ScoreboardPacketBytes::SetScoreboardIdentity(p) => Self::SetScoreboardIdentity(p),
        }
    }
}

/// PM `SurvivalBlockBreakHandler` state (src/player/SurvivalBlockBreakHandler.php):
/// everything the per-tick `update()` needs. `break_speed` is progress
/// percentage per game tick; `break_progress` accumulates it; the handler
/// breaks the block at `progress >= 1.0` (PM `update()` return).
#[derive(Debug, Clone, PartialEq)]
pub struct BreakHandlerState {
    /// Target block position.
    pub pos: (i32, i32, i32),
    /// Currently targeted face (`setTargetedFace` on CRACK_BREAK).
    pub targeted_face: i32,
    /// Calculated progress per tick (`calculateBreakProgressPerTick`).
    pub break_speed: f32,
    /// Accumulated break progress `0.0..=1.0`.
    pub break_progress: f32,
    /// FX ticker (`$this->fxTicker++ % fxTickInterval === 0`).
    pub fx_ticker: u32,
    /// PM `$maxPlayerDistance` (constructor arg passed by `attackBlock`).
    pub max_player_distance: i32,
}

/// A dynamic container opened with `ContainerOpenPacket` (0x2E), port of
/// PocketMine `Player::openInventory` for block inventories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenContainer {
    /// Client container id (10 = crafting table, 16 = anvil in BDS).
    pub window_id: u8,
    /// Bedrock `ContainerType` byte sent in `ContainerOpenPacket`
    /// (`CONTAINER_TYPE_WORKBENCH`, `CONTAINER_TYPE_ANVIL`, ...).
    pub container_type: u8,
    /// Block position of the container block.
    pub position: (i32, i32, i32),
    /// Inventory kind: `crafting_table` or `anvil`.
    pub kind: String,
}

pub struct PlayerSession {
    pub session_id: u64,
    pub client_addr: SocketAddr,
    pub state: SessionState,
    pub protocol_version: u32,
    pub username: String,
    pub xuid: String,
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub position: Vector3f,
    pub pitch: f32,
    pub yaw: f32,
    /// Independent head yaw (`PlayerAuthInputPacket.headYaw`), Bedrock
    /// canonical `[0, 360)`. The body yaw/pitch above drive movement;
    /// head yaw drives `EntityMetadata` head packets to Java viewers.
    pub head_yaw: f32,
    pub gamemode: i32,
    pub is_flying: bool,
    pub chunk_radius: i32,
    pub max_view_distance: i32,
    pub sent_chunks: HashSet<(i32, i32)>,
    pub compression_enabled: bool,
    /// When true (set by teleport()), ignore client-reported position in
    /// PlayerAuthInput until the client confirms the server's position.
    /// Matches PocketMine's `forceMoveSync` to prevent desync after /tp.
    pub force_move_sync: bool,
    pub generator: Arc<dyn WorldGenerator>,
    /// Shared world state (terrain + plugin edits).
    pub world: Arc<WorldState>,
    /// Plugin runtime, when PHP plugins are loaded.
    pub plugins: Option<Arc<PluginManager>>,
    /// Player name registry used by the PHP host bridge.
    pub registry: Option<Arc<PlayerRegistry>>,
    /// Operators, used when building player snapshots.
    pub ops: Arc<RwLock<HashSet<String>>>,
    /// Bedrock UUID used in AddPlayer / PlayerList.
    pub uuid: [u8; 16],
    /// Current skin (PM `Human::$skin`). Starts as the placeholder Steve and
    /// is replaced by a validated `PlayerSkinPacket`.
    pub skin: SkinData,
    /// `InGamePacketHandler::$lastRequestedFullSkinId`: suppresses the skin
    /// echo loop clients cause after receiving a different skin.
    pub last_skin_full_id: String,
    /// The skin changed and every online player must receive a
    /// `PlayerSkinPacket` (`Human::sendSkin()`).
    pub pending_skin_update: bool,
    /// PLAYER_SPAWN has been sent and doFirstSpawn completed.
    pub spawned: bool,
    /// `NetworkSession::notifyTerrainReady()` has fired: `PLAYER_SPAWN` was
    /// sent and the session is in the SpawnResponse phase, awaiting
    /// `SetLocalPlayerAsInitialized` (`0x71`) before `doFirstSpawn`.
    pub terrain_ready: bool,
    /// `Player::$viewDistance !== -1`: the client sent `RequestChunkRadius`
    /// (`Player::setViewDistance`). Until then no chunks stream.
    pub view_distance_received: bool,
    /// `Player::$spawnThreshold`: chunks sent from spawn before
    /// `notifyTerrainReady` fires (`(min(viewDistance, 4) ** 2) * pi`).
    pub spawn_threshold: i32,
    /// `Player::$spawnChunkLoadCount`: chunks sent since spawn, `0..threshold`;
    /// `-1` once the threshold fired (never re-fired).
    pub spawn_chunk_load_count: i32,
    /// `Player::$nextChunkOrderRun`: `doChunkRequests` passes until the next
    /// `orderChunks()` run; `i32::MAX` means "not scheduled".
    pub next_chunk_order_run: i32,
    /// Pending chunk coordinates to stream, populated on `orderChunks()`.
    pub chunk_load_queue: Vec<(i32, i32)>,
    /// When PreSpawn was entered (`pub` for tests); `None` once spawned.
    pub prespawn_started_at: Option<std::time::Instant>,
    /// A move happened and must be broadcast to viewers by the manager.
    pub pending_move_broadcast: bool,
    /// Entity flags changed and must be broadcast to viewers by the manager.
    pub pending_data_broadcast: bool,
    /// A first spawn happened and must be broadcast by the manager.
    pub pending_spawn_broadcast: bool,
    /// Sessions that have spawned this player (Entity::hasSpawned).
    pub viewers: HashSet<u64>,
    /// Players this session hides (Player::hiddenPlayers -> canSee).
    pub hidden_players: HashSet<u64>,
    /// Movement toggles driven by PlayerAuthInputFlags.
    pub is_sneaking: bool,
    pub is_sprinting: bool,
    pub is_swimming: bool,
    pub is_gliding: bool,
    /// Last decoded PlayerAuthInput flag mask, for edge detection.
    pub last_input_flags: u128,
    /// Length of the last `PlayerAuthInputPacket::input_data` tail, for the
    /// "auth_input tail len=…" tail-shape diagnostic (fires on change only).
    pub last_input_len: usize,
    /// Last instant the rate-limited "zero block actions with
    /// PERFORM_BLOCK_ACTIONS" diagnostic fired (at most one per 2 seconds).
    pub last_block_actions_diag: Option<std::time::Instant>,
    /// Hunger (0..20) and saturation (0..20), HungerManager.
    pub food: f32,
    pub saturation: f32,
    /// Experience level/progress, ExperienceManager.
    pub xp_level: i32,
    pub xp_progress: f32,
    /// Breath ticks, Living::breathTicks (max 300).
    pub air: i16,
    /// `Entity::$fallDistance`: distance fallen since the last landing, fed by
    /// client movement through `Entity::updateFallState()`.
    pub survival: crate::survival::PlayerSurvivalState,
    pub fall_distance: f32,
    /// `Entity::$onGround`, resolved by `Player::checkGroundState()`.
    pub on_ground: bool,
    /// Sounds this player produced that its **viewers** must hear
    /// (`Entity::broadcastSound()`: fall/landing sounds, self excluded).
    pub pending_actor_sounds: Vec<ActorSound>,
    /// Emotes this player played; the manager rebroadcasts each one to the
    /// player's viewers (PM `Human::emote()` -> `onEmote`).
    pub pending_emotes: Vec<String>,
    /// `Player::$lastEmoteTick`: wall-clock equivalent of PM's five-tick
    /// throttle (one tick is 50 ms).
    last_emote_at: Option<std::time::Instant>,
    /// Actor events this player must broadcast to its viewers (self
    /// excluded), e.g. the death animation. Keeping them here avoids a
    /// manager reference inside the session tick.
    pub pending_viewer_events: Vec<(u64, u8)>,
    /// Actions emitted by plugins while handling the current packet.
    pub pending_actions: Vec<PluginAction>,
    /// `InGamePacketHandler::$lastBlockAttacked` (PM): the block the client
    /// last attacked via START_BREAK/CONTINUE — the client sends CONTINUE
    /// for the current target right before `PREDICT_DESTROY`, which must
    /// not count as a new left-click.
    pub last_block_attacked: Option<(i32, i32, i32)>,
    /// PM `SurvivalBlockBreakHandler` (src/player/...): server-side dig
    /// progress for non-instantly-breakable blocks in non-creative modes.
    /// Creative clients break via `PREDICT_DESTROY` only (`attackBlock`
    /// never creates the handler in creative).
    pub break_handler: Option<BreakHandlerState>,
    /// Incoming `BossEventPacket`s (0x4A) for the manager to answer
    /// (apiBossBar `PacketListener`: register/unregister/query).
    pub pending_boss_events: Vec<BossEventPacket>,
    /// Incoming `ModalFormResponsePacket`s (0x65): `(form id, response)`.
    /// `SessionManager` routes them to the PHP form after dropping the
    /// session lock, because the round trip calls back into the runtime.
    pub pending_form_responses: Vec<(u32, Option<String>)>,
    /// Packets queued asynchronously (broadcasts, plugin actions).
    pub pending_outgoing: Vec<OutgoingPacket>,
    /// Chat/system lines to broadcast on the next session dispatch.
    pub pending_broadcasts: Vec<String>,
    /// Whether PlayerJoinEvent has already been fired.
    pub joined: bool,
    /// Move-event throttle/statistics.
    pub move_events: u64,
    /// Core-command actions waiting for `SessionManager` to apply them.
    pub pending_core: Vec<CommandAction>,
    /// `allow-cheats` from the server configuration.
    pub allow_cheats: bool,
    /// `max-players` from the server configuration, reported by `/list`.
    pub max_players: i32,
    /// Current health in half-hearts; `0.0` means dead.
    pub health: f32,
    pub max_health: f32,
    /// Set between death and the client's respawn request.
    pub is_dead: bool,
    /// Display name of the last entity that damaged this player, used by the
    /// death message (`PlayerDeathEvent::deriveMessage()`).
    pub last_damage_by: Option<String>,
    /// `EntityDamageEvent` cause of the last damage taken.
    pub last_damage_cause: i32,
    /// Server-side inventory (36 main slots plus armor, offhand and cursor).
    pub inventory: PlayerInventory,
    /// Currently opened dynamic container (crafting table, anvil, ...).
    pub open_container: Option<OpenContainer>,
    /// Crafting-table inventory (3x3 + result), `CraftingTable` block.
    pub crafting_table: crate::crafting::CraftingTableInventory,
    /// Anvil inventory (left, right, result + XP cost).
    pub anvil_inventory: crate::anvil::AnvilInventory,
    /// Anvil world-block damage stage for the anvil this player last hit.
    pub anvil_damage: u8,
    /// Respawn position set with `/spawnpoint`; `None` means the world spawn.
    pub spawn_point: Option<(f64, f64, f64)>,
    /// Server ban and whitelist lists, shared with every session.
    pub access: Arc<crate::access::AccessList>,
    /// Directory for `players/<name>.json`; `None` disables persistence.
    pub data_dir: Option<std::path::PathBuf>,
    /// A saved position was loaded and must not be replaced by the generator.
    pub has_saved_data: bool,
    /// `Player::getFirstPlayed()` (0.0 = never played, loaded from JSON v2).
    pub first_played: f64,
    /// `Player::getLastPlayed()` (0.0 = never played, loaded from JSON v2).
    pub last_played: f64,
    /// Tick sampler, shared with the server tick loop (`/tps`).
    pub metrics: Option<Arc<crate::metrics::TickMetrics>>,
    /// Permission registry and this player's attachments.
    pub permissions: Option<Arc<crate::permission::PermissionManager>>,
    /// Per-player scoreboard (`Player::getScoreboard()`), `None` until a
    /// plugin or `/scoreboard` sets one. Re-sent after `PLAYER_SPAWN`.
    pub scoreboard: Option<Scoreboard>,
    /// The manager resolved the persisted personal scoreboard for the
    /// (login-known) username and queued it. Set once per session by
    /// `sync_scoreboard_after_spawn`.
    pub scoreboard_synced: bool,
}

impl PlayerSession {
    pub fn new(session_id: u64, client_addr: SocketAddr) -> Self {
        let generator: Arc<dyn WorldGenerator> = Arc::new(FlatGenerator::new());
        Self::build(session_id, client_addr, generator, 0)
    }

    pub fn with_generator(
        session_id: u64,
        client_addr: SocketAddr,
        generator: Arc<dyn WorldGenerator>,
    ) -> Self {
        Self::with_generator_and_gamemode(session_id, client_addr, generator, 0)
    }

    pub fn with_generator_and_gamemode(
        session_id: u64,
        client_addr: SocketAddr,
        generator: Arc<dyn WorldGenerator>,
        gamemode: i32,
    ) -> Self {
        Self::build(session_id, client_addr, generator, gamemode)
    }

    fn build(
        session_id: u64,
        client_addr: SocketAddr,
        generator: Arc<dyn WorldGenerator>,
        gamemode: i32,
    ) -> Self {
        let (px, py, pz) = generator.player_position();
        let world = Arc::new(WorldState::new("world", Arc::clone(&generator)));
        let uuid = derive_uuid_for_session(session_id, &format!("Player_{}", session_id));
        Self {
            session_id,
            client_addr,
            state: SessionState::Connected,
            protocol_version: 0,
            username: format!("Player_{}", session_id),
            xuid: String::new(),
            entity_unique_id: session_id as i64,
            entity_runtime_id: session_id,
            position: Vector3f::new(px, py, pz),
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            gamemode,
            is_flying: false,
            chunk_radius: 8,
            max_view_distance: 12,
            sent_chunks: HashSet::new(),
            compression_enabled: false,
            force_move_sync: false,
            generator,
            world,
            plugins: None,
            registry: None,
            ops: Arc::new(RwLock::new(HashSet::new())),
            uuid,
            skin: SkinData::default_for(&uuid),
            last_skin_full_id: String::new(),
            pending_skin_update: false,
            spawned: false,
            terrain_ready: false,
            view_distance_received: false,
            // `Player::__construct`: `(CHUNK_SENDING_SPAWN_RADIUS(4) ** 2) * pi`
            spawn_threshold: ((CHUNK_SENDING_SPAWN_RADIUS as f64).powi(2)
                * std::f64::consts::PI) as i32,
            spawn_chunk_load_count: 0,
            next_chunk_order_run: 5,
            chunk_load_queue: Vec::new(),
            prespawn_started_at: None,
            pending_move_broadcast: false,
            pending_data_broadcast: false,
            pending_spawn_broadcast: false,
            viewers: HashSet::new(),
            hidden_players: HashSet::new(),
            is_sneaking: false,
            is_sprinting: false,
            is_swimming: false,
            is_gliding: false,
            last_input_flags: 0,
            last_input_len: 0,
            last_block_actions_diag: None,
            food: 20.0,
            saturation: 20.0,
            xp_level: 0,
            xp_progress: 0.0,
            air: 300,
            survival: crate::survival::PlayerSurvivalState::default(),
            fall_distance: 0.0,
            // `Server::__construct()` flags new players on-ground until their
            // first movement; without it a spawn in the air would deal fall
            // damage on the first packet.
            on_ground: true,
            pending_actor_sounds: Vec::new(),
            pending_emotes: Vec::new(),
            last_emote_at: None,
            pending_viewer_events: Vec::new(),
            pending_actions: Vec::new(),
            last_block_attacked: None,
            break_handler: None,
            pending_boss_events: Vec::new(),
            pending_form_responses: Vec::new(),
            pending_outgoing: Vec::new(),
            pending_broadcasts: Vec::new(),
            joined: false,
            move_events: 0,
            pending_core: Vec::new(),
            allow_cheats: true,
            max_players: 1000,
            health: 20.0,
            max_health: 20.0,
            is_dead: false,
            last_damage_by: None,
            last_damage_cause: php_plugin_bridge::events::CAUSE_CUSTOM,
            inventory: PlayerInventory::new(),
            open_container: None,
            crafting_table: crate::crafting::CraftingTableInventory::new(),
            anvil_inventory: Default::default(),
            anvil_damage: 0,
            spawn_point: None,
            access: Arc::new(crate::access::AccessList::new()),
            data_dir: None,
            has_saved_data: false,
            first_played: 0.0,
            last_played: 0.0,
            metrics: None,
            permissions: None,
            scoreboard: None,
            scoreboard_synced: false,
        }
    }

    /// Attaches the shared world, plugin runtime and player registry.
    pub fn attach_runtime(
        &mut self,
        world: Arc<WorldState>,
        plugins: Option<Arc<PluginManager>>,
        registry: Arc<PlayerRegistry>,
        ops: Arc<RwLock<HashSet<String>>>,
    ) {
        self.world = world;
        self.plugins = plugins;
        self.registry = Some(registry);
        self.ops = ops;
    }

    /// Shares the server ban/whitelist lists with this session.
    pub fn attach_access(&mut self, access: Arc<crate::access::AccessList>) {
        self.access = access;
    }

    /// Shares the tick sampler used by `/tps`.
    pub fn attach_metrics(&mut self, metrics: Arc<crate::metrics::TickMetrics>) {
        self.metrics = Some(metrics);
    }

    /// Shares the permission registry used to gate commands.
    pub fn attach_permissions(&mut self, permissions: Arc<crate::permission::PermissionManager>) {
        self.permissions = Some(permissions);
    }

    /// `players/<name>.json` for this player, or `None` without persistence.
    pub fn player_data_path(&self) -> Option<std::path::PathBuf> {
        let dir = self.data_dir.as_ref()?;
        Some(
            dir.join("players")
                .join(format!("{}.json", self.username.to_lowercase())),
        )
    }

    /// `Player::hasPlayedBefore(): bool`: data existed before this session
    /// (`has_saved_data` from load) or `last_played` exceeds `first_played`
    /// by more than 1ms (axolotl threshold).
    pub fn has_played_before(&self) -> bool {
        self.has_saved_data
            || (self.first_played > 0.0 && self.last_played > self.first_played + 0.001)
    }

    /// Epoch seconds with sub-second precision (`microtime(true)` in PHP).
    pub fn now_played_secs() -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs_f64())
            .unwrap_or(0.0)
    }

    /// Writes JSON v2 (27 campos) directly to `players/<name>.json`.
    ///
    /// PocketMine uses `players/<name>.dat` (NBT); JSON keeps the same data
    /// without an NBT serializer. `y` is canonical Bedrock world Y (never
    /// legacy `y+64`). Virtual (Java) saves write this exact object to the
    /// same path via `player.save` — no staging file.
    pub fn save_player_data(&self) -> std::io::Result<()> {
        let Some(path) = self.player_data_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let now = Self::now_played_secs();
        // Preserve previously saved first/last when this session never
        // loaded them (e.g. autosave before login finished).
        let existing_first_last = if self.first_played <= 0.0 {
            std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        } else {
            None
        };
        let first_played = if self.first_played > 0.0 {
            self.first_played
        } else if let Some(existing) = existing_first_last.as_ref() {
            existing.get("first_played").and_then(|entry| entry.as_f64()).filter(|v| *v > 0.0).unwrap_or(now)
        } else {
            now
        };
        let mut snapshot = self.player_context();
        snapshot.first_played = first_played;
        snapshot.last_played = now;
        let value = snapshot.to_save_json();
        let bytes = serde_json::to_vec(&value)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))?;
        std::fs::write(path, bytes)
    }

    /// Restores a snapshot written by [`PlayerSession::save_player_data`].
    /// Old files (8-field v1) load with defaults for the new fields.
    pub fn load_player_data(&mut self) -> bool {
        let Some(path) = self.player_data_path() else {
            return false;
        };
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return false;
        };
        let number = |key: &str| value.get(key).and_then(|entry| entry.as_f64());
        let first_number = |keys: &[&str]| keys.iter().filter_map(|key| number(key)).next();
        let first_bool = |keys: &[&str]| {
            keys.iter()
                .filter_map(|key| value.get(*key).and_then(|entry| entry.as_bool()))
                .next()
        };

        if let (Some(x), Some(y), Some(z)) = (number("x"), number("y"), number("z")) {
            self.position = Vector3f::new(x as f32, y as f32, z as f32);
            self.has_saved_data = true;
        }
        if let Some(yaw) = number("yaw") {
            self.yaw = yaw as f32;
        }
        if let Some(pitch) = number("pitch") {
            self.pitch = pitch as f32;
        }
        if let Some(gamemode) = value.get("gamemode").and_then(|entry| entry.as_i64()) {
            self.gamemode = gamemode as i32;
        }
        if let Some(health) = number("health") {
            self.health = health as f32;
        }
        if let Some(max_health) = first_number(&["max_health", "maxHealth"]) {
            self.max_health = max_health.max(1.0) as f32;
        }
        if let Some(food) = number("food") {
            self.food = food as f32;
        }
        if let Some(saturation) = number("saturation") {
            self.saturation = saturation as f32;
        }
        if let Some(xp) = number("xp") {
            self.xp_progress = xp as f32;
        }
        if let Some(level) = value
            .get("xp_level")
            .or_else(|| value.get("xpLevel"))
            .and_then(|entry| entry.as_i64())
        {
            self.xp_level = level as i32;
        }
        if let Some(air) = value.get("air").and_then(|entry| entry.as_i64()) {
            self.air = air as i16;
        }
        if let Some(flying) = first_bool(&["flying", "is_flying", "isFlying"]) {
            self.is_flying = flying;
        }
        if let Some(v) = first_bool(&["sneaking", "is_sneaking", "isSneaking"]) {
            self.is_sneaking = v;
        }
        if let Some(v) = first_bool(&["sprinting", "is_sprinting", "isSprinting"]) {
            self.is_sprinting = v;
        }
        if let Some(v) = first_bool(&["swimming", "is_swimming", "isSwimming"]) {
            self.is_swimming = v;
        }
        if let Some(v) = first_bool(&["gliding", "is_gliding", "isGliding"]) {
            self.is_gliding = v;
        }
        if let Some(xuid) = value.get("xuid").and_then(|entry| entry.as_str()) {
            if !xuid.is_empty() {
                self.xuid = xuid.to_string();
            }
        }
        if let Some(first) = first_number(&["first_played", "firstPlayed"]) {
            self.first_played = first;
        }
        if let Some(last) = first_number(&["last_played", "lastPlayed"]) {
            self.last_played = last;
        }
        if let Some(point) = value
            .get("spawn_point")
            .or_else(|| value.get("spawnPoint"))
            .and_then(|entry| entry.as_array())
        {
            let coords: Vec<f64> = point
                .iter()
                .filter_map(|entry| entry.as_f64())
                .collect();
            if coords.len() == 3 {
                self.spawn_point = Some((coords[0], coords[1], coords[2]));
            }
        }
        true
    }

    pub fn is_op(&self) -> bool {
        self.ops.read().contains(&self.username.to_lowercase())
    }

    /// Snapshot passed to PHP plugins.
    pub fn player_context(&self) -> PlayerContext {
        PlayerContext {
            name: self.username.clone(),
            display_name: self.username.clone(),
            address: self.client_addr,
            runtime_id: self.entity_runtime_id,
            unique_id: self.entity_unique_id,
            ping: 0,
            gamemode: self.gamemode.max(0) as u32,
            x: self.position.x as f64,
            y: self.position.y as f64,
            z: self.position.z as f64,
            yaw: self.yaw as f64,
            pitch: self.pitch as f64,
            head_yaw: self.head_yaw as f64,
            world: self.world.name.clone(),
            health: self.health,
            max_health: self.max_health,
            is_op: self.is_op(),
            is_virtual: false,
            xuid: self.xuid.clone(),
            first_played: self.first_played,
            last_played: self.last_played,
            food: self.food,
            saturation: self.saturation,
            xp: self.xp_progress,
            xp_level: self.xp_level,
            air: self.air,
            is_flying: self.is_flying,
            spawn_point: self.spawn_point.map(|(x, y, z)| [x, y, z]),
            is_sneaking: self.is_sneaking,
            is_sprinting: self.is_sprinting,
            is_swimming: self.is_swimming,
            is_gliding: self.is_gliding,
        }
    }

    /// Snapshot of who ran the command currently being processed.
    pub fn command_source(&self) -> CommandSource {
        CommandSource {
            name: self.username.clone(),
            position: (
                self.position.x as f64,
                self.position.y as f64,
                self.position.z as f64,
            ),
            is_op: self.is_op(),
            allow_cheats: self.allow_cheats,
            is_console: false,
            max_players: self.max_players,
            world_time: self.world.time(),
            world_seed: self.world.seed(),
            world_spawn: {
                let (x, y, z) = self.world.spawn();
                (x as f64, y as f64, z as f64)
            },
            access: Some(Arc::clone(&self.access)),
            plugins: self
                .plugins
                .as_ref()
                .map(|manager| manager.load_order())
                .unwrap_or_default(),
            tps: self
                .metrics
                .as_ref()
                .map(|metrics| metrics.current())
                .unwrap_or((20.0, 20.0, 20.0)),
            permissions: self.permissions.clone(),
        }
    }

    /// Online players known by the registry, used to resolve command targets.
    ///
    /// The sender is always included, so `/tp <name>` still resolves before the
    /// plugin registry has caught up (for example right after joining).
    pub fn online_players(&self) -> Vec<OnlinePlayer> {
        let mut players: Vec<OnlinePlayer> = self
            .registry
            .as_ref()
            .map(|registry| {
                registry
                    .all()
                    .into_iter()
                    .map(|player| OnlinePlayer {
                        display_name: java_bridge::display::bedrock_view_display_name(
                            &player.name,
                            player.is_virtual,
                        ),
                        name: player.name,
                        position: (player.x, player.y, player.z),
                        gamemode: player.gamemode as i32,
                    })
                    .collect()
            })
            .unwrap_or_default();

        if !players
            .iter()
            .any(|player| player.name.eq_ignore_ascii_case(&self.username))
        {
            players.push(OnlinePlayer {
                name: self.username.clone(),
                display_name: self.username.clone(),
                position: (
                    self.position.x as f64,
                    self.position.y as f64,
                    self.position.z as f64,
                ),
                gamemode: self.gamemode,
            });
        }

        players
    }

    /// Authoritative teleport: moves the player and tells the client.
    ///
    /// Chunks around the destination are NOT sent here. They will be sent
    /// naturally when the client confirms the new position via PlayerAuthInput
    /// (handle_player_auth_input). Sending chunks immediately would race with
    /// the client's current position and cause protocol violations / bad-packet
    /// disconnects, because the client hasn't actually moved yet.
    pub fn teleport(&mut self, x: f64, y: f64, z: f64, yaw: Option<f32>, pitch: Option<f32>) {
        let y = y.clamp(WORLD_MIN_Y as f64, WORLD_MAX_Y as f64);
        self.position = Vector3f::new(x as f32, y as f32, z as f32);
        // Canonical Bedrock range (see `java_sync`): yaw folds to
        // `[0, 360)` and pitch to `(-180, 180]`, matching the values
        // a Java (virtual) player publishes in the registry — the PHP
        // bridge does the inverse `+180` dance in `syncTeleport`.
        if let Some(yaw) = yaw {
            self.yaw = crate::java_sync::normalize_bedrock_yaw(yaw);
            self.head_yaw = self.yaw;
        }
        if let Some(pitch) = pitch {
            self.pitch = crate::java_sync::bedrock_pitch_to_java(pitch);
        }
        if self.gamemode != 1 {
            self.is_flying = false;
        }
        // `Player::teleport()` resets the fall state: a teleport is not a fall.
        self.fall_distance = 0.0;
        let packet = self.create_move_player_packet(2, yaw, pitch);
        self.pending_outgoing.push(OutgoingPacket::RawWire(packet));
        self.register_self();
        // Mark that a teleport is pending so we ignore client-reported
        // position until the client confirms the server's position.
        // Matches PocketMine's forceMoveSync.
        self.force_move_sync = true;
        // `Player::teleport`: re-order chunks around the destination and
        // restart the terrain-ready count unless it already fired.
        self.next_chunk_order_run = 0;
        if self.spawn_chunk_load_count != -1 {
            self.spawn_chunk_load_count = 0;
        }
        // Viewers must see the same teleport as a MoveActorAbsolute.
        self.pending_move_broadcast = true;
    }

    fn register_self(&self) {
        if let Some(registry) = &self.registry {
            // A virtual player already owns this name: do not downgrade the
            // entry to Bedrock (keeps /list counting it exactly once).
            if let Some(existing) = registry.get(&self.username) {
                if existing.is_virtual {
                    return;
                }
            }
            registry.upsert(self.player_context());
        }
    }

    /// Dispatches an event to native and PHP listeners, collecting actions.
    pub fn fire_event(&mut self, event: &mut dyn Event) -> Vec<PluginAction> {
        let Some(plugins) = self.plugins.clone() else {
            return Vec::new();
        };
        let ipc_started = std::time::Instant::now();
        // One hotspot per event name: a slow plugin names itself in the report.
        let _event_scope = crate::profiler::scope_dyn(|| format!("plugin.{}", event.name()));
        let result = plugins.dispatch_event_sync(event);
        // Plugin events cross the process boundary synchronously, so their
        // round-trip is charged to the caller (the packet or tick thread).
        crate::metrics::ipc().record(ipc_started.elapsed());
        match result {
            Ok(actions) => {
                self.pending_actions.extend(actions.iter().cloned());
                actions
            }
            Err(error) => {
                warn!("Plugin event '{}' failed: {}", event.name(), error);
                Vec::new()
            }
        }
    }

    /// The player as an entity snapshot (`entity_json()` shape), so damage
    /// events can hand `getEntity()` a real `Player`.
    fn player_entity_json(&self) -> serde_json::Value {
        serde_json::json!({
            "unique_id": self.entity_unique_id,
            "runtime_id": self.entity_runtime_id,
            "type": "minecraft:player",
            "x": self.position.x,
            "y": self.position.y,
            "z": self.position.z,
            "yaw": self.yaw,
            "pitch": self.pitch,
            "name_tag": self.username,
            "health": self.health,
            "max_health": self.max_health,
            "alive": !self.is_dead,
        })
    }

    /// Fires the `EntityDamageEvent` chain for one hit and returns the damage
    /// to apply (`None` when a plugin cancelled it).
    ///
    /// PocketMine fires one instance of the most specific class and its parent
    /// listeners receive it through `instanceof`; the bridge dispatches by
    /// exact name, so the chain is explicit: `EntityDamageEvent` first, then
    /// `EntityDamageByEntityEvent` / `EntityDamageByChildEntityEvent`.
    fn fire_damage_event(
        &mut self,
        entity: serde_json::Value,
        cause: i32,
        damage: f32,
        damager: Option<serde_json::Value>,
        child: Option<serde_json::Value>,
    ) -> Option<f32> {
        let Some(plugins) = self.plugins.clone() else {
            return Some(damage);
        };
        let started = std::time::Instant::now();
        let result = SessionManager::damage_chain(&plugins, entity, cause, damage, damager, child);
        crate::metrics::ipc().record(started.elapsed());
        result
    }

    pub fn is_in_game(&self) -> bool {
        self.state == SessionState::InGame || self.state == SessionState::PreSpawn
    }

    pub fn is_spawned(&self) -> bool {
        self.spawned
    }

    /// Time since PreSpawn was entered, when still waiting for `0x71`.
    pub fn prespawn_elapsed(&self) -> Option<std::time::Duration> {
        self.prespawn_started_at.map(|t| t.elapsed())
    }

    /// True when this session is stuck in PreSpawn past `threshold` without
    /// `0x71` (diagnostics only — PocketMine never forces a spawn; the
    /// session simply awaits `RequestChunkRadius` and terrain-ready
    /// chunks).
    pub fn is_prespawn_timed_out(&self, threshold: std::time::Duration) -> bool {
        self.state == SessionState::PreSpawn
            && !self.spawned
            && self
                .prespawn_started_at
                .map(|t| t.elapsed() >= threshold)
                .unwrap_or(false)
    }

    pub fn feet_position(&self) -> Vector3f {
        self.position
    }

    pub fn eye_position(&self) -> Vector3f {
        Vector3f::new(self.position.x, self.position.y + EYE_HEIGHT, self.position.z)
    }

    /// `Player::dropItem()` (Q key): spawns the thrown `ItemEntity` in front of
    /// the player at mouth/chest height (`y + 1.3`) with `getDirectionVector()->multiply(0.4)`
    /// and a 40-tick pickup delay, matching PocketMine-MP 5 exactly (`Player.php:2192`).
    fn drop_item_entity(&mut self, item: ItemStack) {
        let yaw = self.yaw.to_radians();
        let pitch = self.pitch.to_radians();
        let direction = Vector3f::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let motion = Vector3f::new(
            direction.x * 0.4,
            direction.y * 0.4,
            direction.z * 0.4,
        );
        let spawn_pos = Vector3f::new(
            self.position.x,
            self.position.y + 1.3,
            self.position.z,
        );
        let owner = self.username.clone();
        self.world
            .spawn_item_with_delay(spawn_pos, item, Some(motion), &owner, 40);
    }

    pub fn can_see(&self, other_session_id: u64) -> bool {
        !self.hidden_players.contains(&other_session_id)
    }

    pub fn hide_player(&mut self, other_session_id: u64) -> bool {
        self.hidden_players.insert(other_session_id)
    }

    pub fn show_player(&mut self, other_session_id: u64) -> bool {
        self.hidden_players.remove(&other_session_id)
    }

    pub fn data_flags(&self) -> i64 {
        let mut flags: i64 = FLAG_HAS_COLLISION | FLAG_AFFECTED_BY_GRAVITY | FLAG_CAN_CLIMB;
        if self.is_sneaking {
            flags |= FLAG_SNEAKING;
        }
        if self.is_sprinting {
            flags |= FLAG_SPRINTING;
        }
        if self.is_swimming {
            flags |= FLAG_SWIMMING;
        }
        if self.is_gliding {
            flags |= FLAG_GLIDING;
        }
        flags
    }

    pub fn add_player_packet(&self) -> AddPlayerPacket {
        // Geyser/Floodgate-style cross-visibility (see `java_bridge::display`):
        // a Bedrock viewer sees every player verbatim, so the AddPlayer
        // username, PlayerList username and the metadata-4 nametag all use
        // the Bedrock-view display name (currently the raw name). Java ->
        // Bedrock is deliberately prefix-free, like Geyser's Java nick.
        let display = self.bedrock_display_name();
        let metadata = vec![
            MetadataEntry::new(0, MetadataValue::Long(self.data_flags())),
            MetadataEntry::new(4, MetadataValue::String(display.clone())),
            MetadataEntry::new(7, MetadataValue::Short(self.air)),
            MetadataEntry::new(42, MetadataValue::Short(self.air)),
            MetadataEntry::new(38, MetadataValue::Float(1.0)),
            MetadataEntry::new(53, MetadataValue::Float(0.6)),
            MetadataEntry::new(54, MetadataValue::Float(1.8)),
        ];
        AddPlayerPacket::new(
            self.uuid,
            display,
            self.entity_runtime_id,
            self.feet_position(),
            self.pitch,
            self.yaw,
            self.yaw,
            self.inventory.held_item(),
            self.gamemode,
            metadata,
            // `Human::spawnTo` passes `$this->getId()` (entity id), not the
            // XUID stored in `entity_unique_id`.
            bedrock_protocol::AbilitiesData::visitor(self.entity_runtime_id as i64),
        )
    }

    pub fn skin_data(&self) -> SkinData {
        self.skin.clone()
    }

    pub fn player_list_addition(&self) -> PlayerListEntry {
        // `NetworkSession::syncPlayerList` (axolotl `NetworkSession.php:1374`):
        // `PlayerListEntry::createAdditionEntry($player->getUniqueId(),
        // $player->getId(), ...)` — `actorUniqueId` is the small entity id
        // (`getId()` == `entity_runtime_id`), NOT the XUID. The XUID travels
        // in the `xboxUserId` string field (`self.xuid`). Using the XUID /
        // FNV hash here duplicated the Xbox id in two fields and did not
        // match `StartGamePacket`'s `actorUniqueId` semantics in PHP
        // (`PreSpawnPacketHandler::setUp()` passes `$player->getId()` for
        // both `actorUniqueId` and `actorRuntimeId`).
        // The username is the Bedrock-view display name (verbatim, see
        // `java_bridge::display`), matching `add_player_packet` and the
        // metadata-4 nametag.
        PlayerListEntry::addition(
            self.uuid,
            self.entity_runtime_id as i64,
            self.bedrock_display_name(),
            self.skin_data(),
            self.xuid.clone(),
        )
    }

    /// Name as seen by Bedrock viewers (verbatim, Floodgate does not prefix
    /// Java in Bedrock; see `java_bridge::display`).
    pub fn bedrock_display_name(&self) -> String {
        bedrock_view_display_name(&self.username, false)
    }

    pub fn is_disconnected(&self) -> bool {
        self.state == SessionState::Disconnected
    }

    /// Primary dispatch method: processes an incoming raw Bedrock packet payload by ID.
    pub fn handle_packet(
        &mut self,
        packet_id: u32,
        payload: &[u8],
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        if self.is_disconnected() {
            return Err(SessionError::Disconnected);
        }

        // Deadlock instrumentation (INFO, visible in `server.log` at the
        // default level): the Bedrock login deadlock is silent — after
        // `StartGame` the server logs nothing when `RequestChunkRadius`
        // (`0x45`) never arrives. This line makes "client sent / client
        // never sent" distinguishable for the three spawn-gating packets
        // without spamming for high-frequency packets (`0x90` is still
        // logged at dispatch, but its handler stays silent in PreSpawn).
        // `0x90` (PlayerAuthInput) arrives 20x/second: only log it while the
        // client is still spawning. Logging it forever produced ~130k lines
        // per run and measurably slowed the tick/bridge.
        if matches!(packet_id, 0x45 | 0x71) || (packet_id == 0x90 && !self.spawned) {
            info!(
                "Session {} handle_packet dispatch: packet=0x{:02X} len={} state={:?} terrain_ready={} spawned={} view_distance_received={}",
                self.session_id,
                packet_id,
                payload.len(),
                self.state,
                self.terrain_ready,
                self.spawned,
                self.view_distance_received
            );
        }

        match packet_id {
            0xC1 => {
                let mut reader = Reader::new(payload);
                let packet = RequestNetworkSettingsPacket::decode(&mut reader)?;
                self.handle_network_settings_request(packet)
            }
            0x01 => {
                let mut reader = Reader::new(payload);
                let packet = LoginPacket::decode(&mut reader)?;
                self.handle_login(packet)
            }
            0x08 => {
                let mut reader = Reader::new(payload);
                let packet = ResourcePackClientResponsePacket::decode(&mut reader)?;
                self.handle_resource_pack_response(packet)
            }
            0x45 => {
                let mut reader = Reader::new(payload);
                let packet = RequestChunkRadiusPacket::decode(&mut reader)?;
                self.handle_chunk_radius_request(packet)
            }
            0x90 => {
                let mut reader = Reader::new(payload);
                let packet = PlayerAuthInputPacket::decode(&mut reader)?;
                self.handle_player_auth_input(packet)
            }
            0x71 => {
                let mut reader = Reader::new(payload);
                let _runtime_id = reader.read_var_u64().ok();
                self.handle_set_local_player_as_initialized()
            }
            // `MovePlayerPacket` (0x13) serverbound: `InGamePacketHandler`
            // is `#[SilentDiscard(MovePlayerPacket::class)]` — echoed
            // movement packets carry no new information (movement travels in
            // `PlayerAuthInput` 0x90) and are ignored without a response.
            0x13 => {
                let _ = payload;
                self.handle_move_player()
            }
            0x09 => {
                let mut reader = Reader::new(payload);
                let packet = TextPacket::decode(&mut reader)?;
                self.handle_text(packet)
            }
            // BossEventPacket (0x4A): only register/unregister/query
            // travel client -> server (apiBossBar `PacketListener`).
            // Queued for the manager (`handle_boss_event`), which
            // owns the registry needed to answer `TYPE_QUERY`.
            0x4A => {
                let mut reader = Reader::new(payload);
                match BossEventPacket::decode(&mut reader) {
                    Ok(packet) => {
                        debug!(
                            "BossEventPacket from session {}: boss={} player={} type={}",
                            self.session_id,
                            packet.boss_actor_unique_id,
                            packet.player_actor_unique_id,
                            packet.event_type
                        );
                        self.pending_boss_events.push(packet);
                        Ok(Vec::new())
                    }
                    Err(error) => {
                        warn!(
                            "Failed to decode BossEventPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x1E => {
                let mut reader = Reader::new(payload);
                match InventoryTransactionPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_inventory_transaction(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode InventoryTransactionPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(self.resync_inventory())
                    }
                }
            }
            0x93 => {
                let mut reader = Reader::new(payload);
                match bedrock_protocol::packets::item_stack_request::ItemStackRequestPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_item_stack_request(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode ItemStackRequestPacket from session {}: {}",
                            self.session_id, error
                        );
                        // Reject the requests so the client rolls its
                        // prediction back instead of diverging silently.
                        Ok(self.item_stack_error_response(payload))
                    }
                }
            }
            0x2F => {
                let mut reader = Reader::new(payload);
                match bedrock_protocol::packets::container_close::ContainerClosePacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_container_close(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode ContainerClosePacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x1F => {
                let mut reader = Reader::new(payload);
                match bedrock_protocol::packets::mob_equipment::MobEquipmentPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_mob_equipment(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode MobEquipmentPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x21 => {
                let mut reader = Reader::new(payload);
                match bedrock_protocol::packets::interact::InteractPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_interact(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode InteractPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x22 => {
                let mut reader = Reader::new(payload);
                match BlockPickRequestPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_block_pick_request(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode BlockPickRequestPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x23 => {
                let mut reader = Reader::new(payload);
                match ActorPickRequestPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_actor_pick_request(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode ActorPickRequestPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x24 => {
                let mut reader = Reader::new(payload);
                match PlayerActionPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_player_action(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode PlayerActionPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x2D => {
                let mut reader = Reader::new(payload);
                let packet = RespawnPacket::decode_payload(&mut reader)?;
                if packet.state == RespawnPacket::CLIENT_READY_TO_SPAWN {
                    Ok(self.handle_respawn())
                } else {
                    Ok(Vec::new())
                }
            }
            0x4D => {
                let mut reader = Reader::new(payload);
                match CommandRequestPacket::decode(&mut reader) {
                    Ok(packet) => self.handle_command_request(packet),
                    Err(error) => {
                        warn!(
                            "Failed to decode CommandRequestPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            // `ModalFormResponsePacket` (0x65): the player answered (or
            // closed) a form. Queued for the manager, which calls
            // `Form::handleResponse()` in the PHP runtime.
            0x65 => {
                let mut reader = Reader::new(payload);
                match ModalFormResponsePacket::decode_payload(&mut reader) {
                    Ok(packet) => {
                        self.pending_form_responses
                            .push((packet.form_id, packet.data));
                        Ok(Vec::new())
                    }
                    Err(error) => {
                        warn!(
                            "Failed to decode ModalFormResponsePacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x3E => {
                let mut reader = Reader::new(payload);
                let packet = SetPlayerGameTypePacket::decode(&mut reader)?;
                self.handle_set_player_game_type(packet)
            }
            0xB8 => {
                let mut reader = Reader::new(payload);
                let packet = RequestAbilityPacket::decode(&mut reader)?;
                self.handle_request_ability(packet)
            }
            0x5D => {
                let mut reader = Reader::new(payload);
                match PlayerSkinPacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_player_skin(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode PlayerSkinPacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x8A => {
                let mut reader = Reader::new(payload);
                match EmotePacket::decode_payload(&mut reader) {
                    Ok(packet) => Ok(self.handle_emote(packet)),
                    Err(error) => {
                        warn!(
                            "Failed to decode EmotePacket from session {}: {}",
                            self.session_id, error
                        );
                        Ok(Vec::new())
                    }
                }
            }
            0x9C => {
                let mut reader = Reader::new(payload);
                match PacketViolationWarningPacket::decode(&mut reader) {
                    Ok(p) => {
                        error!(
                            "[:WebRTC] >>> CLIENT PACKET VIOLATION (0x9C) from session {}: type={}, severity={}, packet_id=0x{:02X}, reason='{}'",
                            self.session_id, p.violation_type, p.severity, p.packet_id, p.message
                        );
                    }
                    Err(e) => {
                        error!("[:WebRTC] Failed to decode 0x9C packet violation from session {}: {}", self.session_id, e);
                    }
                }
                Ok(Vec::new())
            }
            _ => {
                debug!(
                    "Unhandled packet ID 0x{:02X} (len {}) from session {}",
                    packet_id,
                    payload.len(),
                    self.session_id
                );
                Ok(Vec::new())
            }
        }
    }

    /// Handles RequestNetworkSettingsPacket (0xC1).
    pub fn handle_network_settings_request(
        &mut self,
        packet: RequestNetworkSettingsPacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        debug!(
            "Session {} requested network settings (client protocol: {})",
            self.session_id, packet.client_protocol_version
        );

        let response = NetworkSettingsPacket {
            compression_threshold: 512,
            compression_algorithm: 0, // 0 = Deflate (Standard Bedrock)
            client_throttle: false,
            client_throttle_threshold: 0,
            client_throttle_scalar: 0.0,
        };

        Ok(vec![OutgoingPacket::NetworkSettings(response)])
    }

    /// Handles LoginPacket (0x01).
    pub fn handle_login(
        &mut self,
        packet: LoginPacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        if self.state != SessionState::Connected {
            return Err(SessionError::UnexpectedPacket {
                state: self.state,
                packet_id: 0x01,
            });
        }

        self.protocol_version = packet.protocol_version;
        let identity = parse_login_identity(&packet.connection_request);
        self.username = identity.display_name.clone();
        let _ = self.load_player_data();
        self.xuid = identity.xuid.clone();
        if let Some(xuid) = identity.xuid.parse::<i64>().ok() {
            self.entity_unique_id = xuid;
        } else {
            self.entity_unique_id = identity.unique_id();
        }
        self.uuid = uuid_from_str(&identity.uuid)
            .unwrap_or_else(|| derive_uuid_for_session(self.session_id, &self.username));
        debug!(
            "Session {} login attempt with protocol version {} as '{}' (xuid: {})",
            self.session_id, self.protocol_version, self.username, self.xuid
        );
        // `NetworkSession`: the name is known after login.
        info!(
            "{}",
            crate::translations::Translator::english()
                .fill_named("pocketmine.network.session.playerName", &[("playerName", &format!("\u{a7}b{}\u{a7}r", self.username))])
                .unwrap_or_else(|| format!("Player: {}", self.username))
        );

        // Transition state to ResourcePacks
        self.state = SessionState::ResourcePacks;

        let play_status = PlayStatusPacket {
            status: PlayStatusPacket::LOGIN_SUCCESS,
        };
        let packs_info = ResourcePacksInfoPacket {
            must_accept: false,
            has_addons: false,
            has_scripts: false,
            disable_vibrant_visuals: false,
            world_template_uuid: [0u8; 16],
            world_template_version: String::new(),
            behavior_packs: Vec::new(),
            resource_packs: Vec::new(),
        };

        Ok(vec![
            OutgoingPacket::PlayStatus(play_status),
            OutgoingPacket::ResourcePacksInfo(packs_info),
        ])
    }

    /// Handles ResourcePackClientResponsePacket (0x08).
    pub fn handle_resource_pack_response(
        &mut self,
        packet: ResourcePackClientResponsePacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        match packet.response_status {
            0 => {
                debug!("Session {} refused resource packs; disconnecting.", self.session_id);
                self.state = SessionState::Disconnected;
                Ok(vec![OutgoingPacket::Disconnect(DisconnectPacket {
                    reason: 0,
                    skip_message: false,
                    message: Some("Resource packs were refused.".to_string()),
                })])
            }
            1 => {
                // Client requests packs downloading
                Ok(Vec::new())
            }
            2 | 3 if self.state == SessionState::ResourcePacks => {
                self.state = SessionState::ResourcePackStack;
                let stack = ResourcePackStackPacket {
                    must_accept: false,
                    behavior_packs: Vec::new(),
                    resource_packs: Vec::new(),
                    game_version: "1.26.60".to_string(),
                    experiments_previously_enabled: false,
                    has_editor_packs: false,
                };
                debug!("Session {} accepted packs, sending ResourcePackStack", self.session_id);
                Ok(vec![OutgoingPacket::ResourcePackStack(stack)])
            }
            3 | 4 if self.state == SessionState::ResourcePackStack || self.state == SessionState::ResourcePacks => {
                self.state = SessionState::PreSpawn;
                self.spawned = false;
                self.prespawn_started_at = Some(std::time::Instant::now());
                debug!("Session {} entered world (InGame) - sending pre-spawn declaration and world packets", self.session_id);

                let mut out = Vec::new();

                let bisect_no_static = std::env::var("PM_CORE_BISECT_NOSTATIC").as_deref() == Ok("1");
                // 1. JigsawStructureDataPacket (0x139 / 313) - Required before StartGame in 1.21+ / 1.26
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(StaticPackets::JIGSAW_STRUCTURE_DATA.to_vec()));
                }

                // 2. VoxelShapesPacket (0x151 / 337) - Required before StartGame in 1.21+ / 1.26
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(StaticPackets::VOXEL_SHAPES.to_vec()));
                }

                // 3. StartGamePacket (0x0B / 11) - Core world configuration
                // `PreSpawnPacketHandler::setUp()` (LevelSettings.php + StartGamePacket.php):
                // seed = -1, SpawnSettings(BIOME_TYPE_DEFAULT=0, "", OVERWORLD=0),
                // hasEduFeaturesEnabled = true, isTexturePacksRequired = true
                // (LevelSettings default), limitedWorld 0, PlayerMovementSettings(0, true),
                // levelId = "". The world spawn / time / difficulty / gamemode /
                // generator are the only live fields.
                // `blockNetworkIdsAreHashes` is deliberately NOT taken from
                // `PreSpawnPacketHandler`: that line passes `false` because
                // PMMP resolves ids as indices into the *full* canonical
                // palette it sends in the same packet
                // (`StaticPacketCache::getBlockPaletteEntries()` +
                // `BlockTranslator::internalIdToNetworkId` -> canonical
                // index in `data/canonical_block_states.nbt`). This server
                // sends an empty palette (like vanilla BDS, see
                // `data/bds-capture/start_game/1.json`:
                // `"block_properties": []`,
                // `"block_network_ids_are_hashes": true`) and every chunk /
                // UpdateBlock / inventory runtime id it emits is the
                // FNV-1a hash from `bedrock-world/src/block_id.rs`
                // (verified against BDS `creative_content` / `crafting_data`
                // captures for 25 of the 27 generator blocks; AIR and WATER
                // come from `ModernChunk::BEDROCK_BLOCKS`, the same table
                // `java_chunk.rs` uses for Bedrock<->Java sync, and the
                // client renders sky and water from them). Sending
                // `false` with an empty palette and hash ids is the
                // `Block / ClientDisconnection-90` signature (hash values
                // read as palette indices, far outside the 0..23960
                // canonical range). `StartGamePacket::default()` already
                // uses `true`; keeping the default restores consistency.
                let mut start_game = StartGamePacket::default();
                // `PreSpawnPacketHandler::setUp()` (`StartGamePacket::create`):
                // `actorUniqueId = $player->getId()` and
                // `actorRuntimeId = $player->getId()` — the same small entity
                // id for both. `entity_unique_id` here holds the Xbox XUID
                // (or an FNV fallback hash, see `handle_login`), which in PHP
                // is sent only as `PlayerList.xboxUserId`, never as an actor
                // id. Use the runtime id (== session id) for `actorUniqueId`
                // so `StartGame` and the `PlayerList` addition above agree
                // with PHP (`unique == runtime == getId()`).
                start_game.actor_unique_id = self.entity_runtime_id as i64;
                start_game.actor_runtime_id = self.entity_runtime_id;
                start_game.player_gamemode = self.gamemode;
                if !self.has_saved_data {
                    let (px, py, pz) = self.generator.player_position();
                    self.position = Vector3f::new(px, py, pz);
                }
                start_game.player_position = self.eye_position();
                start_game.pitch = self.pitch;
                start_game.yaw = self.yaw;
                start_game.level_settings.seed = u64::MAX;
                start_game.level_settings.spawn_biome_type = 0;
                start_game.level_settings.spawn_biome_name = String::new();
                // Per-player spawn (`/spawnpoint`) wins over the world spawn,
                // like `Player::getSpawn()` vs `World::getSpawnLocation()`.
                let (sx, sy, sz) = match self.spawn_point {
                    Some((x, y, z)) => (x.floor() as i32, y.floor() as i32, z.floor() as i32),
                    None => self.world.spawn(),
                };
                start_game.level_settings.spawn_position = BlockPos::new(sx, sy, sz);
                start_game.level_settings.generator_type = self.generator.generator_type();
                start_game.level_settings.world_gamemode = self.gamemode;
                start_game.level_settings.difficulty = self.world.difficulty();
                start_game.level_settings.time = self.world.time();
                start_game.level_settings.dimension = 0;
                start_game.level_settings.has_edu_features_enabled = true;
                start_game.level_settings.is_texture_packs_required = true;
                start_game.level_settings.limited_world_width = 0;
                start_game.level_settings.limited_world_length = 0;
                start_game.level_id = String::new();
                start_game.world_name = "Axolotl-PM World".to_string();
                start_game.rewind_history_size = 0;
                // Keep `StartGamePacket::default()` (`true`): must match the
                // FNV-1a hash runtime ids in every chunk palette (see
                // `bedrock-world/src/block_id.rs` and the BDS capture note
                // above). Removing this override (previously `false`,
                // copied from PMMP's index-mode `StartGamePacket::create`)
                // fixes the out-of-range palette ids the client rejects
                // with `Block / ClientDisconnection-90`.
                // Snapshot for the INFO diagnostic below: `start_game` is
                // moved into `out`, so reading its fields after the push
                // would be a use-after-move.
                let sg_seed = start_game.level_settings.seed;
                let sg_generator = start_game.level_settings.generator_type;
                let sg_difficulty = start_game.level_settings.difficulty;
                let sg_time = start_game.level_settings.time;
                let sg_dimension = start_game.level_settings.dimension;
                let sg_rewind = start_game.rewind_history_size;
                let sg_hashes = start_game.block_network_ids_are_hashes;
                if bisect_no_static {
                    // BISSECT: send verbatim BDS StartGame (1025 B) to isolate LevelChunk
                    out.push(OutgoingPacket::RawWire(StaticPackets::START_GAME.to_vec()));
                    let _ = start_game;
                } else {
                    out.push(OutgoingPacket::StartGame(start_game));
                }

                // 4. ItemRegistryPacket (0xA2 / 162) - Dynamic session item dictionary
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(StaticPackets::ITEM_REGISTRY.to_vec()));
                }

                // 5. AvailableActorIdentifiersPacket (0x77 / 119) - Entity definitions
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(StaticPackets::AVAILABLE_ENTITY_IDENTIFIERS.to_vec()));
                }

                // 6. BiomeDefinitionListPacket (0x7A / 122) - World biomes
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(StaticPackets::BIOME_DEFINITION_LIST.to_vec()));
                }

                // 7. UpdateAttributesPacket (0x1D / 29) -
                // `entityEventBroadcaster->syncAttributes`: health, hunger,
                // movement speed. No `SetHealthPacket` (0x2A) here: PM
                // never sends it (health is the `minecraft:health`
                // attribute) and no `TrimDataPacket` (0x12E): PM never
                // sends it at login.
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(self.create_update_attributes_packet()));
                }

                // 8. AvailableCommandsPacket (0x4C / 76) -
                // `syncAvailableCommands()`: registers the native commands
                // plus the PHP plugin commands (registered at `onEnable`,
                // e.g. EasyEdit's `/set` -> `//set`) so the client lists and
                // autocompletes them. Before abilities, like the reference.
                let plugin_commands = self
                    .plugins
                    .as_ref()
                    .map(|plugins| plugins.php_commands())
                    .unwrap_or_default();
                out.push(OutgoingPacket::RawWire(available_commands_wire(
                    &plugin_commands,
                )));

                // 9. UpdateAbilitiesPacket (0xBB / 187) + AdventureSettings
                // (0xBC / 188) - `syncAbilities()` then
                // `syncAdventureSettings()`.
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(self.create_update_abilities_packet()));
                    out.push(OutgoingPacket::RawWire(StaticPackets::UPDATE_ADVENTURE_SETTINGS.to_vec()));
                }

                // 10. Effects: `onEntityEffectAdded` per active effect.
                // A fresh join has none, so nothing is queued here.

                // 11. SetActorDataPacket (0x27 / 39) -
                // `player->sendData([$player])`: collision, gravity,
                // scale, air.
                if !bisect_no_static {
                    out.push(OutgoingPacket::RawWire(self.create_set_actor_data_packet()));
                }

                // 12. Inventory `syncAll()` (36-slot windows) +
                // `syncSelectedHotbarSlot()` (`MobEquipmentPacket` 0x1F).
                if !bisect_no_static {
                    for window_wire in self.inventory_window_wires() {
                        out.push(OutgoingPacket::RawWire(window_wire));
                    }
                    out.push(OutgoingPacket::RawWire(self.mob_equipment_wire()));
                }

                // 13. Creative catalog (`0x91`) - `syncCreative()` -
                // then 14. recipe book (`0x34`) - `CraftingDataCache::
                // getCache()`, before `syncPlayerList`. Both wires come
                // from `data/recipes/` / `data/creative/` (generated) or
                // the `data/bds-capture/` re-encodings (capture, the
                // default) — see `static_packets.rs`.
                // `PM_CORE_CREATIVE=off` omits `0x91` entirely; the
                // generated vs capture choice is `PM_CORE_CREATIVE_MODE`
                // (read inside `creative_content_wire`).
                if std::env::var("PM_CORE_CREATIVE").as_deref() != Ok("off") {
                    let creative_mode = std::env::var("PM_CORE_CREATIVE_MODE")
                        .unwrap_or_else(|_| "capture".to_string());
                    let wire = Self::creative_content_wire();
                    info!(
                        "CreativeContent 0x91: mode={} len={}",
                        creative_mode,
                        wire.len()
                    );
                    out.push(OutgoingPacket::RawWire(wire));
                } else {
                    info!("CreativeContent 0x91: mode=off (not sending 0x91)")
                }
                // Diagnostic: `PM_CORE_CRAFTING_MODE=off` omits 0x34 entirely to
                // isolate the "invalid string" crash on Bedrock login.
                let crafting_mode = std::env::var("PM_CORE_CRAFTING_MODE").unwrap_or_else(|_| "capture".to_string());
                match crafting_mode.as_str() {
                    "off" => {
                        info!("CraftingData 0x34: mode=off (not sending 0x34)")
                    }
                    mode => {
                        let wire = Self::crafting_data_wire();
                        info!("CraftingData 0x34: mode={} len={}", mode, wire.len());
                        out.push(OutgoingPacket::RawWire(wire));
                    }
                }

                // 15. PlayerListPacket (0x3F) - `syncPlayerList(online)`.
                // LAST packet of `setUp()`: the 1.26 client only leaves
                // "Localizando servidor..." and sends `RequestChunkRadius`
                // after it. Without it the session deadlocks in PreSpawn
                // (no chunks, no `PLAYER_SPAWN`). Self is the first
                // entry; later joins are broadcast via
                // `broadcast_add_player_locked` after `doFirstSpawn`.
                out.push(OutgoingPacket::PlayerList(PlayerListPacket::with_additions(
                    vec![self.player_list_addition()],
                )));

                // NOTE: `PreSpawnPacketHandler::setUp()` sends no chunk
                // packets at all — no `NetworkChunkPublisherUpdate`, no
                // `LevelChunk`. Chunks stream later via
                // `do_chunk_requests()` (`Player::doChunkRequests`, driven by
                // `NetworkSession::tick()`): `RequestChunkRadius` ->
                // `ChunkRadiusUpdated`, then `orderChunks()` emits the
                // publisher update and `LevelChunk`s (up to
                // `CHUNK_SENDING_PER_TICK` per pass), and after
                // `spawn_threshold` chunks `notifyTerrainReady()` sends
                // `PLAYER_SPAWN`. Sending chunks inside this bundle made the
                // 1.26 client close the session right after login.
                //
                // NOTE: PLAYER_SPAWN is intentionally NOT sent here either. It
                // is sent by `do_chunk_requests()` once the terrain-ready
                // threshold is reached; `0x71` then completes `doFirstSpawn`.

                // Visible at default log level so a silent login (StartGame
                // queued but never acknowledged) is distinguishable from a
                // malformed StartGame the client dropped. Includes the
                // PreSpawn bundle size + wire order (must mirror
                // `PreSpawnPacketHandler::setUp()` lines 66-171), the
                // `StartGame` identity fields, and the `PlayerList` self
                // entry (`syncPlayerList`): if the client never answers with
                // `0x45`, the next `handle_packet dispatch` line will simply
                // never appear — the silent-discard signature.
                {
                    let packet_ids: Vec<String> = out
                        .iter()
                        .map(|packet| format!("0x{:02X}", packet.packet_id()))
                        .collect();
                    let uuid_hex: String = self
                        .uuid
                        .iter()
                        .map(|byte| format!("{byte:02x}"))
                        .collect();
                    info!(
                        "Session {} handle_resource_pack_response: PreSpawn bundle out={} packets=[{}] StartGame(unique={}, runtime={}, xuid_entity={}, gamemode={}, seed=0x{:016X}, generator={}, difficulty={}, time={}, dimension={}, rewind={}, hashes={}) PlayerList(uuid={}, username='{}', xuid='{}', actorUniqueId={}) entered PreSpawn (awaiting RequestChunkRadius 0x45 and terrain-ready chunks for PLAYER_SPAWN, then 0x71)",
                        self.session_id,
                        out.len(),
                        packet_ids.join(","),
                        self.entity_runtime_id as i64,
                        self.entity_runtime_id,
                        self.entity_unique_id,
                        self.gamemode,
                        sg_seed,
                        sg_generator,
                        sg_difficulty,
                        sg_time,
                        sg_dimension,
                        sg_rewind,
                        sg_hashes,
                        uuid_hex,
                        self.username,
                        self.xuid,
                        self.entity_runtime_id as i64,
                    );
                }

                Ok(out)
            }
            other => {
                debug!("Session {} sent unknown resource pack status: {}", self.session_id, other);
                Ok(Vec::new())
            }
        }
    }

    /// NetworkSession::onEnterWorld: syncs Time / Difficulty / Spawn (+
    /// weather, so `/weather` survives every join; PM leaves a TODO there).
    /// `PreSpawnPacketHandler::setUp()` sends NONE of these — time,
    /// difficulty and spawn live in `StartGamePacket` (`LevelSettings`)
    /// and are re-synced here on world change / first spawn.
    fn on_enter_world_packets(&self) -> Vec<OutgoingPacket> {
        let (sx, sy, sz) = self.world.spawn();
        let mut out = vec![
            OutgoingPacket::RawWire(set_time_wire(self.world.time())),
            OutgoingPacket::RawWire(set_difficulty_wire(self.world.difficulty() as u32)),
            OutgoingPacket::SetSpawnPosition(SetSpawnPositionPacket::new_player_spawn(
                BlockPos::new(sx, sy, sz),
                0,
            )),
        ];
        if let Some(state) = WeatherState::from_i32(self.world.weather()) {
            if state != WeatherState::Clear {
                for event_id in state.level_events() {
                    out.push(OutgoingPacket::RawWire(level_event_wire(
                        *event_id,
                        DEFAULT_WEATHER_TICKS,
                    )));
                }
            }
        }
        out
    }

    /// `SpawnResponsePacketHandler` + `Player::doFirstSpawn` equivalent:
    /// the client answered `PLAYER_SPAWN` with
    /// `SetLocalPlayerAsInitialized` (`0x71`). Fires the join event exactly
    /// once and enters InGame. It does NOT send `PLAYER_SPAWN` — that
    /// belongs to `notifyTerrainReady()`, fired by the chunk-streaming
    /// threshold in [`Self::do_chunk_requests`]. A `0x71` arriving before
    /// terrain-ready is ignored (the SpawnResponse handler does not exist
    /// yet in the reference), as is a duplicate one after `doFirstSpawn`.
    pub fn handle_set_local_player_as_initialized(
        &mut self,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        info!(
            "Session {} handle_set_local_player_as_initialized dispatch: state={:?} terrain_ready={} spawned={} prespawn_elapsed_ms={}",
            self.session_id,
            self.state,
            self.terrain_ready,
            self.spawned,
            self.prespawn_elapsed().map(|elapsed| elapsed.as_millis()).unwrap_or(0)
        );
        if self.state != SessionState::PreSpawn && self.state != SessionState::InGame {
            return Ok(Vec::new());
        }
        if !self.terrain_ready || self.spawned {
            info!(
                "Session {} handle_set_local_player_as_initialized ignored: terrain_ready={} spawned={} (0x71 before terrain-ready is ignored, like SpawnResponsePacketHandler)",
                self.session_id, self.terrain_ready, self.spawned
            );
            return Ok(Vec::new());
        }
        self.spawned = true;
        self.prespawn_started_at = None;
        self.state = SessionState::InGame;
        self.pending_spawn_broadcast = true;
        info!(
            "Session {} handle_set_local_player_as_initialized: doFirstSpawn (InGame)",
            self.session_id
        );

        let mut out = self.on_enter_world_packets();

        // Scoreboard objectives are client-side state: re-send the
        // current board after every spawn (PocketMine re-sends its
        // objectives on respawn). The manager syncs the persisted
        // personal copy right after this returns (see
        // `sync_scoreboard_after_spawn`), so the global seed sent here
        // is overwritten by the personal board when one exists.
        if let Some(scoreboard) = &self.scoreboard {
            out.extend(
                scoreboard
                    .bedrock_packets()
                    .into_iter()
                    .map(OutgoingPacket::from),
            );
        }

        if !self.joined {
            self.joined = true;
            self.register_self();
            let mut event = PlayerJoinEvent::new(
                self.player_context(),
                format!("{} joined the game", self.username),
            );
            self.fire_event(&mut event);
            // `Server::addOnlinePlayer`: `pocketmine.player.logIn` (AQUA name).
            {
                let fmt_coord = |v: f64| -> String {
                    let s = format!("{:.4}", v);
                    let s = s.trim_end_matches('0').trim_end_matches('.');
                    if s.is_empty() || s == "-0" { "0".to_string() } else { s.to_string() }
                };
                let name = format!("\u{a7}b{}\u{a7}r", self.username);
                let ip = self.client_addr.ip().to_string();
                let port = self.client_addr.port().to_string();
                let id = self.entity_runtime_id.to_string();
                let world = self.world.name.clone();
                let x = fmt_coord(self.position.x as f64);
                let y = fmt_coord(self.position.y as f64);
                let z = fmt_coord(self.position.z as f64);
                info!(
                    "{}",
                    crate::translations::Translator::english()
                        .fill("pocketmine.player.logIn", &[&name, &ip, &port, &id, &world, &x, &y, &z])
                        .unwrap_or_else(|| format!("{}[/{}:{}] logged in with entity id {} at ({}, {}, {}, {})", self.username, ip, port, id, world, x, y, z))
                );
            }
            if !event.join_message.is_empty() {
                self.pending_broadcasts.push(event.join_message);
            }
        }

        Ok(out)
    }

    /// `Player::setViewDistance` equivalent: clamps via
    /// `Server::getAllowedViewDistance` (`max(2, min(distance, max_view_distance))`),
    /// recomputes the spawn threshold, schedules chunk ordering and sends
    /// `ChunkRadiusUpdatedPacket` — and only that. Chunks stream from
    /// [`Self::do_chunk_requests`]; nothing else is sent here.
    pub fn set_view_distance(&mut self, distance: i32) -> Vec<OutgoingPacket> {
        // (PocketMine fires `PlayerViewDistanceChangeEvent` on change; the
        // plugin bridge has no such event, so no event is fired here.)
        // `Server::getViewDistance()` is `max(2, config view-distance)` and
        // `getAllowedViewDistance()` is `max(2, min(distance, memory
        // .getViewDistance(getViewDistance())))`; `MemoryManager` is
        // identity outside low memory, so the ceiling is `max(2, max)`.
        let clamped = distance.clamp(2, self.max_view_distance.max(2));
        self.chunk_radius = clamped;
        self.view_distance_received = true;
        self.spawn_threshold =
            ((clamped.min(CHUNK_SENDING_SPAWN_RADIUS) as f64).powi(2) * std::f64::consts::PI) as i32;
        self.next_chunk_order_run = 0;
        info!(
            "Session {} handle_chunk_radius_request: RequestChunkRadius 0x45 radius={} clamped={} spawn_threshold={} state={:?} max_view_distance={}",
            self.session_id, distance, clamped, self.spawn_threshold, self.state, self.max_view_distance
        );
        vec![OutgoingPacket::ChunkRadiusUpdated(
            ChunkRadiusUpdatedPacket::new(clamped),
        )]
    }

    /// Handles RequestChunkRadiusPacket (0x45).
    ///
    /// `PreSpawnPacketHandler::handleRequestChunkRadius` and
    /// `InGamePacketHandler::handleRequestChunkRadius` both delegate to
    /// `Player::setViewDistance()` — no spawn forcing, no publisher update,
    /// no chunks. The old fallback that force-spawned on the first radius
    /// request inverted the protocol (PLAYER_SPAWN before terrain-ready)
    /// and the 1.26 client closed the session ~0.3 s after login.
    pub fn handle_chunk_radius_request(
        &mut self,
        packet: RequestChunkRadiusPacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        info!(
            "Session {} handle_chunk_radius_request dispatch: radius={} state={:?} (PreSpawn handleRequestChunkRadius -> setViewDistance)",
            self.session_id, packet.radius, self.state
        );
        if !(self.state == SessionState::InGame || self.state == SessionState::PreSpawn) {
            return Err(SessionError::UnexpectedPacket {
                state: self.state,
                packet_id: 0x45,
            });
        }
        Ok(self.set_view_distance(packet.radius))
    }

    /// `ChunkSelector::selectChunks` port (nearest-first rings over the
    /// circle of `radius` chunks centered on the given chunk). Mirrors the
    /// reference exactly: ring `subRadius` covers
    /// `subRadius^2 <= dist^2 < (subRadius+1)^2`, the left bound is
    /// `(int)(subRadius / M_SQRT2)`, and coordinates are mirrored into four
    /// quadrants (plus the diagonal mirror when `x != z`).
    fn select_chunks(radius: i32, center_x: i32, center_z: i32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        if radius <= 0 {
            return out;
        }
        for sub_radius in 0..radius {
            let sub_sq = sub_radius * sub_radius;
            let next_sq = (sub_radius + 1) * (sub_radius + 1);
            let min_x = (sub_radius as f64 / std::f64::consts::SQRT_2) as i32;
            let mut last_z = 0;
            let mut x = sub_radius;
            while x >= min_x {
                let mut z = last_z;
                while z <= x {
                    let dist_sq = x * x + z * z;
                    if dist_sq >= next_sq {
                        break;
                    }
                    if dist_sq >= sub_sq {
                        last_z = z;
                        /* Top right quadrant */
                        out.push((center_x + x, center_z + z));
                        /* Top left quadrant */
                        out.push((center_x - x - 1, center_z + z));
                        /* Bottom right quadrant */
                        out.push((center_x + x, center_z - z - 1));
                        /* Bottom left quadrant */
                        out.push((center_x - x - 1, center_z - z - 1));
                        if x != z {
                            /* Top right quadrant mirror */
                            out.push((center_x + z, center_z + x));
                            /* Top left quadrant mirror */
                            out.push((center_x - z - 1, center_z + x));
                            /* Bottom right quadrant mirror */
                            out.push((center_x + z, center_z - x - 1));
                            /* Bottom left quadrant mirror */
                            out.push((center_x - z - 1, center_z - x - 1));
                        }
                    }
                    z += 1;
                }
                x -= 1;
            }
        }
        out
    }

    /// Publisher-update radius in blocks for the current view distance
    /// (`NetworkSession::syncViewAreaCenterPoint`: `viewDistance * 16`).
    fn publisher_radius_blocks(view_distance: i32) -> u32 {
        (view_distance.max(0) as u32) * 16
    }

    /// `Player::doChunkRequests` pass (driven by `NetworkSession::tick()`
    /// in the reference; here driven once per central tick by
    /// [`SessionManager::drive_chunk_requests`], so streaming progresses
    /// even when the client sends no further packets after
    /// `RequestChunkRadius`):
    ///
    /// - when an ordering pass is scheduled, `orderChunks()` runs: chunks
    ///   outside the new radius are unloaded and, if the load/unload sets are
    ///   non-empty, a `NetworkChunkPublisherUpdate` (center = player block,
    ///   radius = viewDistance * 16) is queued before any chunk;
    /// - up to `CHUNK_SENDING_PER_TICK` missing `LevelChunk`s are sent
    ///   nearest-first, each with dimension 0, `sub_chunk_request_limit`
    ///   `None`, cache disabled, no blob hashes, `client_biome_update`
    ///   `false` (`ChunkRequestTask` creation);
    /// - each sent chunk advances the terrain-ready counter; the chunk that
    ///   reaches `spawn_threshold` fires `notifyTerrainReady()` — the
    ///   `PlayStatusPacket::PLAYER_SPAWN` is queued right after that chunk.
    ///
    /// No-op until `RequestChunkRadius` set the view distance.
    /// True when [`Self::do_chunk_requests`] would stream terrain to this
    /// session (the manager uses it to plan and request columns).
    pub fn wants_chunk_streaming(&self) -> bool {
        self.view_distance_received
            && (self.state == SessionState::PreSpawn || self.state == SessionState::InGame)
    }

    /// Columns the next [`Self::do_chunk_requests`] pass will stream.
    ///
    /// Generation never runs on the tick thread: the manager requests this
    /// list (plus lookahead) from `crate::chunk_pipeline` and streams only the
    /// columns whose payload is already cached.
    pub fn next_chunk_columns(&self) -> Vec<(i32, i32)> {
        self.upcoming_chunk_columns(CHUNK_SENDING_PER_TICK)
    }

    pub fn plan_chunk_requests(&mut self) -> ChunkRequestPlan {
        let mut plan = ChunkRequestPlan::default();
        if !self.view_distance_received {
            return plan;
        }
        if !(self.state == SessionState::PreSpawn || self.state == SessionState::InGame) {
            return plan;
        }

        // `Player::doChunkRequests()`: `if (next !== PHP_INT_MAX &&
        // next-- <= 0) { next = PHP_INT_MAX; orderChunks(); }` — trigger
        // when the *old* value is <= 0, not when the decremented value is.
        let mut ordered = false;
        if self.next_chunk_order_run != i32::MAX {
            let old = self.next_chunk_order_run;
            self.next_chunk_order_run -= 1;
            if old <= 0 {
                self.next_chunk_order_run = i32::MAX;
                ordered = true;
            }
        }

        // `orderChunks()`: selection uses `Server::getAllowedViewDistance(
        // viewDistance)` while `syncViewAreaCenterPoint(location,
        // viewDistance)` (radius `*16`) uses the stored value. They coincide
        // once `set_view_distance` clamped, but the split keeps the port
        // exact if the ceiling moves between calls.
        let stored_view_distance = self.chunk_radius;
        if ordered || (self.chunk_load_queue.is_empty() && self.sent_chunks.is_empty()) {
            let allowed_radius =
                stored_view_distance.clamp(2, self.max_view_distance.max(2));
            let curr_cx = (self.position.x.floor() as i32) >> 4;
            let curr_cz = (self.position.z.floor() as i32) >> 4;
            let needed = Self::select_chunks(allowed_radius, curr_cx, curr_cz);
            let needed_set: HashSet<(i32, i32)> = needed.iter().copied().collect();

            let before = self.sent_chunks.len();
            self.sent_chunks.retain(|chunk| needed_set.contains(chunk));
            let unloaded = before - self.sent_chunks.len();

            self.chunk_load_queue = needed
                .into_iter()
                .filter(|chunk| !self.sent_chunks.contains(chunk))
                .collect();

            // `orderChunks()` syncs the view-area center point when the
            // load/unload sets are non-empty — always before the chunks.
            if ordered && (!self.chunk_load_queue.is_empty() || unloaded > 0) {
                let center = BlockPos::new(
                    self.position.x.floor() as i32,
                    self.position.y.floor() as i32,
                    self.position.z.floor() as i32,
                );
                plan.publisher_update = Some(OutgoingPacket::NetworkChunkPublisherUpdate(
                    NetworkChunkPublisherUpdatePacket::new(
                        center,
                        Self::publisher_radius_blocks(stored_view_distance),
                    ),
                ));
            }
        }

        if self.chunk_load_queue.is_empty() {
            // Deadlock instrumentation: `do_chunk_requests` ran (client sent
            // *something* after the radius) but there was nothing to stream.
            if ordered || plan.publisher_update.is_some() {
                debug!(
                    "Session {} do_chunk_requests: view_distance_received={} chunk_radius={} spawn_threshold={} spawn_chunk_load_count={} sent_chunks={} missing=0 out={} ordered={} state={:?}",
                    self.session_id,
                    self.view_distance_received,
                    self.chunk_radius,
                    self.spawn_threshold,
                    self.spawn_chunk_load_count,
                    self.sent_chunks.len(),
                    usize::from(plan.publisher_update.is_some()),
                    ordered,
                    self.state
                );
            }
            plan.prefetch = self.upcoming_chunk_columns(CHUNK_PREFETCH_PER_TICK);
            return plan;
        }

        let take_count = self.chunk_load_queue.len().min(CHUNK_SENDING_PER_TICK);
        plan.columns = self
            .chunk_load_queue
            .iter()
            .take(take_count)
            .copied()
            .collect();
        plan.prefetch = self.upcoming_chunk_columns(CHUNK_PREFETCH_PER_TICK);
        plan
    }

    /// Streams the columns of a plan, generating any missing payload
    /// synchronously.
    ///
    /// This is PocketMine's `Player::doChunkRequests()` shape and what tests
    /// and block resends use. The tick loop does **not** call it: it uses
    /// [`Self::plan_chunk_requests`] plus cache-only packets, so terrain
    /// generation never runs on the tick thread.
    pub fn do_chunk_requests(&mut self) -> Vec<OutgoingPacket> {
        let mut plan = self.plan_chunk_requests();
        plan.ready = plan
            .columns
            .iter()
            .map(|&(cx, cz)| (cx, cz, self.create_chunk_packet(cx, cz)))
            .collect();
        self.commit_chunk_requests(plan)
    }

    /// Commits a plan: queues the publisher update, then every ready
    /// `LevelChunk`, and advances the terrain-ready counter. Columns whose
    /// payload was not ready stay in `chunk_load_queue` for a later pass.
    pub fn commit_chunk_requests(&mut self, plan: ChunkRequestPlan) -> Vec<OutgoingPacket> {
        let mut out = Vec::with_capacity(plan.ready.len() + 1);
        if let Some(update) = plan.publisher_update {
            out.push(update);
        }

        let sent = plan.ready.len();
        for (cx, cz, packet) in plan.ready {
            self.sent_chunks.insert((cx, cz));
            if !self.chunk_load_queue.is_empty() {
                self.chunk_load_queue.retain(|queued| *queued != (cx, cz));
            }
            out.push(OutgoingPacket::LevelChunk(packet));
            // `Player::requestChunks()` completion callback: count toward the
            // terrain-ready threshold.
            if self.spawn_chunk_load_count == -1 {
                // Already fired: keep streaming normally.
            } else if self.spawn_chunk_load_count == self.spawn_threshold {
                self.spawn_chunk_load_count = -1;
                if !self.terrain_ready {
                    self.terrain_ready = true;
                    info!(
                        "Session {} do_chunk_requests: notifyTerrainReady PLAYER_SPAWN sent (threshold={} chunk_radius={} state={:?})",
                        self.session_id, self.spawn_threshold, self.chunk_radius, self.state
                    );
                    out.push(OutgoingPacket::PlayStatus(PlayStatusPacket {
                        status: PlayStatusPacket::PLAYER_SPAWN,
                    }));
                }
            } else {
                self.spawn_chunk_load_count += 1;
            }
        }

        debug!(
            "Session {} do_chunk_requests: sent {} chunks (spawn_chunk_load_count={}/{} terrain_ready={} sent_chunks={} out={})",
            self.session_id,
            sent,
            self.spawn_chunk_load_count,
            self.spawn_threshold,
            self.terrain_ready,
            self.sent_chunks.len(),
            out.len()
        );

        out
    }

    /// Columns this session will need soon, nearest-first, for the generation
    /// pipeline. Never mutates the session.
    pub fn upcoming_chunk_columns(&self, limit: usize) -> Vec<(i32, i32)> {
        let mut columns: Vec<(i32, i32)> = self
            .chunk_load_queue
            .iter()
            .take(limit)
            .copied()
            .collect();
        if columns.len() >= limit || !self.wants_chunk_streaming() {
            return columns;
        }
        let allowed_radius = self.chunk_radius.clamp(2, self.max_view_distance.max(2));
        let curr_cx = (self.position.x.floor() as i32) >> 4;
        let curr_cz = (self.position.z.floor() as i32) >> 4;
        for chunk in Self::select_chunks(allowed_radius, curr_cx, curr_cz) {
            if columns.len() >= limit {
                break;
            }
            if !self.sent_chunks.contains(&chunk) && !columns.contains(&chunk) {
                columns.push(chunk);
            }
        }
        columns
    }

    /// Handles serverbound `MovePlayerPacket` (0x13).
    ///
    /// Mirrors `InGamePacketHandler`'s
    /// `#[SilentDiscard(MovePlayerPacket::class)]`: the packet is discarded
    /// without processing or response. Movement arrives in
    /// `PlayerAuthInput` (0x90); serverbound `MovePlayer` echoes add no
    /// information (per the reference comment: "Not needed, noisy debug
    /// when landing on ground").
    pub fn handle_move_player(&mut self) -> Result<Vec<OutgoingPacket>, SessionError> {
        Ok(Vec::new())
    }

    /// Handles PlayerAuthInputPacket (0x90).
    ///
    /// Mirrors `InGamePacketHandler::handlePlayerAuthInput`:
    /// - NaN/Inf in position/rotation is discarded,
    /// - the client position is the eye (- 1.62 gives the feet),
    /// - rotation is folded into [0, 360),
    /// - sneak/sprint/swim/glide/fly toggles are edge-detected and flagged
    ///   for a SetActorData broadcast by the manager.
    ///
    /// In PreSpawn / SpawnResponse the reference handlers
    /// (`PreSpawnPacketHandler`, `SpawnResponsePacketHandler`) silently
    /// discard `PlayerAuthInput` ("spammed after StartGame even though the
    /// player has no controls"), so movement and chunk streaming here only
    /// apply in InGame. Chunk streaming itself belongs to
    /// [`Self::do_chunk_requests`] (`Player::doChunkRequests`), not to
    /// each input packet.
    pub fn handle_player_auth_input(
        &mut self,
        packet: PlayerAuthInputPacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        if self.state != SessionState::InGame {
            return Ok(Vec::new());
        }
        for component in [
            packet.position.x,
            packet.position.y,
            packet.position.z,
            packet.pitch,
            packet.yaw,
            packet.head_yaw,
            packet.move_vec_x,
            packet.move_vec_z,
        ] {
            if !component.is_finite() {
                return Ok(Vec::new());
            }
        }
        let raw_eye = packet.position;
        let raw_yaw = packet.yaw;
        let raw_pitch = packet.pitch;
        // Canonical Bedrock storage, identical to `teleport`: yaw folds to
        // `[0, 360)` and pitch to `(-180, 180]` via `java_sync`. The old
        // manual wrap stored pitch in `[0, 360)`, so after any teleport a
        // looking-up pitch of -10 was stored as 350 and every subsequent
        // input looked like a 360-degree movement (and broadcast wrong).
        // `mut`: a plugin may rewrite the `PlayerMoveEvent` destination
        // (`setTo`), which then replaces these before they are applied.
        let mut yaw = crate::java_sync::normalize_bedrock_yaw(raw_yaw);
        let mut pitch = crate::java_sync::bedrock_pitch_to_java(raw_pitch);
        let mut new_feet = Vector3f::new(
            (raw_eye.x * 10_000.0).round() / 10_000.0,
            ((raw_eye.y - EYE_HEIGHT) * 10_000.0).round() / 10_000.0,
            (raw_eye.z * 10_000.0).round() / 10_000.0,
        );

        // If a teleport is pending (force_move_sync), ignore the client's
        // reported position until it matches the server's position. This
        // matches PocketMine's forceMoveSync and prevents desync after /tp.
        if self.force_move_sync {
            let dx = new_feet.x - self.position.x;
            let dy = new_feet.y - self.position.y;
            let dz = new_feet.z - self.position.z;
            let distance_sq = dx * dx + dy * dy + dz * dz;
            // Client has confirmed the teleported position (PM tolerates 1
            // block for client-side physics at spawn).
            if distance_sq <= 1.0 {
                self.force_move_sync = false;
                // Fall through to normal handling with server position.
            } else {
                // Client hasn't confirmed yet: keep server position and
                // re-send MovePlayerPacket to correct the client.
                // Do NOT generate or stream chunks until the client confirms
                // the teleport, otherwise the client gets flooded with chunks
                // for a position it hasn't reached yet and disconnects.
                let packet = self.create_move_player_packet(2, None, None);
                self.pending_outgoing.push(OutgoingPacket::RawWire(packet));
                return Ok(Vec::new());
            }
        }

        let old_cx = (self.position.x.floor() as i32) >> 4;
        let old_cz = (self.position.z.floor() as i32) >> 4;

        // PM `Player::processMostRecentMovements`: `from` is the last
        // location (feet + yaw/pitch + world), `to` the new one. The
        // PlayerAuthInput position is the eye; `new_feet` already removed
        // `EYE_HEIGHT` above, so both endpoints are feet-based `Location`s
        // like `Player::getLocation()` returns.
        let world_name = self.world.name.clone();
        let from = MoveLocation::new(
            self.position.x as f64,
            self.position.y as f64,
            self.position.z as f64,
            self.yaw as f64,
            self.pitch as f64,
            world_name.clone(),
        );
        let to = MoveLocation::new(
            new_feet.x as f64,
            new_feet.y as f64,
            new_feet.z as f64,
            yaw as f64,
            pitch as f64,
            world_name,
        );
        let dx = from.x - to.x;
        let dy = from.y - to.y;
        let dz = from.z - to.z;
        let dist_sq = dx * dx + dy * dy + dz * dz;
        let has_moved_position = dist_sq > 0.0001;
        let has_moved_rotation = (self.yaw - yaw).abs() > 0.0001 || (self.pitch - pitch).abs() > 0.0001;
        let has_moved_for_move = has_moved_position || has_moved_rotation;

        let block_from = (from.x.floor() as i32, from.y.floor() as i32, from.z.floor() as i32);
        let block_to = (to.x.floor() as i32, to.y.floor() as i32, to.z.floor() as i32);
        let block_changed = block_from != block_to;
        let new_cx = (to.x.floor() as i32) >> 4;
        let new_cz = (to.z.floor() as i32) >> 4;
        let chunk_changed = new_cx != old_cx || new_cz != old_cz;

        // PlayerMoveEvent dispatch discipline:
        // 1. Never dispatch on pure rotation / camera turns (0 IPC roundtrips when standing still).
        // 2. Dispatch immediately when the player crosses a chunk boundary (`chunk_changed == true`),
        //    ensuring plugins tracking chunk borders, claim regions, or world boundaries are alerted.
        // 3. While moving within chunks, throttle event dispatch to at most once every 4 movement
        //    packets (~5 Hz) when a block has changed, preventing 20-30/sec synchronous IPC calls
        //    from stalling the main server tick thread.
        self.move_events = self.move_events.wrapping_add(1);
        let should_dispatch_move = has_moved_position
            && (chunk_changed || (block_changed && self.move_events % 4 == 0));

        if self
            .plugins
            .as_ref()
            .map(|plugins| plugins.has_listeners("PlayerMoveEvent"))
            .unwrap_or(false)
            && should_dispatch_move
        {
            // Upstream the player is already standing at `to` when the
            // event fires, so the snapshot carries the new position.
            let mut context = self.player_context();
            context.apply_position(to.x, to.y, to.z, to.yaw, to.pitch);
            let mut event = PlayerMoveEvent::new(context, from.clone(), to.clone());
            self.fire_event(&mut event);
            if event.cancelled {
                return Ok(Vec::new());
            }
            // PM: `if ($to->distanceSquared($ev->getTo()) > 0.01)` the
            // plugin rewrote the destination (`setTo`), so teleport there.
            // World changes via `setTo` are ignored: this server has a
            // single world, so only position/rotation are adopted.
            if to.distance_squared(&event.to) > 0.01 {
                new_feet = Vector3f::new(
                    event.to.x as f32,
                    event.to.y as f32,
                    event.to.z as f32,
                );
                yaw = event.to.yaw as f32;
                pitch = event.to.pitch as f32;
            }
        }

        // Rotation is always accepted; position follows PM's
        // if (!$this->forceMoveSync && $hasMoved).
        let position_changed = !self.force_move_sync && has_moved_for_move;
        self.yaw = yaw;
        self.pitch = pitch;
        // Head rotation is independent of the body rotation (Bedrock
        // `PlayerAuthInputPacket.headYaw`): Java viewers render it with
        // `EntityHeadRotationPacket`, so it must survive the registry
        // round-trip instead of being dropped here.
        self.head_yaw = crate::java_sync::normalize_bedrock_yaw(packet.head_yaw);
        if position_changed {
            let previous_y = self.position.y;
            self.position = new_feet;
            self.pending_move_broadcast = true;
            // `Player::actuallyHandleMovement()` -> `Entity::move()`:
            // `updateFallState($dy, $this->onGround)` runs after the new
            // position is applied, so the ground check uses the new feet.
            self.update_fall_state(new_feet.y - previous_y);
        }
        self.register_self();

        // Movement toggles (PlayerAuthInputFlags -> Living flags).
        let flags = parse_input_flags(&packet.input_data);
        if flags != self.last_input_flags {
            let mut data_changed = false;
            if has_input_flag(flags, INPUT_FLAG_START_SNEAKING) && !self.is_sneaking {
                self.is_sneaking = true;
                data_changed = true;
            } else if has_input_flag(flags, INPUT_FLAG_STOP_SNEAKING) && self.is_sneaking {
                self.is_sneaking = false;
                data_changed = true;
            }
            if has_input_flag(flags, INPUT_FLAG_START_SPRINTING) && !self.is_sprinting {
                self.is_sprinting = true;
                data_changed = true;
            } else if has_input_flag(flags, INPUT_FLAG_STOP_SPRINTING) && self.is_sprinting {
                self.is_sprinting = false;
                data_changed = true;
            }
            if has_input_flag(flags, INPUT_FLAG_START_SWIMMING) && !self.is_swimming {
                self.is_swimming = true;
                data_changed = true;
            } else if has_input_flag(flags, INPUT_FLAG_STOP_SWIMMING) && self.is_swimming {
                self.is_swimming = false;
                data_changed = true;
            }
            if has_input_flag(flags, INPUT_FLAG_START_GLIDING) && !self.is_gliding {
                self.is_gliding = true;
                data_changed = true;
            } else if has_input_flag(flags, INPUT_FLAG_STOP_GLIDING) && self.is_gliding {
                self.is_gliding = false;
                data_changed = true;
            }
            if has_input_flag(flags, INPUT_FLAG_START_FLYING) {
                if self.gamemode == 1 && !self.is_flying {
                    self.is_flying = true;
                    // `Player::setFlying(true)`: `resetFallDistance()`.
                    self.fall_distance = 0.0;
                    self.pending_outgoing
                        .push(OutgoingPacket::RawWire(self.create_update_abilities_packet()));
                }
            } else if has_input_flag(flags, INPUT_FLAG_STOP_FLYING) {
                if self.is_flying {
                    self.is_flying = false;
                    self.fall_distance = 0.0;
                    self.pending_outgoing
                        .push(OutgoingPacket::RawWire(self.create_update_abilities_packet()));
                }
            }
            let _ = has_input_flag(flags, INPUT_FLAG_START_JUMPING);
            let _ = has_input_flag(flags, INPUT_FLAG_MISSED_SWING);
            if data_changed {
                self.pending_data_broadcast = true;
            }
            self.last_input_flags = flags;
        }

        // Chunk streaming itself lives in `do_chunk_requests()`
        // (`Player::doChunkRequests`); movement only schedules the next
        // `orderChunks()` run when the player crosses a chunk boundary.
        let curr_cx = (self.position.x.floor() as i32) >> 4;
        let curr_cz = (self.position.z.floor() as i32) >> 4;
        let moved = curr_cx != old_cx || curr_cz != old_cz;
        if moved {
            self.next_chunk_order_run = 0;
        }

        let out: Vec<OutgoingPacket> = Vec::new();

        // Tail-shape diagnostic: the input_data tail (item payloads +
        // block actions) only appears when it rides a real interaction, so
        // log its length only when it changes — never per packet.
        if packet.input_data.len() != self.last_input_len {
            debug!(
                "auth_input tail len={} (was {})",
                packet.input_data.len(),
                self.last_input_len
            );
            self.last_input_len = packet.input_data.len();
        }

        // Block break / interact actions ride in the input_data tail behind
        // the movement fields. Handling runs after chunk streaming so a
        // cancelled break can resend its chunk without it being regenerated
        // above. Parsing is best-effort and never affects movement. It is
        // NOT gated on plugin listeners: vanilla break/place must edit the
        // world even when no plugin listens (Fase 1/2 sync Bedrock -> Java).
        // `handle_block_actions` itself fires the cancellable events only
        // when a plugin manager is installed (`fire_event` is a no-op
        // otherwise) and queues the authoritative `SetBlock` either way.
        self.handle_block_actions(&packet.input_data);

        Ok(out)
    }

    /// Fires block events from `PlayerAuthInput` block actions.
    ///
    /// Decodes the tail with [`parse_block_actions_result`], which also
    /// returns the embedded `ItemInteractionData` when the client put the
    /// item payloads in this packet. Reference order
    /// (`target/axolotl-pm` `InGamePacketHandler::handlePlayerAuthInput`):
    /// `handleUseItemTransaction` (the embedded interaction) runs FIRST,
    /// then `itemStackRequest` (the Q drop when no window is open), then
    /// `blockActions` LAST — so the
    /// embedded `UseItem` CLICK_BLOCK is applied through
    /// [`Self::handle_use_item_place`] before the actions below run. The
    /// standalone `InventoryTransactionPacket` path still works for clients
    /// that keep sending the legacy packet.
    ///
    /// Break flow: `handlePlayerActionFromData(PREDICT_DESTROY_BLOCK)` calls
    /// `Player::breakBlock`, which runs `World::useBreakOn` ->
    /// `World::setBlockAt(AIR)`. `setBlockAt` only records the edit in
    /// `World::$changedBlocks`; the broadcast happens on the **next**
    /// `World::actuallyDoTick`: for each chunk with changes,
    /// `createBlockUpdatePackets` builds one `UpdateBlockPacket`
    /// (`FLAG_NETWORK`, `DATA_LAYER_NORMAL`, plus a `BlockActorDataPacket`
    /// for container tiles) and `broadcastPacketToPlayersUsingChunk`
    /// delivers it to exactly the players with that chunk in view
    /// (at most once per viewer per tick, buffered by chunk). Above 512
    /// changed blocks in one chunk PM instead resends the whole `LevelChunk`
    /// via `Player::onChunkChanged`; this port always sends per-block
    /// `UpdateBlockPacket`s, which converges to the same state.
    ///
    /// Rust equivalent here:
    /// - `START_BREAK` fires a cancellable `PlayerInteractEvent`
    ///   (left click). Nothing is applied, so cancellation needs no undo.
    ///   In PM `START_BREAK` also drives `attackBlock` /
    ///   `SurvivalBlockBreakHandler`; the authoritative break still arrives
    ///   as `PREDICT_DESTROY_BLOCK`, which is what this port acts on.
    /// - `PREDICT_DESTROY_BLOCK` fires a cancellable `BlockBreakEvent` with
    ///   the current block id. When not cancelled the break is applied
    ///   authoritatively (air edit queued as a manager-level `SetBlock` so
    ///   every viewer gets the change); when cancelled the chunk is
    ///   resent to this session to undo the client's prediction. PM
    ///   instead `syncBlocksNearby`s the 6 neighbours to the breaker only;
    ///   a whole-chunk resend to the breaker is the same undo.
    ///   That `SetBlock` goes through `apply_actions` -> `world.set_block`,
    ///   which is what enqueues the edit for Fase 1 (Java
    ///   `world.take_block_changes`) and Fase 2 (`poll_block_changes`
    ///   broadcasts the `UpdateBlockPacket` to chunk viewers, matching
    ///   PM's next-tick delivery except the dispatch path polls in the
    ///   same dispatch instead of waiting one tick).
    /// - `BlockPlaceEvent` is NOT fired from block actions: placement
    ///   travels in `InventoryTransactionPacket` (`UseItem` CLICK_BLOCK) and
    ///   is applied by [`Self::handle_use_item_place`], not by block
    ///   actions. PM also accepts the same `UseItemTransactionData`
    ///   embedded in `PlayerAuthInputPacket::itemInteractionData`
    ///   (`handleUseItemTransaction` runs BEFORE the block actions); this
    ///   port now decodes that embedded form (`parse_block_actions_result`
    ///   returns the [`ItemInteractionData`] too) and reuses the same
    ///   placement path, including the cancellable `BlockPlaceEvent`.
    /// - `CREATIVE_PLAYER_DESTROY_BLOCK` is intentionally ignored here too:
    ///   PM notes the client sends `PREDICT_DESTROY_BLOCK` anyway.
    fn handle_block_actions(&mut self, input_data: &[u8]) {
        let (actions, interaction, request) = parse_block_actions_result(input_data);

        // Reference order: the embedded item interaction (the same
        // `UseItemTransactionData` the legacy packet carries) is handled
        // BEFORE the block actions. Placement reuses the exact
        // standalone-packet path, including the cancellable BlockPlaceEvent.
        if let Some(interaction) = interaction {
            self.handle_use_item_place(&interaction.transaction);
        }

        // `handlePlayerAuthInput` -> `handleItemStackRequest` for the embedded
        // request: with no window open a modern client drops with Q through
        // `PlayerAuthInput` (`PERFORM_ITEM_STACK_REQUEST`), not the standalone
        // 0x93 packet, so it must run before the empty-actions return below.
        if let Some(request) = request {
            let out = self.handle_item_stack_request(
                bedrock_protocol::packets::item_stack_request::ItemStackRequestPacket::with_requests(
                    vec![request],
                ),
            );
            self.pending_outgoing.extend(out);
        }

        if actions.is_empty() {
            // A client that flags PERFORM_BLOCK_ACTIONS but decodes to zero
            // actions used to be invisible (old code bailed silently and all
            // embedded payloads were dropped before the fix). Report it at
            // most once per 2 seconds, with the tail length and the first
            // bytes so a wire-layout regression is easy to spot in the log.
            if has_input_flag(
                parse_input_flags(input_data),
                INPUT_FLAG_PERFORM_BLOCK_ACTIONS,
            ) {
                let now = std::time::Instant::now();
                let due = self
                    .last_block_actions_diag
                    .map_or(true, |last| now.duration_since(last).as_secs_f32() >= 2.0);
                if due {
                    self.last_block_actions_diag = Some(now);
                    let preview_len = input_data.len().min(24);
                    let preview: Vec<String> = input_data[..preview_len]
                        .iter()
                        .map(|byte| format!("{:02x}", byte))
                        .collect();
                    debug!(
                        "block actions flagged but none decoded: input_data len={} hex[0..{}]={}",
                        input_data.len(),
                        preview_len,
                        preview.join(" ")
                    );
                }
            }
            return;
        }

        let types: Vec<String> = actions
            .iter()
            .map(|action| action.action_type.to_string())
            .collect();
        debug!("block_actions types={}", types.join(","));

        self.apply_block_actions(actions);
    }

    /// PM `InGamePacketHandler::handlePlayerActionFromData` dispatch for the
    /// validated block actions of one `PlayerAuthInputPacket`. Split from
    /// [`Self::handle_block_actions`] so tests can drive the exact PM state
    /// machine without rebuilding the wire tail.
    fn apply_block_actions(&mut self, actions: Vec<PlayerBlockAction>) {
        for action in actions {
            match action.action_type {
                BLOCK_ACTION_START_BREAK | BLOCK_ACTION_CONTINUE_DESTROY => {
                    let Some((x, y, z)) = action.position else {
                        continue;
                    };
                    // PM `InGamePacketHandler`: the client sends
                    // CONTINUE_DESTROY_BLOCK for the block it is already
                    // destroying right before `PREDICT_DESTROY_BLOCK`; it
                    // must not count as a new left-click
                    // (`$lastBlockAttacked` dedup).
                    if self.last_block_attacked == Some((x, y, z)) {
                        continue;
                    }
                    // PM `Player::attackBlock`: cancellable LEFT_CLICK event.
                    let block_id = self.world.block_at(x, y, z);
                    let mut event = PlayerInteractEvent::new(
                        self.player_context(),
                        self.world.name.clone(),
                        x,
                        y,
                        z,
                        PlayerInteractEvent::ACTION_LEFT_CLICK,
                    );
                    self.fire_event(&mut event);
                    self.last_block_attacked = Some((x, y, z));
                    if event.cancelled {
                        // PM: `attackBlock` returning false triggers
                        // `syncBlocksNearby` (authoritative resend).
                        let chunk = (x >> 4, z >> 4);
                        if self.sent_chunks.remove(&chunk) {
                            self.pending_outgoing.push(OutgoingPacket::LevelChunk(
                                self.create_chunk_packet(chunk.0, chunk.1),
                            ));
                        }
                        continue;
                    }
                    // PM `attackBlock` returns before creating the handler
                    // in creative because the client forecasts the break and
                    // sends `PREDICT_DESTROY_BLOCK` itself. A client that
                    // *digs* (START/CRACK) needs server-driven progress even
                    // when the session is flagged creative (its own gamemode
                    // view can lag behind `syncAbilities`), so creative digs
                    // are served instantly (instabuild semantics: one tick)
                    // instead of being dropped.
                    let creative = self.gamemode == 1;
                    if self.gamemode == 2 || self.gamemode == 3 {
                        continue;
                    }
                    let break_secs = if creative {
                        Some(0.0)
                    } else {
                        crate::survival::break_time_secs(
                            block_id,
                            &self.inventory.held_item(),
                            self.is_in_water(),
                            self.on_ground,
                            0,
                            0,
                        )
                    };
                    if let Some(secs) = break_secs {
                        // `calculateBreakProgressPerTick`: seconds * 20
                        // = ticks, progress = 1 / ticks.
                        let ticks = secs * 20.0;
                        let break_speed = if creative || ticks <= 0.0 {
                            1.0
                        } else {
                            1.0 / ticks
                        };
                        self.break_handler = Some(BreakHandlerState {
                            pos: (x, y, z),
                            targeted_face: action.face.unwrap_or(0),
                            break_speed,
                            break_progress: 0.0,
                            fx_ticker: 0,
                            max_player_distance: 16,
                        });
                        // PM handler constructor: broadcast
                        // `BLOCK_START_BREAK` with `65535 * breakSpeed` to
                        // the viewers of the block (the digger included) —
                        // this drives the client's crack rendering in
                        // server-auth breaking; the client sends
                        // `PREDICT_DESTROY_BLOCK` when its crack completes.
                        self.pending_actions.push(PluginAction::BroadcastLevelEvent {
                            event_id: LEVEL_EVENT_BLOCK_START_BREAK,
                            event_data: (65535.0 * break_speed) as i32,
                            x,
                            y,
                            z,
                        });
                        debug!(
                            "break handler started: ({},{},{}) speed/tick={:.4}",
                            x, y, z, break_speed
                        );
                    }
                }
                BLOCK_ACTION_CRACK_BREAK => {
                    let Some((x, y, z)) = action.position else {
                        continue;
                    };
                    // PM `continueBreakBlock`: refresh the targeted face on
                    // the current target only.
                    if let Some(handler) = self.break_handler.as_mut() {
                        if handler.pos == (x, y, z) {
                            if let Some(face) = action.face {
                                handler.targeted_face = face;
                            }
                        }
                    }
                    self.last_block_attacked = Some((x, y, z));
                }
                BLOCK_ACTION_STOP_BREAK | BLOCK_ACTION_ABORT_BREAK => {
                    let Some((x, y, z)) = action.position else {
                        continue;
                    };
                    // PM `stopBreakBlock`: drop the handler for the current
                    // target (`__destruct` broadcasts BLOCK_STOP_BREAK).
                    if let Some(handler) = self
                        .break_handler
                        .take_if(|handler| handler.pos == (x, y, z))
                    {
                        self.pending_actions.push(PluginAction::BroadcastLevelEvent {
                            event_id: LEVEL_EVENT_BLOCK_STOP_BREAK,
                            event_data: 0,
                            x: handler.pos.0,
                            y: handler.pos.1,
                            z: handler.pos.2,
                        });
                    }
                    if self.last_block_attacked == Some((x, y, z)) {
                        self.last_block_attacked = None;
                    }
                }
                BLOCK_ACTION_PREDICT_DESTROY => {
                    let Some((x, y, z)) = action.position else {
                        continue;
                    };
                    let block_id = self.world.block_at(x, y, z);
                    if self.gamemode == 2
                        || self.gamemode == 3
                        || (self.gamemode == 0
                            && crate::survival::block_hardness(block_id).is_none())
                    {
                        let chunk = (x >> 4, z >> 4);
                        if self.sent_chunks.remove(&chunk) {
                            self.pending_outgoing.push(OutgoingPacket::LevelChunk(
                                self.create_chunk_packet(chunk.0, chunk.1),
                            ));
                        }
                        continue;
                    }
                    let mut event = BlockBreakEvent::new(
                        self.player_context(),
                        self.world.name.clone(),
                        x,
                        y,
                        z,
                        block_id,
                    );
                    self.fire_event(&mut event);
                    if event.cancelled {
                        let chunk = (x >> 4, z >> 4);
                        if self.sent_chunks.remove(&chunk) {
                            self.pending_outgoing.push(OutgoingPacket::LevelChunk(
                                self.create_chunk_packet(chunk.0, chunk.1),
                            ));
                        }
                    } else {
                        self.pending_actions.push(PluginAction::SetBlock {
                            world: self.world.name.clone(),
                            x,
                            y,
                            z,
                            block_id: AIR,
                        });
                        self.pending_actions.push(PluginAction::BroadcastLevelEvent {
                            event_id: LEVEL_EVENT_PARTICLE_DESTROY_BLOCK,
                            event_data: block_id as i32,
                            x,
                            y,
                            z,
                        });
                        // `World::useBreakOn()`: `if($player->hasFiniteResources())
                        // { foreach($block->getDrops($item) as $drop){
                        //     $this->dropItem($pos->add(0.5, 0.5, 0.5), $drop); } }`.
                        // Survival only: creative (and adventure) breaks leave
                        // nothing behind. The held item decides the table
                        // (stone -> cobblestone, an ore -> its resource).
                        if self.gamemode == 0 && block_id != AIR {
                            let held = self.inventory.held_item();
                            let tool = crate::block_info::BreakTool::from_item(&held);
                            self.world
                                .drop_block_item(x, y, z, block_id, &tool, &self.username);
                            let xp_seed = self.entity_runtime_id
                                ^ ((x as u64).wrapping_mul(0x9E37_79B1))
                                ^ ((y as u64).wrapping_mul(0x85EB_CA77))
                                ^ (z as u64);
                            let xp = crate::survival::ore_break_xp(block_id, &held, xp_seed);
                            if xp > 0 {
                                self.world.spawn_experience_orb(
                                    Vector3f::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5),
                                    xp,
                                );
                            }
                            self.damage_held_tool_for_block(block_id);
                            self.add_exhaustion(0.005);
                        }
                    }
                    // PM `breakBlock` starts by calling `stopBreakBlock($pos)`.
                    if let Some(handler) = self
                        .break_handler
                        .take_if(|handler| handler.pos == (x, y, z))
                    {
                        self.pending_actions.push(PluginAction::BroadcastLevelEvent {
                            event_id: LEVEL_EVENT_BLOCK_STOP_BREAK,
                            event_data: 0,
                            x: handler.pos.0,
                            y: handler.pos.1,
                            z: handler.pos.2,
                        });
                    }
                    self.last_block_attacked = None;
                }
                _ => {}
            }
        }
    }

    /// Handles TextPacket (0x09) for chat and in-game slash commands.
    pub fn handle_text(&mut self, packet: TextPacket) -> Result<Vec<OutgoingPacket>, SessionError> {
        let mut trimmed = packet.message.trim().to_string();

        if trimmed.starts_with('/') {
            // 1. PlayerCommandPreprocessEvent (cancellable, message mutable).
            if self
                .plugins
                .as_ref()
                .map(|plugins| plugins.has_listeners("PlayerCommandPreprocessEvent"))
                .unwrap_or(false)
            {
                let mut event =
                    PlayerCommandPreprocessEvent::new(self.player_context(), trimmed.clone());
                self.fire_event(&mut event);
                if event.cancelled {
                    return Ok(Vec::new());
                }
                trimmed = event.message;
            }

            // 2. Built-in core commands (tp, gamemode, spawn, time, ...).
            // Their side effects are queued for the SessionManager, which owns
            // the other sessions, the world clock and the operator list.
            if let Some(output) =
                crate::command::handle_command(&trimmed, &self.command_source(), &self.online_players())
            {
                self.pending_core.extend(output.actions);
                return Ok(output
                    .feedback
                    .into_iter()
                    .map(|line| OutgoingPacket::Text(TextPacket::raw(line)))
                    .collect());
            }

            // 3. Plugin commands.
            if let Some(plugins) = self.plugins.clone() {
                let sender = CommandSender::Player(self.player_context());
                let _cmd_scope = crate::profiler::scope("plugin.command");
                let ipc_started = std::time::Instant::now();
                let res = plugins.execute_command_sync(&sender, &trimmed);
                crate::metrics::ipc().record(ipc_started.elapsed());
                match res {
                    Ok(Some(outcome)) => {
                        self.pending_actions.extend(outcome.actions);
                        return Ok(Vec::new());
                    }
                    Ok(None) => {}
                    Err(error) => {
                        warn!("Plugin command '{}' failed: {}", trimmed, error);
                    }
                }
            }

            return Ok(vec![OutgoingPacket::Text(TextPacket::raw(
                crate::command::not_found_message(
                    trimmed
                        .trim_start_matches('/')
                        .split_whitespace()
                        .next()
                        .unwrap_or(""),
                ),
            ))]);
        }

        // Normal chat: PlayerChatEvent (cancellable, message/format mutable).
        let recipients = self
            .registry
            .as_ref()
            .map(|registry| registry.names())
            .unwrap_or_else(|| vec![self.username.clone()]);

        let mut event = PlayerChatEvent::new(self.player_context(), trimmed.clone());
        event.recipients = recipients;
        self.fire_event(&mut event);

        if event.cancelled {
            return Ok(Vec::new());
        }

        let format = if event.format.trim().is_empty() {
            format!("<{}> {}", self.username, event.message)
        } else {
            event.format
        };

        if event.recipients.is_empty() {
            Ok(vec![OutgoingPacket::Text(TextPacket::raw(format))])
        } else {
            self.pending_broadcasts.push(format);
            Ok(Vec::new())
        }
    }

    /// Handles CommandRequestPacket (0x4D): modern clients send slash commands
    /// through this packet instead of `TextPacket`.
    ///
    /// Mirrors Axolotl's `InGamePacketHandler::handleCommandRequest`, which
    /// only forwards lines that start with `/` into the chat pipeline.
    pub fn handle_command_request(
        &mut self,
        packet: CommandRequestPacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        if !self.is_in_game() || !packet.command.starts_with('/') {
            return Ok(Vec::new());
        }
        self.handle_text(TextPacket::raw(packet.command))
    }

    fn position_tuple(&self) -> (f32, f32, f32) {
        (self.position.x, self.position.y, self.position.z)
    }

    /// Sends health + full attributes to the client.
    pub fn sync_health(&mut self) {
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(set_health_wire(self.health)));
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(self.create_update_attributes_packet()));
    }

    /// Sends every inventory window (main, armor, offhand, cursor).
    pub fn sync_inventory(&mut self) {
        for wire in self.inventory_window_wires() {
            self.pending_outgoing.push(OutgoingPacket::RawWire(wire));
        }
    }

    /// InventoryContentPacket wire bytes for every modelled window.
    pub fn inventory_window_wires(&self) -> Vec<Vec<u8>> {
        let mut wires = Vec::new();
        for (window_id, items) in self.inventory.windows() {
            let mut writer = Writer::new();
            writer.write_var_u32(InventoryContentPacket::PACKET_ID);
            InventoryContentPacket {
                window_id,
                items,
                container_id: 0,
                dynamic_container_id: None,
                storage: ItemStack::empty(),
            }
            .encode_payload(&mut writer);
            wires.push(writer.into_bytes().to_vec());
        }
        wires
    }

    /// Handles InventoryTransactionPacket (0x1E): applies the container actions
    /// and answers with the slots that changed, or resyncs everything when the
    /// client and the server disagree.
    pub fn handle_inventory_transaction(
        &mut self,
        packet: InventoryTransactionPacket,
    ) -> Vec<OutgoingPacket> {
        if packet.actions.len() > 50 {
            warn!(
                "Session {}: {} actions in an inventory transaction",
                self.session_id,
                packet.actions.len()
            );
            return self.resync_inventory();
        }
        if matches!(packet.data, TransactionData::Mismatch) {
            return self.resync_inventory();
        }

        let applied = self.inventory.apply_actions(&packet.actions);
        if applied.rejected {
            debug!(
                "Session {}: rejected inventory transaction, resyncing",
                self.session_id
            );
            return self.resync_inventory();
        }

        for item in applied.dropped {
            self.drop_item_entity(item);
        }

        let mut out = Vec::new();
        for (window_id, slot) in &applied.changed {
            if let Some(item) = self.inventory.window_slot(*window_id, *slot) {
                out.push(OutgoingPacket::RawWire(inventory_slot_wire(
                    *window_id, *slot, item,
                )));
            }
        }

        // `requestChangedSlots` asks for an unconditional resend of those slots.
        for group in packet.request_changed_slots.iter().flatten() {
            if group.container_id != 0 {
                continue;
            }
            for net_slot in &group.slot_indexes {
                let slot = *net_slot as u32;
                if let Some(item) = self.inventory.window_slot(WINDOW_ID_INVENTORY, slot) {
                    out.push(OutgoingPacket::RawWire(inventory_slot_wire(
                        WINDOW_ID_INVENTORY,
                        slot,
                        item,
                    )));
                }
            }
        }

        // Bedrock block placement (Fase 1/2 sync): a `UseItem` CLICK_BLOCK
        // transaction places `item_in_hand.block_runtime_id` against the
        // clicked block. Without this the Java bridge never saw Bedrock
        // placements (only breaks via `PREDICT_DESTROY_BLOCK` arrived).
        if let TransactionData::UseItem(use_item) = &packet.data {
            if use_item.action_type == ACTION_CLICK_AIR {
                self.handle_use_item_air(use_item);
            } else {
                self.handle_use_item_place(use_item);
            }
        }
        if let TransactionData::UseItemOnEntity(data) = &packet.data {
            self.handle_use_item_on_entity(data);
        }
        if let TransactionData::ReleaseItem(data) = &packet.data {
            // `ReleaseItemTransactionData` with a bow/throwable in hand: the
            // server spawns the projectile (`Player::handleReleaseItem`).
            self.handle_release_item(data);
        }
        // Legacy container actions may have touched the open block window.
        self.persist_block_container();

        out
    }

    /// `InGamePacketHandler::handleUseItemOnEntityTransaction` with
    /// `ACTION_ATTACK`: `Player::attack()` on the target actor
    /// (`EntityDamageByEntityEvent` with the bare-hand damage). The resulting
    /// hurt/death animation is queued by [`WorldState::damage_entity`].
    fn handle_use_item_on_entity(
        &mut self,
        data: &bedrock_protocol::packets::inventory_transaction::UseItemOnEntityData,
    ) {
        if data.hotbar_slot >= 0 && (data.hotbar_slot as usize) < crate::inventory::HOTBAR_SIZE {
            self.inventory
                .set_selected_hotbar_slot(data.hotbar_slot as u8);
        }
        if data.action_type
            != bedrock_protocol::packets::inventory_transaction::ACTION_ATTACK
        {
            return;
        }
        if self.is_dead || self.gamemode == 3 {
            return;
        }
        let held = self.inventory.held_item();
        // Fuerza/Debilidad modifican el ataque cuerpo a cuerpo antes del evento.
        let base_damage = (crate::survival::weapon_attack_damage(&held)
            + effects::attack_damage_bonus(&self.survival.effects))
        .max(0.0);
        // `Player::isCriticalHit()` is evaluated before the hit: +50% final
        // damage (`EntityDamageByEntityEvent::MODIFIER_CRITICAL`).
        let critical = self.is_critical_hit();
        let Some(target) = self.world.entity_by_runtime(data.actor_runtime_id) else {
            if data.actor_runtime_id != self.entity_runtime_id {
                // PM resolves player targets through the same reach check as
                // world entities; the position is validated when the queued
                // hit is applied (the session owns it, not the world).
                let damage = if critical {
                    base_damage * 1.5
                } else {
                    base_damage
                };
                self.survival
                    .pending_player_attacks
                    .push((data.actor_runtime_id, damage));
                self.damage_held_weapon();
                self.add_exhaustion(0.1);
            }
            return;
        };
        if !self.can_reach_entity(target.position) {
            return;
        }
        let attacker = self.player_entity_json();
        let Some(mut damage) = self.fire_damage_event(
            crate::plugin_host::entity_json(&target),
            CAUSE_ENTITY_ATTACK,
            base_damage,
            Some(attacker),
            None,
        ) else {
            return;
        };
        if critical {
            damage *= 1.5;
        }
        if damage <= 0.0 {
            return;
        }
        let Some((_unique_id, outcome)) = self.world.damage_entity(data.actor_runtime_id, damage)
        else {
            return;
        };
        if outcome == crate::entity::DamageOutcome::Ignored {
            return;
        }
        self.damage_held_weapon();
        self.add_exhaustion(0.1);
        // `Living::knockBack()` away from the attacker.
        if let Some(target) = self.world.entity_by_runtime(data.actor_runtime_id) {
            let dx = target.position.x - self.position.x;
            let dz = target.position.z - self.position.z;
            self.world
                .knock_back_entity(data.actor_runtime_id, dx, dz, 0.4);
        }
    }

    fn damage_held_weapon(&mut self) {
        if self.gamemode != 0 {
            return;
        }
        let slot = self.inventory.selected_hotbar_slot();
        let Some(mut item) = self
            .inventory
            .window_slot(WINDOW_ID_INVENTORY, u32::from(slot))
            .cloned()
        else {
            return;
        };
        let before = item.clone();
        if crate::survival::item_max_durability(item.network_id).is_some() {
            crate::survival::damage_item(&mut item, 1);
            if item != before {
                self.inventory
                    .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), item);
                self.sync_hotbar_slot_wires(slot);
            }
        }
    }

    fn handle_consume_food(&mut self) {
        if self.is_dead || self.gamemode == 3 {
            return;
        }
        let held = self.inventory.held_item();
        let Some(stats) = crate::survival::food_stats(&held) else {
            return;
        };
        let raw = crate::inventory::item_canonical_name(held.network_id).unwrap_or("");
        let bare = raw.strip_prefix("minecraft:").unwrap_or(raw);
        let always_edible = matches!(
            bare,
            "golden_apple" | "enchanted_golden_apple" | "chorus_fruit" | "honey_bottle"
        );
        if self.gamemode == 0 && !always_edible && self.food >= 20.0 {
            return;
        }
        if self.gamemode == 0 {
            let slot = self.inventory.selected_hotbar_slot();
            let mut remaining = held;
            if remaining.count > 1 {
                remaining.count -= 1;
            } else {
                remaining = ItemStack::empty();
            }
            self.inventory
                .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), remaining);
            if let Some(container_name) = stats.container {
                if let Some(container_id) = crate::inventory::item_network_id(container_name) {
                    self.inventory.add_item(&ItemStack::new(container_id, 1));
                }
            }
            self.sync_inventory();
        }
        self.food = (self.food + stats.nutrition).clamp(0.0, 20.0);
        self.saturation = (self.saturation + stats.saturation).min(self.food).max(0.0);
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(self.create_update_attributes_packet()));
    }

    /// Bebe una poción del slot activo: aplica sus efectos y devuelve una
    /// botella vacía, como `Potion::getResidue()` + `Player::consumeHeldItem()`.
    fn handle_potion_use(&mut self) -> bool {
        if self.is_dead || self.gamemode == 3 {
            return false;
        }
        let held = self.inventory.held_item();
        let Some(raw_name) = crate::inventory::item_canonical_name(held.network_id) else {
            return false;
        };
        if raw_name != "minecraft:potion" {
            return false;
        }
        for effect in effects::potion_effects(held.meta as i32) {
            self.add_potion_effect(effect);
        }
        if self.gamemode == 0 {
            let slot = self.inventory.selected_hotbar_slot();
            let mut remaining = held;
            if remaining.count > 1 {
                remaining.count -= 1;
            } else {
                remaining = ItemStack::empty();
            }
            self.inventory
                .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), remaining);
            if let Some(bottle_id) = crate::inventory::item_network_id("minecraft:glass_bottle") {
                self.inventory.add_item(&ItemStack::new(bottle_id, 1));
            }
            self.sync_inventory();
        }
        true
    }

    /// `ReleaseItemTransactionData`: eating food (`ACTION_CONSUME`), throwing a
    /// snowball/egg/pearl, or firing a bow (`ACTION_RELEASE`).
    fn handle_release_item(
        &mut self,
        data: &bedrock_protocol::packets::inventory_transaction::ReleaseItemData,
    ) {
        use crate::entity::ProjectileKind;
        use bedrock_protocol::packets::inventory_transaction::ACTION_CONSUME;

        if data.hotbar_slot >= 0 && (data.hotbar_slot as usize) < crate::inventory::HOTBAR_SIZE {
            self.inventory
                .set_selected_hotbar_slot(data.hotbar_slot as u8);
        }
        if data.action_type == ACTION_CONSUME {
            self.handle_consume_food();
            return;
        }
        let active_item = if self.gamemode == 0 {
            self.inventory.held_item()
        } else {
            data.item_in_hand.clone()
        };
        let network_id = active_item.network_id;
        let mut potion = None;
        let (kind, damage, speed) = if Some(network_id) == crate::inventory::item_network_id("minecraft:bow")
        {
            (ProjectileKind::Arrow, 2.0, 3.0)
        } else if Some(network_id) == crate::inventory::item_network_id("minecraft:snowball") {
            (ProjectileKind::Snowball, 0.0, 1.5)
        } else if Some(network_id) == crate::inventory::item_network_id("minecraft:egg") {
            (ProjectileKind::Egg, 0.0, 1.5)
        } else if Some(network_id) == crate::inventory::item_network_id("minecraft:ender_pearl") {
            (ProjectileKind::EnderPearl, 0.0, 1.5)
        } else if Some(network_id) == crate::inventory::item_network_id("minecraft:experience_bottle") {
            (ProjectileKind::ExperienceBottle, 0.0, 1.5)
        } else if Some(network_id) == crate::inventory::item_network_id("minecraft:splash_potion") {
            potion = Some(crate::entity::PotionProjectile {
                potion_meta: active_item.meta as i32,
                linger: false,
            });
            (ProjectileKind::SplashPotion, 0.0, 1.5)
        } else if Some(network_id) == crate::inventory::item_network_id("minecraft:lingering_potion") {
            potion = Some(crate::entity::PotionProjectile {
                potion_meta: active_item.meta as i32,
                linger: true,
            });
            (ProjectileKind::SplashPotion, 0.0, 1.5)
        } else if Some(network_id) == crate::inventory::item_network_id("minecraft:trident") {
            (ProjectileKind::Trident, 8.0, 2.5)
        } else {
            return;
        };
        if self.gamemode == 0 {
            if kind == ProjectileKind::Arrow {
                let Some(arrow_id) = crate::inventory::item_network_id("minecraft:arrow") else {
                    return;
                };
                if self.inventory.remove_item(arrow_id, None, Some(1)) == 0 {
                    self.sync_inventory();
                    return;
                }
                self.damage_held_weapon();
                self.sync_inventory();
            } else if kind != ProjectileKind::Trident {
                let slot = self.inventory.selected_hotbar_slot();
                let Some(mut item) = self
                    .inventory
                    .window_slot(WINDOW_ID_INVENTORY, u32::from(slot))
                    .cloned()
                else {
                    return;
                };
                if item.is_empty() {
                    return;
                }
                if item.count > 1 {
                    item.count -= 1;
                } else {
                    item = ItemStack::empty();
                }
                self.inventory
                    .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), item);
                self.sync_hotbar_slot_wires(slot);
            }
        }
        // `Entity::getDirectionVector()`: Bedrock yaw grows clockwise from +Z.
        let yaw = self.yaw.to_radians();
        let pitch = self.pitch.to_radians();
        let direction = Vector3f::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let origin = Vector3f::new(self.position.x, self.position.y + 1.62, self.position.z);
        let motion = Vector3f::new(
            direction.x * speed,
            direction.y * speed,
            direction.z * speed,
        );
        if let Some(potion) = potion {
            self.world.spawn_potion_projectile(
                origin,
                motion,
                &self.username,
                self.entity_runtime_id,
                potion,
            );
        } else {
            self.world.spawn_projectile(
                kind,
                origin,
                motion,
                &self.username,
                self.entity_runtime_id,
                damage,
                kind == ProjectileKind::Arrow,
            );
        }
    }

    /// Authoritative Bedrock block placement from a `UseItem` transaction.
    ///
    /// Mirrors `handle_block_actions` for breaks and the Java bridge's
    /// `placeBlock()`: the target cell is `block_position + face offset`
    /// (0 abajo, 1 arriba, 2 norte, 3 sur, 4 oeste, 5 este), it must be
    /// empty (air, like Java's `isEmpty` gate) and inside world Y bounds,
    /// and the placed id is the held block's runtime id
    /// (`item_in_hand.block_runtime_id`, the same FNV-1a hash `world.set_block`
    /// accepts). `data.block_runtime_id` is the clicked block's own id
    /// (prediction/validation), NOT the block to place.
    ///
    /// When a plugin listens to `BlockPlaceEvent`, the event is cancellable:
    /// cancellation resends the affected `LevelChunk` to this session alone
    /// so the client's predicted placement is undone. The edit itself is
    /// queued as a `PluginAction::SetBlock` so the manager broadcasts the
    /// `UpdateBlockPacket` (0x15) to chunk viewers (Fase 2) and the Java
    /// queue is filled (Fase 1) exactly like a break.
    fn handle_use_item_place(&mut self, use_item: &UseItemData) {
        if use_item.hotbar_slot >= 0
            && (use_item.hotbar_slot as usize) < crate::inventory::HOTBAR_SIZE
        {
            self.inventory
                .set_selected_hotbar_slot(use_item.hotbar_slot as u8);
        }
        if use_item.action_type != ACTION_CLICK_BLOCK || self.is_dead || self.gamemode == 3 {
            return;
        }
        // PM `World::useItemOn()`: `$blockClicked->onInteract()` runs *before*
        // item placement and consumes the click. Without this a right click on
        // a button placed the held block next to it instead of pressing it.
        if self.handle_block_interact(use_item) {
            return;
        }
        if self.gamemode == 2 {
            return;
        }
        // PM `Bucket::onInteractBlock()` / `LiquidBucket::onInteractBlock()`:
        // a bucket acts on the clicked block and never places one.
        if self.handle_bucket_use(use_item) {
            return;
        }
        // Bedrock `SpawnEgg` use: the item summons its mob on the clicked face
        // and never places a block.
        if self.handle_spawn_egg_use(use_item) {
            return;
        }
        // Bedrock `FireworkRocket` use on block: summons the firework rocket entity.
        if self.handle_firework_use(use_item) {
            return;
        }
        let block_id = if use_item.item_in_hand.block_runtime_id != 0 {
            use_item.item_in_hand.block_runtime_id
        } else {
            match Self::resolve_block_id_from_item(use_item.item_in_hand.network_id) {
                Some(id) => id,
                None => return,
            }
        };
        let Some((ox, oy, oz)) = Self::face_offset(use_item.face) else {
            return;
        };
        let (bx, by, bz) = use_item.block_position;
        let (x, y, z) = (bx + ox, by + oy, bz + oz);
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&y) {
            return;
        }
        // PM `Block::canBePlacedAt()` is `$blockReplace->canBeReplaced()`: air,
        // liquids, fire, snow layers, vines and the like. Requiring an *empty*
        // cell refused a block placed into a flowing stream, so the client's
        // predicted block floated there until the next water update erased it
        // (which looked like the flow deleting the block that was in its way).
        let target = self.world.block_at(x, y, z);
        if !physics::is_replaceable(bedrock_world::block_states::state_name(target).unwrap_or(""))
        {
            return;
        }
        // PM `World::useItemOn` refuses the placement when the placed block's
        // collision boxes intersect an entity (`getCollidingEntities`): without
        // this a player could place a block inside themselves and get stuck.
        if self.placement_blocked_by_entity(x, y, z, block_id) {
            self.revert_predicted_placement(x, z);
            return;
        }
        // PM `Block::getStateForPlacement()` (`Torch::place()`, `Lantern::place()`):
        // the item only carries its own block state (`blockRuntimeId`), which
        // for a torch is the fixed `unknown` variant. The placed state depends
        // on the clicked face and the support around the target cell.
        let Some(block_id) =
            physics::state_for_placement_oriented(block_id, use_item.face as i32, self.yaw, |dx, dy, dz| {
                self.world.block_at(x + dx, y + dy, z + dz)
            })
        else {
            self.revert_predicted_placement(x, z);
            return;
        };
        // PM `Block::canBePlacedAt()`: blocks using `StaticSupportTrait`
        // (torch, lantern, sapling, snow layer, ...) refuse a placement with
        // no support around the target cell.
        if !physics::can_be_placed_at(block_id, |dx, dy, dz| {
            self.world.block_at(x + dx, y + dy, z + dz)
        }) {
            self.revert_predicted_placement(x, z);
            return;
        }
        // `Trapdoor::place()`: the upper half comes from the click height
        // (`$clickVector->y > 0.5 && $face !== Facing::UP`), which the state
        // resolver cannot see.
        let mut block_id = block_id;
        if bedrock_world::block_states::state_name(block_id).is_some_and(|name| {
            name == "trapdoor" || name.ends_with("_trapdoor") || name.ends_with("_stairs")
        }) {
            let relative_y = use_item.click_position.1 - y as f32;
            if relative_y > 0.5 && use_item.face != 1 {
                block_id = bedrock_world::block_states::with_property(
                    block_id,
                    "upside_down_bit",
                    "true",
                )
                .unwrap_or(block_id);
            }
        }
        // `Door::place()`: a door is two cells sharing facing/hinge. The lower
        // one needs a block underneath (`canBeSupportedAt`) and the upper cell
        // must be replaceable (`!$blockUp->canBeReplaced()`).
        let mut upper_half = None;
        if bedrock_world::block_states::state_name(block_id)
            .is_some_and(|name| name.ends_with("_door"))
        {
            let below_name = bedrock_world::block_states::state_name(self.world.block_at(x, y - 1, z))
                .unwrap_or("air");
            let above_name = bedrock_world::block_states::state_name(self.world.block_at(x, y + 1, z))
                .unwrap_or("air");
            if physics::is_replaceable(below_name)
                || !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&(y + 1))
                || !physics::is_replaceable(above_name)
            {
                self.revert_predicted_placement(x, z);
                return;
            }
            let Some(hinged) = physics::orient_door(block_id, self.yaw, |dx, dy, dz| {
                self.world.block_at(x + dx, y + dy, z + dz)
            }) else {
                self.revert_predicted_placement(x, z);
                return;
            };
            block_id = hinged;
            upper_half = bedrock_world::block_states::with_property(
                block_id,
                "upper_block_bit",
                "true",
            );
        }

        // Cancellable plugin hook when a listener exists. `fire_event` is a
        // no-op without a plugin manager, so vanilla placement also works
        // with no plugins (unlike the old listener-gated break path).
        let has_place_listeners = self
            .plugins
            .as_ref()
            .map(|plugins| plugins.has_listeners("BlockPlaceEvent"))
            .unwrap_or(false);
        if has_place_listeners {
            let mut event = BlockPlaceEvent::new(
                self.player_context(),
                self.world.name.clone(),
                x,
                y,
                z,
                block_id,
            );
            self.fire_event(&mut event);
            if event.cancelled {
                self.revert_predicted_placement(x, z);
                return;
            }
        }

        self.pending_actions.push(PluginAction::SetBlock {
            world: self.world.name.clone(),
            x,
            y,
            z,
            block_id,
        });
        if let Some(upper_half) = upper_half {
            self.pending_actions.push(PluginAction::SetBlock {
                world: self.world.name.clone(),
                x,
                y: y + 1,
                z,
                block_id: upper_half,
            });
        }
        // PM `World::addSound(new BlockPlaceSound($placed))`: the client only
        // plays the block's place sound when the server broadcasts
        // `LevelSoundEventPacket(PLACE, blockId)`. Without it the block appeared
        // with no sound at all.
        self.pending_actions.push(PluginAction::BroadcastSound {
            sound: LEVEL_SOUND_PLACE.to_string(),
            extra_data: block_id as i32,
            x,
            y,
            z,
        });

        if self.gamemode == 0 {
            let slot = self.inventory.selected_hotbar_slot() as u32;
            if let Some(item) = self.inventory.window_slot(WINDOW_ID_INVENTORY, slot).cloned() {
                if !item.is_empty() {
                    let mut new_item = item;
                    new_item.count = new_item.count.saturating_sub(1);
                    if new_item.count == 0 {
                        new_item = ItemStack::empty();
                    }
                    self.inventory.set_window_slot(WINDOW_ID_INVENTORY, slot, new_item);
                    self.sync_hotbar_slot_wires(slot as u8);
                }
            }
        }
    }

    /// `SpawnEgg` use: summons the mob in the cell adjacent to the clicked
    /// face, centred in the block and with the player's yaw. The inventory
    /// action of the same transaction removes one egg in survival; this never
    /// touches the inventory itself, so the egg cannot be consumed twice.
    fn handle_spawn_egg_use(&mut self, use_item: &UseItemData) -> bool {
        let Some(entity_type) =
            crate::entity_types::spawn_egg_type(use_item.item_in_hand.network_id)
        else {
            return false;
        };
        let Some((ox, oy, oz)) = Self::face_offset(use_item.face) else {
            return true;
        };
        let (bx, by, bz) = use_item.block_position;
        let (x, y, z) = (bx + ox, by + oy, bz + oz);
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&y) {
            return true;
        }
        // BDS spawns the actor in the centre of the target cell with its feet
        // on the cell floor.
        self.world.spawn_mob_configured(
            entity_type,
            Vector3f::new(x as f32 + 0.5, y as f32, z as f32 + 0.5),
            self.yaw,
            0.0,
            None,
        );
        true
    }

    fn handle_use_item_air(&mut self, use_item: &UseItemData) {
        if self.handle_potion_use() {
            return;
        }
        self.handle_firework_use(use_item);
    }

    /// PM `FireworkRocket::onInteractBlock()` and elytra rocket boost.
    fn handle_firework_use(&mut self, use_item: &UseItemData) -> bool {
        let Some(firework_id) = crate::inventory::item_network_id("minecraft:firework_rocket") else {
            return false;
        };
        if use_item.item_in_hand.network_id != firework_id {
            return false;
        }

        let (flight_multiplier, explosions, metadata_tag) =
            parse_firework_nbt(&use_item.item_in_hand.nbt);

        // Pseudorandom duration: (($flightTimeMultiplier + 1) * 10) + mt_rand(0, 12);
        let seed = (self.session_id as u32).wrapping_add(self.world.time() as u32);
        let rand_val = (seed ^ (use_item.hotbar_slot as u32 * 31)) % 13;
        let random_duration = ((flight_multiplier as u32 + 1) * 10) + rand_val;

        if self.is_gliding {
            // Elytra boost!
            let yaw_rad = self.yaw.to_radians();
            let pitch_rad = self.pitch.to_radians();
            let dir = Vector3f::new(
                -yaw_rad.sin() * pitch_rad.cos(),
                -pitch_rad.sin(),
                yaw_rad.cos() * pitch_rad.cos(),
            );
            let rocket_motion = Vector3f::new(dir.x * 1.5, dir.y * 1.5, dir.z * 1.5);

            self.world.add_sound_at(
                bedrock_protocol::packets::level_sound_event::LEVEL_SOUND_LAUNCH,
                0,
                self.position.x,
                self.position.y,
                self.position.z,
            );

            let (unique_id, runtime_id) = self.world.next_entity_ids();
            let rocket_data = crate::entity::FireworkRocketData {
                max_flight_time_ticks: random_duration,
                explosions,
                metadata_tag_bytes: metadata_tag,
                owner_runtime_id: self.entity_runtime_id,
            };
            self.world.spawn_entity(crate::entity::Entity::firework_rocket(
                unique_id,
                runtime_id,
                self.position,
                rocket_motion,
                self.yaw,
                self.pitch,
                rocket_data,
            ));
            return true;
        }

        // Spawn position: block face or player eye height
        let spawn_pos = if use_item.action_type == ACTION_CLICK_BLOCK {
            let (ox, oy, oz) = Self::face_offset(use_item.face).unwrap_or((0, 1, 0));
            let (bx, by, bz) = use_item.block_position;
            Vector3f::new(
                bx as f32 + 0.5 + ox as f32 * 0.15,
                by as f32 + (if oy > 0 { 1.15 } else if oy < 0 { -0.15 } else { 0.5 }),
                bz as f32 + 0.5 + oz as f32 * 0.15,
            )
        } else {
            Vector3f::new(self.position.x, self.position.y + 1.2, self.position.z)
        };

        // PM motion: ((rand - rand) * 0.0023, 0.05, (rand - rand) * 0.0023)
        let rx = (((seed.wrapping_mul(17) % 100) as f32 / 100.0)
            - ((seed.wrapping_mul(31) % 100) as f32 / 100.0))
            * 0.0023;
        let rz = (((seed.wrapping_mul(43) % 100) as f32 / 100.0)
            - ((seed.wrapping_mul(67) % 100) as f32 / 100.0))
            * 0.0023;
        let motion = Vector3f::new(rx, 0.05, rz);
        let yaw = (seed.wrapping_mul(13) % 360) as f32;
        let pitch = 90.0;

        self.world.add_sound_at(
            bedrock_protocol::packets::level_sound_event::LEVEL_SOUND_LAUNCH,
            0,
            spawn_pos.x,
            spawn_pos.y,
            spawn_pos.z,
        );

        let (unique_id, runtime_id) = self.world.next_entity_ids();
        let rocket_data = crate::entity::FireworkRocketData {
            max_flight_time_ticks: random_duration,
            explosions,
            metadata_tag_bytes: metadata_tag,
            owner_runtime_id: self.entity_runtime_id,
        };
        self.world.spawn_entity(crate::entity::Entity::firework_rocket(
            unique_id,
            runtime_id,
            spawn_pos,
            motion,
            yaw,
            pitch,
            rocket_data,
        ));
        true
    }

    /// Cell adjacent to `face` of a clicked block (0 down, 1 up, 2 north,
    /// 3 south, 4 west, 5 east), shared by block placement and spawn eggs.
    fn face_offset(face: u8) -> Option<(i32, i32, i32)> {
        Some(match face {
            0 => (0, -1, 0),
            1 => (0, 1, 0),
            2 => (0, 0, -1),
            3 => (0, 0, 1),
            4 => (-1, 0, 0),
            5 => (1, 0, 0),
            _ => return None,
        })
    }

    /// PM `Bucket::onInteractBlock()` (fill) and
    /// `LiquidBucket::onInteractBlock()` (empty).
    ///
    /// - An empty bucket clicked on a liquid **source** takes it: the cell
    ///   becomes air (`setBlock(..., AIR)`), the bucket becomes the matching
    ///   liquid bucket and `bucket.fill.water`/`bucket.fill.lava` plays at the
    ///   block centre.
    /// - A liquid bucket clicked against a replaceable cell places the
    ///   liquid's **flowing** form there (`getFlowingForm()`), plays
    ///   `bucket.empty.*` and turns back into an empty bucket.
    ///
    /// Returns true whenever the held item is a bucket, because a bucket is
    /// not a block item: the click must never fall through to block placement
    /// (PM returns `ItemUseResult::NONE`/`FAIL` in those cases).
    fn handle_bucket_use(&mut self, use_item: &UseItemData) -> bool {
        let held = use_item.item_in_hand.network_id;
        let empty_bucket = held == fluid::BUCKET_ITEM;
        let liquid_bucket = if held == fluid::WATER_BUCKET_ITEM {
            Some(true)
        } else if held == fluid::LAVA_BUCKET_ITEM {
            Some(false)
        } else {
            None
        };
        if !empty_bucket && liquid_bucket.is_none() {
            return false;
        }

        let (bx, by, bz) = use_item.block_position;
        if empty_bucket {
            let clicked = self.world.block_at(bx, by, bz);
            let Some(liquid) = fluid::Liquid::from_state(clicked) else {
                return true;
            };
            if !liquid.is_source() {
                return true;
            }
            let filled = if liquid.water {
                fluid::WATER_BUCKET_ITEM
            } else {
                fluid::LAVA_BUCKET_ITEM
            };
            self.pending_actions.push(PluginAction::SetBlock {
                world: self.world.name.clone(),
                x: bx,
                y: by,
                z: bz,
                block_id: AIR,
            });
            self.pending_actions.push(PluginAction::BroadcastSound {
                sound: if liquid.water {
                    "bucket.fill.water".to_string()
                } else {
                    "bucket.fill.lava".to_string()
                },
                extra_data: -1,
                x: bx,
                y: by,
                z: bz,
            });
            self.exchange_held_item(filled);
            return true;
        }

        // `LiquidBucket::onInteractBlock()`: the cell the click points at must
        // be replaceable (`canBeReplaced()`).
        let Some(water) = liquid_bucket else {
            return true;
        };
        let offset: (i32, i32, i32) = match use_item.face {
            0 => (0, -1, 0),
            1 => (0, 1, 0),
            2 => (0, 0, -1),
            3 => (0, 0, 1),
            4 => (-1, 0, 0),
            5 => (1, 0, 0),
            _ => return true,
        };
        let (x, y, z) = (bx + offset.0, by + offset.1, bz + offset.2);
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&y) {
            return true;
        }
        if !fluid::can_be_flowed_into(self.world.block_at(x, y, z)) {
            return true;
        }
        let placed = fluid::Liquid {
            water,
            decay: 0,
            falling: false,
            // `getFlowingForm()`: the placed bucket is a flowing source.
            still: false,
        };
        self.pending_actions.push(PluginAction::SetBlock {
            world: self.world.name.clone(),
            x,
            y,
            z,
            block_id: placed.state(),
        });
        self.pending_actions.push(PluginAction::BroadcastSound {
            sound: if water {
                "bucket.empty.water".to_string()
            } else {
                "bucket.empty.lava".to_string()
            },
            extra_data: -1,
            x,
            y,
            z,
        });
        self.exchange_held_item(fluid::BUCKET_ITEM);
        true
    }

    /// `Item::pop()` plus the item PM pushes into `$returnedItems`: one held
    /// item is consumed and `new_id` takes its place in the hotbar slot when
    /// the stack runs out (a bucket never stacks past one of these swaps).
    fn exchange_held_item(&mut self, new_id: i16) {
        let slot = self.inventory.selected_hotbar_slot() as u32;
        let Some(item) = self
            .inventory
            .window_slot(WINDOW_ID_INVENTORY, slot)
            .cloned()
        else {
            return;
        };
        if item.is_empty() {
            return;
        }
        let result = ItemStack::new(new_id, 1);
        let mut remaining = item;
        remaining.count = remaining.count.saturating_sub(1);
        if remaining.count == 0 {
            self.inventory
                .set_window_slot(WINDOW_ID_INVENTORY, slot, result);
        } else {
            self.inventory
                .set_window_slot(WINDOW_ID_INVENTORY, slot, remaining);
            self.inventory.add_item(&result);
        }
    }

    /// PM `Block::onInteract()` for the blocks the reference gives one: buttons
    /// (`Button::onInteract`: press, then a scheduled update releases it),
    /// levers (`Lever::onInteract`: toggle), fence gates, doors and trapdoors
    /// (`open_bit` plus the door sound) and the container blocks
    /// (`CraftingTable`, `Anvil`, `Chest`, `BrewingStand`, `Dispenser`, ...:
    /// open the matching window).
    ///
    /// Returns true when the click was consumed — either because the block
    /// changed, because it was already in the requested state, because a
    /// container window opened, or because the client's prediction was refused.
    /// Sneaking only skips the interaction when the hand holds an item
    /// (`PlayerInteractEvent::setUseBlock($item->isNull())` in
    /// `World::useItemOn`), so a door can still be opened empty-handed.
    fn handle_block_interact(&mut self, use_item: &UseItemData) -> bool {
        let (x, y, z) = use_item.block_position;
        let current = self.world.block_at(x, y, z);
        if bedrock_world::block_states::interact(current).is_none() {
            return false;
        }
        if self.is_sneaking && use_item.item_in_hand.network_id != 0 {
            return false;
        }

        let has_interact_listeners = self
            .plugins
            .as_ref()
            .map(|plugins| plugins.has_listeners("PlayerInteractEvent"))
            .unwrap_or(false);
        if has_interact_listeners {
            let mut event = PlayerInteractEvent::new(
                self.player_context(),
                self.world.name.clone(),
                x,
                y,
                z,
                PlayerInteractEvent::ACTION_RIGHT_CLICK,
            );
            self.fire_event(&mut event);
            if event.cancelled {
                // PM: a cancelled `PlayerInteractEvent` makes `useItemOn`
                // return false without placing anything.
                return false;
            }
        }

        // PM `onInteract()` edits the world inline (`World::setBlock`), which
        // also schedules a pressed button's release.
        let Some(interaction) = self.world.interact_block(x, y, z) else {
            return false;
        };
        // `CraftingTable::onInteract`, `Anvil::onInteract`, `Chest::onInteract`:
        // the block opens a container window instead of changing state.
        if let Some(kind) = interaction.open_container {
            self.open_block_container(kind, (x, y, z));
            return true;
        }
        if interaction.new_state == current {
            // Already pressed/activated: PM's `Button::onInteract` still
            // returns true, so the click never reaches the item.
            return true;
        }

        if interaction.door_sound {
            // PM `FenceGate::onInteract` -> `DoorSound` ->
            // `LevelEventPacket(SOUND_DOOR)` at the block itself.
            self.pending_actions.push(PluginAction::BroadcastLevelEvent {
                event_id: LEVEL_EVENT_SOUND_DOOR,
                event_data: 0,
                x,
                y,
                z,
            });
        } else {
            let sound = if interaction.powered {
                LEVEL_SOUND_POWER_ON
            } else {
                LEVEL_SOUND_POWER_OFF
            };
            self.pending_actions.push(PluginAction::BroadcastSound {
                sound: sound.to_string(),
                extra_data: -1,
                x,
                y,
                z,
            });
        }
        true
    }

    /// Opens the window a clicked block owns (`Player::setCurrentWindow`).
    ///
    /// Crafting tables and anvils use the inventories modelled for them
    /// (`crafting_table`, `anvil_inventory`); chests, barrels, shulkers,
    /// dispensers, droppers, hoppers, brewing stands and the furnace family
    /// load their slots from the world into a [`BlockContainer`], whose window
    /// id then resolves through [`crate::inventory::PlayerInventory::window`]
    /// so `ItemStackRequest` can move items in and out. The remaining kinds
    /// (enchanting table, grindstone, loom, ...) only consume the click.
    fn open_block_container(
        &mut self,
        kind: bedrock_world::block_states::ContainerKind,
        position: (i32, i32, i32),
    ) {
        use bedrock_world::block_states::ContainerKind;
        use crate::block_container::BlockContainer;

        // `Player::removeCurrentWindow()`: switching screens returns the
        // previous container's inputs to the main inventory (crafting table,
        // anvil) or leaves them in the block (chests and the like).
        let mut out = Vec::new();
        if self.open_container.is_some() {
            self.close_container_window();
            out.extend(self.resync_inventory());
        }

        if kind == ContainerKind::CraftingTable {
            out.extend(self.open_crafting_table(position));
            self.pending_outgoing.extend(out);
            return;
        }
        if kind == ContainerKind::Anvil {
            out.extend(self.open_anvil(position));
            self.pending_outgoing.extend(out);
            return;
        }

        let Some(slot_count) = BlockContainer::slot_count(kind) else {
            debug!(
                "Session {}: {} at {:?} has no modelled inventory yet",
                self.session_id,
                kind.name(),
                position
            );
            self.pending_outgoing.extend(out);
            return;
        };
        let slots = self.world.container_slots(position, slot_count);
        let Some(container) = BlockContainer::open(kind, position, slots) else {
            self.pending_outgoing.extend(out);
            return;
        };
        out.push(OutgoingPacket::RawWire(crate::packets_wire::container_open_wire(
            container.window_id,
            container.container_type,
            position,
            crate::packets_wire::BLOCK_CONTAINER_ACTOR_ID,
        )));
        // `InventoryManager::syncContents`: the window contents follow the
        // open packet, addressed with the same window id the client will use
        // for its `ItemStackRequest` slots.
        out.push(OutgoingPacket::RawWire(crate::packets_wire::inventory_content_wire(
            container.window_id as u32,
            &container.slots,
        )));
        self.open_container = Some(OpenContainer {
            window_id: container.window_id,
            container_type: container.container_type,
            position,
            kind: kind.name().to_string(),
        });
        self.inventory.set_block_container(container);
        self.pending_outgoing.extend(out);
    }

    /// `Player::removeCurrentWindow()`: forgets the open window without sending
    /// a close packet (the caller is switching screens).
    ///
    /// A block container keeps its slots in the world; the crafting table and
    /// anvil grids return their inputs to the main inventory (their result
    /// slot is a preview and is not dropped).
    fn close_container_window(&mut self) {
        let Some(previous) = self.open_container.take() else {
            return;
        };
        if let Some(block) = self.inventory.take_block_container() {
            self.world.set_container_slots(block.position, block.slots);
        }
        let drops = match previous.kind.as_str() {
            "crafting_table" => self.crafting_table.close_drops(),
            "anvil" => {
                let mut d = self.anvil_inventory.close_drops();
                d.extend(self.inventory.take_anvil_drops());
                d
            }
            _ => Vec::new(),
        };
        for drop in drops {
            let leftover = self.inventory.add_item(&drop);
            debug!(
                "Session {}: {} items of the closed {} container did not fit",
                self.session_id, leftover, previous.kind
            );
        }
    }

    /// Stores the open container's slots back into the block.
    ///
    /// `Chest::onClose` keeps the contents in the container, and a dispenser
    /// must fire what its own window shows, so every slot change is persisted
    /// immediately instead of waiting for the window to close.
    fn persist_block_container(&self) {
        let Some(container) = self.inventory.block_container() else {
            return;
        };
        self.world
            .set_container_slots(container.position, container.slots.clone());
    }

    /// Undoes the block this client has already predicted (a refused placement):
    /// resending the column makes the ghost block disappear, exactly like PM
    /// (which never lets the client keep a placement the server rejected).
    fn revert_predicted_placement(&mut self, x: i32, z: i32) {
        let chunk = (x >> 4, z >> 4);
        if self.sent_chunks.remove(&chunk) {
            self.pending_outgoing.push(OutgoingPacket::LevelChunk(
                self.create_chunk_packet(chunk.0, chunk.1),
            ));
        }
    }

    /// PM `World::useItemOn`: the placement is refused when an entity's
    /// bounding box intersects the block being placed, i.e.
    /// `count($world->getCollidingEntities($collisionBox)) > 0`.
    ///
    /// The canonical state table carries no collision geometry, so passable
    /// blocks are recognised by name and everything else is treated as a solid
    /// cell (conservative: it refuses rather than letting a player stand inside
    /// a newly placed block).
    fn placement_blocked_by_entity(&self, x: i32, y: i32, z: i32, block_id: u32) -> bool {
        const HALF_WIDTH: f64 = 0.3; // player hitbox is 0.6 x 1.8
        const HEIGHT: f64 = 1.8;

        let name = bedrock_world::block_states::state_name(block_id).unwrap_or("air");
        if !bedrock_world::block_states::has_collision(name) {
            return false;
        }

        let (cell_min_x, cell_max_x) = (x as f64, x as f64 + 1.0);
        let (cell_min_y, cell_max_y) = (y as f64, y as f64 + 1.0);
        let (cell_min_z, cell_max_z) = (z as f64, z as f64 + 1.0);
        let intersects = |px: f64, py: f64, pz: f64| {
            let (min_x, max_x) = (px - HALF_WIDTH, px + HALF_WIDTH);
            let (min_y, max_y) = (py, py + HEIGHT);
            let (min_z, max_z) = (pz - HALF_WIDTH, pz + HALF_WIDTH);
            min_x < cell_max_x
                && max_x > cell_min_x
                && min_y < cell_max_y
                && max_y > cell_min_y
                && min_z < cell_max_z
                && max_z > cell_min_z
        };

        if intersects(
            self.position.x as f64,
            self.position.y as f64,
            self.position.z as f64,
        ) {
            return true;
        }
        self.registry.as_ref().is_some_and(|registry| {
            registry
                .all()
                .iter()
                .any(|player| intersects(player.x, player.y, player.z))
        })
    }

/// Resolves the block a held item places, from its numeric item id.
///
/// The client normally sends the block's runtime id in
/// `ItemStack::block_runtime_id`; this is the fallback for the stacks that only
/// carry the item id (BDS sends `blockRuntimeId = 0` for several items,
/// redstone dust among them). The item registry answers by name, so redstone
/// dust no longer turns into stone; items that are not blocks answer `None` and
/// the placement is refused instead of substituting a wrong block.
pub fn resolve_block_id_from_item(network_id: i16) -> Option<u32> {
    if let Some(name) = crate::inventory::item_canonical_name(network_id) {
        if let Some(id) = Self::block_state_for_item(name) {
            return Some(id);
        }
    }
    // Legacy numeric ids the registry does not know, kept from the original
    // small table (`4` is cobblestone, whose block id is not in `block_id`).
    use bedrock_world::block_id::*;
    match network_id {
        1 => Some(STONE),
        2 => Some(GRASS_BLOCK),
        3 => Some(DIRT),
        4 => Some(STONE),
        7 => Some(BEDROCK),
        12 => Some(SAND),
        13 => Some(GRAVEL),
        14 => Some(GOLD_ORE),
        15 => Some(IRON_ORE),
        16 => Some(COAL_ORE),
        17 => Some(OAK_LOG),
        18 => Some(OAK_LEAVES),
        24 => Some(SANDSTONE),
        56 => Some(DIAMOND_ORE),
        73 => Some(REDSTONE_ORE),
        129 => Some(EMERALD_ORE),
        _ => None,
    }
}

/// Item identifier -> the block it places.
///
/// Three items are named differently from the block they place: redstone dust
/// (`redstone` -> `redstone_wire`), repeaters and comparators (whose unpowered
/// block is `unpowered_*`). Everything else shares the name.
fn block_state_for_item(name: &str) -> Option<u32> {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    let block = match bare {
        "redstone" => "redstone_wire",
        "repeater" => "unpowered_repeater",
        "comparator" => "unpowered_comparator",
        other => other,
    };
    bedrock_world::block_states::network_id(block)
}

    /// Sends every modelled window so client and server agree again.
    pub fn resync_inventory(&mut self) -> Vec<OutgoingPacket> {
        let mut out = Vec::new();
        for window_id in [
            WINDOW_ID_INVENTORY,
            WINDOW_ID_ARMOR,
            WINDOW_ID_OFFHAND,
            WINDOW_ID_CURSOR,
        ] {
            let items = self.inventory.window(window_id).unwrap_or(&[]).to_vec();
            let mut writer = Writer::new();
            writer.write_var_u32(InventoryContentPacket::PACKET_ID);
            InventoryContentPacket {
                window_id,
                items,
                container_id: 0,
                dynamic_container_id: None,
                storage: ItemStack::empty(),
            }
            .encode_payload(&mut writer);
            out.push(OutgoingPacket::RawWire(writer.into_bytes().to_vec()));
        }
        // The open block container is a window like any other: resend it too.
        if let Some(container) = self.inventory.block_container() {
            out.push(OutgoingPacket::RawWire(crate::packets_wire::inventory_content_wire(
                container.window_id as u32,
                &container.slots,
            )));
        }
        out
    }

    // -----------------------------------------------------------------
    // Crafting / containers / ItemStackRequest
    // -----------------------------------------------------------------

    /// Opens the crafting table at `(x, y, z)` and sends
    /// `ContainerOpenPacket` (0x2E, window 10, workbench container type).
    pub fn open_crafting_table(&mut self, position: (i32, i32, i32)) -> Vec<OutgoingPacket> {
        let container_type = crate::packets_wire::CONTAINER_TYPE_WORKBENCH;
        self.open_container = Some(OpenContainer {
            window_id: 10,
            container_type,
            position,
            kind: "crafting_table".to_string(),
        });
        vec![OutgoingPacket::RawWire(crate::packets_wire::container_open_wire(
            10,
            container_type,
            position,
            crate::packets_wire::BLOCK_CONTAINER_ACTOR_ID,
        ))]
    }

    /// Opens the anvil at `(x, y, z)`: window 16, anvil container type.
    pub fn open_anvil(&mut self, position: (i32, i32, i32)) -> Vec<OutgoingPacket> {
        let container_type = crate::packets_wire::CONTAINER_TYPE_ANVIL;
        self.open_container = Some(OpenContainer {
            window_id: 16,
            container_type,
            position,
            kind: "anvil".to_string(),
        });
        vec![OutgoingPacket::RawWire(crate::packets_wire::container_open_wire(
            16,
            container_type,
            position,
            crate::packets_wire::BLOCK_CONTAINER_ACTOR_ID,
        ))]
    }

    /// Handles `ContainerClosePacket` (0x2F): returns crafting/anvil inputs
    /// to the main inventory and resyncs it.
    pub fn handle_container_close(
        &mut self,
        packet: bedrock_protocol::packets::container_close::ContainerClosePacket,
    ) -> Vec<OutgoingPacket> {
        let Some(container) = self.open_container.take() else {
            // The player inventory screen (window 0) is opened directly by
            // `handle_interact`; the client still expects its close to be
            // acknowledged, or it refuses to open another window later.
            if packet.window_id as u32 == WINDOW_ID_INVENTORY {
                return vec![OutgoingPacket::RawWire(
                    crate::packets_wire::container_close_wire(
                        packet.window_id,
                        packet.container_type,
                        false,
                    ),
                )];
            }
            return Vec::new();
        };
        // `Chest::onClose` / `Dispenser::onClose`: the contents stay in the
        // block, so the next opener (or the dispenser itself) finds them.
        if let Some(block) = self.inventory.take_block_container() {
            self.world.set_container_slots(block.position, block.slots);
        }
        let drops = match container.kind.as_str() {
            "crafting_table" => self.crafting_table.close_drops(),
            "anvil" => {
                let mut d = self.anvil_inventory.close_drops();
                d.extend(self.inventory.take_anvil_drops());
                d
            }
            _ => Vec::new(),
        };
        for drop in drops {
            let leftover = self.inventory.add_item(&drop);
            debug!(
                "Session {}: {} items of the closed {} container did not fit",
                self.session_id, leftover, container.kind
            );
        }
        let mut out = self.resync_inventory();
        out.push(OutgoingPacket::RawWire(
            crate::packets_wire::container_close_wire(
                container.window_id,
                container.container_type,
                false,
            ),
        ));
        out
    }

    /// Handles `InteractPacket` (0x21): `ACTION_OPEN_INVENTORY` (action 6)
    /// opens the player inventory screen; other actions are ignored.
    ///
    /// Since 1.16 the client waits for `ContainerOpenPacket` before showing
    /// *any* container screen, its own inventory included (Mojang
    /// "Server Auth Inventory / Item Stack packets disabled" guide), and BDS
    /// does not re-send `InventoryContentPacket` when that screen opens. So
    /// the open packet is what was missing: without it the inventory button
    /// did nothing, in creative as much as in survival.
    pub fn handle_interact(
        &mut self,
        packet: bedrock_protocol::packets::interact::InteractPacket,
    ) -> Vec<OutgoingPacket> {
        if packet.action != bedrock_protocol::packets::interact::ACTION_OPEN_INVENTORY {
            return Vec::new();
        }
        // The inventory button closes whatever block window is open
        // (`Player::removeCurrentWindow()`); its contents are persisted by the
        // helper.
        self.close_container_window();
        let mut out = vec![OutgoingPacket::RawWire(crate::packets_wire::container_open_wire(
            WINDOW_ID_INVENTORY as u8,
            crate::packets_wire::CONTAINER_TYPE_INVENTORY,
            (0, 0, 0),
            // `ContainerOpenPacket::entityInv(..., $player->getId())`: the
            // screen belongs to the player entity itself.
            self.entity_runtime_id as i64,
        ))];
        // The server owns the contents, so re-send them for window 0 (the
        // id the open packet uses); harmless when the client already has
        // them and needed after creative catalog clicks.
        out.extend(self.resync_inventory());
        out
    }

    /// Handles `ItemStackRequestPacket` (0x93), answers with
    /// `ItemStackResponsePacket` (0x94) plus inventory slot updates, one
    /// response per request (the packet may batch several).
    pub fn handle_item_stack_request(
        &mut self,
        packet: bedrock_protocol::packets::item_stack_request::ItemStackRequestPacket,
    ) -> Vec<OutgoingPacket> {
        let is_creative = self.gamemode == 1;
        let mut out = Vec::new();
        for request in &packet.requests {
            let outcome = crate::crafting::apply_item_stack_request(
                &mut self.inventory,
                crate::crafting::manager(),
                request,
                is_creative,
                crate::crafting::creative_catalog(),
            );
            out.push(OutgoingPacket::RawWire(crate::packets_wire::item_stack_response_wire(
                &outcome.response,
            )));
            let mut touched_furnace_output = false;
            // Tell the client the final state of every slot we touched (the
            // request names slots with container UI ids, not window ids).
            for (slot, item) in &outcome.changed {
                let Some((window, index)) = crate::crafting::ui_container_window(
                    slot.container,
                    slot.slot,
                    self.inventory.block_container_window(),
                ) else {
                    continue;
                };
                if slot.container == crate::crafting::UI_FURNACE_RESULT
                    || (self.inventory.block_container_window() == Some(15) && index == 2)
                {
                    touched_furnace_output = true;
                }
                out.push(OutgoingPacket::RawWire(inventory_slot_wire(window, index, item)));
            }
            if touched_furnace_output {
                if let Some(ref open) = self.open_container {
                    if matches!(open.kind.as_str(), "furnace" | "blast_furnace" | "smoker") {
                        let xp = self.world.take_furnace_xp(open.position);
                        if xp > 0 {
                            crate::survival::add_xp_points(
                                &mut self.xp_level,
                                &mut self.xp_progress,
                                xp,
                            );
                            out.push(OutgoingPacket::RawWire(self.create_update_attributes_packet()));
                        }
                    }
                }
            }
            // `Player::dropItem()`: the Q key throws the stack out through the
            // eye along the look direction, so the block leaves the inventory
            // as a real `ItemEntity` (visible and pickable on both editions)
            // instead of vanishing.
            for item in outcome.dropped {
                self.drop_item_entity(item);
            }
        }
        // A container window edit is stored in the block right away (see
        // `persist_block_container`), then the held-item change reaches
        // viewers.
        self.persist_block_container();
        out.push(OutgoingPacket::RawWire(self.mob_equipment_wire()));
        out
    }

    /// Answers an undecodable `ItemStackRequestPacket` (0x93) with an error
    /// result for every request id it could read, so the client drops its
    /// prediction instead of being left waiting for a response.
    pub fn item_stack_error_response(&self, payload: &[u8]) -> Vec<OutgoingPacket> {
        let mut reader = Reader::new(payload);
        let Ok(count) = reader.read_var_u32() else {
            return Vec::new();
        };
        let mut responses = Vec::new();
        for _ in 0..count.min(64) {
            let Ok(request_id) = reader.read_var_i32() else {
                break;
            };
            responses.push(crate::crafting::ItemStackResponseEntry::error(request_id));
        }
        if responses.is_empty() {
            return Vec::new();
        }
        let mut writer = Writer::new();
        writer.write_var_u32(bedrock_protocol::packets::item_stack_response::ItemStackResponsePacket::PACKET_ID);
        bedrock_protocol::packets::item_stack_response::ItemStackResponsePacket::new(responses)
            .encode_payload(&mut writer);
        vec![OutgoingPacket::RawWire(writer.into_bytes().to_vec())]
    }

    /// `MobEquipmentPacket` (0x1F) for the held item in the main hand.
    pub fn mob_equipment_wire(&self) -> Vec<u8> {
        let mut writer = Writer::new();
        writer.write_var_u32(bedrock_protocol::packets::mob_equipment::MobEquipmentPacket::PACKET_ID);
        bedrock_protocol::packets::mob_equipment::MobEquipmentPacket::new(
            self.entity_runtime_id,
            self.inventory.held_item(),
            self.inventory.selected_hotbar_slot() as i32,
            bedrock_protocol::packets::mob_equipment::HAND_MAIN,
            0,
        )
        .encode_payload(&mut writer);
        writer.into_bytes().to_vec()
    }

    /// `CraftingDataPacket` (0x34) wire bytes.
    ///
    /// Default is the *generated* wire (`921` classic recipes from
    /// [`crate::crafting::manager`]), now translated from the real 2225
    /// wire (`target/BedrockProtocol/src/CraftingDataPacket.php`):
    /// 8 lists without type-tag, messy descriptors, `ItemStackWithoutStackId`.
    /// The BDS capture (`PM_CORE_CRAFTING_MODE=capture`) is the **old**
    /// interleaved format (type varu per recipe, 3660 unified) and is kept
    /// only for reference — it still causes `invalid string` on 1.26.60.
    pub fn crafting_data_wire() -> Vec<u8> {
        if std::env::var("PM_CORE_CRAFTING_MODE").as_deref() == Ok("capture") {
            return StaticPackets::CRAFTING_DATA.to_vec();
        }
        Self::generated_crafting_data_wire()
    }

    /// Generated `CraftingDataPacket` (0x34) from the loaded recipe manager
    /// (~921 classic recipes). Currently NOT sent to clients by default —
    /// see [`PlayerSession::crafting_data_wire`].
    pub fn generated_crafting_data_wire() -> Vec<u8> {
        use bedrock_protocol::packets::crafting_data as cd;
        use crate::crafting::RecipeIngredient;

        // NOTE (crafting wire fix, protocol 2225): descriptors are item
        // string ids now (`StringIdMetaItemDescriptor`), resolved from the
        // numeric ids via `CraftingManager::item_names` (recorded while the
        // recipe JSON is loaded). Tag ingredients use `item_tag` with the
        // wildcard meta, empty grid cells use the empty descriptor — all
        // as `TypeConverter::coreRecipeIngredientToNet` does. If a name is
        // ever missing, the cell degrades to an empty descriptor instead
        // of emitting a wrong id.
        fn descriptor(
            mgr: &crate::crafting::CraftingManager,
            ingredient: &RecipeIngredient,
        ) -> cd::RecipeDescriptor {
            let name_of = |id: i16| mgr.item_names.get(&id);
            match ingredient {
                RecipeIngredient::Exact { network_id, meta } => {
                    match name_of(*network_id) {
                        Some(id) => cd::RecipeDescriptor::StringIdMeta {
                            id: id.clone(),
                            meta: *meta as i32,
                            count: 1,
                        },
                        None => cd::RecipeDescriptor::invalid(),
                    }
                }
                RecipeIngredient::MetaWildcard { network_id } => {
                    match name_of(*network_id) {
                        Some(id) => cd::RecipeDescriptor::StringIdMeta {
                            id: id.clone(),
                            meta: cd::WILDCARD_META,
                            count: 1,
                        },
                        None => cd::RecipeDescriptor::invalid(),
                    }
                }
                RecipeIngredient::TagWildcard { tag } => cd::RecipeDescriptor::ItemTag {
                    tag: tag.clone(),
                    meta: cd::WILDCARD_META,
                    count: 1,
                },
            }
        }

        fn output(item: &bedrock_protocol::ItemStack) -> cd::CraftingItemStack {
            cd::CraftingItemStack::from_item_stack(item)
        }

        fn uuid_of(recipe_id: &str) -> [u8; 16] {
            // FNV-1a (64-bit) twice with different seeds, so equal ids
            // always map to the same UUID without external state.
            fn hash(seed: u64, bytes: &[u8]) -> u64 {
                let mut h = seed;
                for &b in bytes {
                    h ^= b as u64;
                    h = h.wrapping_mul(0x100000001b3);
                }
                h
            }
            let mut uuid = [0u8; 16];
            uuid[0..8].copy_from_slice(&hash(0xcbf29ce484222325, recipe_id.as_bytes()).to_le_bytes());
            uuid[8..16].copy_from_slice(&hash(0x84222325cbf29ce4, recipe_id.as_bytes()).to_le_bytes());
            uuid
        }

        /// Potion id/meta for one ingredient; tag ingredients cannot be
        /// represented in the brewing tables and skip the recipe.
        fn ingredient_id_meta(
            ingredient: &RecipeIngredient,
        ) -> Option<(i32, i32)> {
            match ingredient {
                RecipeIngredient::Exact { network_id, meta } => {
                    Some((*network_id as i32, *meta as i32))
                }
                RecipeIngredient::MetaWildcard { network_id } => {
                    Some((*network_id as i32, 32767))
                }
                RecipeIngredient::TagWildcard { .. } => None,
            }
        }

        const RECIPE_ID_OFFSET: u32 = 1;

        let mgr = crate::crafting::manager();
        let mut recipes = Vec::new();
        let mut next_id = RECIPE_ID_OFFSET;
        for recipe in &mgr.shaped {
            let height = recipe.shape.len() as u32;
            let width = recipe
                .shape
                .first()
                .map(|row| row.len() as u32)
                .unwrap_or(0);
            let inputs = recipe
                .shape
                .iter()
                .flatten()
                .map(|cell| match cell {
                    Some(ingredient) => descriptor(mgr, ingredient),
                    None => cd::RecipeDescriptor::invalid(),
                })
                .collect();
            recipes.push(cd::CraftingRecipe::Shaped(cd::ShapedRecipe {
                recipe_id: recipe.id.clone(),
                width,
                height,
                inputs,
                outputs: vec![output(&recipe.result)],
                uuid: uuid_of(&recipe.id),
                block: "crafting_table".to_string(),
                // Axolotl's CraftingDataCache sends the constant 50 here.
                priority: 50,
                assume_symmetry: true,
                unlocking: Some(cd::UnlockingRequirement::always_unlocked()),
                network_id: next_id,
            }));
            next_id += 1;
        }
        for recipe in &mgr.shapeless {
            recipes.push(cd::CraftingRecipe::Shapeless(cd::ShapelessRecipe {
                recipe_id: recipe.id.clone(),
                inputs: recipe
                    .ingredients
                    .iter()
                    .map(|i| descriptor(mgr, i))
                    .collect(),
                outputs: vec![output(&recipe.result)],
                uuid: uuid_of(&recipe.id),
                block: "crafting_table".to_string(),
                // Axolotl's CraftingDataCache sends the constant 50 here.
                priority: 50,
                unlocking: Some(cd::UnlockingRequirement::always_unlocked()),
                network_id: next_id,
            }));
            next_id += 1;
        }
        for recipe in &mgr.furnace {
            recipes.push(cd::CraftingRecipe::Shapeless(cd::ShapelessRecipe {
                recipe_id: recipe.id.clone(),
                inputs: vec![descriptor(mgr, &recipe.input)],
                outputs: vec![output(&recipe.output)],
                uuid: uuid_of(&recipe.id),
                block: recipe.block.clone(),
                // Axolotl's CraftingDataCache sends the constant 50 here.
                priority: 50,
                unlocking: Some(cd::UnlockingRequirement::always_unlocked()),
                network_id: next_id,
            }));
            next_id += 1;
        }

        let potion_types = mgr
            .brewing
            .iter()
            .filter_map(|recipe| {
                let (input_id, input_meta) = ingredient_id_meta(&recipe.input)?;
                let (ingredient_id, ingredient_meta) =
                    ingredient_id_meta(&recipe.ingredient)?;
                Some(cd::PotionTypeRecipe {
                    input_id,
                    input_meta,
                    ingredient_id,
                    ingredient_meta,
                    output_id: recipe.output.network_id as i32,
                    output_meta: recipe.output.meta as i32,
                })
            })
            .collect();
        let potion_containers = mgr
            .potion_container
            .iter()
            .filter_map(|recipe| {
                let (input_id, _) = ingredient_id_meta(&recipe.input)?;
                let (ingredient_id, _) = ingredient_id_meta(&recipe.ingredient)?;
                Some(cd::PotionContainerRecipe {
                    input_id,
                    ingredient_id,
                    output_id: recipe.output.network_id as i32,
                })
            })
            .collect();

        let mut writer = Writer::new();
        writer.write_var_u32(cd::CraftingDataPacket::PACKET_ID);
        cd::CraftingDataPacket::new(recipes, potion_types, potion_containers)
            .encode_payload(&mut writer);
        writer.into_bytes().to_vec()
    }

    /// `CreativeContentPacket` (0x91) wire bytes.
    ///
    /// Default is the BDS capture (`StaticPackets::CREATIVE_CONTENT`),
    /// byte-identical to what BDS 1.26.60 sends, so real clients parse it
    /// with certainty. The generated wire (`PM_CORE_CREATIVE_MODE=generated`,
    /// from `data/creative/*.json`) currently fails on real clients with
    /// `Invalid enum value` because `block_states` are ignored and every
    /// stack is sent with `block_runtime_id=0` (invalid for blocks with
    /// states). The generated path is kept behind the flag until the
    /// block-state runtime resolution is implemented.
    pub fn creative_content_wire() -> Vec<u8> {
        if std::env::var("PM_CORE_CREATIVE_MODE").as_deref() != Ok("generated") {
            return StaticPackets::CREATIVE_CONTENT.to_vec();
        }
        Self::generated_creative_content_wire()
    }

    /// Generated `CreativeContentPacket` (0x91) from `data/creative/*.json`.
    /// Currently NOT sent to clients by default — see
    /// [`PlayerSession::creative_content_wire`].
    pub fn generated_creative_content_wire() -> Vec<u8> {
        let mut writer = Writer::new();
        writer.write_var_u32(bedrock_protocol::packets::creative_content::CreativeContentPacket::PACKET_ID);
        bedrock_protocol::packets::creative_content::CreativeContentPacket {
            groups: crate::crafting::creative_groups(),
            items: crate::crafting::creative_items(),
        }
        .encode_payload(&mut writer);
        writer.into_bytes().to_vec()
    }

    /// Damages the anvil at `(x, y, z)` after a block break, firing the
    /// cancellable `AnvilDamageEvent`. Returns `true` when the anvil broke.
    pub fn damage_anvil_at(&mut self, x: i32, y: i32, z: i32, roll: u8) -> bool {
        let old_damage = self.anvil_damage;
        let mut state = crate::anvil::AnvilState::new(old_damage);
        let hit = state.damage(roll);
        if self
            .plugins
            .as_ref()
            .map(|plugins| plugins.has_listeners("AnvilDamageEvent"))
            .unwrap_or(false)
        {
            let mut event = php_plugin_bridge::AnvilDamageEvent::new(
                self.player_context(),
                self.world.name.clone(),
                x,
                y,
                z,
                old_damage,
                hit.damage,
                hit.broken,
            );
            self.fire_event(&mut event);
            if event.cancelled {
                return false;
            }
        }
        self.anvil_damage = hit.damage;
        hit.broken
    }

    /// `Player::checkGroundState()`: a block with collision intersects the
    /// 0.4-high slice of the player's bounding box around the feet.
    pub fn is_on_ground(&self) -> bool {
        physics::is_on_ground(
            self.position.x,
            self.position.y,
            self.position.z,
            |x, y, z| self.world.block_at(x, y, z),
        )
    }

    /// `Entity::updateFallState()` + `Living::onHitGround()` for client-driven
    /// movement: accumulates the fall distance, and on landing applies the
    /// landing block's effect (`HayBale`, `Bed`, `Slime`) and then the fall
    /// damage (`calculateFallDamage`).
    fn update_fall_state(&mut self, dy: f32) {
        use bedrock_world::block_states;

        // `onEntityInside()` of water/lava/cobweb/ladder/vine resets the fall
        // before the landing check ever runs.
        let feet_id = self.world.block_at(
            self.position.x.floor() as i32,
            self.position.y.floor() as i32,
            self.position.z.floor() as i32,
        );
        if block_states::state_name(feet_id).is_some_and(physics::resets_fall_distance) {
            self.fall_distance = 0.0;
            self.on_ground = true;
            return;
        }

        self.on_ground = self.is_on_ground();
        self.fall_distance = physics::update_fall_distance(self.fall_distance, dy);
        if !self.on_ground || self.fall_distance <= 0.0 {
            return;
        }

        // `Living::onHitGround()`: the block under the feet, or the one below
        // it when the feet cell carries no collision box.
        let block_x = self.position.x.floor() as i32;
        let block_z = self.position.z.floor() as i32;
        let mut block_y = self.position.y.floor() as i32;
        let mut landing_id = self.world.block_at(block_x, block_y, block_z);
        let mut landing_name = block_states::state_name(landing_id);
        if landing_name.map_or(true, |name| !block_states::has_collision(name)) {
            block_y -= 1;
            landing_id = self.world.block_at(block_x, block_y, block_z);
            landing_name = block_states::state_name(landing_id);
        }
        let mut distance = self.fall_distance;
        self.fall_distance = 0.0;
        if let Some(name) = landing_name {
            match physics::on_entity_land(name) {
                physics::LandingEffect::Reset => distance = 0.0,
                physics::LandingEffect::Multiply(factor) => distance *= factor,
                physics::LandingEffect::None => {}
            }
        }

        let damage = physics::calculate_fall_damage(distance, self.is_flying, 0);
        if damage > 0.0 {
            self.damage_player_caused(damage, CAUSE_FALL, None);
        }

        // `Living::onHitGround()`: `EntityLongFallSound` for damage > 4,
        // `EntityShortFallSound` otherwise, and `EntityLandSound` for a
        // harmless landing on a non-air block (never on air/water).
        let (sound, extra_data) = if damage > 4.0 {
            (LEVEL_SOUND_FALL_BIG, -1)
        } else if damage > 0.0 {
            (LEVEL_SOUND_FALL_SMALL, -1)
        } else if landing_id != AIR {
            // `EntityLandSound` carries the landed-on block as extra data.
            (LEVEL_SOUND_LAND, landing_id as i32)
        } else {
            return;
        };
        // `Entity::broadcastSound()`: an actor sound at the player's position,
        // sent to the player's viewers only.
        self.pending_actor_sounds.push(ActorSound {
            sound: sound.to_string(),
            extra_data,
            x: self.position.x,
            y: self.position.y,
            z: self.position.z,
            entity_type: "minecraft:player",
            actor_unique_id: self.entity_runtime_id as i64,
        });
    }

    /// Takes the actor sounds produced since the last flush.
    pub fn take_actor_sounds(&mut self) -> Vec<ActorSound> {
        std::mem::take(&mut self.pending_actor_sounds)
    }

    /// `Living::attack()` for environmental damage (currently fall damage).
    ///
    /// Creative and spectator players are immune, like vanilla; the death path
    /// reuses [`PlayerSession::kill_player`] so `PlayerDeathEvent` and the
    /// respawn flow stay in one place.
    pub fn damage_player(&mut self, damage: f32) {
        self.damage_player_caused(damage, CAUSE_CUSTOM, None);
    }

    /// `Living::attack(new EntityDamageEvent($this, $cause, $damage))` for the
    /// player: fires the damage chain first, so `EntityDamageEvent` listeners
    /// see fall/void/explosion damage, and applies what the plugins left.
    pub fn damage_player_caused(
        &mut self,
        damage: f32,
        cause: i32,
        damager: Option<serde_json::Value>,
    ) -> bool {
        if damage <= 0.0 || self.is_dead || self.gamemode == 1 || self.gamemode == 3 {
            return false;
        }
        // `FireProtectionEffect`: el jugador es inmune al fuego, la lava y el
        // daño periódico de quemadura (PM `EntityDamageEvent` cause filter).
        if effects::has(&self.survival.effects, effects::FIRE_RESISTANCE)
            && matches!(
                cause,
                php_plugin_bridge::events::CAUSE_FIRE
                    | php_plugin_bridge::events::CAUSE_FIRE_TICK
                    | php_plugin_bridge::events::CAUSE_LAVA
            )
        {
            return false;
        }
        // El vacío y el suicidio ignoran la ventana de invulnerabilidad, como
        // la exclusión de CAUSE_SUICIDE en `Living::attack()`.
        let ignores_invulnerability = matches!(
            cause,
            php_plugin_bridge::events::CAUSE_VOID | php_plugin_bridge::events::CAUSE_SUICIDE
        );
        let damager_name = damager
            .as_ref()
            .and_then(|d| d.get("name_tag"))
            .and_then(|name| name.as_str())
            .map(str::to_string);
        // Igual que PM, un golpe que no supera el daño recordado se descarta
        // antes de disparar el evento: los plugins no deben ver golpes que la
        // inmunidad absorbe. Se compara ya con la armadura aplicada.
        let resistance_scale = 1.0 - effects::resistance_reduction(&self.survival.effects);
        if !ignores_invulnerability && self.survival.hurt_ticks > 0 {
            let pre_event_final = crate::survival::apply_armor_damage_reduction(
                damage,
                self.inventory.armor_slots(),
                cause,
            ) * resistance_scale;
            if pre_event_final <= self.survival.last_hurt_damage {
                return false;
            }
        }
        // El evento se dispara antes de la comprobación definitiva: los
        // plugins pueden modificar el daño y la diferencia se recalcula con el
        // valor final, después de armadura.
        let Some(base_damage) =
            self.fire_damage_event(self.player_entity_json(), cause, damage, damager, None)
        else {
            return false;
        };
        if base_damage <= 0.0 {
            return false;
        }
        let reduced = crate::survival::apply_armor_damage_reduction(
            base_damage,
            self.inventory.armor_slots(),
            cause,
        ) * resistance_scale;
        if reduced <= 0.0 {
            return false;
        }
        // Bedrock/vanilla: si el golpe no supera al que abrió la inmunidad se
        // cancela; si la supera, solo se aplica el exceso y se renueva el
        // timer (`PlayerSurvivalState::absorb_hurt`).
        let applied = if ignores_invulnerability {
            self.survival.last_hurt_damage = reduced;
            self.survival.hurt_ticks = crate::survival::HURT_INVULNERABILITY_TICKS;
            reduced
        } else {
            match self.survival.absorb_hurt(reduced) {
                Some(applied) => applied,
                None => return false,
            }
        };
        // `Living::setLastDamageCause()`: solo un golpe que aplica daño
        // reemplaza al killer anterior; los golpes absorbidos no lo tocan.
        self.last_damage_cause = cause;
        self.last_damage_by = damager_name;
        // El desgaste de armadura usa el daño base del evento aceptado, como
        // `Living::damageArmor($source->getBaseDamage())`. Un golpe absorbido
        // ya salió arriba y no desgasta nada.
        if crate::survival::damage_worn_armor(
            self.inventory.armor_slots_mut(),
            base_damage,
            cause,
        ) {
            self.pending_outgoing
                .push(OutgoingPacket::RawWire(crate::packets_wire::inventory_content_wire(
                    WINDOW_ID_ARMOR,
                    self.inventory.armor_slots(),
                )));
        }
        self.add_exhaustion(0.1);
        self.health = (self.health - applied).clamp(0.0, self.max_health);
        if self.health <= 0.0 {
            self.kill_player();
            return true;
        }
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(set_health_wire(self.health)));
        // `Living::setHealth()` -> `$this->healthAttr->setValue(ceil($health), true)`:
        // the health attribute is re-sent, not just the health packet.
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(self.create_update_attributes_packet()));
        // `Living::doHitAnimation()` -> `HurtAnimation` -> ActorEvent(HURT).
        self.pending_outgoing.push(OutgoingPacket::RawWire(actor_event_wire(
            self.entity_runtime_id,
            EVENT_HURT,
        )));
        true
    }

    /// Kills the player: drops inventory and XP, broadcasts the death
    /// message, plays the death animation and tells the client to look for a
    /// spawn (0x2D state 0), like `Player::onDeath()` does.
    pub fn kill_player(&mut self) {
        if self.is_dead {
            return;
        }
        // `PlayerDeathEvent` (simplified bridge payload: player + message),
        // always fired like PM; an empty message suppresses the broadcast.
        let mut event = PlayerDeathEvent::new(self.player_context(), self.death_message());
        self.fire_event(&mut event);
        let message = event.death_message.clone();

        // `Player::onDeath()` -> `dropEverything()`: every player-owned stack is
        // dropped where the player died, then the windows are cleared.
        let death_position = self.position;
        for item in self.inventory.clear_contents() {
            self.world.spawn_item(death_position, item, None, "");
        }
        for (window_id, items) in [
            (WINDOW_ID_INVENTORY, self.inventory.contents()),
            (WINDOW_ID_ARMOR, self.inventory.armor_slots().to_vec()),
            (
                crate::inventory::WINDOW_ID_OFFHAND,
                vec![self.inventory.offhand_item()],
            ),
            (
                crate::inventory::WINDOW_ID_CURSOR,
                vec![ItemStack::empty()],
            ),
        ] {
            self.pending_outgoing
                .push(OutgoingPacket::RawWire(crate::packets_wire::inventory_content_wire(
                    window_id, &items,
                )));
        }

        // `Human::getXpDropAmount()` = min(100, 7 * level), split into orbs.
        let xp_drop = (7 * self.xp_level).clamp(0, 100);
        for size in crate::survival::experience_orb_sizes(xp_drop) {
            self.world.spawn_experience_orb(death_position, size);
        }
        self.xp_level = 0;
        self.xp_progress = 0.0;

        if !message.is_empty() {
            self.pending_broadcasts.push(message);
        }
        // PM `Player::onDeath()` limpia los efectos; el cliente debe recibir
        // los `MobEffectPacket` REMOVE antes de la pantalla de muerte.
        self.clear_potion_effects();
        self.health = 0.0;
        self.is_dead = true;

        self.pending_outgoing
            .push(OutgoingPacket::RawWire(set_health_wire(0.0)));
        self.pending_outgoing.push(OutgoingPacket::RawWire(actor_event_wire(
            self.entity_runtime_id,
            EVENT_DEATH_ANIMATION,
        )));
        // `Living::startDeathAnimation()` -> `broadcastAnimation()`: every
        // viewer must play the death animation, not just the dying client.
        self.pending_viewer_events
            .push((self.entity_runtime_id, EVENT_DEATH_ANIMATION));
        let attributes = self.create_update_attributes_packet();
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(attributes));
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(respawn_wire(
                self.position_tuple(),
                RespawnPacket::SEARCHING_FOR_SPAWN,
                self.entity_runtime_id,
            )));
    }

    /// Vanilla death message for the last damage taken
    /// (`PlayerDeathEvent::deriveMessage()`, English locale).
    fn death_message(&self) -> String {
        death_message_for(&self.username, self.last_damage_cause, self.last_damage_by.as_deref())
    }

    /// `Entity::isUnderwater()`: the eye block is water (PM checks the fluid
    /// height too; at eye level inside the block is close enough).
    fn is_underwater(&self) -> bool {
        let eye = self.eye_position();
        matches!(
            bedrock_world::block_states::state_name(self.world.block_at(
                eye.x.floor() as i32,
                eye.y.floor() as i32,
                eye.z.floor() as i32,
            )),
            Some("water" | "flowing_water")
        )
    }

    /// Crítico de Bedrock: hay que estar cayendo, no volar, no estar bajo el
    /// agua y no estar dentro de un bloque escalable. A diferencia de
    /// Java/PMMP (`Player.php:2018`), en Bedrock el sprint no cancela el
    /// crítico: puede combinarse con el golpe de sprint-knockback. Tampoco se
    /// modelan ceguera ni slow falling porque esos efectos aún no existen.
    fn is_critical_hit(&self) -> bool {
        self.fall_distance > 0.0
            && !self.is_flying
            && !self.is_underwater()
            && !self.is_in_climbable_block()
    }

    /// `Entity::onClimbable()`: escaleras, enredaderas y cobwebs en los pies o
    /// a la altura de los ojos. Una trampilla abierta tampoco permite el
    /// crítico cuando hay una escalera en la misma columna (el truco de
    /// colgarse de la escalera bajo la trampilla).
    fn is_in_climbable_block(&self) -> bool {
        let x = self.position.x.floor() as i32;
        let z = self.position.z.floor() as i32;
        let feet_y = (self.position.y + 0.1).floor() as i32;
        let eye_y = (self.position.y + EYE_HEIGHT).floor() as i32;
        [feet_y, eye_y].into_iter().any(|y| {
            let block = self.world.block_at(x, y, z);
            let Some(name) = bedrock_world::block_states::state_name(block) else {
                return false;
            };
            if matches!(name, "ladder" | "vine" | "web") {
                return true;
            }
            let is_trapdoor = name == "trapdoor" || name.ends_with("_trapdoor");
            is_trapdoor
                && bedrock_world::block_states::bool_property(block, "open_bit").unwrap_or(false)
                && [-1, 0, 1].iter().any(|dy| {
                    bedrock_world::block_states::state_name(self.world.block_at(x, y + dy, z))
                        == Some("ladder")
                })
        })
    }

    /// `Player::canInteract($entity->getLocation(), MAX_REACH_DISTANCE_ENTITY_INTERACTION)`:
    /// the eye-to-target distance must fit in 8 blocks.
    fn can_reach_entity(&self, position: Vector3f) -> bool {
        can_reach_position(self.eye_position(), position)
    }

    /// `Living::knockBack()` contra un jugador. PM parte del movimiento actual
    /// (`motion / 2`), le suma el impulso horizontal normalizado con fuerza 0.4
    /// y limita el componente vertical a 0.4. El servidor no simula el
    /// movimiento del jugador (Bedrock lo integra en el cliente y no lo envía
    /// en `PlayerAuthInput`), así que la mitad de la velocidad existente no se
    /// puede sumar: el `SetActorMotionPacket` lleva solo el impulso nuevo. Es
    /// una limitación del transporte, no una diferencia de fórmula.
    pub fn knock_back_from(&mut self, source: (f32, f32, f32), force: f32) {
        let dx = self.position.x - source.0;
        let dz = self.position.z - source.2;
        let length = (dx * dx + dz * dz).sqrt();
        if length <= 0.0 {
            // PM: `if($f <= 0) return;` — sin dirección horizontal no hay empuje.
            return;
        }
        // `$f = 1 / $f`, luego `+ $x * $f * $force`: horizontal normalizado.
        let nx = dx / length;
        let nz = dz / length;
        let vertical = force.min(0.4);
        let velocity = Vector3f::new(nx * force, vertical, nz * force);
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(crate::packets_wire::set_actor_motion_wire(
                self.entity_runtime_id,
                velocity,
            )));
    }

    /// Encola un `MobEffectPacket` para el runtime id del propio jugador.
    fn queue_effect_packet(&mut self, event_id: u8, effect: &PotionEffect) {
        use bedrock_protocol::packets::MobEffectPacket;

        let packet = MobEffectPacket {
            target_runtime_id: self.entity_runtime_id,
            event_id,
            effect_id: effect.id as i32,
            amplifier: i32::from(effect.amplifier),
            particles: effect.visible,
            duration: effect.duration.max(0),
            tick: 0,
            ambient: false,
        };
        self.pending_outgoing.push(OutgoingPacket::RawWire(
            crate::packets_wire::mob_effect_wire(&packet),
        ));
    }

    fn queue_effect_remove(&mut self, effect_id: u32) {
        use bedrock_protocol::packets::MobEffectPacket;

        let packet = MobEffectPacket::remove(self.entity_runtime_id, effect_id as i32);
        self.pending_outgoing.push(OutgoingPacket::RawWire(
            crate::packets_wire::mob_effect_wire(&packet),
        ));
    }

    /// Empuja los atributos que dependen de efectos (movimiento) al cliente.
    fn sync_effect_attributes(&mut self) {
        self.pending_outgoing.push(OutgoingPacket::RawWire(
            self.create_update_attributes_packet(),
        ));
    }

    /// Añade un efecto no instantáneo. Si ya existe, la amplitud mayor gana y
    /// la duración se queda con la más larga, como el merge de vanilla.
    pub fn add_potion_effect(&mut self, effect: PotionEffect) {
        self.add_potion_effect_with_potency(effect, 1.0);
    }

    /// Igual que [`Self::add_potion_effect`], pero los efectos instantáneos usan
    /// la potencia de la fuente (poción arrojadiza o nube persistente).
    pub fn add_potion_effect_with_potency(&mut self, effect: PotionEffect, potency: f32) {
        if self.is_dead {
            return;
        }
        if effect.is_instant() {
            self.apply_instant_effect(effect, potency);
            return;
        }
        use bedrock_protocol::packets::MobEffectPacket;

        if let Some(index) = self
            .survival
            .effects
            .iter()
            .position(|active| active.id == effect.id)
        {
            let old = self.survival.effects[index];
            let (merged, event_id) = if effect.amplifier > old.amplifier {
                (effect, MobEffectPacket::EVENT_ADD)
            } else {
                let mut merged = old;
                merged.duration = old.duration.max(effect.duration);
                merged.visible = old.visible || effect.visible;
                (merged, MobEffectPacket::EVENT_UPDATE)
            };
            self.survival.effects[index] = merged;
            self.queue_effect_packet(event_id, &merged);
        } else {
            self.survival.effects.push(effect);
            self.queue_effect_packet(MobEffectPacket::EVENT_ADD, &effect);
        }
        self.sync_effect_attributes();
    }

    /// PM `SplashPotion::onHit()`: efectos escalados por la distancia al
    /// impacto (1.0 para el objetivo directo).
    pub fn apply_splash_effects(&mut self, potion_meta: i32, distance_multiplier: f32) {
        for applied in effects::splash_effects(potion_meta, distance_multiplier) {
            self.add_potion_effect_with_potency(applied.effect, applied.potency);
        }
    }

    /// Aplica una sola vez un efecto instantáneo (curación o daño).
    fn apply_instant_effect(&mut self, effect: PotionEffect, potency: f32) {
        let level = effect.amplifier.min(30) as u32;
        match effect.id {
            effects::INSTANT_HEALTH => {
                if self.health >= self.max_health {
                    return;
                }
                let amount = (4u64 << level) as f32 * potency;
                self.health = (self.health + amount).min(self.max_health);
                self.pending_outgoing
                    .push(OutgoingPacket::RawWire(set_health_wire(self.health)));
                self.sync_effect_attributes();
            }
            effects::INSTANT_DAMAGE => {
                let amount = (6u64 << level) as f32 * potency;
                self.damage_player_caused(amount, php_plugin_bridge::events::CAUSE_MAGIC, None);
            }
            _ => {}
        }
    }

    /// Quita un efecto concreto y avisa al cliente. Devuelve si existía.
    pub fn remove_potion_effect(&mut self, effect_id: u32) -> bool {
        let Some(index) = self
            .survival
            .effects
            .iter()
            .position(|active| active.id == effect_id)
        else {
            return false;
        };
        self.survival.effects.remove(index);
        self.queue_effect_remove(effect_id);
        self.sync_effect_attributes();
        true
    }

    /// `/effect <player> clear`: quita todos los efectos activos.
    pub fn clear_potion_effects(&mut self) {
        let ids: Vec<u32> = self
            .survival
            .effects
            .iter()
            .map(|effect| effect.id)
            .collect();
        self.survival.effects.clear();
        for id in ids {
            self.queue_effect_remove(id);
        }
        self.sync_effect_attributes();
    }

    /// Tick de efectos: pulso periódico antes de decrementar (PM
    /// `EffectManager::tick`) y retirada al llegar a cero.
    pub fn tick_potion_effects(&mut self) {
        if self.is_dead {
            return;
        }
        let mut pulses: Vec<(u32, u8)> = Vec::new();
        let mut expired: Vec<u32> = Vec::new();
        for effect in &mut self.survival.effects {
            let interval = effects::pulse_interval(effect.id, effect.amplifier);
            if interval > 0 && effect.duration % interval == 0 {
                pulses.push((effect.id, effect.amplifier));
            }
            effect.duration -= 1;
            if effect.duration <= 0 {
                expired.push(effect.id);
            }
        }
        for (id, amplifier) in pulses {
            self.apply_effect_pulse(id, amplifier);
        }
        for id in expired {
            self.remove_potion_effect(id);
        }
    }

    fn apply_effect_pulse(&mut self, effect_id: u32, amplifier: u8) {
        match effect_id {
            effects::REGENERATION => {
                if self.health < self.max_health {
                    self.health = (self.health + 1.0).min(self.max_health);
                    self.pending_outgoing
                        .push(OutgoingPacket::RawWire(set_health_wire(self.health)));
                    self.sync_effect_attributes();
                }
            }
            effects::POISON => {
                if self.health > 1.0 {
                    self.damage_player_caused(1.0, php_plugin_bridge::events::CAUSE_MAGIC, None);
                }
            }
            effects::FATAL_POISON | effects::WITHER => {
                let _ = amplifier;
                self.damage_player_caused(1.0, php_plugin_bridge::events::CAUSE_MAGIC, None);
            }
            _ => {}
        }
    }

    /// Handles `PlayerSkinPacket` (0x5D): PM `InGamePacketHandler::handlePlayerSkin()`.
    ///
    /// The packet UUID is ignored: a client may only change its own skin. The
    /// skin is validated with PM's `Skin` rules before it replaces the current
    /// one, then every online player receives the rebroadcast from `flush_skins`.
    pub fn handle_player_skin(&mut self, packet: PlayerSkinPacket) -> Vec<OutgoingPacket> {
        if packet.skin.full_skin_id == self.last_skin_full_id {
            // 1.19.60+ clients echo a different skin back to the server;
            // accepting it again would create a feedback loop.
            debug!(
                "Refused duplicate skin change request from session {}",
                self.session_id
            );
            return Vec::new();
        }
        if !valid_player_skin(&packet.skin) {
            warn!(
                "Rejected invalid skin from session {} ({} bytes, {}x{})",
                self.session_id,
                packet.skin.skin_image.data.len(),
                packet.skin.skin_image.width,
                packet.skin.skin_image.height,
            );
            return Vec::new();
        }
        self.last_skin_full_id = packet.skin.full_skin_id.clone();
        self.skin = packet.skin;
        self.pending_skin_update = true;
        Vec::new()
    }

    /// Handles `EmotePacket` (0x8A): PM `Player::emote()`.
    ///
    /// Only the emote id is trusted; the actor id, length, Xbox/platform ids
    /// and flags are replaced when the manager rebroadcasts it. PM throttles
    /// emotes to one every five ticks (250 ms).
    pub fn handle_emote(&mut self, packet: EmotePacket) -> Vec<OutgoingPacket> {
        // Emote ids are short namespaced strings (UUIDs for built-in emotes).
        // Refusing oversized ones keeps a malicious client from queuing huge
        // broadcasts for every viewer.
        if packet.emote_id.is_empty() || packet.emote_id.len() > 256 {
            return Vec::new();
        }
        let now = std::time::Instant::now();
        if let Some(last) = self.last_emote_at {
            if now.duration_since(last) < std::time::Duration::from_millis(250) {
                return Vec::new();
            }
        }
        self.last_emote_at = Some(now);
        self.pending_emotes.push(packet.emote_id);
        Vec::new()
    }

    /// Handles `BlockPickRequestPacket` (0x22): PM `Player::pickBlock()`.
    ///
    /// The packet's `hotbar_slot` is deliberately ignored: PocketMine chooses
    /// the slot from the inventory contents, exactly like
    /// `equipOrAddPickedItem()`.
    pub fn handle_block_pick_request(&mut self, packet: BlockPickRequestPacket) -> Vec<OutgoingPacket> {
        let (x, y, z) = packet.block_position;
        let block_id = self.world.block_at(x, y, z);
        let Some(item) = picked_item_for_block(block_id) else {
            // Unknown block or a block without an item form: PM returns true
            // and changes nothing.
            return Vec::new();
        };
        let existing = self.picked_item_slot(&item);
        self.equip_or_add_picked_item(existing, item)
    }

    /// Handles `ActorPickRequestPacket` (0x23): PM `Player::pickEntity()`.
    pub fn handle_actor_pick_request(&mut self, packet: ActorPickRequestPacket) -> Vec<OutgoingPacket> {
        let Some(entity) = self.world.entity_by_id(packet.actor_unique_id) else {
            return Vec::new();
        };
        let Some(item) = picked_item_for_entity(&entity) else {
            // Most PM entities inherit `Entity::getPickedItem()`, which is
            // null; the click is a silent no-op.
            return Vec::new();
        };
        let existing = self.picked_item_slot(&item);
        self.equip_or_add_picked_item(existing, item)
    }

    /// PM `Player::equipOrAddPickedItem()`: selects an existing stack, swaps it
    /// into the hand, or (creative only) creates the item in an empty slot.
    ///
    /// With finite resources and no existing stack PM cancels the pick, so the
    /// inventory is left untouched.
    fn equip_or_add_picked_item(
        &mut self,
        existing: Option<usize>,
        item: ItemStack,
    ) -> Vec<OutgoingPacket> {
        let held = self.inventory.selected_hotbar_slot() as usize;
        let mut changed: Vec<usize> = Vec::new();
        let mut select: Option<usize> = None;

        match existing {
            Some(slot) if slot < crate::inventory::HOTBAR_SIZE => {
                // Already in the hotbar: just hold it.
                select = Some(slot);
            }
            Some(slot) => {
                // Existing stack outside the hotbar: swap it into the hand.
                self.inventory.swap_inventory_slots(held, slot);
                changed.extend([held, slot]);
            }
            None if self.gamemode == 1 => {
                // Creative: `firstEmpty()` over the 36 main slots.
                let first_empty = self
                    .inventory
                    .slots()
                    .iter()
                    .position(ItemStack::is_empty);
                match first_empty {
                    None => {
                        // Full inventory: replace the held stack, as
                        // `setItemInHand()` does.
                        self.inventory.set_window_slot(
                            WINDOW_ID_INVENTORY,
                            held as u32,
                            item,
                        );
                        changed.push(held);
                    }
                    Some(slot) if slot < crate::inventory::HOTBAR_SIZE => {
                        self.inventory.set_window_slot(
                            WINDOW_ID_INVENTORY,
                            slot as u32,
                            item,
                        );
                        changed.push(slot);
                        select = Some(slot);
                    }
                    Some(slot) => {
                        // Swap the held stack with the empty storage slot, then
                        // put the picked item in the hand.
                        self.inventory.swap_inventory_slots(held, slot);
                        self.inventory.set_window_slot(
                            WINDOW_ID_INVENTORY,
                            held as u32,
                            item,
                        );
                        changed.extend([held, slot]);
                    }
                }
            }
            None => return Vec::new(),
        }

        if let Some(slot) = select {
            self.inventory.set_selected_hotbar_slot(slot as u8);
        }

        let mut out = Vec::new();
        for slot in changed {
            if let Some(stack) = self
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, slot as u32)
            {
                out.push(OutgoingPacket::RawWire(inventory_slot_wire(
                    WINDOW_ID_INVENTORY,
                    slot as u32,
                    stack,
                )));
            }
        }
        out.push(OutgoingPacket::RawWire(self.mob_equipment_wire()));
        out
    }

    /// PM `Inventory::first()`: first non-empty main-inventory slot with the
    /// same item id/meta (and NBT when the picked item carries it).
    fn picked_item_slot(&self, item: &ItemStack) -> Option<usize> {
        self.inventory.slots().iter().position(|slot| {
            !slot.is_empty()
                && slot.network_id == item.network_id
                && slot.meta == item.meta
                && (item.nbt.is_empty() || slot.nbt == item.nbt)
        })
    }

    /// Handles `PlayerActionPacket` (0x24). The death screen button sends
    /// `RESPAWN`; PM's `DeathPacketHandler` calls `Player::respawn()` there.
    pub fn handle_player_action(&mut self, packet: PlayerActionPacket) -> Vec<OutgoingPacket> {
        if packet.action == ACTION_RESPAWN {
            self.respawn_player()
        } else {
            Vec::new()
        }
    }

    /// `Player::actuallyRespawn()`: restores health and teleports the player.
    /// The `READY_TO_SPAWN` confirmation is sent by [`Self::handle_respawn`]
    /// when the client reports `CLIENT_READY_TO_SPAWN`, matching PM's
    /// `DeathPacketHandler` split.
    fn respawn_player(&mut self) -> Vec<OutgoingPacket> {
        if !self.is_dead {
            return Vec::new();
        }

        let (spawn_x, spawn_y, spawn_z) = match self.spawn_point {
            Some(position) => position,
            None => {
                let (x, y, z) = self.world.spawn();
                (x as f64 + 0.5, y as f64, z as f64 + 0.5)
            }
        };

        // `PlayerRespawnEvent` (bridge: cancellable, position mutable). PM
        // upstream is not cancellable; the bridge keeps the flag so plugins
        // can veto the respawn. Fired only when a plugin listens.
        if self
            .plugins
            .as_ref()
            .map(|plugins| plugins.has_listeners("PlayerRespawnEvent"))
            .unwrap_or(false)
        {
            let mut event =
                PlayerRespawnEvent::new(self.player_context(), (spawn_x, spawn_y, spawn_z));
            self.fire_event(&mut event);
            if event.cancelled {
                return Vec::new();
            }
            let (spawn_x, spawn_y, spawn_z) = event.position;
            self.is_dead = false;
            self.health = self.max_health;
            self.food = 20.0;
            self.saturation = 5.0;
            self.air = 300;
            self.fall_distance = 0.0;
            self.survival = crate::survival::PlayerSurvivalState::default();
            self.teleport(spawn_x, spawn_y, spawn_z, None, None);
        } else {
            self.is_dead = false;
            self.health = self.max_health;
            self.food = 20.0;
            self.saturation = 5.0;
            self.air = 300;
            self.fall_distance = 0.0;
            self.survival = crate::survival::PlayerSurvivalState::default();
            self.teleport(spawn_x, spawn_y, spawn_z, None, None);
        }
        self.register_self();

        let mut out = vec![
            OutgoingPacket::RawWire(set_health_wire(self.health)),
            OutgoingPacket::RawWire(self.create_update_attributes_packet()),
        ];
        // The teleport queued the move packet and the chunk refresh.
        out.append(&mut self.pending_outgoing);
        out
    }

    /// Handles the client's `CLIENT_READY_TO_SPAWN` (0x2D state 2). If the
    /// player is still dead (client skipped `PlayerAction::RESPAWN`), revive
    /// first; either way, confirm with `READY_TO_SPAWN`.
    pub fn handle_respawn(&mut self) -> Vec<OutgoingPacket> {
        let mut out = if self.is_dead {
            self.respawn_player()
        } else {
            Vec::new()
        };
        if self.is_dead {
            // `PlayerRespawnEvent` was cancelled: keep the death screen.
            return out;
        }
        out.push(OutgoingPacket::RawWire(respawn_wire(
            self.position_tuple(),
            RespawnPacket::READY_TO_SPAWN,
            self.entity_runtime_id,
        )));
        out
    }

    /// Handles `MobEquipmentPacket` (0x1F): syncs the active hotbar slot from
    /// the client and echoes the server-authoritative held item.
    pub fn handle_mob_equipment(
        &mut self,
        packet: bedrock_protocol::packets::mob_equipment::MobEquipmentPacket,
    ) -> Vec<OutgoingPacket> {
        if packet.hand == bedrock_protocol::packets::mob_equipment::HAND_MAIN
            && packet.window_id == 0
            && packet.inventory_slot >= 0
            && (packet.inventory_slot as usize) < crate::inventory::HOTBAR_SIZE
        {
            self.inventory
                .set_selected_hotbar_slot(packet.inventory_slot as u8);
            vec![OutgoingPacket::RawWire(self.mob_equipment_wire())]
        } else {
            Vec::new()
        }
    }

    fn is_in_water(&self) -> bool {
        let bx = self.position.x.floor() as i32;
        let by = (self.position.y + 0.1).floor() as i32;
        let eye_y = (self.position.y + 1.62).floor() as i32;
        let bz = self.position.z.floor() as i32;
        for check_y in [by, eye_y] {
            let block_id = self.world.block_at(bx, check_y, bz);
            if let Some(name) = bedrock_world::block_states::state_name(block_id) {
                if matches!(name, "water" | "flowing_water") {
                    return true;
                }
            }
        }
        false
    }

    fn sync_hotbar_slot_wires(&mut self, slot: u8) {
        let item = self
            .inventory
            .window_slot(WINDOW_ID_INVENTORY, u32::from(slot))
            .cloned()
            .unwrap_or_else(ItemStack::empty);
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(inventory_slot_wire(
                WINDOW_ID_INVENTORY,
                u32::from(slot),
                &item,
            )));
        self.pending_outgoing
            .push(OutgoingPacket::RawWire(self.mob_equipment_wire()));
    }

    fn damage_held_tool_for_block(&mut self, block_id: u32) {
        let slot = self.inventory.selected_hotbar_slot();
        let Some(mut item) = self
            .inventory
            .window_slot(WINDOW_ID_INVENTORY, u32::from(slot))
            .cloned()
        else {
            return;
        };
        let cost = crate::survival::block_break_durability_cost(block_id, &item);
        if cost == 0 {
            return;
        }
        let before = item.clone();
        crate::survival::damage_item(&mut item, cost);
        if item != before {
            self.inventory
                .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), item);
            self.sync_hotbar_slot_wires(slot);
        }
    }

    /// Consumes `amount` hunger exhaustion (`saturation` first, then `food`).
    pub fn add_exhaustion(&mut self, amount: f32) {
        if crate::survival::consume_exhaustion(
            &mut self.survival,
            &mut self.food,
            &mut self.saturation,
            self.world.difficulty(),
            self.is_dead,
            self.gamemode,
            amount,
        ) {
            self.pending_outgoing
                .push(OutgoingPacket::RawWire(self.create_update_attributes_packet()));
        }
    }

    /// Handles SetPlayerGameTypePacket (0x3E) from client settings.
    ///
    /// PM `InGamePacketHandler::handleSetPlayerGameType()` treats this as a
    /// client report, never as an authorization: if the requested mode
    /// differs from the server's, it resends the authoritative gamemode and
    /// abilities. Accepting the packet made any client able to switch itself
    /// to creative.
    pub fn handle_set_player_game_type(
        &mut self,
        packet: SetPlayerGameTypePacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        if packet.gamemode == self.gamemode {
            return Ok(Vec::new());
        }
        Ok(vec![
            OutgoingPacket::SetPlayerGameType(SetPlayerGameTypePacket::new(self.gamemode)),
            OutgoingPacket::RawWire(self.create_update_abilities_packet()),
        ])
    }

    /// Handles RequestAbilityPacket (0xB8) such as toggling flight.
    pub fn handle_request_ability(
        &mut self,
        packet: RequestAbilityPacket,
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        if packet.ability_id == RequestAbilityPacket::ABILITY_FLYING {
            if self.gamemode == 1 {
                self.is_flying = packet.bool_value;
            } else {
                self.is_flying = false;
            }
            return Ok(vec![OutgoingPacket::RawWire(self.create_update_abilities_packet())]);
        }
        Ok(Vec::new())
    }

    /// Generates a LevelChunkPacket for (chunk_x, chunk_z) using the active
    /// world state (terrain plus plugin edits).
    pub fn create_chunk_packet(&self, chunk_x: i32, chunk_z: i32) -> LevelChunkPacket {
        let (sub_chunk_count, payload) = self.world.chunk_payload(chunk_x, chunk_z);
        LevelChunkPacket::new(
            chunk_x,
            chunk_z,
            0,     // dimension: 0 (Overworld)
            sub_chunk_count,
            None,  // sub_chunk_request_limit: None
            false, // cache_enabled: false
            Vec::new(), // used_blob_hashes: empty
            payload,
            false, // client_biome_update: false
        )
    }

    /// Creates a SetActorDataPacket (0x27) - data flags (incl. sneak/sprint/
    /// swim/glide), nametag, scale, bounding box and air.
    pub fn create_set_actor_data_packet(&self) -> Vec<u8> {
        let packet = SetActorDataPacket::new(
            self.entity_runtime_id,
            vec![
                MetadataEntry::new(0, MetadataValue::Long(self.data_flags())),
                MetadataEntry::new(4, MetadataValue::String(self.username.clone())),
                MetadataEntry::new(7, MetadataValue::Short(self.air)),
                MetadataEntry::new(42, MetadataValue::Short(self.air)),
                MetadataEntry::new(38, MetadataValue::Float(1.0)),
                MetadataEntry::new(53, MetadataValue::Float(0.6)),
                MetadataEntry::new(54, MetadataValue::Float(1.8)),
            ],
            bedrock_protocol::PropertySyncData::empty(),
            0,
        );
        let mut writer = Writer::new();
        writer.write_var_u32(SetActorDataPacket::PACKET_ID);
        packet.encode_payload(&mut writer);
        writer.into_bytes().to_vec()
    }

    /// Creates an UpdateAttributesPacket (0x1D) with the player set: health,
    /// hunger, saturation, movement, xp level and xp progress.
    ///
    /// Ranges mirror AttributeFactory (health/hunger/saturation 0..20,
    /// xp level 0..24791, xp progress 0..1). There is no `minecraft:air`
    /// attribute: BDS syncs breath via `SetActorData` metadata 7/42
    /// (`create_set_actor_data_packet`), and sending an unknown attribute
    /// id makes the client log `Cannot find attribute minecraft:air`.
    pub fn create_update_attributes_packet(&self) -> Vec<u8> {
        let mut writer = Writer::new();
        writer.write_var_u32(0x1d);
        writer.write_var_u64(self.entity_runtime_id);
        writer.write_var_u32(6);
        let write_attr = |writer: &mut Writer, min: f32, max: f32, value: f32, def_min: f32, def_max: f32, def: f32, id: &str| {
            writer.write_f32_le(min);
            writer.write_f32_le(max);
            writer.write_f32_le(value);
            writer.write_f32_le(def_min);
            writer.write_f32_le(def_max);
            writer.write_f32_le(def);
            writer.write_string(id);
            writer.write_var_u32(0);
        };
        let movement = 0.1 * effects::movement_multiplier(&self.survival.effects);
        write_attr(&mut writer, 0.0, self.max_health, self.health, 0.0, self.max_health, self.max_health, "minecraft:health");
        write_attr(&mut writer, 0.0, 20.0, self.food, 0.0, 20.0, 20.0, "minecraft:player.hunger");
        write_attr(&mut writer, 0.0, 20.0, self.saturation, 0.0, 20.0, 20.0, "minecraft:player.saturation");
        write_attr(&mut writer, 0.0, f32::MAX, movement, 0.0, f32::MAX, 0.1, "minecraft:movement");
        write_attr(&mut writer, 0.0, 24791.0, self.xp_level as f32, 0.0, 24791.0, 0.0, "minecraft:player.level");
        write_attr(&mut writer, 0.0, 1.0, self.xp_progress, 0.0, 1.0, 0.0, "minecraft:player.experience");
        writer.write_var_u64(0);
        writer.into_bytes().to_vec()
    }

    /// Creates an UpdateAbilitiesPacket (0xBB) setting player abilities
    /// (survival or creative with flight).
    ///
    /// Port of `NetworkSession::syncAbilities($for)` (axolotl
    /// `src/network/mcpe/NetworkSession.php:1149`):
    /// - `targetActorUniqueId` is `$for->getId()` — the small entity id,
    ///   i.e. [`Self::entity_runtime_id`]. NOT `entity_unique_id`, which for
    ///   authenticated clients holds the Xbox XUID: the client silently
    ///   drops an abilities packet addressed to an actor it does not own,
    ///   which left every Bedrock player with default (survival) abilities
    ///   despite StartGame's creative mode.
    /// - `playerPermission` = MEMBER (1), `commandPermission` = NORMAL (0).
    /// - The base layer SETs every ability PM sets (`ABILITY_*` 0..=19,
    ///   including `VERTICAL_FLY_SPEED` at index 19): PM notes "ALL of these
    ///   need to be set for the base layer, otherwise the client will cry".
    /// - Creative: `INFINITE_RESOURCES` (instabuild) + `INVULNERABLE` +
    ///   `ALLOW_FLIGHT`; survival: neither.
    pub fn create_update_abilities_packet(&self) -> Vec<u8> {
        // PM `syncAbilities`: `ABILITY_*` bit indices.
        const ABILITY_BUILD: u32 = 0;
        const ABILITY_MINE: u32 = 1;
        const ABILITY_DOORS_AND_SWITCHES: u32 = 2;
        const ABILITY_OPEN_CONTAINERS: u32 = 3;
        const ABILITY_ATTACK_PLAYERS: u32 = 4;
        const ABILITY_ATTACK_MOBS: u32 = 5;
        const ABILITY_OPERATOR: u32 = 6;
        const ABILITY_TELEPORT: u32 = 7;
        const ABILITY_INVULNERABLE: u32 = 8;
        const ABILITY_FLYING: u32 = 9;
        const ABILITY_ALLOW_FLIGHT: u32 = 10;
        const ABILITY_INFINITE_RESOURCES: u32 = 11;
        const ABILITY_LIGHTNING: u32 = 12;
        const ABILITY_FLY_SPEED: u32 = 13;
        const ABILITY_WALK_SPEED: u32 = 14;
        const ABILITY_MUTED: u32 = 15;
        const ABILITY_WORLD_BUILDER: u32 = 16;
        const ABILITY_NO_CLIP: u32 = 17;
        const ABILITY_PRIVILEGED_BUILDER: u32 = 18;
        const ABILITY_VERTICAL_FLY_SPEED: u32 = 19;

        let creative = self.gamemode == 1;

        let mut set = 0u32;
        let mut values = 0u32;
        let mut set_ability = |ability: u32, value: bool| {
            set |= 1 << ability;
            if value {
                values |= 1 << ability;
            }
        };

        // Every ability PM lists for LAYER_BASE (all of them must be set).
        set_ability(ABILITY_ALLOW_FLIGHT, creative);
        set_ability(ABILITY_FLYING, self.is_flying);
        set_ability(ABILITY_NO_CLIP, false);
        set_ability(ABILITY_OPERATOR, false);
        set_ability(ABILITY_TELEPORT, false);
        set_ability(ABILITY_INVULNERABLE, creative);
        set_ability(ABILITY_MUTED, false);
        set_ability(ABILITY_WORLD_BUILDER, false);
        set_ability(ABILITY_INFINITE_RESOURCES, creative);
        set_ability(ABILITY_LIGHTNING, false);
        set_ability(ABILITY_BUILD, true);
        set_ability(ABILITY_MINE, true);
        set_ability(ABILITY_DOORS_AND_SWITCHES, true);
        set_ability(ABILITY_OPEN_CONTAINERS, true);
        set_ability(ABILITY_ATTACK_PLAYERS, true);
        set_ability(ABILITY_ATTACK_MOBS, true);
        set_ability(ABILITY_PRIVILEGED_BUILDER, false);
        // Speed abilities carry their value in the trailing floats; the
        // encoder marks them set.
        set |= (1 << ABILITY_FLY_SPEED) | (1 << ABILITY_WALK_SPEED) | (1 << ABILITY_VERTICAL_FLY_SPEED);

        let mut writer = Writer::new();
        writer.write_var_u32(0xbb); // UpdateAbilities packet ID
        writer.write_i64_le(self.entity_runtime_id as i64); // PM `$for->getId()`
        writer.write_byte(1); // player_permission: MEMBER
        writer.write_byte(0); // command_permission: NORMAL
        writer.write_byte(1); // layer count: 1
        writer.write_u16_le(1); // LAYER_BASE
        writer.write_u32_le(set);
        writer.write_u32_le(values);
        writer.write_f32_le(0.05); // fly_speed
        writer.write_f32_le(1.0); // vertical_fly_speed (PM passes 1)
        writer.write_f32_le(0.1); // walk_speed
        writer.into_bytes().to_vec()
    }

    /// Builds a MovePlayerPacket (0x13) to move/teleport the local player.
    ///
    /// Mode 2 is `Teleport`, which is accepted even when the client predicts a
    /// different position. If `yaw`/`pitch` are provided they override the
    /// session's current values, matching PocketMine's `/tp x y z yaw pitch`.
    ///
    /// The wire format comes from `MovePlayerPacket` in bedrock-protocol
    /// (axolotl `MovePlayerPacket.php`, protocol 2225): header `0x13` — not
    /// `0x12`, which is MoveActorAbsolute and made Bedrock clients disconnect
    /// with `BinaryStream read() incomplete / packetId: 18` on `/tp` — then
    /// actor VarUInt64, eye Vector3, pitch/yaw/headYaw f32, mode as a single
    /// byte, onGround, riding VarUInt64, the optional telemetry bool plus
    /// (for teleports) cause/source as u32 LE, and the tick VarUInt64.
    /// The position is the eye position, matching PocketMine's
    /// `Human::getOffsetPosition()` (+1.62) in `NetworkSession::syncMovement()`.
    pub fn create_move_player_packet(
        &self,
        mode: u32,
        yaw_override: Option<f32>,
        pitch_override: Option<f32>,
    ) -> Vec<u8> {
        let yaw = yaw_override.unwrap_or(self.yaw);
        let pitch = pitch_override.unwrap_or(self.pitch);
        let packet = MovePlayerPacket::simple(
            self.entity_runtime_id,
            self.eye_position(),
            pitch,
            yaw,
            yaw, // headYaw: PocketMine sends yaw here too (TODO upstream)
            mode as u8,
            true, // onGround: session has no ground tracking; a valid bool,
            // not the cause of the /tp disconnect. Client physics resolves it.
            0,    // ridingActorRuntimeId
            0,    // tick (PocketMine also sends 0 here, TODO upstream)
        );
        let mut writer = Writer::new();
        writer.write_var_u32(packet.packet_id());
        // Encoding a MovePlayerPacket cannot fail: every field is a plain
        // numeric/bool/vector write.
        packet
            .encode(&mut writer)
            .expect("MovePlayerPacket encode is infallible");
        writer.into_bytes().to_vec()
    }

    /// Builds the wire bytes of a `BossEventPacket` (0x4A): id header +
    /// payload. Queued via `OutgoingPacket::BossEvent` on the typed
    /// path; this helper is kept for `RawWire` callers (tests).
    pub fn create_boss_event_wire(&self, packet: &BossEventPacket) -> Vec<u8> {
        let mut writer = Writer::new();
        writer.write_var_u32(packet.packet_id());
        packet
            .encode(&mut writer)
            .expect("BossEventPacket encode is infallible");
        writer.into_bytes().to_vec()
    }

    /// Builds a SetTitlePacket (0x59).
    ///
    /// Title types: 0 clear, 1 reset, 2 title, 3 subtitle, 4 action bar,
    /// 5 times, 6 title+subtitle.
    pub fn create_set_title_packet(
        &self,
        title_type: i32,
        text: &str,
        fade_in: i32,
        stay: i32,
        fade_out: i32,
    ) -> Vec<u8> {
        let mut writer = Writer::new();
        writer.write_var_u32(0x58);
        writer.write_var_i32(title_type);
        writer.write_string(text);
        writer.write_var_i32(fade_in);
        writer.write_var_i32(stay);
        writer.write_var_i32(fade_out);
        writer.write_string(""); // xuid
        writer.write_string(""); // platform online id
        writer.write_string(""); // filtered title
        writer.into_bytes().to_vec()
    }
}

/// Thread-safe player session manager.
/// Bedrock-visible view of a virtual (Java bridge) player.
///
/// Virtual players have no `PlayerSession`, so they are not in the sessions
/// map that `spawn_to_locked` walks. This table keeps their Bedrock entity
/// identity (deterministic UUID, allocated runtime/unique ids) plus the set
/// of Bedrock viewers that already received `PlayerList` + `AddPlayer`, so
/// [`SessionManager::sync_virtuals_locked`] can emit spawn / move / despawn
/// packets for them exactly like Bedrock players.
#[derive(Debug, Clone)]
struct VirtualEntity {
    name: String,
    uuid: [u8; 16],
    unique_id: i64,
    runtime_id: u64,
    /// Sessions that received `AddPlayerPacket` for this entity.
    viewers: HashSet<u64>,
    /// Sessions that received the `PlayerListPacket` addition for this entity.
    listed_to: HashSet<u64>,
    /// Feet position (`PlayerContext` stores feet, like Bedrock sessions).
    x: f64,
    y: f64,
    z: f64,
    yaw: f64,
    pitch: f64,
    gamemode: i32,
    /// Sneak state (`PlayerContext.is_sneaking`, Bedrock
    /// `EntityMetadataFlags::SNEAKING` bit 1 = value 2). Carried in
    /// `AddPlayer` metadata at spawn and re-broadcast as `SetActorData`
    /// on change, so Bedrock viewers see Java players crouch.
    is_sneaking: bool,
    /// Last position/rotation broadcast as `MoveActorAbsolutePacket`
    /// (or `MoveActorDeltaPacket` for small moves).
    sent_x: f64,
    sent_y: f64,
    sent_z: f64,
    sent_yaw: f64,
    sent_pitch: f64,
    /// Last sneak state sent as `SetActorDataPacket`.
    sent_sneaking: bool,
}

impl VirtualEntity {
    fn new(name: String, runtime_id: u64, snapshot: &PlayerContext) -> Self {
        // `name` is the raw registry name; the Bedrock-view display name
        // (see `bedrock_display_name`) derives from it. The UUID is derived
        // from the display name, which is currently identical to the raw
        // name (Java -> Bedrock is prefix-free, like Geyser).
        let display = bedrock_view_display_name(&name, true);
        Self {
            uuid: virtual_uuid_for(&display),
            unique_id: runtime_id as i64,
            runtime_id,
            viewers: HashSet::new(),
            listed_to: HashSet::new(),
            name,
            x: snapshot.x,
            y: snapshot.y,
            z: snapshot.z,
            yaw: snapshot.yaw,
            pitch: snapshot.pitch,
            gamemode: snapshot.gamemode as i32,
            is_sneaking: snapshot.is_sneaking,
            sent_x: snapshot.x,
            sent_y: snapshot.y,
            sent_z: snapshot.z,
            sent_yaw: snapshot.yaw,
            sent_pitch: snapshot.pitch,
            sent_sneaking: snapshot.is_sneaking,
        }
    }

    fn feet_position(&self) -> Vector3f {
        Vector3f::new(self.x as f32, self.y as f32, self.z as f32)
    }

    fn eye_position(&self) -> Vector3f {
        Vector3f::new(
            self.x as f32,
            self.y as f32 + EYE_HEIGHT,
            self.z as f32,
        )
    }

    /// Mirrors [`PlayerSession::add_player_packet`] for a virtual snapshot.
    /// Username, metadata-4 nametag and `PlayerListEntry.username` all use
    /// the Bedrock-view display name (verbatim Java nick, like Geyser).
    fn bedrock_display_name(&self) -> String {
        bedrock_view_display_name(&self.name, true)
    }

    fn add_player_packet(&self) -> AddPlayerPacket {
        let mut flags: i64 = FLAG_HAS_COLLISION | FLAG_AFFECTED_BY_GRAVITY | FLAG_CAN_CLIMB;
        if self.is_sneaking {
            flags |= FLAG_SNEAKING;
        }
        let display = self.bedrock_display_name();
        let metadata = vec![
            MetadataEntry::new(0, MetadataValue::Long(flags)),
            MetadataEntry::new(4, MetadataValue::String(display.clone())),
            MetadataEntry::new(7, MetadataValue::Short(300)),
            MetadataEntry::new(42, MetadataValue::Short(300)),
            MetadataEntry::new(38, MetadataValue::Float(1.0)),
            MetadataEntry::new(53, MetadataValue::Float(0.6)),
            MetadataEntry::new(54, MetadataValue::Float(1.8)),
        ];
        AddPlayerPacket::new(
            self.uuid,
            display,
            self.runtime_id,
            self.feet_position(),
            self.pitch as f32,
            self.yaw as f32,
            self.yaw as f32,
            ItemStack::empty(),
            self.gamemode,
            metadata,
            bedrock_protocol::AbilitiesData::visitor(self.unique_id),
        )
    }

    /// Mirrors [`PlayerSession::data_flags`] for a virtual snapshot.
    fn data_flags(&self) -> i64 {
        let mut flags: i64 = FLAG_HAS_COLLISION | FLAG_AFFECTED_BY_GRAVITY | FLAG_CAN_CLIMB;
        if self.is_sneaking {
            flags |= FLAG_SNEAKING;
        }
        flags
    }

    /// Sneak/state broadcast for viewers that already spawned this entity
    /// (`PlayerSession::create_set_actor_data_packet` mirror).
    fn set_actor_data_packet(&self) -> SetActorDataPacket {
        let display = self.bedrock_display_name();
        SetActorDataPacket::new(
            self.runtime_id,
            vec![
                MetadataEntry::new(0, MetadataValue::Long(self.data_flags())),
                MetadataEntry::new(4, MetadataValue::String(display)),
                MetadataEntry::new(7, MetadataValue::Short(300)),
                MetadataEntry::new(42, MetadataValue::Short(300)),
                MetadataEntry::new(38, MetadataValue::Float(1.0)),
                MetadataEntry::new(53, MetadataValue::Float(0.6)),
                MetadataEntry::new(54, MetadataValue::Float(1.8)),
            ],
            bedrock_protocol::PropertySyncData::empty(),
            0,
        )
    }

    fn player_list_addition(&self) -> PlayerListEntry {
        PlayerListEntry::addition(
            self.uuid,
            self.unique_id,
            self.bedrock_display_name(),
            SkinData::default_for(&self.uuid),
            String::new(),
        )
    }

    fn moved_since_sent(&self) -> bool {
        (self.x - self.sent_x).abs() > 0.0001
            || (self.y - self.sent_y).abs() > 0.0001
            || (self.z - self.sent_z).abs() > 0.0001
            || (self.yaw - self.sent_yaw).abs() > 0.0001
            || (self.pitch - self.sent_pitch).abs() > 0.0001
    }

    fn mark_sent(&mut self) {
        self.sent_x = self.x;
        self.sent_y = self.y;
        self.sent_z = self.z;
        self.sent_yaw = self.yaw;
        self.sent_pitch = self.pitch;
    }
}

/// Report of one unified server tick (`SessionManager::tick`).
///
/// The central 20 TPS clock in `main.rs` calls this once per 50 ms and
/// then drives `JavaServer::tick_at` with the same `tick` number, so
/// Bedrock and Java observe the same world time in the same tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickReport {
    /// 1-based tick number (first tick is 1).
    pub tick: u64,
    /// World time after this tick's [`WorldState::tick`].
    pub world_time: i32,
    /// Block changes forwarded to Bedrock viewers this tick.
    pub block_changes: usize,
    /// Virtual-entity packets queued for Bedrock viewers this tick.
    pub virtual_queued: usize,
    /// Chunk packets queued by the tick's `doChunkRequests` pass
    /// (`NetworkSession::tick()` -> `Player::doChunkRequests()`):
    /// `NetworkChunkPublisherUpdate` + up to `CHUNK_SENDING_PER_TICK`
    /// `LevelChunk`s (plus the terrain-ready `PLAYER_SPAWN` when the
    /// threshold chunk lands) per eligible session.
    pub chunk_packets_queued: usize,
    /// PreSpawn sessions force-spawned this tick (always 0: PocketMine has
    /// no prespawn-timeout spawn; kept for report compatibility).
    pub prespawn_forced: usize,
}

pub struct SessionManager {
    sessions: RwLock<HashMap<u64, PlayerSession>>,
    next_session_id: AtomicU64,
    generator: Arc<dyn WorldGenerator>,
    world: Arc<WorldState>,
    /// Background generation queue: the tick only requests columns and streams
    /// what this pipeline already produced (see `chunk_pipeline`).
    chunk_pipeline: Arc<crate::chunk_pipeline::ChunkPipeline>,
    registry: Arc<PlayerRegistry>,
    /// Plugin runtime. Shared (`Arc`) with [`SessionBlockEvents`] so the world
    /// tick can dispatch block events through the same slot.
    plugins: Arc<RwLock<Option<Arc<PluginManager>>>>,
    /// Chunks already announced through `ChunkLoadEvent` (PM fires it once per
    /// chunk load, not per viewer).
    loaded_chunks: Mutex<HashSet<(i32, i32)>>,
    ops: Arc<RwLock<HashSet<String>>>,
    default_gamemode: std::sync::atomic::AtomicI32,
    default_view_distance: i32,
    max_players: std::sync::atomic::AtomicI32,
    allow_cheats: RwLock<bool>,
    /// `pvp` server property: `false` blocks player-vs-player damage while
    /// leaving mobs attackable.
    pvp: RwLock<bool>,
    /// Java-player death messages queued while the session map is locked;
    /// drained once per tick through `broadcast_text()`.
    virtual_death_messages: Mutex<Vec<String>>,
    access: Arc<crate::access::AccessList>,
    stop_requested: std::sync::atomic::AtomicBool,
    auto_save: std::sync::atomic::AtomicBool,
    data_dir: RwLock<Option<std::path::PathBuf>>,
    metrics: Arc<crate::metrics::TickMetrics>,
    /// Per-stage latency samples reported once per second (`[lag]` lines).
    lag: crate::metrics::LagProbe,
    permissions: Arc<crate::permission::PermissionManager>,
    virtuals: RwLock<HashMap<String, VirtualEntity>>,
    virtual_states: RwLock<HashMap<String, crate::virtual_player::VirtualPlayerState>>,
    /// `AreaEffectCloud::$victims`: (cloud id, runtime id) -> tick at which
    /// the victim may be affected again (40-tick reapplication delay).
    cloud_immunity: Mutex<HashMap<(u64, u64), u64>>,
    next_virtual_runtime: AtomicU64,
    /// Central tick number (see [`TickReport`]); incremented once per
    /// [`SessionManager::tick`]. This is the single Bedrock-side clock
    /// the Java connector ticks against — no second interval exists.
    tick_count: AtomicU64,
    /// Ticks since the last periodic `SetTime` broadcast
    /// (`tick_world_time`); reset on every broadcast.
    time_tick_counter: std::sync::atomic::AtomicI32,
    /// World time of the last `SetTime` broadcast, or -1 before the
    /// first one. Used to spot jumps (`/time set`, plugin
    /// `world.set_time`) that differ from normal +1/tick progression.
    last_time_broadcast: std::sync::atomic::AtomicI32,
    /// Per-player scoreboards (`Player::setScoreboard`), keyed by
    /// lowercase name. Shared with the Java bridge through the
    /// `take_scoreboard` hook so virtual players render the same
    /// objectives as Bedrock ones.
    scoreboards: RwLock<HashMap<String, Scoreboard>>,
    /// Global/default scoreboard applied to players without a personal
    /// copy (persisted in `scoreboard.json`).
    global_scoreboard: RwLock<Option<Scoreboard>>,
    /// Players whose scoreboards were set via administrative commands
    /// (`/scoreboard`) and must be saved to `scoreboard.json`. Transient
    /// plugin scoreboards are excluded.
    persisted_players: RwLock<HashSet<String>>,
    /// Last scoreboard state framed for each Java client, so
    /// `take_scoreboard_java_frames` only emits the diff. Keyed by
    /// (lowercase name, wire protocol): a 340 client and a 775 client
    /// each get their own full first send.
    java_scoreboard_sent: RwLock<HashMap<(String, i32), Scoreboard>>,
    /// Boss bars (apiBossBar `BossBar`/`DiverseBossBar`): shared state
    /// in `BossBarManager`, delivered as Bedrock `BossEventPacket`
    /// (0x4A) to Bedrock sessions and Java `boss_bar` frames to
    /// virtual players through the `take_bossbar_frames` hook poll.
    bossbars: BossBarManager,
    /// Per-entity network bookkeeping, `Entity::$viewers`:
    /// which sessions already received the spawn packet and the last
    /// position sent, so `sync_entities_locked` only emits the diff.
    entity_views: RwLock<HashMap<i64, EntityView>>,
    /// Active `/tpsbar` bars: lowercase player name -> boss bar actor id.
    /// Purpur keeps one bar per player (`BossBarTask::$bossbars`); the toggle
    /// state lives here because the command layer is pure.
    tps_bars: RwLock<HashMap<String, i64>>,
}

/// `/tpsbar` boss-bar overlay: Purpur's `NOTCHED_20`.
const TPS_BAR_OVERLAY: u8 = BossBarOverlay::Twenty as u8;

/// Purpur's `text-color` bands: green, yellow, red.
fn tps_bar_text_color(good: bool, medium: bool) -> &'static str {
    if good {
        "§a"
    } else if medium {
        "§e"
    } else {
        "§c"
    }
}

/// Purpur's default `settings.command.tpsbar.title`:
/// `TPS: <tps> MSPT: <mspt> Ping: <ping>ms`, each value coloured by its own
/// thresholds (TPS good >= 19 / medium >= 15, MSPT good < 40 / medium < 50,
/// ping good < 100 / medium < 200).
fn tps_bar_title(tps: f64, mspt: f64, ping: u32) -> String {
    format!(
        "§7TPS§e: {}{:.2}§r §7MSPT§e: {}{:.2}§r §7Ping§e: {}{}ms§r",
        tps_bar_text_color(tps >= 19.0, tps >= 15.0),
        tps,
        tps_bar_text_color(mspt < 40.0, mspt < 50.0),
        mspt,
        tps_bar_text_color(ping < 100, ping < 200),
        ping
    )
}

/// Bar colour for `fill-mode: MSPT` (`progress-color`): green below 40 ms,
/// yellow below the 50 ms tick budget, red past it.
fn tps_bar_bar_color(mspt: f64) -> u8 {
    if mspt < 40.0 {
        BossBarColor::Green as u8
    } else if mspt < 50.0 {
        BossBarColor::Yellow as u8
    } else {
        BossBarColor::Red as u8
    }
}

/// `Entity::$viewers` plus the last broadcast position and rotation.
#[derive(Debug, Clone, Default)]
struct EntityView {
    viewers: HashSet<u64>,
    sent: Option<Vector3f>,
    /// Last `(pitch, yaw, head_yaw)` sent: a mob that turns on the spot
    /// (blocked against a wall) or only moves its head must still rotate for
    /// its viewers.
    sent_rotation: Option<(f32, f32, f32)>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionManager {
    pub fn new() -> Self {
        Self::with_generator(Arc::new(bedrock_world::NormalGenerator::new(12345678)))
    }

    pub fn with_generator(generator: Arc<dyn WorldGenerator>) -> Self {
        Self::with_generator_and_gamemode(generator, 0)
    }

    pub fn with_generator_and_gamemode(generator: Arc<dyn WorldGenerator>, default_gamemode: i32) -> Self {
        Self::with_generator_gamemode_and_view_distance(generator, default_gamemode, 12)
    }

    pub fn with_generator_gamemode_and_view_distance(
        generator: Arc<dyn WorldGenerator>,
        default_gamemode: i32,
        default_view_distance: i32,
    ) -> Self {
        let world = Arc::new(WorldState::new("world", Arc::clone(&generator)));
        let chunk_pipeline = crate::chunk_pipeline::ChunkPipeline::new(Arc::clone(&world));
        Self {
            sessions: RwLock::new(HashMap::new()),
            next_session_id: AtomicU64::new(1),
            generator,
            world,
            chunk_pipeline,
            registry: Arc::new(PlayerRegistry::new()),
            plugins: Arc::new(RwLock::new(None)),
            loaded_chunks: Mutex::new(HashSet::new()),
            ops: Arc::new(RwLock::new(HashSet::new())),
            default_gamemode: std::sync::atomic::AtomicI32::new(default_gamemode),
            default_view_distance,
            max_players: std::sync::atomic::AtomicI32::new(1000),
            allow_cheats: RwLock::new(true),
            pvp: RwLock::new(true),
            virtual_death_messages: Mutex::new(Vec::new()),
            access: Arc::new(crate::access::AccessList::new()),
            stop_requested: std::sync::atomic::AtomicBool::new(false),
            auto_save: std::sync::atomic::AtomicBool::new(true),
            data_dir: RwLock::new(None),
            metrics: Arc::new(crate::metrics::TickMetrics::new()),
            lag: crate::metrics::LagProbe::default(),
            permissions: Arc::new(crate::permission::PermissionManager::new()),
            virtuals: RwLock::new(HashMap::new()),
            virtual_states: RwLock::new(HashMap::new()),
            cloud_immunity: Mutex::new(HashMap::new()),
            // Bedrock runtime ids are session ids (small ints); keep virtual
            // runtime ids in a disjoint range so packets never confuse them.
            next_virtual_runtime: AtomicU64::new(10_000_000),
            tick_count: AtomicU64::new(0),
            time_tick_counter: std::sync::atomic::AtomicI32::new(0),
            last_time_broadcast: std::sync::atomic::AtomicI32::new(-1),
            scoreboards: RwLock::new(HashMap::new()),
            global_scoreboard: RwLock::new(None),
            persisted_players: RwLock::new(HashSet::new()),
            java_scoreboard_sent: RwLock::new(HashMap::new()),
            bossbars: BossBarManager::new(),
            tps_bars: RwLock::new(HashMap::new()),
            entity_views: RwLock::new(HashMap::new()),
        }
    }

    /// Installs the plugin runtime used for events, commands and the tick loop.
    ///
    /// Also installs the world's block-event hook: `BlockSpreadEvent` and
    /// `BlockFormEvent` are fired from inside the world tick (fluid and
    /// random-tick passes), which has no plugin manager of its own.
    pub fn set_plugin_manager(&self, plugins: Arc<PluginManager>) {
        *self.plugins.write() = Some(plugins);
        self.world
            .set_block_event_hook(Some(Arc::new(SessionBlockEvents {
                plugins: Arc::clone(&self.plugins),
                world_name: self.world.name.clone(),
            })));
    }

    /// Enables or disables administrative commands for non-operators
    /// (`allow-cheats` in `server.properties`).
    pub fn set_allow_cheats(&self, allow: bool) {
        *self.allow_cheats.write() = allow;
        for session in self.sessions.write().values_mut() {
            session.allow_cheats = allow;
        }
    }

    /// Sets `max-players`, reported by `/list` like `Server::getMaxPlayers()`.
    pub fn set_max_players(&self, max_players: i32) {
        self.max_players
            .store(max_players, std::sync::atomic::Ordering::Relaxed);
        for session in self.sessions.write().values_mut() {
            session.max_players = max_players;
        }
    }

    /// `allow-cheats` read by the Java chat router to build command sources.
    pub fn allow_cheats(&self) -> bool {
        *self.allow_cheats.read()
    }

    /// `pvp` server property (`Server::getProperty("pvp", true)`).
    pub fn set_pvp(&self, pvp: bool) {
        *self.pvp.write() = pvp;
    }

    /// Whether players may damage each other.
    pub fn pvp(&self) -> bool {
        *self.pvp.read()
    }

    /// Applies damage to a Java (virtual) player and, when it kills them,
    /// drops inventory and XP like `Player::onDeath()` and queues the death
    /// message. The message is broadcast later because the callers may hold
    /// the session map lock while dealing damage.
    fn apply_virtual_damage(
        &self,
        vp: &mut crate::virtual_player::VirtualPlayerState,
        raw_damage: f32,
        cause: i32,
        killer: Option<&str>,
    ) -> f32 {
        let applied = vp.apply_damage(raw_damage, cause);
        // `Living::setLastDamageCause()`: solo un golpe que aplica daño
        // reemplaza al killer anterior; los absorbidos no lo tocan.
        if applied > 0.0 {
            if let Some(killer) = killer {
                vp.last_damage_by = Some(killer.to_string());
            } else if !matches!(
                cause,
                php_plugin_bridge::events::CAUSE_ENTITY_ATTACK
                    | php_plugin_bridge::events::CAUSE_PROJECTILE
                    | php_plugin_bridge::events::CAUSE_ENTITY_EXPLOSION
            ) {
                // Environmental damage owns the death message, like
                // `Living::setLastDamageCause()`.
                vp.last_damage_by = None;
            }
        }
        if applied > 0.0 && vp.is_dead {
            let position = Vector3f::new(vp.x as f32, vp.y as f32, vp.z as f32);
            for item in vp.inventory.clear_contents() {
                self.world.spawn_item(position, item, None, "");
            }
            let xp_drop = (7 * vp.xp_level).clamp(0, 100);
            for size in crate::survival::experience_orb_sizes(xp_drop) {
                self.world.spawn_experience_orb(position, size);
            }
            vp.xp_level = 0;
            vp.xp_progress = 0.0;
            vp.bump_player_inv();
            if let Some(mut ctx) = self.registry.get(&vp.name) {
                vp.sync_vitals_into_context(&mut ctx);
            }
            let message = death_message_for(&vp.name, cause, vp.last_damage_by.as_deref());
            self.virtual_death_messages.lock().push(message);
        }
        applied
    }

    /// `max-players` reported by `/list` for sources built outside a session.
    pub fn max_players(&self) -> i32 {
        self.max_players.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn plugin_manager(&self) -> Option<Arc<PluginManager>> {
        self.plugins.read().clone()
    }

    fn set_scoreboard_internal(&self, name: &str, scoreboard: Option<Scoreboard>, persist: bool) {
        let key = name.to_lowercase();
        if persist {
            if scoreboard.as_ref().map_or(true, |b| b.is_empty()) {
                self.persisted_players.write().remove(&key);
            } else {
                self.persisted_players.write().insert(key.clone());
            }
        } else {
            self.persisted_players.write().remove(&key);
        }
        match &scoreboard {
            Some(board) => {
                self.scoreboards.write().insert(key.clone(), board.clone());
            }
            None => {
                self.scoreboards.write().remove(&key);
            }
        }
        if let Some(id) = self.session_id_for(name) {
            let mut map = self.sessions.write();
            if let Some(session) = map.get_mut(&id) {
                let old = session.scoreboard.clone();
                let packets = match (&old, &scoreboard) {
                    (None, None) => Vec::new(),
                    (Some(old), None) => old.bedrock_remove_packets(),
                    (Some(old), Some(new)) => new.bedrock_diff_packets(old),
                    (None, Some(new)) => new.bedrock_packets(),
                };
                for packet in packets {
                    session.pending_outgoing.push(OutgoingPacket::from(packet));
                }
                session.scoreboard = scoreboard;
            }
        }
    }

    /// `Player::setScoreboard()`: stores the player's scoreboard and
    /// queues the Bedrock diff (removed objectives + full new state)
    /// when a live Bedrock session exists. Virtual (Java) players have
    /// no Bedrock session; the Java bridge polls the same store through
    /// the `take_scoreboard` hook. Persists across restarts in `scoreboard.json`.
    pub fn set_scoreboard(&self, name: &str, scoreboard: Option<Scoreboard>) {
        self.set_scoreboard_internal(name, scoreboard, true);
    }

    /// Sets a runtime plugin scoreboard. Plugin scoreboards are transient:
    /// they are kept in memory while the player is connected and will not
    /// be saved to `scoreboard.json`.
    pub fn set_plugin_scoreboard(&self, name: &str, scoreboard: Option<Scoreboard>) {
        self.set_scoreboard_internal(name, scoreboard, false);
    }

    /// Whether this player's scoreboard was explicitly set via administrative
    /// commands (`/scoreboard`) and should be persisted to disk.
    pub fn is_scoreboard_persisted(&self, name: &str) -> bool {
        self.persisted_players.write().contains(&name.to_lowercase())
    }

    /// Cleans up transient (plugin) scoreboards and diff caches on player leave.
    pub fn cleanup_transient_scoreboard(&self, name: &str) {
        let key = name.to_lowercase();
        if !self.persisted_players.read().contains(&key) {
            self.scoreboards.write().remove(&key);
        }
        self.clear_java_scoreboard_sent(name);
    }

    /// The player's effective scoreboard: personal copy first, then the
    /// global/default one.
    pub fn get_scoreboard(&self, name: &str) -> Option<Scoreboard> {
        if let Some(board) = self.scoreboards.read().get(&name.to_lowercase()) {
            return Some(board.clone());
        }
        self.global_scoreboard.read().clone()
    }

    /// Applies one `/scoreboard` mutation and persists the result.
    /// `global` targets the default scoreboard; players mutate their
    /// personal copy only (a first mutation does not copy the global
    /// board into it).
    fn apply_scoreboard_operation(
        &self,
        target: &str,
        operation: &crate::command::ScoreboardOperation,
    ) {
        use crate::command::ScoreboardOperation;
        use crate::scoreboard::ScoreboardObjective;

        fn apply(board: &mut Scoreboard, operation: &ScoreboardOperation) {
            match operation {
                ScoreboardOperation::Clear => board.clear(),
                ScoreboardOperation::AddObjective(objective) => {
                    if let Some(existing) = board.get_objective_mut(&objective.name) {
                        // `set` updates the display name but keeps lines.
                        existing.display_name = objective.display_name.clone();
                        existing.slot = objective.slot;
                    } else {
                        board.add_objective(objective.clone());
                    }
                }
                ScoreboardOperation::RemoveObjective(name) => {
                    board.remove_objective(name);
                }
                ScoreboardOperation::AddScore {
                    objective_name,
                    score,
                    text,
                } => {
                    if board.get_objective(objective_name).is_none() {
                        board.add_objective(ScoreboardObjective::sidebar(
                            objective_name.clone(),
                            objective_name.clone(),
                        ));
                    }
                    board.add_score(objective_name, *score, text.clone());
                }
                ScoreboardOperation::RemoveScore {
                    objective_name,
                    score,
                } => {
                    board.remove_score(objective_name, *score);
                }
            }
        }

        if target.eq_ignore_ascii_case("global") {
            let mut board = self.global_scoreboard.read().clone().unwrap_or_default();
            apply(&mut board, operation);
            self.set_global_scoreboard(Some(board));
        } else {
            let mut board = self
                .scoreboards
                .read()
                .get(&target.to_lowercase())
                .cloned()
                .unwrap_or_default();
            apply(&mut board, operation);
            self.set_scoreboard(target, Some(board));
        }
        if let Err(error) = self.save_scoreboards() {
            warn!("scoreboard.json save failed: {error}");
        }
    }

    /// After a session spawns, resolve its persisted personal
    /// scoreboard by the (now login-known) username and queue the diff
    /// against whatever the session already sent (the global seed).
    /// Runs once per session (`scoreboard_synced`); the queued packets
    /// land in `pending_outgoing` and are drained by the caller.
    fn sync_scoreboard_after_spawn(&self, session: &mut PlayerSession) {
        if !session.spawned || session.scoreboard_synced || session.username.is_empty() {
            return;
        }
        session.scoreboard_synced = true;
        let Some(personal) = self
            .scoreboards
            .read()
            .get(&session.username.to_lowercase())
            .cloned()
        else {
            return;
        };
        if personal.is_empty() && session.scoreboard.as_ref().map_or(true, |b| b.is_empty()) {
            return;
        }
        if session.scoreboard.as_ref() == Some(&personal) {
            return;
        }
        let packets = match &session.scoreboard {
            Some(old) => personal.bedrock_diff_packets(old),
            None => personal.bedrock_packets(),
        };
        for packet in packets {
            session
                .pending_outgoing
                .push(OutgoingPacket::from(packet));
        }
        session.scoreboard = Some(personal);
    }

    /// Java scoreboard drain (`take_scoreboard_frames` hook): framed
    /// `scoreboard_objective` / `scoreboard_score` /
    /// `scoreboard_display_objective` / `reset_score` packets for the
    /// diff between the player's effective board and the last state
    /// sent to their Java client. Modern (769-775) uses per-protocol
    /// ids from `ModernProfile`; legacy (340) uses 0x42/0x45/0x3B.
    /// Entry names are the line texts (Java has no fake-player ids);
    /// Bedrock's background tint has no Java counterpart and is
    /// ignored here.
    ///
    /// Observer-relative names (Geyser/Floodgate-style, `java_bridge::display`):
    /// objective display names and line texts are rendered for this Java
    /// viewer with live Bedrock raw names prefixed by `.`. E.g. a line
    /// `"Nombre: Steve"` stored verbatim shows to a Java player as
    /// `"Nombre: .Steve"`, while Bedrock viewers of the same board keep the
    /// verbatim text. Scoreboard lines stay opaque otherwise (no invented
    /// text), so plugins also see the dot and should use
    /// `java_bridge::display::display_name` when they build `Nombre: ...`
    /// lines themselves.
    /// Clears the scoreboard diff cache for `name`. Called on Java player
    /// join and leave so reconnecting sends the entire scoreboard cleanly.
    pub fn clear_java_scoreboard_sent(&self, name: &str) {
        let name_lower = name.to_lowercase();
        self.java_scoreboard_sent
            .write()
            .retain(|(n, _), _| n != &name_lower);
    }

    pub fn take_scoreboard_java_frames(&self, name: &str, protocol: i32) -> Vec<Vec<u8>> {
        let key = (name.to_lowercase(), protocol);
        let current = self.get_scoreboard(name).unwrap_or_default();
        let sent = self
            .java_scoreboard_sent
            .read()
            .get(&key)
            .cloned()
            .unwrap_or_default();
        if current == sent {
            return Vec::new();
        }
        let java_text = |raw: &str| raw.to_string();
        let modern = java_protocol::ModernProfile::for_protocol(protocol);
        let mut frames = Vec::new();
        let mut push = |id: i32, payload: Vec<u8>| {
            frames.push(java_protocol::protocol::frame(id, &payload));
        };
        // Removed objectives first.
        for objective in &sent.objectives {
            if current.get_objective(&objective.name).is_none() {
                match &modern {
                    Some(profile) => push(
                        profile.id("scoreboard_objective"),
                        java_protocol::scoreboard::modern_objective_remove(&objective.name),
                    ),
                    None => push(
                        java_protocol::scoreboard::S2C_SCOREBOARD_OBJECTIVE,
                        java_protocol::scoreboard::legacy_objective_remove(&objective.name),
                    ),
                }
            }
        }
        for objective in &current.objectives {
            let position = objective.slot.java_position();
            let old_opt = sent.get_objective(&objective.name);
            match &modern {
                Some(profile) => {
                    if let Some(old) = old_opt {
                        if java_text(&old.display_name) != java_text(&objective.display_name) {
                            push(
                                profile.id("scoreboard_objective"),
                                java_protocol::scoreboard::modern_objective_update(
                                    &objective.name,
                                    &java_text(&objective.display_name),
                                ),
                            );
                        }
                        if old.slot != objective.slot {
                            push(
                                profile.id("scoreboard_display_objective"),
                                java_protocol::scoreboard::modern_display_payload(
                                    position,
                                    &objective.name,
                                ),
                            );
                        }
                    } else {
                        push(
                            profile.id("scoreboard_objective"),
                            java_protocol::scoreboard::modern_objective_create(
                                &objective.name,
                                &java_text(&objective.display_name),
                            ),
                        );
                        push(
                            profile.id("scoreboard_display_objective"),
                            java_protocol::scoreboard::modern_display_payload(
                                position,
                                &objective.name,
                            ),
                        );
                    }
                    // Lines dropped or changed from a kept objective need a reset.
                    if let Some(old) = old_opt {
                        for old_line in &old.lines {
                            let old_text = java_text(&old_line.text);
                            let still_exists = objective.lines.iter().any(|l| {
                                java_text(&l.text) == old_text && l.score == old_line.score
                            });
                            if !still_exists {
                                push(
                                    profile.id("reset_score"),
                                    java_protocol::scoreboard::modern_reset_score_payload(
                                        &old_text,
                                        &objective.name,
                                    ),
                                );
                            }
                        }
                    }
                    for line in objective.sorted_lines() {
                        let cur_text = java_text(&line.text);
                        let is_same = old_opt.map_or(false, |old| {
                            old.lines
                                .iter()
                                .any(|ol| java_text(&ol.text) == cur_text && ol.score == line.score)
                        });
                        if !is_same {
                            push(
                                profile.id("scoreboard_score"),
                                java_protocol::scoreboard::modern_score_payload(
                                    &objective.name,
                                    &cur_text,
                                    line.score as i32,
                                ),
                            );
                        }
                    }
                }
                None => {
                    if let Some(old) = old_opt {
                        if java_text(&old.display_name) != java_text(&objective.display_name) {
                            push(
                                java_protocol::scoreboard::S2C_SCOREBOARD_OBJECTIVE,
                                java_protocol::scoreboard::legacy_objective_update(
                                    &objective.name,
                                    &java_text(&objective.display_name),
                                ),
                            );
                        }
                        if old.slot != objective.slot {
                            push(
                                java_protocol::scoreboard::S2C_SCOREBOARD_DISPLAY_OBJECTIVE,
                                java_protocol::scoreboard::legacy_display_payload(
                                    position,
                                    &objective.name,
                                ),
                            );
                        }
                    } else {
                        push(
                            java_protocol::scoreboard::S2C_SCOREBOARD_OBJECTIVE,
                            java_protocol::scoreboard::legacy_objective_create(
                                &objective.name,
                                &java_text(&objective.display_name),
                            ),
                        );
                        push(
                            java_protocol::scoreboard::S2C_SCOREBOARD_DISPLAY_OBJECTIVE,
                            java_protocol::scoreboard::legacy_display_payload(
                                position,
                                &objective.name,
                            ),
                        );
                    }
                    if let Some(old) = old_opt {
                        for old_line in &old.lines {
                            let old_text = java_text(&old_line.text);
                            let still_exists = objective.lines.iter().any(|l| {
                                java_text(&l.text) == old_text && l.score == old_line.score
                            });
                            if !still_exists {
                                push(
                                    java_protocol::scoreboard::S2C_SCOREBOARD_SCORE,
                                    java_protocol::scoreboard::legacy_score_remove_payload(
                                        &objective.name,
                                        &old_text,
                                    ),
                                );
                            }
                        }
                    }
                    for line in objective.sorted_lines() {
                        let cur_text = java_text(&line.text);
                        let is_same = old_opt.map_or(false, |old| {
                            old.lines
                                .iter()
                                .any(|ol| java_text(&ol.text) == cur_text && ol.score == line.score)
                        });
                        if !is_same {
                            push(
                                java_protocol::scoreboard::S2C_SCOREBOARD_SCORE,
                                java_protocol::scoreboard::legacy_score_payload(
                                    &objective.name,
                                    &cur_text,
                                    line.score as i32,
                                ),
                            );
                        }
                    }
                }
            }
        }
        self.java_scoreboard_sent
            .write()
            .insert(key, current);
        frames
    }

    // -- `/tpsbar` (Purpur TPSBar) ---------------------------------------

    /// Toggles the Purpur-style TPS bar for `target` and tells `notify` the
    /// resulting state (`Tpsbar toggled on/off for <target>`).
    fn toggle_tps_bar(&self, target: &str, notify: &str) {
        let key = crate::bossbar::viewer_key(target);
        if let Some(boss_id) = self.tps_bars.write().remove(&key) {
            self.bossbars.remove(boss_id);
            self.tps_bar_feedback(notify, false, target);
            return;
        }

        let boss_id = self.bossbars.create();
        self.bossbars.with_bar(boss_id, |bar| {
            bar.set_style(tps_bar_bar_color(0.0), TPS_BAR_OVERLAY);
            bar.add_player(target);
        });
        self.tps_bars.write().insert(key, boss_id);
        // Fill the bar before the first `show`, so the client opens it with
        // this second's numbers instead of an empty title.
        self.refresh_tps_bar(boss_id, target);
        if let Some(packet) = self.bossbars.get(boss_id).map(|bar| bar.show_packet()) {
            self.bossbar_queue(target, packet);
        }
        self.tps_bar_feedback(notify, true, target);
    }

    /// `Tpsbar toggled <onoff> for <target>` to the sender and the console.
    fn tps_bar_feedback(&self, notify: &str, enabled: bool, target: &str) {
        let onoff = if enabled { "§aon" } else { "§coff" };
        let message = format!("§aTpsbar toggled {onoff}§a for §f{target}");
        self.queue_packet(notify, OutgoingPacket::Text(TextPacket::raw(&message)));
        crate::logging::console_message(&message);
    }

    /// Refreshes one bar: title (TPS/MSPT/ping), colour and fill. The fill is
    /// MSPT as a fraction of the 50 ms budget — Purpur's default
    /// `fill-mode: MSPT` — so a healthy tick leaves the bar nearly empty.
    fn refresh_tps_bar(&self, boss_id: i64, target: &str) {
        let now = std::time::Instant::now();
        let tps = self.metrics.tps(60, now);
        let mspt = self.metrics.average_tick_time();
        let ping = self.player_ping(target);
        let title = tps_bar_title(tps, mspt, ping);
        let percentage = (mspt / 50.0).clamp(0.0, 1.0) as f32;
        let color = tps_bar_bar_color(mspt);
        if let Some((title_packet, health_packet, properties_packet)) =
            self.bossbars.with_bar(boss_id, |bar| {
                bar.set_title(title);
                bar.set_percentage(percentage);
                bar.set_style(color, TPS_BAR_OVERLAY);
                (
                    bar.title_packet(),
                    bar.health_packet(),
                    bar.properties_packet(),
                )
            })
        {
            for packet in [title_packet, health_packet, properties_packet] {
                self.bossbar_queue(target, packet);
            }
        }
    }

    /// One-second refresh of every active `/tpsbar` bar.
    fn update_tps_bars(&self) {
        if self.tps_bars.read().is_empty() {
            return;
        }
        let bars: Vec<(String, i64)> = self
            .tps_bars
            .read()
            .iter()
            .map(|(name, boss_id)| (name.clone(), *boss_id))
            .collect();
        for (name, boss_id) in bars {
            self.refresh_tps_bar(boss_id, &name);
        }
    }

    /// `Player::getPing()`: the Java bridge tracks RTT in the player registry;
    /// Bedrock sessions do not measure it yet, so they report 0 like a client
    /// that has not answered a keep-alive.
    fn player_ping(&self, name: &str) -> u32 {
        self.registry.get(name).map(|player| player.ping).unwrap_or(0)
    }

    // -- Boss bars (apiBossBar `BossBar` / `DiverseBossBar`) -------------

    /// The shared boss-bar registry (`BossBarManager`).
    pub fn bossbar_manager(&self) -> &BossBarManager {
        &self.bossbars
    }

    /// Queue one Bedrock `BossEventPacket` for `name` when a live
    /// Bedrock session exists. Java delivery needs no work here:
    /// `take_bossbar_java_frames` re-derives ADD/UPDATE/REMOVE frames
    /// from the bar state + last-sent snapshot at drain time (same
    /// split as chat: Bedrock packets vs Java poll).
    fn bossbar_queue(&self, name: &str, bedrock: BossEventPacket) {
        if let Some(id) = self.session_id_for(name) {
            if let Some(session) = self.sessions.write().get_mut(&id) {
                session.pending_outgoing.push(OutgoingPacket::BossEvent(bedrock));
            }
        }
    }

    /// Creates an empty shared bar (`new BossBar()`). Returns its
    /// Bedrock actor id; the bar shows nothing until `bossbar_add_player`.
    pub fn bossbar_create(&self) -> i64 {
        self.bossbars.create()
    }

    /// Creates an empty diverse bar (`new DiverseBossBar()`).
    pub fn bossbar_create_diverse(&self) -> i64 {
        self.bossbars.create_diverse()
    }

    /// `BossBar::createForEntity($entity)`: `actor_id` is the entity's
    /// Bedrock unique id (e.g. a session's `entity_unique_id`).
    pub fn bossbar_create_for_entity(&self, actor_id: i64, entity: impl Into<String>) -> i64 {
        self.bossbars.create_for_entity(actor_id, entity)
    }

    pub fn bossbar_get(&self, boss_id: i64) -> Option<BossBar> {
        self.bossbars.get(boss_id)
    }

    pub fn bossbar_get_diverse(&self, boss_id: i64) -> Option<DiverseBossBar> {
        self.bossbars.get_diverse(boss_id)
    }

    /// `BossBar::addPlayer($player)`: subscribe `name` and show the bar.
    /// Returns `false` when the bar is unknown.
    pub fn bossbar_add_player(&self, boss_id: i64, name: &str) -> bool {
        if let Some(bar) = self.bossbars.get(boss_id) {
            let packet = bar.show_packet();
            self.bossbars.with_bar(boss_id, |bar| {
                bar.add_player(name);
            });
            self.bossbar_queue(name, packet);
            return true;
        }
        if let Some(bar) = self.bossbars.get_diverse(boss_id) {
            let packet = bar.show_packet_for(name);
            self.bossbars.with_diverse(boss_id, |bar| {
                bar.add_player(name);
            });
            self.bossbar_queue(name, packet);
            return true;
        }
        false
    }

    /// `BossBar::addPlayers($players)`.
    pub fn bossbar_add_players(&self, boss_id: i64, names: &[String]) -> bool {
        let mut added = false;
        for name in names {
            added |= self.bossbar_add_player(boss_id, name);
        }
        added
    }

    /// `BossBar::removePlayer($player)`: hide + unsubscribe.
    pub fn bossbar_remove_player(&self, boss_id: i64, name: &str) -> bool {
        let Some(bar) = self.bossbars.get(boss_id) else {
            if self.bossbars.get_diverse(boss_id).is_some() {
                let packet = BossEventPacket::hide(boss_id);
                self.bossbars.with_diverse(boss_id, |bar| {
                    bar.remove_player(name);
                });
                self.bossbar_queue(name, packet);
                return true;
            }
            return false;
        };
        let _ = bar;
        let packet = BossEventPacket::hide(boss_id);
        self.bossbars.with_bar(boss_id, |bar| {
            bar.remove_player(name);
        });
        self.bossbar_queue(name, packet);
        true
    }

    /// `BossBar::removePlayers($players)`.
    pub fn bossbar_remove_players(&self, boss_id: i64, names: &[String]) -> bool {
        let mut removed = false;
        for name in names {
            removed |= self.bossbar_remove_player(boss_id, name);
        }
        removed
    }

    /// `BossBar::removeAllPlayers()`.
    pub fn bossbar_remove_all_players(&self, boss_id: i64) -> bool {
        let viewers = self
            .bossbars
            .get(boss_id)
            .map(|bar| bar.viewers())
            .unwrap_or_else(|| {
                self.bossbars
                    .get_diverse(boss_id)
                    .map(|bar| bar.viewers())
                    .unwrap_or_default()
            });
        if viewers.is_empty()
            && !self.bossbars.contains(boss_id)
        {
            return false;
        }
        let packet = BossEventPacket::hide(boss_id);
        if self.bossbars.with_bar(boss_id, |bar| { bar.remove_all_players(); }).is_some() {
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        if self.bossbars.with_diverse(boss_id, |bar| { bar.remove_all_players(); }).is_some() {
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        false
    }

    /// `BossBar::hideFrom($players)`: hide without unsubscribing.
    pub fn bossbar_hide_from(&self, boss_id: i64, names: &[String]) -> bool {
        if !self.bossbars.contains(boss_id) {
            return false;
        }
        let packet = BossEventPacket::hide(boss_id);
        for name in names {
            self.bossbar_queue(name, packet.clone());
        }
        true
    }

    /// `BossBar::showTo($players)`: show without subscribing new viewers.
    pub fn bossbar_show_to(&self, boss_id: i64, names: &[String]) -> bool {
        if let Some(bar) = self.bossbars.get(boss_id) {
            let packet = bar.show_packet();
            for name in names {
                self.bossbar_queue(name, packet.clone());
            }
            return true;
        }
        if let Some(bar) = self.bossbars.get_diverse(boss_id) {
            for name in names {
                self.bossbar_queue(name, bar.show_packet_for(name));
            }
            return true;
        }
        false
    }

    /// `BossBar::hideFromAll()`.
    pub fn bossbar_hide_all(&self, boss_id: i64) -> bool {
        let viewers = self
            .bossbars
            .get(boss_id)
            .map(|bar| bar.viewers())
            .unwrap_or_else(|| {
                self.bossbars
                    .get_diverse(boss_id)
                    .map(|bar| bar.viewers())
                    .unwrap_or_default()
            });
        if !self.bossbars.contains(boss_id) {
            return false;
        }
        let packet = BossEventPacket::hide(boss_id);
        for viewer in &viewers {
            self.bossbar_queue(viewer, packet.clone());
        }
        true
    }

    /// `BossBar::showToAll()`.
    pub fn bossbar_show_all(&self, boss_id: i64) -> bool {
        if let Some(bar) = self.bossbars.get(boss_id) {
            let packet = bar.show_packet();
            for viewer in bar.viewers() {
                self.bossbar_queue(&viewer, packet.clone());
            }
            return true;
        }
        if let Some(bar) = self.bossbars.get_diverse(boss_id) {
            for viewer in bar.viewers() {
                self.bossbar_queue(&viewer, bar.show_packet_for(&viewer));
            }
            return true;
        }
        false
    }

    /// `BossBar::setTitle($title)` (shared default; sends the title
    /// event to every viewer).
    pub fn bossbar_set_title(&self, boss_id: i64, title: impl Into<String>) -> bool {
        if let Some(mut bar) = self.bossbars.get(boss_id) {
            bar.set_title(title);
            let viewers = bar.viewers();
            let packet = bar.title_packet();
            self.bossbars
                .with_bar(boss_id, |stored| *stored = bar.clone());
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        if let Some(mut bar) = self.bossbars.get_diverse(boss_id) {
            bar.set_title(title);
            let viewers = bar.viewers();
            let packets: Vec<(String, BossEventPacket)> = viewers
                .iter()
                .map(|viewer| (viewer.clone(), bar.title_packet_for(viewer)))
                .collect();
            self.bossbars
                .with_diverse(boss_id, |stored| *stored = bar.clone());
            for (viewer, packet) in packets {
                self.bossbar_queue(&viewer, packet);
            }
            return true;
        }
        false
    }

    /// `BossBar::setSubTitle($subTitle)`.
    pub fn bossbar_set_subtitle(&self, boss_id: i64, subtitle: impl Into<String>) -> bool {
        if let Some(mut bar) = self.bossbars.get(boss_id) {
            bar.set_subtitle(subtitle);
            let viewers = bar.viewers();
            let packet = bar.title_packet();
            self.bossbars
                .with_bar(boss_id, |stored| *stored = bar.clone());
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        if let Some(mut bar) = self.bossbars.get_diverse(boss_id) {
            bar.set_subtitle(subtitle);
            let viewers = bar.viewers();
            let packets: Vec<(String, BossEventPacket)> = viewers
                .iter()
                .map(|viewer| (viewer.clone(), bar.title_packet_for(viewer)))
                .collect();
            self.bossbars
                .with_diverse(boss_id, |stored| *stored = bar.clone());
            for (viewer, packet) in packets {
                self.bossbar_queue(&viewer, packet);
            }
            return true;
        }
        false
    }

    /// `BossBar::setPercentage($percentage)` (clamped 0..1).
    pub fn bossbar_set_percentage(&self, boss_id: i64, percentage: f32) -> bool {
        if let Some(mut bar) = self.bossbars.get(boss_id) {
            bar.set_percentage(percentage);
            let viewers = bar.viewers();
            let packet = bar.health_packet();
            self.bossbars
                .with_bar(boss_id, |stored| *stored = bar.clone());
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        if let Some(mut bar) = self.bossbars.get_diverse(boss_id) {
            bar.set_percentage(percentage);
            let viewers = bar.viewers();
            let packets: Vec<(String, BossEventPacket)> = viewers
                .iter()
                .map(|viewer| (viewer.clone(), bar.health_packet_for(viewer)))
                .collect();
            self.bossbars
                .with_diverse(boss_id, |stored| *stored = bar.clone());
            for (viewer, packet) in packets {
                self.bossbar_queue(&viewer, packet);
            }
            return true;
        }
        false
    }

    /// `BossBar::setColor($color)` (re-sends `show`, as upstream does).
    pub fn bossbar_set_color(&self, boss_id: i64, color: u8) -> bool {
        if let Some(mut bar) = self.bossbars.get(boss_id) {
            bar.set_color(color);
            let viewers = bar.viewers();
            let packet = bar.show_packet();
            self.bossbars
                .with_bar(boss_id, |stored| *stored = bar.clone());
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        if let Some(mut bar) = self.bossbars.get_diverse(boss_id) {
            bar.set_color(color);
            let viewers = bar.viewers();
            let packets: Vec<(String, BossEventPacket)> = viewers
                .iter()
                .map(|viewer| (viewer.clone(), bar.show_packet_for(viewer)))
                .collect();
            self.bossbars
                .with_diverse(boss_id, |stored| *stored = bar.clone());
            for (viewer, packet) in packets {
                self.bossbar_queue(&viewer, packet);
            }
            return true;
        }
        false
    }

    /// `setStyle(color, overlay)` (new in this port; sends `properties`).
    pub fn bossbar_set_style(&self, boss_id: i64, color: u8, overlay: u8) -> bool {
        if let Some(mut bar) = self.bossbars.get(boss_id) {
            bar.set_style(color, overlay);
            let viewers = bar.viewers();
            let packet = bar.properties_packet();
            self.bossbars
                .with_bar(boss_id, |stored| *stored = bar.clone());
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        if let Some(mut bar) = self.bossbars.get_diverse(boss_id) {
            bar.set_style(color, overlay);
            let viewers = bar.viewers();
            let packet = bar.bar.properties_packet();
            self.bossbars
                .with_diverse(boss_id, |stored| *stored = bar.clone());
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        false
    }

    /// Java-only flags (darken/music/fog); Bedrock ignores them.
    pub fn bossbar_set_flags(&self, boss_id: i64, flags: u8) -> bool {
        if let Some(mut bar) = self.bossbars.get(boss_id) {
            bar.set_flags(flags);
            self.bossbars
                .with_bar(boss_id, |stored| *stored = bar.clone());
            return true;
        }
        if let Some(mut bar) = self.bossbars.get_diverse(boss_id) {
            bar.set_flags(flags);
            self.bossbars
                .with_diverse(boss_id, |stored| *stored = bar.clone());
            return true;
        }
        false
    }

    /// `BossBar::setEntity($entity)` (re-shows to every viewer).
    pub fn bossbar_set_entity(&self, boss_id: i64, entity: Option<String>) -> bool {
        if let Some(mut bar) = self.bossbars.get(boss_id) {
            bar.set_entity(entity);
            let viewers = bar.viewers();
            let packet = bar.show_packet();
            self.bossbars
                .with_bar(boss_id, |stored| *stored = bar.clone());
            for viewer in &viewers {
                self.bossbar_queue(viewer, packet.clone());
            }
            return true;
        }
        if let Some(mut bar) = self.bossbars.get_diverse(boss_id) {
            bar.set_entity(entity);
            let viewers = bar.viewers();
            let packets: Vec<(String, BossEventPacket)> = viewers
                .iter()
                .map(|viewer| (viewer.clone(), bar.show_packet_for(viewer)))
                .collect();
            self.bossbars
                .with_diverse(boss_id, |stored| *stored = bar.clone());
            for (viewer, packet) in packets {
                self.bossbar_queue(&viewer, packet);
            }
            return true;
        }
        false
    }

    /// `BossBar::resetEntity($removeEntity = false)`: unbind and
    /// re-show. Upstream also closes the bound entity when
    /// `$removeEntity` is true; this core has no entity lifecycle,
    /// so the flag only documents intent (bound name is dropped).
    pub fn bossbar_reset_entity(&self, boss_id: i64, _remove_entity: bool) -> bool {
        self.bossbar_set_entity(boss_id, None)
    }

    /// Destroy a bar: hide from every viewer, then unregister.
    pub fn bossbar_destroy(&self, boss_id: i64) -> bool {
        if !self.bossbars.contains(boss_id) {
            return false;
        }
        self.bossbar_remove_all_players(boss_id);
        self.bossbars.remove(boss_id)
    }

    // -- Diverse per-player overrides --------------------------------

    /// `DiverseBossBar::setTitleFor($players, $title)`.
    pub fn bossbar_set_title_for(
        &self,
        boss_id: i64,
        names: &[String],
        title: impl Into<String>,
    ) -> bool {
        let title = title.into();
        let Some(mut bar) = self.bossbars.get_diverse(boss_id) else {
            return false;
        };
        bar.set_title_for(names.iter().cloned(), title);
        self.bossbars
            .with_diverse(boss_id, |stored| *stored = bar.clone());
        for name in names {
            self.bossbar_queue(name, bar.title_packet_for(name));
        }
        true
    }

    /// `DiverseBossBar::setSubTitleFor($players, $subTitle)`.
    pub fn bossbar_set_subtitle_for(
        &self,
        boss_id: i64,
        names: &[String],
        subtitle: impl Into<String>,
    ) -> bool {
        let subtitle = subtitle.into();
        let Some(mut bar) = self.bossbars.get_diverse(boss_id) else {
            return false;
        };
        bar.set_subtitle_for(names.iter().cloned(), subtitle);
        self.bossbars
            .with_diverse(boss_id, |stored| *stored = bar.clone());
        for name in names {
            self.bossbar_queue(name, bar.title_packet_for(name));
        }
        true
    }

    /// `DiverseBossBar::setPercentageFor($players, $percentage)`.
    pub fn bossbar_set_percentage_for(
        &self,
        boss_id: i64,
        names: &[String],
        percentage: f32,
    ) -> bool {
        let Some(mut bar) = self.bossbars.get_diverse(boss_id) else {
            return false;
        };
        bar.set_percentage_for(names.iter().cloned(), percentage);
        self.bossbars
            .with_diverse(boss_id, |stored| *stored = bar.clone());
        for name in names {
            self.bossbar_queue(name, bar.health_packet_for(name));
        }
        true
    }

    /// `DiverseBossBar::setColorFor($players, $color)`.
    pub fn bossbar_set_color_for(
        &self,
        boss_id: i64,
        names: &[String],
        color: u8,
    ) -> bool {
        let Some(mut bar) = self.bossbars.get_diverse(boss_id) else {
            return false;
        };
        bar.set_color_for(names.iter().cloned(), color);
        self.bossbars
            .with_diverse(boss_id, |stored| *stored = bar.clone());
        for name in names {
            self.bossbar_queue(name, bar.show_packet_for(name));
        }
        true
    }

    /// `DiverseBossBar::resetFor($player)` (re-shows with defaults).
    pub fn bossbar_reset_for(&self, boss_id: i64, name: &str) -> bool {
        let Some(mut bar) = self.bossbars.get_diverse(boss_id) else {
            return false;
        };
        bar.reset_for(name);
        self.bossbars
            .with_diverse(boss_id, |stored| *stored = bar.clone());
        self.bossbar_queue(name, bar.show_packet_for(name));
        true
    }

    /// `DiverseBossBar::resetForAll()`.
    pub fn bossbar_reset_for_all(&self, boss_id: i64) -> bool {
        let Some(mut bar) = self.bossbars.get_diverse(boss_id) else {
            return false;
        };
        bar.reset_for_all();
        let viewers = bar.viewers();
        self.bossbars
            .with_diverse(boss_id, |stored| *stored = bar.clone());
        for viewer in &viewers {
            self.bossbar_queue(viewer, bar.show_packet_for(viewer));
        }
        true
    }

    // -- wire -> state (PHP `set_bossbar` full-state pattern) -----------

    /// Applies a whole PHP `set_bossbar` payload: builds the bar from
    /// `data`, diffs it against the stored copy, and queues the
    /// minimal Bedrock/Java deltas exactly like `set_scoreboard`
    /// does for scoreboards. Unknown `boss_id` values create the bar.
    pub fn bossbar_apply_data(&self, data: &BossBarData) {
        let boss_id = data.boss_id;
        // Snapshot of the previous state (defaults when new).
        let previous_shared = self.bossbars.get(boss_id);
        let previous_diverse = self.bossbars.get_diverse(boss_id);

        // Build the new state.
        let mut shared = BossBar::new(boss_id);
        shared
            .set_title(data.title.clone())
            .set_subtitle(data.subtitle.clone())
            .set_percentage(data.percentage)
            .set_color(data.color)
            .set_overlay(data.overlay)
            .set_flags(data.flags)
            .set_entity(data.entity.clone());
        for player in &data.players {
            shared.add_player(player);
        }

        if data.diverse {
            let mut diverse = DiverseBossBar::new(boss_id);
            diverse.bar = shared.clone();
            for entry in &data.overrides {
                if !entry.player.is_empty() {
                    if let Some(title) = &entry.title {
                        diverse.set_title_for([entry.player.clone()], title.clone());
                    }
                    if let Some(subtitle) = &entry.subtitle {
                        diverse
                            .set_subtitle_for([entry.player.clone()], subtitle.clone());
                    }
                    if let Some(percentage) = entry.percentage {
                        diverse.set_percentage_for([entry.player.clone()], percentage);
                    }
                    if let Some(color) = entry.color {
                        diverse.set_color_for([entry.player.clone()], color);
                    }
                }
            }
            self.bossbars.diverse_insert(boss_id, diverse);
            self.bossbars.shared_remove_quiet(boss_id);
            self.bossbar_diff_diverse(
                boss_id,
                previous_diverse.as_ref(),
                data,
            );
        } else {
            self.bossbars.shared_insert(boss_id, shared);
            self.bossbars.diverse_remove_quiet(boss_id);
            self.bossbar_diff_shared(boss_id, previous_shared.as_ref(), data);
        }
    }

    fn bossbar_diff_shared(
        &self,
        boss_id: i64,
        previous: Option<&BossBar>,
        data: &BossBarData,
    ) {
        let Some(new) = self.bossbars.get(boss_id) else {
            return;
        };
        let hidden: std::collections::HashSet<String> =
            data.hidden.iter().map(|name| name.to_lowercase()).collect();
        let previous_viewers: std::collections::HashSet<String> = previous
            .map(|bar| bar.viewers().into_iter().collect())
            .unwrap_or_default();
        let new_viewers: std::collections::HashSet<String> =
            new.viewers().into_iter().collect();

        for viewer in new.viewers() {
            let is_new = !previous_viewers.contains(&viewer);
            let is_hidden = hidden.contains(&viewer);
            if is_new || !is_hidden {
                // New viewer (or un-hidden): full ADD/show.
                self.bossbar_queue(&viewer, new.show_packet());
            } else {
                // Stays hidden: nothing.
                continue;
            }
            // Field updates only apply to viewers that were already
            // showing the bar.
            if is_new {
                continue;
            }
            if previous.is_some_and(|old| old.full_title() != new.full_title()) {
                self.bossbar_queue(&viewer, new.title_packet());
            }
            if previous.is_some_and(|old| old.percentage() != new.percentage()) {
                self.bossbar_queue(&viewer, new.health_packet());
            }
            if previous.is_some_and(|old| old.color() != new.color() || old.overlay() != new.overlay())
            {
                self.bossbar_queue(&viewer, new.properties_packet());
            }
        }
        for viewer in previous_viewers {
            if !new_viewers.contains(&viewer) || hidden.contains(&viewer) {
                self.bossbar_queue(&viewer, BossEventPacket::hide(boss_id));
            }
        }
        // Brand-new bar with no field changes: viewers were handled
        // above as ADD. A bar whose `boss_id` never existed has
        // `previous == None`, so every viewer already got `show`.
    }

    fn bossbar_diff_diverse(
        &self,
        boss_id: i64,
        previous: Option<&DiverseBossBar>,
        data: &BossBarData,
    ) {
        let Some(new) = self.bossbars.get_diverse(boss_id) else {
            return;
        };
        let hidden: std::collections::HashSet<String> =
            data.hidden.iter().map(|name| name.to_lowercase()).collect();
        let previous_viewers: std::collections::HashSet<String> = previous
            .map(|bar| bar.viewers().into_iter().collect())
            .unwrap_or_default();

        for viewer in new.viewers() {
            if hidden.contains(&viewer) {
                continue;
            }
            let is_new = !previous_viewers.contains(&viewer);
            if is_new {
                self.bossbar_queue(&viewer, new.show_packet_for(&viewer));
                continue;
            }
            let Some(old) = previous else { continue };
            if old.full_title_for(&viewer) != new.full_title_for(&viewer) {
                self.bossbar_queue(&viewer, new.title_packet_for(&viewer));
            }
            if old.percentage_for(&viewer) != new.percentage_for(&viewer) {
                self.bossbar_queue(&viewer, new.health_packet_for(&viewer));
            }
            if old.color_for(&viewer) != new.color_for(&viewer) {
                self.bossbar_queue(&viewer, new.show_packet_for(&viewer));
            }
        }
        for viewer in previous_viewers {
            if !new.is_viewer(&viewer) || hidden.contains(&viewer) {
                self.bossbar_queue(&viewer, BossEventPacket::hide(boss_id));
            }
        }
    }

    /// Java frame callback for `java-bridge`: drains the ADD /
    /// UPDATE_* / REMOVE deltas for `name` on `protocol`, diffing the
    /// current bar state against the last-sent snapshot
    /// (`BossBarManager::java_sent_*`). Bedrock sessions get
    /// `BossEventPacket` via `pending_outgoing` instead (same
    /// session-or-virtual split as `queue_packet`/`take_plugin_messages`).
    pub fn take_bossbar_java_frames(
        &self,
        name: &str,
        protocol: i32,
    ) -> Vec<java_bridge::BossBarFrame> {
        if self.session_id_for(name).is_some() {
            return Vec::new();
        }
        use crate::bossbar::JavaSentState;
        let uuid = |boss_id: i64| java_bridge::bossbar::bossbar_uuid(boss_id);
        let bossbar = java_bridge::bossbar::boss_bar_packet_id(protocol);
        let mut frames = Vec::new();

        for boss_id in self.bossbars.all_actor_ids() {
            // Effective per-player view for this bar.
            let (title, percentage, color, overlay, flags, watching) =
                if let Some(bar) = self.bossbars.get(boss_id) {
                    (
                        bar.full_title(),
                        bar.percentage(),
                        bar.color(),
                        bar.overlay(),
                        bar.flags(),
                        bar.is_viewer(name),
                    )
                } else if let Some(bar) = self.bossbars.get_diverse(boss_id) {
                    (
                        bar.full_title_for(name),
                        bar.percentage_for(name),
                        bar.color_for(name),
                        bar.bar.overlay(),
                        bar.bar.flags(),
                        bar.is_viewer(name),
                    )
                } else {
                    continue;
                };
            let sent = self.bossbars.java_sent_get(name, boss_id);
            match (watching, sent) {
                (false, Some(_)) => {
                    if let (Some(id), Some(frame)) = (
                        bossbar,
                        java_bridge::bossbar::remove_frame(&uuid(boss_id), protocol),
                    ) {
                        let _ = id;
                        frames.push(crate::bossbar::java_frame(frame));
                    }
                    self.bossbars.java_sent_remove(name, boss_id);
                }
                (true, None) => {
                    if let Some(frame) = java_bridge::bossbar::add_frame(
                        &uuid(boss_id),
                        protocol,
                        &title,
                        percentage,
                        java_bridge::bossbar::bedrock_color_to_java(color),
                        overlay as i32,
                        flags,
                    ) {
                        frames.push(crate::bossbar::java_frame(frame));
                    }
                    self.bossbars.java_sent_set(
                        name,
                        boss_id,
                        JavaSentState {
                            title,
                            percentage,
                            color,
                            overlay,
                            flags,
                        },
                    );
                }
                (true, Some(previous)) => {
                    let Some(id) = bossbar else { continue };
                    if previous.title != title {
                        frames.push(crate::bossbar::java_frame(
                            java_bridge::wire::frame(
                                id,
                                &java_bridge::bossbar::update_title_payload(
                                    &uuid(boss_id),
                                    protocol,
                                    &title,
                                ),
                            ),
                        ));
                    }
                    if previous.percentage != percentage {
                        frames.push(crate::bossbar::java_frame(
                            java_bridge::wire::frame(
                                id,
                                &java_bridge::bossbar::update_health_payload(
                                    &uuid(boss_id),
                                    percentage,
                                ),
                            ),
                        ));
                    }
                    if previous.color != color || previous.overlay != overlay {
                        frames.push(crate::bossbar::java_frame(
                            java_bridge::wire::frame(
                                id,
                                &java_bridge::bossbar::update_style_payload(
                                    &uuid(boss_id),
                                    java_bridge::bossbar::bedrock_color_to_java(color),
                                    overlay as i32,
                                ),
                            ),
                        ));
                    }
                    if previous.flags != flags {
                        frames.push(crate::bossbar::java_frame(
                            java_bridge::wire::frame(
                                id,
                                &java_bridge::bossbar::update_flags_payload(
                                    &uuid(boss_id),
                                    flags,
                                ),
                            ),
                        ));
                    }
                    self.bossbars.java_sent_set(
                        name,
                        boss_id,
                        JavaSentState {
                            title,
                            percentage,
                            color,
                            overlay,
                            flags,
                        },
                    );
                }
                (false, None) => {}
            }
        }
        // Bars deleted since the last drain get a REMOVE too.
        for boss_id in self.bossbars.java_sent_ids(name) {
            if self.bossbars.contains(boss_id) {
                continue;
            }
            if let Some(frame) =
                java_bridge::bossbar::remove_frame(&uuid(boss_id), protocol)
            {
                frames.push(crate::bossbar::java_frame(frame));
                self.bossbars.java_sent_remove(name, boss_id);
            }
        }
        frames
    }

    /// Hides every bar from a leaving player (`PlayerQuitEvent` ->
    /// `removePlayer` on all bars that player watched).
    pub fn bossbar_remove_viewer(&self, name: &str) {
        let key = name.to_lowercase();
        for boss_id in self.bossbars.all_actor_ids() {
            let watched = self
                .bossbars
                .get(boss_id)
                .map(|bar| bar.is_viewer(name))
                .unwrap_or_else(|| {
                    self.bossbars
                        .get_diverse(boss_id)
                        .map(|bar| bar.is_viewer(name))
                        .unwrap_or(false)
                });
            if !watched {
                continue;
            }
            if self.bossbars.with_bar(boss_id, |bar| { bar.remove_player(name); }).is_some() {
                self.bossbar_queue(name, BossEventPacket::hide(boss_id));
            } else if self
                .bossbars
                .with_diverse(boss_id, |bar| { bar.remove_player(name); })
                .is_some()
            {
                self.bossbar_queue(name, BossEventPacket::hide(boss_id));
            }
        }
        self.bossbars.java_sent_clear(&key);
    }

    /// Incoming `BossEventPacket` (0x4A) from a Bedrock client, the
    /// `PacketListener` port: register/unregister from the client
    /// are acknowledged in debug logs, `TYPE_QUERY` resends the
    /// whole bar, and any other (server-only) event type is logged.
    /// Upstream kicks on unexpected types; this core logs instead so a
    /// vanilla client quirk never drops a player.
    pub fn handle_boss_event(
        &self,
        session_id: u64,
        packet: BossEventPacket,
    ) -> Vec<OutgoingPacket> {
        use bedrock_protocol::BossEventPacket as Packet;
        match packet.event_type {
            Packet::TYPE_REGISTER_PLAYER => {
                debug!(
                    "BossEventPacket register by client for boss {} player {} (session {})",
                    packet.boss_actor_unique_id, packet.player_actor_unique_id, session_id
                );
                Vec::new()
            }
            Packet::TYPE_UNREGISTER_PLAYER => {
                debug!(
                    "BossEventPacket unregister by client for boss {} player {} (session {})",
                    packet.boss_actor_unique_id, packet.player_actor_unique_id, session_id
                );
                Vec::new()
            }
            Packet::TYPE_QUERY => {
                if let Some(bar) = self.bossbars.get(packet.boss_actor_unique_id) {
                    vec![OutgoingPacket::BossEvent(bar.show_packet())]
                } else if let Some(bar) = self.bossbars.get_diverse(packet.boss_actor_unique_id) {
                    let name = self
                        .sessions
                        .read()
                        .get(&session_id)
                        .map(|session| session.username.clone())
                        .unwrap_or_default();
                    vec![OutgoingPacket::BossEvent(bar.show_packet_for(&name))]
                } else {
                    Vec::new()
                }
            }
            other => {
                debug!(
                    "BossEventPacket unknown event type {} from session {} (boss {})",
                    other, session_id, packet.boss_actor_unique_id
                );
                Vec::new()
            }
        }
    }

    /// Sets (or clears, with `None`) the global/default scoreboard.
    /// Live sessions without a personal copy are re-sent the new one.
    pub fn set_global_scoreboard(&self, scoreboard: Option<Scoreboard>) {
        *self.global_scoreboard.write() = scoreboard;
        let personal: HashSet<String> = self.scoreboards.read().keys().cloned().collect();
        let names: Vec<String> = {
            let map = self.sessions.read();
            map.values()
                .filter(|session| session.joined)
                .map(|session| session.username.clone())
                .collect()
        };
        for name in names {
            if !personal.contains(&name.to_lowercase()) {
                let board = self.global_scoreboard.read().clone();
                self.set_scoreboard(&name, board);
            }
        }
    }

    /// `scoreboard.json`: global scoreboard + per-player copies.
    pub fn save_scoreboards(&self) -> std::io::Result<()> {
        let Some(dir) = self.data_dir.read().clone() else {
            return Ok(());
        };
        let persisted_names = self.persisted_players.read();
        let all_scoreboards = self.scoreboards.read();
        let persisted_players: HashMap<String, Scoreboard> = all_scoreboards
            .iter()
            .filter(|(name, board)| persisted_names.contains(*name) && !board.is_empty())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let file = crate::scoreboard::ScoreboardFile::new(
            self.global_scoreboard.read().clone(),
            persisted_players,
        );
        let bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))?;
        std::fs::write(dir.join("scoreboard.json"), bytes)
    }

    /// Loads `scoreboard.json` (missing file = empty, like `world.json`).
    /// Returns how many player scoreboards were restored.
    pub fn load_scoreboards(&self) -> usize {
        let dir = self
            .data_dir
            .read()
            .clone()
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let Ok(bytes) = std::fs::read(dir.join("scoreboard.json")) else {
            return 0;
        };
        let Ok(file) = serde_json::from_slice::<crate::scoreboard::ScoreboardFile>(&bytes)
        else {
            warn!("scoreboard.json is unreadable; starting without persisted objectives");
            return 0;
        };
        let count = file.players.len();
        let mut persisted = self.persisted_players.write();
        persisted.clear();
        for key in file.players.keys() {
            persisted.insert(key.clone());
        }
        *self.global_scoreboard.write() = file.global;
        *self.scoreboards.write() = file.players;
        count
    }

    pub fn world(&self) -> &Arc<WorldState> {
        &self.world
    }

    pub fn registry(&self) -> &Arc<PlayerRegistry> {
        &self.registry
    }

    pub fn ops(&self) -> &Arc<RwLock<HashSet<String>>> {
        &self.ops
    }

    pub fn set_ops(&self, ops: HashSet<String>) {
        *self.ops.write() = ops;
    }

    fn new_session(&self, id: u64, addr: SocketAddr) -> PlayerSession {
        // `NetworkSession::onSessionStart`: "Session opened".
        info!(
            "{}",
            crate::translations::Translator::english()
                .translate("pocketmine.network.session.open", &[])
        );
        let mut session = PlayerSession::with_generator_and_gamemode(
            id,
            addr,
            Arc::clone(&self.generator),
            self.default_gamemode
                .load(std::sync::atomic::Ordering::Relaxed),
        );
        session.max_view_distance = self.default_view_distance;
        session.allow_cheats = *self.allow_cheats.read();
        session.max_players = self.max_players.load(std::sync::atomic::Ordering::Relaxed);
        session.attach_access(Arc::clone(&self.access));
        session.attach_metrics(Arc::clone(&self.metrics));
        session.attach_permissions(Arc::clone(&self.permissions));
        session.data_dir = self.data_dir.read().clone();
        session.attach_runtime(
            Arc::clone(&self.world),
            self.plugin_manager(),
            Arc::clone(&self.registry),
            Arc::clone(&self.ops),
        );
        // Persisted/default objectives: personal copy first, then the
        // global scoreboard (`scoreboard.json`). The username is not
        // known yet (login assigns it), so resolution happens again in
        // `handle_set_local_player_as_initialized` where the identity
        // is final; this only seeds the global default.
        session.scoreboard = self.global_scoreboard.read().clone();
        session
    }

    /// Registers a new session and returns its id.
    ///
    /// The manager owns the only copy: transports address the session through
    /// [`Self::handle_session_packet`] with the returned id, so there is no
    /// detached handle whose queued packets could be lost.
    pub fn create_session(&self, addr: SocketAddr) -> u64 {
        let id = self.next_session_id.fetch_add(1, Ordering::SeqCst);
        let session = self.new_session(id, addr);
        self.sessions.write().insert(id, session);
        id
    }

    pub fn add_session(&self, session: PlayerSession) {
        let mut map = self.sessions.write();
        map.insert(session.session_id, session);
    }

    /// Removes a session and fires `PlayerQuitEvent`, broadcasting its message.
    pub fn remove_session(&self, session_id: u64) -> Option<PlayerSession> {
        let mut session = self.sessions.write().remove(&session_id)?;
        self.finalize_session(&mut session, "Disconnected");
        Some(session)
    }

    /// Handles a WebRTC peer disconnect (data channel closed).
    pub fn handle_peer_disconnect(&self, peer: SocketAddr) -> Vec<PluginAction> {
        let session_id = {
            let map = self.sessions.read();
            map.values()
                .find(|session| session.client_addr == peer)
                .map(|session| session.session_id)
        };

        let Some(session_id) = session_id else {
            return Vec::new();
        };

        let Some(mut session) = self.sessions.write().remove(&session_id) else {
            return Vec::new();
        };

        let actions = self.finalize_session(&mut session, "Disconnected");
        self.apply_actions(&actions, 0);
        actions
    }

    fn finalize_session(&self, session: &mut PlayerSession, reason: &str) -> Vec<PluginAction> {
        let _ = session.save_player_data();
        if let Some(registry) = &session.registry {
            // Only drop the entry we own; a virtual player with the same
            // name must survive a Bedrock disconnect.
            registry.remove_if_bedrock(&session.username);
        }
        // Purpur persists the toggle in player data; this port keeps it for
        // the session only, so the bar goes away with the player.
        if let Some(boss_id) = self
            .tps_bars
            .write()
            .remove(&crate::bossbar::viewer_key(&session.username))
        {
            self.bossbars.remove(boss_id);
        }

        if !session.joined && !session.spawned {
            session.joined = false;
            session.spawned = false;
            self.forget_viewer(session.session_id);
            // `NetworkSession::close`: "Session closed: {%reason}".
            info!(
                "{}",
                crate::translations::Translator::english()
                    .fill_named("pocketmine.network.session.close", &[("reason", reason)])
                    .unwrap_or_else(|| format!("Session closed: {reason}"))
            );
            return Vec::new();
        }
        session.joined = false;
        session.spawned = false;

        // Despawn the entity + player-list removal for every viewer
        // (despawnFromAll + onPlayerRemoved).
        let (uuid, unique_id, quitter_id, viewers) = (
            session.uuid,
            session.entity_unique_id,
            session.session_id,
            session.viewers.clone(),
        );
        session.viewers.clear();
        self.broadcast_remove_actor_snapshot(uuid, unique_id, quitter_id, &viewers);
        // The quitter no longer views virtual (Java) entities either.
        self.forget_viewer(quitter_id);
        // apiBossBar: the quitter unsubscribes from every bar it
        // watched so stale bars never linger on rejoin.
        self.bossbar_remove_viewer(&session.username);
        self.cleanup_transient_scoreboard(&session.username);

        let mut event = PlayerQuitEvent::new(
            session.player_context(),
            format!("{} left the game", session.username),
            reason,
        );
        // `NetworkSession::close`: "Session closed: {%reason}".
        info!(
            "{}",
            crate::translations::Translator::english()
                .fill_named("pocketmine.network.session.close", &[("reason", reason)])
                .unwrap_or_else(|| format!("Session closed: {reason}"))
        );
        let actions = session.fire_event(&mut event);
        if !event.quit_message.is_empty() {
            self.broadcast_text(&event.quit_message);
        }
        actions
    }

    pub fn session_id_for(&self, name: &str) -> Option<u64> {
        let name = name.to_lowercase();
        self.sessions
            .read()
            .values()
            .find(|session| session.username.to_lowercase() == name)
            .map(|session| session.session_id)
    }

    /// Mirrors `ConfigGroup::setConfigBool()` + `save()` for `server.properties`.
    fn persist_server_property(&self, key: &str, value: &str) {
        let Some(dir) = self.data_dir.read().clone() else {
            return;
        };
        crate::config::set_server_property(&dir, key, value);
    }

    fn queue_packet(&self, name: &str, packet: OutgoingPacket) {
        let Some(id) = self.session_id_for(name) else {
            // Virtual players (Java bridge) have no Bedrock session: route text
            // lines to the registry inbox and titles/actionbars to VirtualPlayerState.
            match &packet {
                OutgoingPacket::Text(text) => {
                    let chat_like = matches!(
                        text.text_type,
                        TextPacket::TYPE_RAW
                            | TextPacket::TYPE_CHAT
                            | TextPacket::TYPE_SYSTEM
                            | TextPacket::TYPE_WHISPER
                    );
                    if chat_like && self.registry.get(name).is_some() {
                        self.registry.push_message(name, text.message.clone());
                    }
                }
                OutgoingPacket::SetTitle(title) => {
                    use bedrock_protocol::packets::set_title::SetTitlePacket;
                    use java_bridge::{VirtualTitle, VirtualTitleKind};
                    let kind = match title.title_type {
                        SetTitlePacket::TYPE_SET_TITLE => Some(VirtualTitleKind::Title),
                        SetTitlePacket::TYPE_SET_SUBTITLE => Some(VirtualTitleKind::Subtitle),
                        SetTitlePacket::TYPE_SET_ACTIONBAR_MESSAGE => {
                            Some(VirtualTitleKind::ActionBar)
                        }
                        _ => None,
                    };
                    if let Some(kind) = kind {
                        let lower = name.to_lowercase();
                        if let Some(vp) = self.virtual_states.write().get_mut(&lower) {
                            vp.pending_titles.push(VirtualTitle {
                                kind,
                                text: title.text.clone(),
                            });
                        }
                    }
                }
                _ => {}
            }
            return;
        };
        if let Some(session) = self.sessions.write().get_mut(&id) {
            session.pending_outgoing.push(packet);
        }
    }

    /// Broadcasts one text line to every player.
    ///
    /// Per-viewer display names (Geyser/Floodgate-style, `java_bridge::display`):
    /// Bedrock sessions receive `message` verbatim, Java inboxes receive a
    /// variant where whole-word occurrences of live Bedrock raw names are
    /// prefixed with `.` (Floodgate `BedrockPrefix`). Thus a Bedrock sender's
    /// `"<Steve> hola"` / `"Steve joined the game"` / `"Nombre: Steve"`
    /// appears to Java as `"<.Steve> hola"` etc., while a Java sender's line
    /// (no Bedrock name inside) is identical for both audiences. The stored
    /// board/line is never mutated; only the delivered Java copy differs.
    pub fn broadcast_text(&self, message: &str) {
        let packet = OutgoingPacket::Text(TextPacket::raw(message));
        let live: HashSet<String> = {
            let mut map = self.sessions.write();
            let live = map
                .values()
                .map(|session| session.username.to_lowercase())
                .collect();
            for session in map.values_mut() {
                if session.joined {
                    session.pending_outgoing.push(packet.clone());
                }
            }
            live
        };
        // Virtual players (Java bridge) have no session for the packet; their
        // copy waits in the registry inbox instead.
        for name in self.registry.names() {
            if !live.contains(&name) {
                self.registry.push_message(&name, message);
            }
        }
    }

    fn queue_all(&self, packet: OutgoingPacket) {
        let mut map = self.sessions.write();
        for session in map.values_mut() {
            if session.joined {
                session.pending_outgoing.push(packet.clone());
            }
        }
    }

    fn queue_targeted(&self, target: &str, packet: OutgoingPacket) {
        if target.eq_ignore_ascii_case("@all") || target.eq_ignore_ascii_case("@a") {
            self.queue_all(packet);
            return;
        }
        self.queue_packet(target, packet);
    }

    /// Entity::spawnTo: spawns target_id for viewer_id (idempotent).
    fn spawn_to_locked(map: &mut HashMap<u64, PlayerSession>, viewer_id: u64, target_id: u64) -> bool {
        if viewer_id == target_id {
            return false;
        }
        let (viewer_spawned, target_spawned, viewer_dead, target_dead, can_see, already) = {
            let Some(viewer) = map.get(&viewer_id) else {
                return false;
            };
            let Some(target) = map.get(&target_id) else {
                return false;
            };
            (
                viewer.spawned && viewer.joined,
                target.spawned && target.joined,
                viewer.is_dead,
                target.is_dead,
                viewer.can_see(target_id),
                target.viewers.contains(&viewer_id),
            )
        };
        if !viewer_spawned || !target_spawned || viewer_dead || target_dead || !can_see || already {
            return false;
        }
        let add_packet = {
            let target = map.get(&target_id).expect("checked above");
            target.add_player_packet()
        };
        if let Some(target) = map.get_mut(&target_id) {
            target.viewers.insert(viewer_id);
        }
        if let Some(viewer) = map.get_mut(&viewer_id) {
            viewer
                .pending_outgoing
                .push(OutgoingPacket::AddPlayer(add_packet));
        }
        true
    }

    /// Entity::despawnFrom: despawns target_id for viewer_id (idempotent).
    fn despawn_from_locked(
        map: &mut HashMap<u64, PlayerSession>,
        viewer_id: u64,
        target_id: u64,
    ) -> bool {
        if viewer_id == target_id {
            return false;
        }
        let unique_id = {
            let Some(target) = map.get(&target_id) else {
                return false;
            };
            if !target.viewers.contains(&viewer_id) {
                return false;
            }
            target.entity_unique_id
        };
        if let Some(target) = map.get_mut(&target_id) {
            target.viewers.remove(&viewer_id);
        }
        if let Some(viewer) = map.get_mut(&viewer_id) {
            viewer
                .pending_outgoing
                .push(OutgoingPacket::RemoveActor(RemoveActorPacket::new(unique_id)));
        }
        true
    }

    fn broadcast_add_player_locked(&self, map: &mut HashMap<u64, PlayerSession>, player_id: u64) {
        let others: Vec<u64> = map
            .values()
            .filter(|s| s.session_id != player_id && s.joined && s.spawned)
            .map(|s| s.session_id)
            .collect();
        let addition = {
            let Some(target) = map.get(&player_id) else {
                return;
            };
            target.player_list_addition()
        };
        let other_entries: Vec<PlayerListEntry> = others
            .iter()
            .filter_map(|id| map.get(id).map(|s| s.player_list_addition()))
            .collect();
        if let Some(newbie) = map.get_mut(&player_id) {
            if !other_entries.is_empty() {
                let packet = PlayerListPacket::with_additions(other_entries);
                newbie.pending_outgoing.push(OutgoingPacket::PlayerList(packet));
            }
        }
        for other_id in &others {
            if let Some(viewer) = map.get_mut(other_id) {
                let packet = PlayerListPacket::addition(addition.clone());
                viewer.pending_outgoing.push(OutgoingPacket::PlayerList(packet));
            }
        }
        for other_id in others {
            Self::spawn_to_locked(map, other_id, player_id);
            Self::spawn_to_locked(map, player_id, other_id);
        }
        // Virtual (Java bridge) players have no session, so the loop above
        // never spots them: sync them here so a Bedrock newbie immediately
        // sees every Java body (spawn + player-list) and the other Bedrock
        // viewers learn about any Java player that registered earlier.
        self.sync_virtuals_locked(map);
    }

    /// Reconciles Bedrock visibility of virtual (Java bridge) players.
    ///
    /// The shared registry is the source of truth: every virtual snapshot
    /// (`is_virtual`) becomes a Bedrock entity for every live Bedrock viewer
    /// (spawned + joined + not dead, same gate as [`Self::spawn_to_locked`]).
    /// New snapshots emit `PlayerListPacket` addition + `AddPlayerPacket`
    /// (feet position, like `PlayerSession::add_player_packet`), position
    /// changes emit `MoveActorAbsolutePacket` (eye position), and vanished
    /// snapshots emit `RemoveActorPacket` + `PlayerListPacket` removal
    /// (`player.unregister`).
    ///
    /// Snapshots whose name is owned by a live Bedrock session are skipped
    /// so one name never renders twice. Returns how many packets were
    /// queued. Caller must hold the sessions write lock.
    fn sync_virtuals_locked(&self, map: &mut HashMap<u64, PlayerSession>) -> usize {
        let snapshots = self.registry.all();
        let bedrock_names: HashSet<String> = map
            .values()
            .map(|s| s.username.to_lowercase())
            .collect();
        let mut current: HashMap<String, PlayerContext> = HashMap::new();
        for snapshot in snapshots {
            if !snapshot.is_virtual || snapshot.name.is_empty() {
                continue;
            }
            let lower = snapshot.name.to_lowercase();
            if bedrock_names.contains(&lower) {
                continue;
            }
            current.insert(lower, snapshot);
        }

        let mut queued = 0usize;
        let mut virtuals = self.virtuals.write();

        // Despawn: virtuals that left the registry (`player.unregister`).
        let removed: Vec<String> = virtuals
            .keys()
            .filter(|key| !current.contains_key(*key))
            .cloned()
            .collect();
        for key in removed {
            if let Some(entity) = virtuals.remove(&key) {
                let recipients: HashSet<u64> = entity
                    .listed_to
                    .union(&entity.viewers)
                    .copied()
                    .collect();
                for viewer_id in recipients {
                    if let Some(viewer) = map.get_mut(&viewer_id) {
                        viewer.pending_outgoing.push(OutgoingPacket::RemoveActor(
                            RemoveActorPacket::new(entity.unique_id),
                        ));
                        viewer.pending_outgoing.push(OutgoingPacket::PlayerList(
                            PlayerListPacket::removal(entity.uuid),
                        ));
                        queued += 2;
                    }
                }
            }
        }

        // Spawn / move: every current virtual for every eligible viewer.
        for (lower, snapshot) in &current {
            let runtime_id = match virtuals.get(lower) {
                Some(existing) => existing.runtime_id,
                None => self
                    .virtual_states
                    .read()
                    .get(lower)
                    .map(|s| s.runtime_id)
                    .unwrap_or_else(|| self.next_virtual_runtime.fetch_add(1, Ordering::SeqCst)),
            };
            let entity = virtuals
                .entry(lower.clone())
                .or_insert_with(|| VirtualEntity::new(snapshot.name.clone(), runtime_id, snapshot));
            entity.name = snapshot.name.clone();
            entity.x = snapshot.x;
            entity.y = snapshot.y;
            entity.z = snapshot.z;
            entity.yaw = snapshot.yaw;
            entity.pitch = snapshot.pitch;
            entity.gamemode = snapshot.gamemode as i32;
            entity.is_sneaking = snapshot.is_sneaking;

            let viewers: Vec<u64> = map
                .values()
                .filter(|s| {
                    s.spawned && s.joined && !s.is_dead && s.username.to_lowercase() != *lower
                })
                .map(|s| s.session_id)
                .collect();

            // `moved` is decided once for the whole entity, before the
            // viewer loop: `mark_sent` must not run per-viewer, or only
            // the first Bedrock viewer would ever receive the move and
            // every later viewer would keep seeing a frozen body.
            let moved = entity.moved_since_sent();
            let sneak_changed = entity.is_sneaking != entity.sent_sneaking;
            // Large jumps stay on the absolute channel (teleport);
            // continuous small movement goes on the interpolated delta
            // channel (`MoveActorDeltaPacket`, `ticks = 1`) so Bedrock
            // viewers slide instead of stepping/teleporting every tick.
            // Bedrock -> Bedrock keeps `MoveActorAbsolutePacket` (same as
            // PM `Entity::broadcastMovement`) — only Java virtuals use
            // the delta channel.
            let dist_from_sent = ((entity.x - entity.sent_x).abs()
                + (entity.y - entity.sent_y).abs()
                + (entity.z - entity.sent_z).abs())
                > 8.0;
            let mut moved_packets = 0;
            let mut sneak_packets = 0;

            for viewer_id in viewers {
                if !entity.viewers.contains(&viewer_id) {
                    if !entity.listed_to.contains(&viewer_id) {
                        if let Some(viewer) = map.get_mut(&viewer_id) {
                            viewer.pending_outgoing.push(OutgoingPacket::PlayerList(
                                PlayerListPacket::addition(entity.player_list_addition()),
                            ));
                            queued += 1;
                        }
                        entity.listed_to.insert(viewer_id);
                    }
                    if let Some(viewer) = map.get_mut(&viewer_id) {
                        viewer
                            .pending_outgoing
                            .push(OutgoingPacket::AddPlayer(entity.add_player_packet()));
                        queued += 1;
                    }
                    entity.viewers.insert(viewer_id);
                } else if moved {
                    // Java `player.update_position` publishes x/y/z/yaw/pitch;
                    // Bedrock viewers see small moves as interpolated
                    // `MoveActorDeltaPacket`s (eye position, head yaw =
                    // body yaw like PM `broadcastMovement`) and long jumps
                    // as `MoveActorAbsolutePacket` teleports.
                    if dist_from_sent {
                        let packet = MoveActorAbsolutePacket::new(
                            entity.runtime_id as i64,
                            entity.eye_position(),
                            entity.pitch as f32,
                            entity.yaw as f32,
                            entity.yaw as f32,
                            0,
                        );
                        if let Some(viewer) = map.get_mut(&viewer_id) {
                            viewer
                                .pending_outgoing
                                .push(OutgoingPacket::MoveActorAbsolute(packet));
                            queued += 1;
                            moved_packets += 1;
                        }
                    } else {
                        let packet = MoveActorDeltaPacket::full_move(
                            entity.runtime_id,
                            entity.eye_position(),
                            entity.pitch as f32,
                            entity.yaw as f32,
                            entity.yaw as f32,
                        );
                        if let Some(viewer) = map.get_mut(&viewer_id) {
                            viewer
                                .pending_outgoing
                                .push(OutgoingPacket::MoveActorDelta(packet));
                            queued += 1;
                            moved_packets += 1;
                        }
                    }
                }
                if sneak_changed && entity.viewers.contains(&viewer_id) {
                    if let Some(viewer) = map.get_mut(&viewer_id) {
                        viewer
                            .pending_outgoing
                            .push(OutgoingPacket::SetActorData(entity.set_actor_data_packet()));
                        queued += 1;
                        sneak_packets += 1;
                    }
                }
            }

            if moved {
                if moved_packets > 0 {
                    debug!(
                        "Virtual player {} moved to ({:.2}, {:.2}, {:.2}); queued {} movement packet(s) for {} Bedrock viewer(s)",
                        entity.name,
                        entity.x,
                        entity.y,
                        entity.z,
                        moved_packets,
                        entity.viewers.len(),
                    );
                }
                entity.mark_sent();
            }
            if sneak_changed && sneak_packets > 0 {
                debug!(
                    "Virtual player {} sneak -> {}; queued SetActorData for {} Bedrock viewer(s)",
                    entity.name,
                    entity.is_sneaking,
                    sneak_packets,
                );
            }
            entity.sent_sneaking = entity.is_sneaking;

            // Drop viewers that disconnected while this entity was visible.
            entity.viewers.retain(|id| map.contains_key(id));
            entity.listed_to.retain(|id| map.contains_key(id));
        }

        queued
    }

    /// Public entry for virtual sync, usable from the tick loop and from the
    /// `ServerPluginHost` virtual notify callback (which runs on the PHP
    /// worker thread). Uses a bounded-retry non-blocking lock so a host
    /// call running inside a session dispatch can never deadlock on the
    /// sessions lock, while still riding out the brief write-lock bursts
    /// of a concurrent Bedrock dispatch instead of dropping the whole
    /// sync cycle: a single `try_write` that loses the race used to delay
    /// a Java move to Bedrock viewers by a full extra poll cycle (up to
    /// 50 ms of jitter at 20 Hz, visible as stepping). A cycle truly
    /// missed here is retried by the next central tick
    /// (`SessionManager::tick` polls every 50 ms).
    pub fn poll_virtual_players(&self) -> usize {
        for _ in 0..32 {
            if let Some(mut map) = self.sessions.try_write() {
                return self.sync_virtuals_locked(&mut map);
            }
            std::hint::spin_loop();
        }
        0
    }

    /// Forgets a disconnected Bedrock session as a virtual viewer.
    fn forget_viewer(&self, viewer_id: u64) {
        let mut virtuals = self.virtuals.write();
        for entity in virtuals.values_mut() {
            entity.viewers.remove(&viewer_id);
            entity.listed_to.remove(&viewer_id);
        }
    }

    pub fn join_virtual_player(
        &self,
        name: &str,
        x: f64,
        y: f64,
        z: f64,
        gamemode: i32,
        health: f32,
    ) -> u64 {
        let lower = name.to_lowercase();
        let runtime_id = self
            .virtuals
            .read()
            .get(&lower)
            .map(|e| e.runtime_id)
            .unwrap_or_else(|| self.next_virtual_runtime.fetch_add(1, Ordering::SeqCst));
        let state = crate::virtual_player::VirtualPlayerState::new(
            name.to_string(),
            runtime_id,
            self.world.name.clone(),
            x,
            y,
            z,
            gamemode,
            health,
        );
        let inv_snap = Self::inventory_snapshot(&state.inventory);
        self.virtual_states.write().insert(lower, state);
        self.registry.publish_inventory(name, inv_snap);
        runtime_id
    }

    pub fn leave_virtual_player(&self, name: &str) {
        let lower = name.to_lowercase();
        if let Some(mut vp) = self.virtual_states.write().remove(&lower) {
            vp.close_open_container(&self.world);
        }
    }

    pub fn update_virtual_position(
        &self,
        name: &str,
        x: f64,
        y: f64,
        z: f64,
        yaw: f64,
        pitch: f64,
    ) {
        let lower = name.to_lowercase();
        if let Some(vp) = self.virtual_states.write().get_mut(&lower) {
            vp.x = x;
            vp.y = y;
            vp.z = z;
            vp.yaw = yaw;
            vp.pitch = pitch;
        }
    }

    pub fn virtual_player_vitals(&self, name: &str) -> Option<java_bridge::VirtualVitals> {
        self.virtual_states
            .read()
            .get(&name.to_lowercase())
            .map(crate::virtual_player::VirtualPlayerState::vitals)
    }

    pub fn take_virtual_inventory_sync(&self, name: &str) -> Option<java_bridge::VirtualWindowSync> {
        let lower = name.to_lowercase();
        self.virtual_states
            .write()
            .get_mut(&lower)
            .and_then(crate::virtual_player::VirtualPlayerState::take_sync)
    }

    pub fn select_virtual_hotbar_slot(&self, name: &str, slot: u8) -> bool {
        let lower = name.to_lowercase();
        let mut states = self.virtual_states.write();
        let Some(vp) = states.get_mut(&lower) else {
            return false;
        };
        vp.inventory.set_selected_hotbar_slot(slot.min(8));
        true
    }

    pub fn set_virtual_creative_slot(
        &self,
        name: &str,
        java_slot: i16,
        item: Option<java_bridge::VirtualItem>,
    ) -> bool {
        let lower = name.to_lowercase();
        let snap = {
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return false;
            };
            if !vp.set_creative_slot(java_slot, item) {
                return false;
            }
            Some((vp.name.clone(), Self::inventory_snapshot(&vp.inventory)))
        };
        if let Some((pname, inv)) = snap {
            self.registry.publish_inventory(&pname, inv);
        }
        true
    }

    pub fn click_virtual_window(
        &self,
        name: &str,
        window_id: u8,
        slot: i16,
        button: i8,
        mode: i32,
    ) -> bool {
        let lower = name.to_lowercase();
        let (ok, snap) = {
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return false;
            };
            let ok = vp.apply_window_click(window_id, slot, button, mode, &self.world);
            (ok, (vp.name.clone(), Self::inventory_snapshot(&vp.inventory)))
        };
        self.registry.publish_inventory(&snap.0, snap.1);
        ok
    }

    pub fn close_virtual_window(&self, name: &str, _window_id: u8) {
        let lower = name.to_lowercase();
        let snap = {
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return;
            };
            vp.close_open_container(&self.world);
            (vp.name.clone(), Self::inventory_snapshot(&vp.inventory))
        };
        self.registry.publish_inventory(&snap.0, snap.1);
    }

    pub fn open_virtual_container(
        &self,
        name: &str,
        kind: bedrock_world::block_states::ContainerKind,
        position: (i32, i32, i32),
    ) -> bool {
        let lower = name.to_lowercase();
        let mut states = self.virtual_states.write();
        let Some(vp) = states.get_mut(&lower) else {
            return false;
        };
        vp.open_container_block(kind, position, &self.world)
    }

    pub fn drop_virtual_held_item(
        &self,
        name: &str,
        all: bool,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) -> bool {
        let lower = name.to_lowercase();
        let (dropped, snap) = {
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return false;
            };
            let slot = u32::from(vp.inventory.selected_hotbar_slot());
            let Some(held) = vp.inventory.window_slot(WINDOW_ID_INVENTORY, slot).cloned() else {
                return false;
            };
            if held.is_empty() {
                return false;
            }
            let count = if all { u32::from(held.count) } else { 1 };
            let Some(item) = vp.inventory.drop_from_slot(WINDOW_ID_INVENTORY, slot, count) else {
                return false;
            };
            vp.bump_player_inv();
            (item, (vp.name.clone(), Self::inventory_snapshot(&vp.inventory)))
        };
        let y_rad = yaw.to_radians();
        let p_rad = pitch.to_radians();
        let speed = 0.35f32;
        let motion = Vector3f::new(
            -y_rad.sin() * p_rad.cos() * speed,
            -p_rad.sin() * speed + 0.1,
            y_rad.cos() * p_rad.cos() * speed,
        );
        self.world.spawn_item_with_delay(
            Vector3f::new(x as f32, y as f32 + 1.32, z as f32),
            dropped,
            Some(motion),
            name,
            40,
        );
        self.registry.publish_inventory(&snap.0, snap.1);
        true
    }

    pub fn break_block_virtual(&self, name: &str, x: i32, y: i32, z: i32) -> bool {
        let lower = name.to_lowercase();
        let (gamemode, held) = {
            let states = self.virtual_states.read();
            let Some(vp) = states.get(&lower) else {
                return false;
            };
            (vp.gamemode, vp.inventory.held_item())
        };
        if gamemode == 2 || gamemode == 3 {
            return false;
        }
        let prev_id = self.world.block_at(x, y, z);
        if prev_id == AIR {
            return false;
        }
        if gamemode == 0 && crate::survival::block_hardness(prev_id).is_none() {
            return false;
        }
        if !self.world.set_block(x, y, z, AIR) {
            return false;
        }
        self.broadcast_level_event(
            LEVEL_EVENT_PARTICLE_DESTROY_BLOCK,
            prev_id as i32,
            x,
            y,
            z,
        );
        if gamemode == 0 {
            let tool = crate::block_info::BreakTool::from_item(&held);
            self.world.drop_block_item(x, y, z, prev_id, &tool, name);
            let seed = ((x as u64).wrapping_mul(0x9E37_79B1))
                ^ ((y as u64).wrapping_mul(0x85EB_CA77))
                ^ (z as u64);
            let xp = crate::survival::ore_break_xp(prev_id, &held, seed);
            if xp > 0 {
                self.world.spawn_experience_orb(
                    Vector3f::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5),
                    xp,
                );
            }
            let diff = self.world.difficulty();
            let snap = {
                let mut states = self.virtual_states.write();
                states.get_mut(&lower).map(|vp| {
                    let cost = crate::survival::block_break_durability_cost(prev_id, &held);
                    if cost > 0 && crate::survival::item_max_durability(held.network_id).is_some() {
                        let slot = vp.inventory.selected_hotbar_slot();
                        let mut worn = held.clone();
                        crate::survival::damage_item(&mut worn, cost);
                        vp.inventory
                            .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), worn);
                        vp.bump_player_inv();
                    }
                    crate::survival::consume_exhaustion(
                        &mut vp.survival,
                        &mut vp.food,
                        &mut vp.saturation,
                        diff,
                        vp.is_dead,
                        vp.gamemode,
                        0.005,
                    );
                    (vp.name.clone(), Self::inventory_snapshot(&vp.inventory))
                })
            };
            if let Some((pname, inv)) = snap {
                self.registry.publish_inventory(&pname, inv);
            }
        }
        true
    }

    pub fn virtual_held_item_state(&self, name: &str) -> Option<(i32, ItemStack)> {
        let lower = name.to_lowercase();
        let states = self.virtual_states.read();
        let vp = states.get(&lower)?;
        Some((vp.gamemode, vp.inventory.held_item()))
    }

    pub fn consume_virtual_held_item(&self, name: &str) {
        let lower = name.to_lowercase();
        let snap = {
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return;
            };
            if vp.gamemode != 0 {
                return;
            }
            let slot = vp.inventory.selected_hotbar_slot();
            if let Some(mut item) = vp
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, u32::from(slot))
                .cloned()
            {
                if item.count > 1 {
                    item.count -= 1;
                } else {
                    item = ItemStack::empty();
                }
                vp.inventory
                    .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), item);
                vp.bump_player_inv();
            }
            Some((vp.name.clone(), Self::inventory_snapshot(&vp.inventory)))
        };
        if let Some((pname, inv)) = snap {
            self.registry.publish_inventory(&pname, inv);
        }
    }

    pub fn use_held_item_virtual(&self, name: &str, _hand: i32) -> bool {
        let lower = name.to_lowercase();
        let projectile_launch = {
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return false;
            };
            if vp.is_dead || vp.gamemode == 3 {
                return false;
            }
            let held = vp.inventory.held_item();
            if held.is_empty() {
                return false;
            }
            if let Some(stats) = crate::survival::can_eat_food(&held, vp.gamemode, vp.food) {
                if vp.gamemode == 0 {
                    let slot = vp.inventory.selected_hotbar_slot();
                    let mut remaining = held.clone();
                    if remaining.count > 1 {
                        remaining.count -= 1;
                    } else {
                        remaining = ItemStack::empty();
                    }
                    vp.inventory
                        .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), remaining);
                    if let Some(container_name) = stats.container {
                        if let Some(cid) = crate::inventory::item_network_id(container_name) {
                            vp.inventory.add_item(&ItemStack::new(cid, 1));
                        }
                    }
                    vp.bump_player_inv();
                }
                vp.food = (vp.food + stats.nutrition).clamp(0.0, 20.0);
                vp.saturation = (vp.saturation + stats.saturation).min(vp.food).max(0.0);
                let inv_snap = Self::inventory_snapshot(&vp.inventory);
                let pname = vp.name.clone();
                let mut ctx_update = None;
                if let Some(mut ctx) = self.registry.get(&pname) {
                    vp.sync_vitals_into_context(&mut ctx);
                    ctx_update = Some(ctx);
                }
                drop(states);
                self.registry.publish_inventory(&pname, inv_snap);
                if let Some(ctx) = ctx_update {
                    self.registry.upsert(ctx);
                }
                return true;
            }

            let Some((kind, damage, speed)) = crate::survival::projectile_for_item(&held) else {
                return false;
            };
            if vp.gamemode == 0 {
                if kind == crate::entity::ProjectileKind::Arrow {
                    let Some(arrow_id) = crate::inventory::item_network_id("minecraft:arrow") else {
                        return false;
                    };
                    if vp.inventory.remove_item(arrow_id, None, Some(1)) == 0 {
                        return false;
                    }
                    let slot = vp.inventory.selected_hotbar_slot();
                    if let Some(mut bow) = vp
                        .inventory
                        .window_slot(WINDOW_ID_INVENTORY, u32::from(slot))
                        .cloned()
                    {
                        if crate::survival::item_max_durability(bow.network_id).is_some() {
                            crate::survival::damage_item(&mut bow, 1);
                            vp.inventory
                                .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), bow);
                        }
                    }
                    vp.bump_player_inv();
                } else if kind != crate::entity::ProjectileKind::Trident {
                    let slot = vp.inventory.selected_hotbar_slot();
                    let mut remaining = held.clone();
                    if remaining.count > 1 {
                        remaining.count -= 1;
                    } else {
                        remaining = ItemStack::empty();
                    }
                    vp.inventory
                        .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), remaining);
                    vp.bump_player_inv();
                }
            }
            let y_rad = (vp.yaw as f32).to_radians();
            let p_rad = (vp.pitch as f32).to_radians();
            let dir = Vector3f::new(
                -y_rad.sin() * p_rad.cos(),
                -p_rad.sin(),
                y_rad.cos() * p_rad.cos(),
            );
            let potion = (kind == crate::entity::ProjectileKind::SplashPotion).then(|| {
                crate::entity::PotionProjectile {
                    potion_meta: held.meta as i32,
                    linger: Some(held.network_id)
                        == crate::inventory::item_network_id("minecraft:lingering_potion"),
                }
            });
            Some((
                kind,
                Vector3f::new(vp.x as f32, vp.y as f32 + 1.62, vp.z as f32),
                Vector3f::new(dir.x * speed, dir.y * speed, dir.z * speed),
                vp.name.clone(),
                vp.runtime_id,
                damage,
                Self::inventory_snapshot(&vp.inventory),
                potion,
            ))
        };

        let Some((kind, origin, motion, pname, runtime_id, damage, snap, potion)) = projectile_launch
        else {
            return false;
        };
        if let Some(potion) = potion {
            self.world
                .spawn_potion_projectile(origin, motion, &pname, runtime_id, potion);
        } else {
            self.world.spawn_projectile(
                kind,
                origin,
                motion,
                &pname,
                runtime_id,
                damage,
                kind == crate::entity::ProjectileKind::Arrow,
            );
        }
        self.registry.publish_inventory(&pname, snap);
        true
    }

    pub fn attack_entity_from_virtual(
        &self,
        attacker_name: &str,
        target_player: Option<&str>,
        target_actor_runtime: Option<u64>,
    ) -> bool {
        let lower = attacker_name.to_lowercase();
        let (attacker_pos, base_damage, attacker_snap, attacker_json) = {
            let diff = self.world.difficulty();
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return false;
            };
            if vp.is_dead || vp.gamemode == 3 {
                return false;
            }
            let held = vp.inventory.held_item();
            let base_damage = crate::survival::weapon_attack_damage(&held);
            if vp.gamemode == 0 && crate::survival::item_max_durability(held.network_id).is_some() {
                let slot = vp.inventory.selected_hotbar_slot();
                let mut worn = held;
                crate::survival::damage_item(&mut worn, 1);
                vp.inventory
                    .set_window_slot(WINDOW_ID_INVENTORY, u32::from(slot), worn);
                vp.bump_player_inv();
            }
            crate::survival::consume_exhaustion(
                &mut vp.survival,
                &mut vp.food,
                &mut vp.saturation,
                diff,
                vp.is_dead,
                vp.gamemode,
                0.1,
            );
            let attacker_json = serde_json::json!({
                "unique_id": vp.runtime_id as i64,
                "runtime_id": vp.runtime_id,
                "type": "minecraft:player",
                "x": vp.x,
                "y": vp.y,
                "z": vp.z,
                "yaw": vp.yaw,
                "pitch": vp.pitch,
                "name_tag": vp.name,
                "health": vp.health,
                "max_health": vp.max_health,
                "alive": !vp.is_dead,
            });
            (
                (vp.x as f32, vp.y as f32, vp.z as f32),
                base_damage,
                Some((vp.name.clone(), Self::inventory_snapshot(&vp.inventory))),
                attacker_json,
            )
        };
        if let Some((pname, snap)) = attacker_snap {
            self.registry.publish_inventory(&pname, snap);
        }

        if let Some(target_name) = target_player {
            // `pvp=false`: players cannot damage other players, mobs stay
            // attackable.
            if !self.pvp() {
                return false;
            }
            if let Some(session_id) = self.session_id_for(target_name) {
                let mut map = self.sessions.write();
                if let Some(target) = map.get_mut(&session_id) {
                    if !target.is_dead && target.joined {
                        let eye = Vector3f::new(
                            attacker_pos.0,
                            attacker_pos.1 + EYE_HEIGHT,
                            attacker_pos.2,
                        );
                        if !can_reach_position(eye, target.position) {
                            return false;
                        }
                        let applied = target.damage_player_caused(
                            base_damage,
                            php_plugin_bridge::events::CAUSE_ENTITY_ATTACK,
                            Some(attacker_json),
                        );
                        if applied {
                            target.knock_back_from(attacker_pos, 0.4);
                        }
                        return applied;
                    }
                }
                return false;
            }
            let target_lower = target_name.to_lowercase();
            if target_lower != lower {
                let mut states = self.virtual_states.write();
                if let Some(target_vp) = states.get_mut(&target_lower) {
                    let applied = self.apply_virtual_damage(
                        target_vp,
                        base_damage,
                        php_plugin_bridge::events::CAUSE_ENTITY_ATTACK,
                        Some(attacker_name),
                    );
                    if applied > 0.0 {
                        let name = target_vp.name.clone();
                        let ctx_opt = self.registry.get(&name).map(|mut ctx| {
                            target_vp.sync_vitals_into_context(&mut ctx);
                            ctx
                        });
                        drop(states);
                        if let Some(ctx) = ctx_opt {
                            self.registry.upsert(ctx);
                        }
                        return true;
                    }
                }
            }
            return false;
        }

        if let Some(runtime_id) = target_actor_runtime {
            let Some(target) = self.world.entity_by_runtime(runtime_id) else {
                return false;
            };
            let eye = Vector3f::new(attacker_pos.0, attacker_pos.1 + EYE_HEIGHT, attacker_pos.2);
            if !can_reach_position(eye, target.position) {
                return false;
            }
            let Some((_uid, outcome)) = self.world.damage_entity(runtime_id, base_damage) else {
                return false;
            };
            if outcome == crate::entity::DamageOutcome::Ignored {
                return false;
            }
            if let Some(target) = self.world.entity_by_runtime(runtime_id) {
                let dx = target.position.x - attacker_pos.0;
                let dz = target.position.z - attacker_pos.2;
                self.world.knock_back_entity(runtime_id, dx, dz, 0.4);
            }
            return true;
        }
        false
    }

    pub fn apply_virtual_fall_damage(&self, name: &str, damage: f32) {
        let lower = name.to_lowercase();
        let diff = self.world.difficulty();
        let ctx_opt = {
            let mut states = self.virtual_states.write();
            let Some(vp) = states.get_mut(&lower) else {
                return;
            };
            let applied = self.apply_virtual_damage(
                vp,
                damage,
                php_plugin_bridge::events::CAUSE_FALL,
                None,
            );
            if applied > 0.0 {
                crate::survival::consume_exhaustion(
                    &mut vp.survival,
                    &mut vp.food,
                    &mut vp.saturation,
                    diff,
                    vp.is_dead,
                    vp.gamemode,
                    0.1,
                );
                self.registry.get(&vp.name).map(|mut ctx| {
                    vp.sync_vitals_into_context(&mut ctx);
                    ctx
                })
            } else {
                None
            }
        };
        if let Some(ctx) = ctx_opt {
            self.registry.upsert(ctx);
        }
    }

    pub fn respawn_virtual_player(&self, name: &str) -> Option<(f64, f64, f64)> {
        let lower = name.to_lowercase();
        let (sx, sy, sz) = self.world.spawn();
        let world_spawn = (sx as f64 + 0.5, sy as f64, sz as f64 + 0.5);
        let (pos, ctx_opt) = {
            let mut states = self.virtual_states.write();
            let vp = states.get_mut(&lower)?;
            let pos = vp.respawn(world_spawn);
            let ctx = self.registry.get(&vp.name).map(|mut c| {
                vp.sync_vitals_into_context(&mut c);
                c.apply_position(pos.0, pos.1, pos.2, vp.yaw, vp.pitch);
                c
            });
            (pos, ctx)
        };
        if let Some(ctx) = ctx_opt {
            self.registry.upsert(ctx);
        }
        Some(pos)
    }

    pub fn take_virtual_pickups(&self, name: &str) -> Vec<(u64, i32)> {
        let lower = name.to_lowercase();
        self.virtual_states
            .write()
            .get_mut(&lower)
            .map(|vp| std::mem::take(&mut vp.pending_pickups))
            .unwrap_or_default()
    }

    pub fn take_virtual_titles(&self, name: &str) -> Vec<java_bridge::VirtualTitle> {
        let lower = name.to_lowercase();
        self.virtual_states
            .write()
            .get_mut(&lower)
            .map(|vp| std::mem::take(&mut vp.pending_titles))
            .unwrap_or_default()
    }

    fn broadcast_remove_actor_locked(
        &self,
        map: &mut HashMap<u64, PlayerSession>,
        uuid: [u8; 16],
        unique_id: i64,
        viewers: &HashSet<u64>,
    ) {
        for viewer_id in viewers {
            if let Some(viewer) = map.get_mut(viewer_id) {
                viewer
                    .pending_outgoing
                    .push(OutgoingPacket::RemoveActor(RemoveActorPacket::new(unique_id)));
                viewer
                    .pending_outgoing
                    .push(OutgoingPacket::PlayerList(PlayerListPacket::removal(uuid)));
            }
        }
    }

    fn broadcast_move_actor_locked(&self, map: &mut HashMap<u64, PlayerSession>, player_id: u64) {
        let (runtime_id, eye, pitch, yaw, viewers) = {
            let Some(target) = map.get(&player_id) else {
                return;
            };
            (
                target.entity_runtime_id as i64,
                target.eye_position(),
                target.pitch,
                target.yaw,
                target.viewers.clone(),
            )
        };
        let packet = MoveActorAbsolutePacket::new(runtime_id, eye, pitch, yaw, yaw, 0);
        for viewer_id in viewers {
            if viewer_id == player_id {
                continue;
            }
            if let Some(viewer) = map.get_mut(&viewer_id) {
                if !viewer.can_see(player_id) {
                    continue;
                }
                viewer
                    .pending_outgoing
                    .push(OutgoingPacket::MoveActorAbsolute(packet.clone()));
            }
        }
    }

    fn broadcast_actor_data_locked(&self, map: &mut HashMap<u64, PlayerSession>, player_id: u64) {
        let (packet, viewers) = {
            let Some(target) = map.get(&player_id) else {
                return;
            };
            // Metadata-4 nametag uses the same Bedrock-view display name as
            // AddPlayer/PlayerList (overhead name == TAB name).
            let data = SetActorDataPacket::new(
                target.entity_runtime_id,
                vec![
                    MetadataEntry::new(0, MetadataValue::Long(target.data_flags())),
                    MetadataEntry::new(4, MetadataValue::String(target.bedrock_display_name())),
                    MetadataEntry::new(7, MetadataValue::Short(target.air)),
                    MetadataEntry::new(42, MetadataValue::Short(target.air)),
                    MetadataEntry::new(38, MetadataValue::Float(1.0)),
                    MetadataEntry::new(53, MetadataValue::Float(0.6)),
                    MetadataEntry::new(54, MetadataValue::Float(1.8)),
                ],
                bedrock_protocol::PropertySyncData::empty(),
                0,
            );
            (data, target.viewers.clone())
        };
        for viewer_id in viewers {
            if viewer_id == player_id {
                continue;
            }
            if let Some(viewer) = map.get_mut(&viewer_id) {
                if !viewer.can_see(player_id) {
                    continue;
                }
                viewer
                    .pending_outgoing
                    .push(OutgoingPacket::SetActorData(packet.clone()));
            }
        }
    }

    fn drain_pending_broadcasts_locked(&self, map: &mut HashMap<u64, PlayerSession>, player_id: u64) {
        let (spawn, move_, data) = {
            let Some(session) = map.get(&player_id) else {
                return;
            };
            (
                session.pending_spawn_broadcast,
                session.pending_move_broadcast,
                session.pending_data_broadcast,
            )
        };
        if spawn {
            self.broadcast_add_player_locked(map, player_id);
            if let Some(session) = map.get_mut(&player_id) {
                session.pending_spawn_broadcast = false;
            }
        }
        if move_ {
            self.broadcast_move_actor_locked(map, player_id);
            if let Some(session) = map.get_mut(&player_id) {
                session.pending_move_broadcast = false;
            }
        }
        if data {
            self.broadcast_actor_data_locked(map, player_id);
            if let Some(session) = map.get_mut(&player_id) {
                session.pending_data_broadcast = false;
            }
        }
    }

    /// Spawns player_id for every other joined player and vice versa.
    pub fn broadcast_add_player(&self, player_id: u64) {
        let mut map = self.sessions.write();
        self.broadcast_add_player_locked(&mut map, player_id);
    }

    /// Despawns player_id for every viewer and removes it from the player list.
    pub fn broadcast_remove_actor(&self, player_id: u64) {
        let mut map = self.sessions.write();
        let Some(target) = map.get(&player_id) else {
            return;
        };
        let (uuid, unique_id, viewers) =
            (target.uuid, target.entity_unique_id, target.viewers.clone());
        for (id, session) in map.iter_mut() {
            if *id != player_id {
                session.viewers.remove(&player_id);
            }
        }
        self.broadcast_remove_actor_locked(&mut map, uuid, unique_id, &viewers);
    }

    /// Snapshot variant used when the session has already been removed.
    pub fn broadcast_remove_actor_snapshot(
        &self,
        uuid: [u8; 16],
        unique_id: i64,
        quitter_id: u64,
        viewers: &HashSet<u64>,
    ) {
        let mut map = self.sessions.write();
        for (_, session) in map.iter_mut() {
            session.viewers.remove(&quitter_id);
            session.hidden_players.remove(&quitter_id);
        }
        self.broadcast_remove_actor_locked(&mut map, uuid, unique_id, viewers);
    }

    /// Broadcasts the current position/rotation to viewers.
    pub fn broadcast_move_actor(&self, player_id: u64) {
        let mut map = self.sessions.write();
        self.broadcast_move_actor_locked(&mut map, player_id);
    }

    /// Broadcasts entity flags (sneak/sprint/swim/glide) to viewers.
    pub fn broadcast_actor_data(&self, player_id: u64) {
        let mut map = self.sessions.write();
        self.broadcast_actor_data_locked(&mut map, player_id);
    }

    /// Player::canSee(viewer, target) exposed for the Java bridge.
    pub fn can_see(&self, viewer: &str, target: &str) -> bool {
        let (Some(viewer_id), Some(target_id)) =
            (self.session_id_for(viewer), self.session_id_for(target))
        else {
            return false;
        };
        if viewer_id == target_id {
            return true;
        }
        let map = self.sessions.read();
        map.get(&viewer_id)
            .map(|s| s.can_see(target_id))
            .unwrap_or(true)
    }

    /// Player::hidePlayer(viewer, target) exposed for the Java bridge.
    pub fn hide_player(&self, viewer: &str, target: &str) -> bool {
        let (Some(viewer_id), Some(target_id)) =
            (self.session_id_for(viewer), self.session_id_for(target))
        else {
            return false;
        };
        if viewer_id == target_id {
            return false;
        }
        let mut map = self.sessions.write();
        if let Some(session) = map.get_mut(&viewer_id) {
            session.hide_player(target_id);
        }
        Self::despawn_from_locked(&mut map, viewer_id, target_id)
    }

    /// Player::showPlayer(viewer, target) exposed for the Java bridge.
    pub fn show_player(&self, viewer: &str, target: &str) -> bool {
        let (Some(viewer_id), Some(target_id)) =
            (self.session_id_for(viewer), self.session_id_for(target))
        else {
            return false;
        };
        if viewer_id == target_id {
            return false;
        }
        let mut map = self.sessions.write();
        if let Some(session) = map.get_mut(&viewer_id) {
            session.show_player(target_id);
        }
        Self::spawn_to_locked(&mut map, viewer_id, target_id)
    }

    /// Delivers a result line to the player who ran a command, or prints it to
    /// the server console when the console ran it. PocketMine shows command
    /// feedback directly on its console, so we use [`console_message`] instead
    /// of `tracing::info!` to avoid the tracing event wrapper.
    fn notify_sender(&self, who: &str, message: &str) {
        if who.is_empty() || who.eq_ignore_ascii_case("CONSOLE") {
            crate::logging::console_message(message);
        } else {
            self.queue_packet(who, OutgoingPacket::Text(TextPacket::raw(message)));
        }
    }

    /// `Command::broadcastCommandMessage`: the sender already received the
    /// plain line, administrators get the grey italic `[source: message]` one.
    fn broadcast_command_message(&self, source: &str, message: &str) {
        // `chat.type.admin`: the console subscribes to the administrative
        // channel as a logger forwarder and receives the uncoloured line, while
        // players get it in grey italics.
        let admin = crate::command::fill_template(crate::command::lang::CHAT_ADMIN, &[source, message]);
        crate::logging::console_message(&admin);
        let line = format!("§7§o{admin}");
        let ops: Vec<String> = self.ops.read().iter().cloned().collect();
        for name in ops {
            if name.eq_ignore_ascii_case(source) {
                continue;
            }
            self.queue_packet(&name, OutgoingPacket::Text(TextPacket::raw(&line)));
        }
    }

    pub fn session_count(&self) -> usize {
        self.sessions.read().len()
    }

    /// Sends the disconnect screen to a player and marks the session closed.
    fn kick_player(&self, name: &str, message: &str) {
        let Some(session_id) = self.session_id_for(name) else {
            return;
        };
        if let Some(session) = self.sessions.write().get_mut(&session_id) {
            if session.state == SessionState::Disconnected {
                return;
            }
            session.state = SessionState::Disconnected;
            session
                .pending_outgoing
                .push(OutgoingPacket::Disconnect(DisconnectPacket {
                    reason: 0,
                    skip_message: false,
                    message: Some(message.to_string()),
                }));
        }
    }

    /// Kicks every session connected from `ip` (`/ban-ip`).
    fn kick_ip(&self, ip: &str, message: &str) {
        let ids: Vec<u64> = self
            .sessions
            .read()
            .iter()
            .filter(|(_, session)| session.client_addr.ip().to_string() == ip)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            if let Some(session) = self.sessions.write().get_mut(&id) {
                session.state = SessionState::Disconnected;
                session
                    .pending_outgoing
                    .push(OutgoingPacket::Disconnect(DisconnectPacket {
                        reason: 0,
                        skip_message: false,
                        message: Some(message.to_string()),
                    }));
            }
        }
    }

    /// `WhitelistCommand::kickNonWhitelistedPlayers()`; operators are exempt.
    fn kick_non_whitelisted(&self) {
        let names: Vec<String> = self
            .sessions
            .read()
            .values()
            .filter(|session| session.joined)
            .map(|session| session.username.clone())
            .collect();
        for name in names {
            if self.ops.read().contains(&name.to_lowercase()) {
                continue;
            }
            if !self.access.is_whitelisted(&name) {
                self.kick_player(
                    &name,
                    &crate::command::lang::DISCONNECT_KICK
                        .replace("{%reason}", crate::command::lang::DISCONNECT_WHITELISTED),
                );
            }
        }
    }

    /// Routes a raw packet to a session and collects everything it queued.
    pub fn handle_session_packet(
        &self,
        session_id: u64,
        packet_id: u32,
        payload: &[u8],
    ) -> Result<Vec<OutgoingPacket>, SessionError> {
        let mut map = self.sessions.write();
        let out_result = {
            let Some(session) = map.get_mut(&session_id) else {
                return Err(SessionError::Disconnected);
            };
            let result = session.handle_packet(packet_id, payload);
            let mut out = match result {
                Ok(out) => out,
                Err(e) => return Err(e),
            };
            if packet_id == 0x01 && !session.username.is_empty() {
                let is_op = session.is_op();
                let ip = session.client_addr.ip().to_string();
                if let Some(reason) = self.access.denial(&session.username, &ip, is_op) {
                    debug!(
                        "Refusing login for '{}' ({}): {}",
                        session.username, ip, reason
                    );
                    session.state = SessionState::Disconnected;
                    out = vec![OutgoingPacket::Disconnect(DisconnectPacket {
                        reason: 0,
                        skip_message: false,
                        message: Some(reason),
                    })];
                }
            }
            self.sync_scoreboard_after_spawn(session);
            out
        };
        self.drain_pending_broadcasts_locked(&mut map, session_id);
        let mut out = out_result;
        // apiBossBar `PacketListener`: answer queued C2S boss events
        // (register/unregister log, query resends the bar).
        let drained: Vec<BossEventPacket> = map
            .get_mut(&session_id)
            .map(|session| std::mem::take(&mut session.pending_boss_events))
            .unwrap_or_default();
        for packet in drained {
            out.extend(self.handle_boss_event(session_id, packet));
        }
        if let Some(session) = map.get_mut(&session_id) {
            out.append(&mut session.pending_outgoing);
        }
        let form_responses: Vec<(String, u32, Option<String>)> = map
            .get_mut(&session_id)
            .map(|session| {
                session
                    .pending_form_responses
                    .drain(..)
                    .map(|(form_id, data)| (session.username.clone(), form_id, data))
                    .collect()
            })
            .unwrap_or_default();
        // The form callback is a PHP round trip: the session lock must be
        // released first (the handler can emit actions for any player).
        drop(map);
        if !form_responses.is_empty() {
            out.extend(self.apply_form_responses(form_responses));
        }
        Ok(out)
    }

    /// Read-only snapshot of a player's 36-slot inventory.
    pub fn player_inventory(&self, name: &str) -> Option<Vec<ItemStack>> {
        let id = self.session_id_for(name)?;
        let map = self.sessions.read();
        map.get(&id).map(|session| session.inventory.contents())
    }

    /// Position of a live player, mainly for diagnostics and tests.
    pub fn player_position(&self, name: &str) -> Option<(f32, f32, f32)> {
        let id = self.session_id_for(name)?;
        let map = self.sessions.read();
        map.get(&id)
            .map(|session| (session.position.x, session.position.y, session.position.z))
    }

    /// World difficulty, as changed by `/difficulty`.
    pub fn world_difficulty(&self) -> i32 {
        self.world.difficulty()
    }

    /// Ban and whitelist lists.
    pub fn access(&self) -> &Arc<crate::access::AccessList> {
        &self.access
    }

    /// Shared world state (terrain, time, spawn and block edits).
    pub fn world_state(&self) -> &Arc<WorldState> {
        &self.world
    }

    /// Restores the persisted `auto-save` property on startup.
    pub fn set_auto_save_enabled(&self, enabled: bool) {
        self.auto_save
            .store(enabled, std::sync::atomic::Ordering::SeqCst);
    }

    /// Enables player and world persistence in `dir`.
    pub fn enable_persistence(&self, dir: std::path::PathBuf) {
        *self.data_dir.write() = Some(dir.clone());
        for session in self.sessions.write().values_mut() {
            session.data_dir = Some(dir.clone());
        }
    }

    /// `Server::saveAll()`: player data plus the world snapshot.
    ///
    /// Virtual (Java) players in the registry are saved directly to
    /// `players/<name>.json` with the same JSON v2 as Bedrock — no staging
    /// file. `first_played`/`xuid` from disk win over empty live values so a
    /// save never resets a returning player's timers.
    pub fn save_all(&self) -> std::io::Result<()> {
        let Some(dir) = self.data_dir.read().clone() else {
            return Ok(());
        };
        {
            let map = self.sessions.read();
            for session in map.values().filter(|session| session.joined) {
                let _ = session.save_player_data();
            }
        }
        for player in self.registry.all() {
            if !player.is_virtual {
                continue;
            }
            let path = dir
                .join("players")
                .join(format!("{}.json", player.name.to_lowercase()));
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let existing = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
            let now = PlayerSession::now_played_secs();
            let mut merged = existing.clone().unwrap_or(serde_json::json!({"name": player.name}));
            if let (Some(object), Some(snap)) = (merged.as_object_mut(), player.to_save_json().as_object()) {
                for (key, value) in snap {
                    object.insert(key.clone(), value.clone());
                }
                // Live empty times must not erase on-disk timers.
                if player.first_played <= 0.0 {
                    if let Some(existing_first) = existing.as_ref().and_then(|entry| entry.get("first_played").and_then(|entry| entry.as_f64())) {
                        if existing_first > 0.0 {
                            object.insert("first_played".to_string(), serde_json::json!(existing_first));
                        }
                    }
                }
                if player.xuid.is_empty() {
                    if let Some(existing_xuid) = existing.as_ref().and_then(|entry| entry.get("xuid").and_then(|entry| entry.as_str())) {
                        if !existing_xuid.is_empty() {
                            object.insert("xuid".to_string(), serde_json::json!(existing_xuid));
                        }
                    }
                }
                object.insert("last_played".to_string(), serde_json::json!(now));
                object.insert("name".to_string(), serde_json::json!(player.name));
            }
            let bytes = serde_json::to_vec(&merged).map_err(|error| std::io::Error::new(std::io::ErrorKind::Other, error))?;
            std::fs::write(path, bytes)?;
        }
        self.save_scoreboards()?;
        self.world.save_to(&dir.join("world.json"))
    }

    /// `save-on` / `save-off` state, checked by the autosave tick.
    pub fn auto_save_enabled(&self) -> bool {
        self.auto_save.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Tick sampler consumed by `/tps`.
    /// Per-stage latency probe (`[lag]` log lines once per second).
    pub fn lag(&self) -> &crate::metrics::LagProbe {
        &self.lag
    }

    pub fn metrics(&self) -> &Arc<crate::metrics::TickMetrics> {
        &self.metrics
    }

    /// Permission registry shared with every session.
    pub fn permissions(&self) -> &Arc<crate::permission::PermissionManager> {
        &self.permissions
    }

    /// `(1m, 5m, 15m)` TPS averages.
    pub fn tps(&self) -> (f64, f64, f64) {
        self.metrics.current()
    }

    /// `/stop` asked the server to shut down.
    pub fn request_stop(&self) {
        self.stop_requested
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn stop_requested(&self) -> bool {
        self.stop_requested
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Lifecycle state of a live session, used by tests and diagnostics.
    pub fn session_state(&self, name: &str) -> Option<SessionState> {
        let id = self.session_id_for(name)?;
        let map = self.sessions.read();
        map.get(&id).map(|session| session.state)
    }

    /// Periodic safety net between packets: forwards Java host
    /// `world.set_block` edits and virtual-player mutations to Bedrock
    /// viewers. PocketMine has no prespawn-timeout spawn (a Bedrock
    /// session simply awaits `RequestChunkRadius` and the terrain-ready
    /// chunks), so this never forces `PLAYER_SPAWN`; it always returns 0.
    pub fn poll_prespawn_timeouts(&self) -> usize {
        // Java edits made only via the `world.set_block` host call have no
        // `apply_actions` of their own, so they are forwarded to Bedrock
        // viewers here even when no Bedrock packet is in flight. Same for
        // virtual (Java bridge) players that mutate the registry through
        // host calls without any Bedrock packet in flight: the host notify
        // callback covers them immediately, this poll is the safety net.
        self.poll_block_changes();
        self.poll_virtual_players();
        0
    }

    /// Dispatches a raw Bedrock network message received over NetherNet WebRtc DataChannels
    pub fn dispatch_webrtc_packet(&self, peer: SocketAddr, raw: &[u8]) -> Vec<bytes::Bytes> {
        let started = std::time::Instant::now();
        let _dispatch_scope = crate::profiler::scope("net.dispatch");
        let out = self.dispatch_webrtc_packet_inner(peer, raw);
        self.lag.dispatch.record(started.elapsed());
        out
    }

    fn dispatch_webrtc_packet_inner(&self, peer: SocketAddr, raw: &[u8]) -> Vec<bytes::Bytes> {
        let batch_started = std::time::Instant::now();
        let ipc_before = crate::metrics::ipc().snapshot();
        // Take the session out of the map so plugin IPC (which may call back
        // into the host) never runs while the session lock is held. Construct
        // any brand-new session outside `self.sessions.write()` as well so
        // worldgen in `new_session` cannot stall concurrent packet/tick threads.
        let mut lock_elapsed;
        let existing = {
            let lock_started = std::time::Instant::now();
            let mut map = self.sessions.write();
            lock_elapsed = lock_started.elapsed();
            map.iter()
                .find(|(_, session)| session.client_addr == peer)
                .map(|(id, _)| *id)
                .map(|id| (id, map.remove(&id).expect("session exists")))
        };
        let (session_id, mut session) = match existing {
            Some(found) => found,
            None => {
                let id = self.next_session_id.fetch_add(1, Ordering::SeqCst);
                let built = self.new_session(id, peer);
                let lock_started = std::time::Instant::now();
                let mut map = self.sessions.write();
                lock_elapsed += lock_started.elapsed();
                if let Some(other_id) = map
                    .iter()
                    .find(|(_, session)| session.client_addr == peer)
                    .map(|(id, _)| *id)
                {
                    (other_id, map.remove(&other_id).expect("session exists"))
                } else {
                    (id, built)
                }
            }
        };

        self.lag.lock.record(lock_elapsed);

        // A session may have been created before plugins finished loading.
        if session.plugins.is_none() {
            session.plugins = self.plugin_manager();
            session.world = Arc::clone(&self.world);
            session.registry = Some(Arc::clone(&self.registry));
            session.ops = Arc::clone(&self.ops);
        }

        let mut outgoing: Vec<OutgoingPacket> = std::mem::take(&mut session.pending_outgoing);

        // Decompress batch or treat as raw uncompressed batch
        let decompressed = match PacketBatch::decompress(raw) {
            Ok(data) => data,
            Err(e) => {
                tracing::warn!("[:WebRTC] Batch decompress failed from {}: {}, using raw", peer, e);
                raw.to_vec()
            }
        };

        // Decode individual packets from the uncompressed buffer
        let packets = match PacketBatch::decode_packets(&decompressed) {
            Ok(pkts) if !pkts.is_empty() => pkts,
            _ => {
                // Fallback: direct unbatched packet format (like uncompressed RequestNetworkSettingsPacket)
                let mut reader = Reader::new(&decompressed);
                let header = reader.read_var_u32().unwrap_or(0);
                let packet_id = header & 0x3FF;
                let payload = reader.read_remaining().to_vec();
                vec![(packet_id, payload)]
            }
        };

        let packet_count = packets.len();
        let mut slow_packet: Option<(std::time::Duration, u32)> = None;
        let packets_started = std::time::Instant::now();
        for (packet_id, payload) in packets {
            let packet_started = std::time::Instant::now();
            debug!(
                "[:WebRTC] Dispatching Bedrock packet 0x{:02X} (len {}) from {}",
                packet_id, payload.len(), peer
            );

            match session.handle_packet(packet_id, &payload) {
                Ok(responses) => outgoing.extend(responses),
                Err(e) => {
                    tracing::warn!(
                        "[:WebRTC] Session error handling 0x{:02X} from {}: {}",
                        packet_id, peer, e
                    );
                }
            }
            let elapsed = packet_started.elapsed();
            if slow_packet
                .as_ref()
                .map_or(true, |(slowest, _)| elapsed > *slowest)
            {
                slow_packet = Some((elapsed, packet_id));
            }
        }
        let packets_total = packets_started.elapsed();

        // Chunk streaming (`Player::doChunkRequests`) is *not* run here:
        // in the reference it runs once per `NetworkSession::tick()`,
        // i.e. on the central 50 ms clock
        // ([`SessionManager::drive_chunk_requests`], called from
        // [`SessionManager::tick`]), never per inbound batch. Driving it
        // per batch stalled the stream when the client went quiet after
        // `RequestChunkRadius` ("Locating/Generating the world"): the
        // first 4 chunks went out with this batch and no further batch
        // ever arrived to trigger the next 4. `ChunkRadiusUpdated` still
        // precedes the chunks it unlocks — it is encoded in this batch,
        // the tick flush that follows sends the PublisherUpdate and
        // LevelChunks after it, and `PLAYER_SPAWN` still follows its
        // threshold chunk inside the tick pass.

        self.sync_scoreboard_after_spawn(&mut session);

        let broadcasts = std::mem::take(&mut session.pending_broadcasts);
        let actions = std::mem::take(&mut session.pending_actions);
        let core_actions = std::mem::take(&mut session.pending_core);
        let compression_enabled = session.compression_enabled
            || outgoing.iter().any(|packet| packet.packet_id() == 0x8F);
        session.compression_enabled = compression_enabled;

        self.sessions.write().insert(session_id, session);

        // Visibility broadcasts for this peer (spawn/move/flags).
        {
            let mut map = self.sessions.write();
            self.drain_pending_broadcasts_locked(&mut map, session_id);
        }

        for message in broadcasts {
            self.broadcast_text(&message);
        }
        self.lag.packets.record(packets_total);
        let actions_started = std::time::Instant::now();
        self.apply_actions(&actions, 0);
        self.apply_command_actions(&core_actions);
        let actions_total = actions_started.elapsed();
        self.lag.actions.record(actions_total);

        // Pick up packets queued by broadcasts/actions for this same session.
        if let Some(session) = self.sessions.write().get_mut(&session_id) {
            outgoing.append(&mut session.pending_outgoing);
        }

        let batch_total = batch_started.elapsed();
        // One line per slow inbound batch: enough to tell a slow handler from
        // a slow action, a slow IPC round-trip or a stalled thread (a large
        // `batch` with a small sum of the parts). See `metrics::LagProbe`.
        if batch_total > std::time::Duration::from_millis(20) {
            let ipc_after = crate::metrics::ipc().snapshot();
            warn!(
                "[lag-slow] batch={:.1}ms npk={} lock={:.1}ms packets={:.1}ms actions={:.1}ms ipc={:.1}ms/{} slowest={:.1}ms/0x{:02X}",
                Self::ms(batch_total),
                packet_count,
                Self::ms(lock_elapsed),
                Self::ms(packets_total),
                Self::ms(actions_total),
                Self::ms(ipc_after.1.saturating_sub(ipc_before.1)),
                ipc_after.0.saturating_sub(ipc_before.0),
                Self::ms(slow_packet.map(|(elapsed, _)| elapsed).unwrap_or_default()),
                slow_packet.map(|(_, id)| id).unwrap_or(0),
            );
        }

        self.encode_outgoing(outgoing, compression_enabled)
    }

    /// Encodes outgoing packets into compressed (or raw) Bedrock batches.
    fn encode_outgoing(
        &self,
        packets: Vec<OutgoingPacket>,
        compression_enabled: bool,
    ) -> Vec<bytes::Bytes> {
        let mut batches: Vec<Vec<u8>> = Vec::new();
        let mut current_batch = Vec::new();

        for resp in packets {
            let pkt_bytes = match &resp {
                OutgoingPacket::RawWire(bytes) => bytes::Bytes::copy_from_slice(bytes),
                _ => {
                    let mut pkt_writer = Writer::new();
                    let header = resp.packet_id() & 0x3FF;
                    pkt_writer.write_var_u32(header);
                    if let Err(e) = resp.encode(&mut pkt_writer) {
                        tracing::error!(
                            "Failed to encode outgoing packet 0x{:02X}: {}",
                            resp.packet_id(),
                            e
                        );
                        continue;
                    }
                    pkt_writer.into_bytes()
                }
            };

            let mut entry_writer = Writer::new();
            entry_writer.write_var_u32(pkt_bytes.len() as u32);
            entry_writer.write_bytes(&pkt_bytes);
            let framed_entry = entry_writer.into_bytes();

            // NetworkSettings must travel uncompressed and on its own.
            if resp.packet_id() == 0x8F {
                return vec![bytes::Bytes::from(framed_entry)];
            }

            // Split batches at ~16KB threshold to keep SCTP message size optimal.
            // A single packet is never split across batches: the batch entry
            // is the length-prefixed packet buffer, exactly like
            // `PacketBatch::encodeRaw` (`target/BedrockProtocol/src/serializer/
            // PacketBatch.php`), so a 425kB `0x34` always occupies one batch on
            // its own. The 16kB bound only caps how many packets share a batch
            // (the reference puts every packet buffered during one tick into a
            // single batch via `NetworkSession::flushGamePacketQueue`); the
            // excess batches are separate SCTP messages for the same stream and
            // preserve wire order. The largest raw batch (the 425kB capture)
            // compresses to ~108kB, below the WebRTC `SctpMaxMessageSize::
            // Bounded(262144)` in `nethernet-rs/src/signaling.rs`, so no
            // transport fragmentation is required for it.
            if !current_batch.is_empty() && current_batch.len() + framed_entry.len() > 16384 {
                batches.push(std::mem::take(&mut current_batch));
            }

            current_batch.extend_from_slice(&framed_entry);
        }

        if !current_batch.is_empty() {
            batches.push(current_batch);
        }

        let mut out = Vec::with_capacity(batches.len());
        for batch in batches {
            if compression_enabled {
                // `Server::prepareBatch` + `ZlibCompressor::
                // DEFAULT_THRESHOLD` (256) in the reference: batches below
                // 256 bytes are sent uncompressed but still get the `0xFF`
                // prefix byte; larger ones are raw-deflated behind `0x00`.
                // `PacketBatch::compress` always emits one of the two
                // algorithm bytes when compression is enabled, matching it.
                match PacketBatch::compress(&batch, bedrock_protocol::batch::COMPRESSION_THRESHOLD) {
                    Ok(compressed) => out.push(bytes::Bytes::from(compressed)),
                    Err(e) => {
                        tracing::error!("Failed to compress outgoing batch: {}", e);
                        out.push(bytes::Bytes::from(batch));
                    }
                }
            } else {
                out.push(bytes::Bytes::from(batch));
            }
        }

        out
    }

    /// Executes actions emitted by plugins against the live sessions.
    ///
    /// `depth` prevents unbounded recursion when a plugin dispatches a command
    /// that itself emits actions.
    /// `Player::sendForm()` responses: hands each one to the PHP runtime,
    /// which calls `Form::handleResponse($player, $data)` and returns the
    /// actions it emitted, then applies those actions and returns the packets
    /// they queued for the responding player.
    fn apply_form_responses(
        &self,
        responses: Vec<(String, u32, Option<String>)>,
    ) -> Vec<OutgoingPacket> {
        let Some(plugins) = self.plugins.read().clone() else {
            return Vec::new();
        };
        let mut emitted = Vec::new();
        let mut answered_by = None;
        for (player, form_id, data) in responses {
            answered_by = Some(player.clone());
            match plugins.dispatch_form_response_sync(&player, form_id, data) {
                Ok(mut actions) => emitted.append(&mut actions),
                Err(error) => {
                    warn!(
                        "Form {} response from '{}' failed: {}",
                        form_id, player, error
                    );
                }
            }
        }
        if emitted.is_empty() {
            return Vec::new();
        }
        self.apply_actions(&emitted, 0);
        // Actions queue packets on their target sessions; hand the answering
        // player theirs so they leave in this same dispatch.
        let Some(name) = answered_by else {
            return Vec::new();
        };
        let Some(id) = self.session_id_for(&name) else {
            return Vec::new();
        };
        self.sessions
            .write()
            .get_mut(&id)
            .map(|session| std::mem::take(&mut session.pending_outgoing))
            .unwrap_or_default()
    }

    pub fn apply_actions(&self, actions: &[PluginAction], depth: usize) -> Vec<PluginAction> {
        if depth > 4 {
            warn!("Plugin action recursion limit reached");
            return Vec::new();
        }

        let mut follow_up = Vec::new();
        let actions_started = std::time::Instant::now();
        // Slowest single action of this call, filled on drop so `continue`
        // arms are measured too. The debug string is only built when needed.
        let mut slow_action: Option<(std::time::Duration, String)> = None;

        struct ActionTimer<'a, F: Fn() -> String> {
            started: std::time::Instant,
            slowest: &'a mut Option<(std::time::Duration, String)>,
            describe: F,
        }

        impl<F: Fn() -> String> Drop for ActionTimer<'_, F> {
            fn drop(&mut self) {
                let elapsed = self.started.elapsed();
                if elapsed > std::time::Duration::from_millis(5)
                    && self
                        .slowest
                        .as_ref()
                        .map_or(true, |(slowest, _)| elapsed > *slowest)
                {
                    *self.slowest = Some((elapsed, (self.describe)()));
                }
            }
        }

        for action in actions {
            let _action_timer = ActionTimer {
                started: std::time::Instant::now(),
                slowest: &mut slow_action,
                describe: || format!("{:?}", action),
            };
            match action {
                PluginAction::SendMessage {
                    target_player,
                    message,
                } => {
                    self.queue_targeted(
                        target_player,
                        OutgoingPacket::Text(TextPacket::raw(message.clone())),
                    );
                }
                PluginAction::SendForm {
                    target_player,
                    form_id,
                    data,
                } => {
                    self.queue_targeted(
                        target_player,
                        OutgoingPacket::ModalFormRequest(ModalFormRequestPacket::new(
                            *form_id,
                            data.clone(),
                        )),
                    );
                }
                PluginAction::BroadcastMessage { message } => {
                    self.broadcast_text(message);
                }
                PluginAction::ConsoleMessage { message } => {
                    info!("[Plugin] {}", crate::logging::to_ansi(&message));
                }
                PluginAction::KickPlayer {
                    target_player,
                    reason,
                } => {
                    self.queue_targeted(
                        target_player,
                        OutgoingPacket::Disconnect(DisconnectPacket {
                            reason: 0,
                            skip_message: false,
                            message: Some(reason.clone()),
                        }),
                    );
                    if let Some(registry) = Some(&self.registry) {
                        registry.remove(target_player);
                    }
                }
                PluginAction::Teleport {
                    target_player,
                    x,
                    y,
                    z,
                    world,
                    yaw,
                    pitch,
                } => {
                    if let Some(id) = self.session_id_for(target_player) {
                        let mut map = self.sessions.write();
                        if let Some(session) = map.get_mut(&id) {
                            if let Some(world) = world {
                                if !world.is_empty() {
                                    session.world = Arc::new(WorldState::new(
                                        world.clone(),
                                        Arc::clone(&session.generator),
                                    ));
                                }
                            }
                            // A portado de `syncTeleport`: el yaw/pitch
                            // Bedrock que trae la acción se conserva
                            // (normalizado en `teleport()`); sin ellos el
                            // jugador quedaba con la rotación anterior.
                            // Si la acción no trae yaw/pitch, se conservan
                            // los del jugador (la sesión no cambia rotación).
                            session.teleport(
                                *x,
                                *y,
                                *z,
                                yaw.map(|v| v as f32),
                                pitch.map(|v| v as f32),
                            );
                            registry_upsert(&self.registry, session);
                        }
                        self.drain_pending_broadcasts_locked(&mut map, id);
                    } else if let Some(mut player) = self.registry.get(target_player) {
                        // Virtual Java player (bridge): no Bedrock session,
                        // keep the shared snapshot so the bridge polls it
                        // and sends the Java position/teleport packet.
                        // A portado de `syncTeleport`: se conserva el
                        // yaw/pitch Bedrock de la acción cuando viene.
                        player.apply_position(
                            *x,
                            *y,
                            *z,
                            yaw.unwrap_or(player.yaw),
                            pitch.unwrap_or(player.pitch),
                        );
                        self.registry.upsert(player);
                        // Bedrock viewers see the teleport as a move.
                        self.poll_virtual_players();
                    }
                }
                PluginAction::SetBlock {
                    world,
                    x,
                    y,
                    z,
                    block_id,
                } => {
                    if !world.is_empty() && !world.eq_ignore_ascii_case(&self.world.name) {
                        continue;
                    }
                    // `set_block` enqueues the edit for both sync
                    // directions (Fase 1: Java `take_block_changes`; Fase
                    // 2: Bedrock broadcast queue). The Bedrock side is
                    // delivered by the `poll_block_changes` at the end of
                    // `apply_actions` as a single `UpdateBlockPacket`
                    // (0x15) per viewer holding the chunk — not by
                    // resending a whole `LevelChunk` as before.
                    debug!(
                        "[SetBlock] world {} at ({},{},{}) id={}",
                        world, x, y, z, block_id
                    );
                    let _ = self.world.set_block(*x, *y, *z, *block_id);
                }
                PluginAction::BroadcastLevelEvent {
                    event_id,
                    event_data,
                    x,
                    y,
                    z,
                } => {
                    // PM `World::broadcastPacketToViewers`: dig progress
                    // events go to every viewer holding the chunk.
                    self.broadcast_level_event(*event_id, *event_data, *x, *y, *z);
                }
                PluginAction::BroadcastSound {
                    sound,
                    extra_data,
                    x,
                    y,
                    z,
                } => {
                    // PM `World::addSound`: block place sounds reach every
                    // viewer holding the chunk, not only the placer.
                    self.broadcast_sound(sound, *extra_data, *x, *y, *z);
                }
                PluginAction::DispatchCommand { command, sender } => {
                    let plugins = self.plugin_manager();
                    let Some(plugins) = plugins else {
                        continue;
                    };
                    let sender = match sender {
                        Some(name) if !name.eq_ignore_ascii_case("CONSOLE") => {
                            match self.registry.get(name) {
                                Some(player) => CommandSender::Player(player),
                                None => CommandSender::Console,
                            }
                        }
                        _ => CommandSender::Console,
                    };
                    let _cmd_scope = crate::profiler::scope("plugin.command");
                    let ipc_started = std::time::Instant::now();
                    let res = plugins.execute_command_sync(&sender, command);
                    crate::metrics::ipc().record(ipc_started.elapsed());
                    match res {
                        Ok(Some(outcome)) => follow_up.extend(outcome.actions),
                        Ok(None) => debug!("Dispatched plugin command '{}' (unhandled)", command),
                        Err(error) => warn!("Dispatched command '{}' failed: {}", command, error),
                    }
                }
                PluginAction::SendTip {
                    target_player,
                    message,
                } => {
                    self.queue_targeted(
                        target_player,
                        OutgoingPacket::Text(text_with_type(TextPacket::TYPE_TIP, message)),
                    );
                }
                PluginAction::SendPopup {
                    target_player,
                    message,
                } => {
                    self.queue_targeted(
                        target_player,
                        OutgoingPacket::Text(text_with_type(TextPacket::TYPE_POPUP, message)),
                    );
                }
                PluginAction::SendTitle {
                    target_player,
                    title,
                    subtitle,
                    fade_in,
                    stay,
                    fade_out,
                } => {
                    if let Some(id) = self.session_id_for(target_player) {
                        if let Some(session) = self.sessions.write().get_mut(&id) {
                            session.pending_outgoing.push(OutgoingPacket::RawWire(
                                session.create_set_title_packet(
                                    2,
                                    title,
                                    *fade_in,
                                    *stay,
                                    *fade_out,
                                ),
                            ));
                            if !subtitle.is_empty() {
                                session.pending_outgoing.push(OutgoingPacket::RawWire(
                                    session.create_set_title_packet(
                                        3,
                                        subtitle,
                                        *fade_in,
                                        *stay,
                                        *fade_out,
                                    ),
                                ));
                            }
                        }
                    } else if let Some(vp) = self
                        .virtual_states
                        .write()
                        .get_mut(&target_player.to_lowercase())
                    {
                        vp.pending_titles.push(java_bridge::VirtualTitle {
                            kind: java_bridge::VirtualTitleKind::Title,
                            text: title.clone(),
                        });
                        if !subtitle.is_empty() {
                            vp.pending_titles.push(java_bridge::VirtualTitle {
                                kind: java_bridge::VirtualTitleKind::Subtitle,
                                text: subtitle.clone(),
                            });
                        }
                    }
                }
                PluginAction::BroadcastTip { message } => {
                    self.queue_all(OutgoingPacket::Text(text_with_type(
                        TextPacket::TYPE_TIP,
                        message,
                    )));
                }
                PluginAction::BroadcastPopup { message } => {
                    self.queue_all(OutgoingPacket::Text(text_with_type(
                        TextPacket::TYPE_POPUP,
                        message,
                    )));
                }
                PluginAction::BroadcastTitle {
                    title,
                    subtitle,
                    fade_in,
                    stay,
                    fade_out,
                } => {
                    let mut map = self.sessions.write();
                    for session in map.values_mut().filter(|session| session.joined) {
                        session.pending_outgoing.push(OutgoingPacket::RawWire(
                            session.create_set_title_packet(
                                2,
                                title,
                                *fade_in,
                                *stay,
                                *fade_out,
                            ),
                        ));
                        if !subtitle.is_empty() {
                            session.pending_outgoing.push(OutgoingPacket::RawWire(
                                session.create_set_title_packet(
                                    3,
                                    subtitle,
                                    *fade_in,
                                    *stay,
                                    *fade_out,
                                ),
                            ));
                        }
                    }
                    drop(map);
                    for vp in self.virtual_states.write().values_mut() {
                        vp.pending_titles.push(java_bridge::VirtualTitle {
                            kind: java_bridge::VirtualTitleKind::Title,
                            text: title.clone(),
                        });
                        if !subtitle.is_empty() {
                            vp.pending_titles.push(java_bridge::VirtualTitle {
                                kind: java_bridge::VirtualTitleKind::Subtitle,
                                text: subtitle.clone(),
                            });
                        }
                    }
                }
                PluginAction::SetGamemode {
                    target_player,
                    gamemode,
                } => {
                    let gamemode = *gamemode as i32;
                    if let Some(id) = self.session_id_for(target_player) {
                        let mut map = self.sessions.write();
                        if let Some(session) = map.get_mut(&id) {
                            session.gamemode = gamemode;
                            session.pending_outgoing.push(OutgoingPacket::SetPlayerGameType(
                                SetPlayerGameTypePacket::new(gamemode),
                            ));
                            let abilities = session.create_update_abilities_packet();
                            session.pending_outgoing.push(OutgoingPacket::RawWire(abilities));
                            registry_upsert(&self.registry, session);
                        }
                    } else {
                        if let Some(vp) = self
                            .virtual_states
                            .write()
                            .get_mut(&target_player.to_lowercase())
                        {
                            vp.gamemode = gamemode;
                            if gamemode != 1 {
                                vp.is_flying = false;
                            }
                        }
                        if let Some(mut player) = self.registry.get(target_player) {
                            player.gamemode = gamemode.max(0) as u32;
                            self.registry.upsert(player);
                        }
                    }
                }
                // ---- Fase A1 (Server+Player API): acceso Server/Player ----
                PluginAction::SetHealth {
                    target_player,
                    health,
                    max_health,
                } => {
                    if let Some(id) = self.session_id_for(target_player) {
                        let mut map = self.sessions.write();
                        if let Some(session) = map.get_mut(&id) {
                            if let Some(max) = max_health {
                                session.max_health = max.max(1.0);
                            }
                            if session.health > session.max_health && session.health > 0.0 {
                                // `Living::setMaxHealth` clamps current health.
                                session.health = session.max_health;
                            }
                            session.health = health.clamp(0.0, session.max_health);
                            if session.health <= 0.0 {
                                session.is_dead = true;
                            } else if session.is_dead && session.health > 0.0 {
                                session.is_dead = false;
                            }
                            session
                                .pending_outgoing
                                .push(OutgoingPacket::RawWire(set_health_wire(session.health)));
                            let attributes = session.create_update_attributes_packet();
                            session
                                .pending_outgoing
                                .push(OutgoingPacket::RawWire(attributes));
                            registry_upsert(&self.registry, session);
                        }
                    } else {
                        let mut states = self.virtual_states.write();
                        if let Some(vp) = states.get_mut(&target_player.to_lowercase()) {
                            if let Some(max) = max_health {
                                vp.max_health = max.max(1.0);
                            }
                            if vp.health > vp.max_health && vp.health > 0.0 {
                                vp.health = vp.max_health;
                            }
                            vp.health = health.clamp(0.0, vp.max_health);
                            if vp.health <= 0.0 {
                                vp.is_dead = true;
                            } else if vp.is_dead && vp.health > 0.0 {
                                vp.is_dead = false;
                            }
                            if let Some(mut ctx) = self.registry.get(&vp.name) {
                                vp.sync_vitals_into_context(&mut ctx);
                                drop(states);
                                self.registry.upsert(ctx);
                            }
                        }
                    }
                }
                PluginAction::SetXp {
                    target_player,
                    xp,
                    level,
                } => {
                    if let Some(id) = self.session_id_for(target_player) {
                        let mut map = self.sessions.write();
                        if let Some(session) = map.get_mut(&id) {
                            session.xp_progress = xp.clamp(0.0, 1.0);
                            if let Some(lvl) = level {
                                session.xp_level = (*lvl).max(0);
                            }
                            let attributes = session.create_update_attributes_packet();
                            session
                                .pending_outgoing
                                .push(OutgoingPacket::RawWire(attributes));
                        }
                    } else {
                        let mut states = self.virtual_states.write();
                        if let Some(vp) = states.get_mut(&target_player.to_lowercase()) {
                            vp.xp_progress = xp.clamp(0.0, 1.0);
                            if let Some(lvl) = level {
                                vp.xp_level = (*lvl).max(0);
                            }
                            if let Some(mut ctx) = self.registry.get(&vp.name) {
                                vp.sync_vitals_into_context(&mut ctx);
                                drop(states);
                                self.registry.upsert(ctx);
                            }
                        }
                    }
                }
                PluginAction::HidePlayer { viewer, target } => {
                    self.hide_player(viewer, target);
                }
                PluginAction::ShowPlayer { viewer, target } => {
                    self.show_player(viewer, target);
                }
                PluginAction::SendSubTitle {
                    target_player,
                    subtitle,
                } => {
                    self.queue_packet(
                        target_player,
                        OutgoingPacket::SetTitle(SetTitlePacket::subtitle(subtitle.clone())),
                    );
                }
                PluginAction::SendActionBar {
                    target_player,
                    message,
                } => {
                    self.queue_packet(
                        target_player,
                        OutgoingPacket::SetTitle(SetTitlePacket::action_bar_message(
                            message.clone(),
                        )),
                    );
                }
                PluginAction::SetScoreboard {
                    target_player,
                    scoreboard,
                } => {
                    let board = Scoreboard::from_data(scoreboard);
                    self.set_plugin_scoreboard(target_player, Some(board));
                }
                PluginAction::RemoveScoreboard { target_player } => {
                    // An explicit empty board masks the global default:
                    // removing must not resurrect it on the next poll.
                    self.set_plugin_scoreboard(target_player, Some(Scoreboard::default()));
                }
                // apiBossBar: PHP owns the full `BossBar`/
                // `DiverseBossBar` object; Rust diffs it against the
                // stored copy and queues Bedrock `BossEventPacket`
                // (0x4A) + Java `boss_bar` deltas.
                PluginAction::SetBossBar { bossbar } => {
                    self.bossbar_apply_data(bossbar);
                }
                PluginAction::RemoveBossBar { boss_id } => {
                    self.bossbar_destroy(*boss_id);
                }
            }
        }

        if !follow_up.is_empty() {
            let nested = self.apply_actions(&follow_up, depth + 1);
            follow_up.extend(nested);
        }

        // Fase 2: forward every queued block change (Bedrock breaks via
        // `PluginAction::SetBlock` above, plus Java edits made through the
        // `world.set_block` host call since the last poll) to Bedrock
        // viewers as `UpdateBlockPacket`s. Polling here, once per
        // `apply_actions`, is what makes the `dispatch_webrtc_packet` /
        // plugin-tick paths deliver in the same dispatch; a no-change
        // poll is an empty drain plus an empty session scan.
        self.poll_block_changes();

        let actions_total = actions_started.elapsed();
        // A slow `apply_actions` is either one pathological action (addressed
        // by the debug string) or many cheap ones (the count gives that away).
        if actions_total > std::time::Duration::from_millis(20) {
            match &slow_action {
                Some((elapsed, label)) => warn!(
                    "[lag-slow] actions={} total={:.1}ms slowest={:.1}ms: {}",
                    actions.len(),
                    Self::ms(actions_total),
                    Self::ms(*elapsed),
                    label
                ),
                None => warn!(
                    "[lag-slow] actions={} total={:.1}ms, none over 5ms",
                    actions.len(),
                    Self::ms(actions_total)
                ),
            }
        }

        follow_up
    }

    /// Milliseconds for the `[lag-slow]` lines.
    fn ms(duration: std::time::Duration) -> f64 {
        (duration.as_secs_f64() * 10000.0).round() / 10.0
    }

    /// Runs a native command from the server console.
    ///
    /// Returns the feedback lines to print when the command is native, or
    /// `None` when it is not, so the caller can try plugin commands.
    pub fn execute_console_command(&self, line: &str) -> Option<Vec<String>> {
        let mut source = CommandSource::console(self.world.time());
        source.world_seed = self.world.seed();
        source.world_spawn = {
            let (x, y, z) = self.world.spawn();
            (x as f64, y as f64, z as f64)
        };
        source.plugins = self
            .plugin_manager()
            .map(|manager| manager.load_order())
            .unwrap_or_default();
        source.tps = self.tps();
        source.permissions = Some(Arc::clone(&self.permissions));
        let players = self.online_players_snapshot();

        let output = crate::command::handle_command(line, &source, &players)?;
        self.apply_command_actions(&output.actions);
        Some(output.feedback)
    }

    /// Public alias of [`Self::online_players_snapshot`] for the Java
    /// chat router (`crates/server-core/src/chat.rs`).
    pub fn online_players_snapshot_public(&self) -> Vec<OnlinePlayer> {
        self.online_players_snapshot()
    }

    /// Authoritative list of players in the world: live Bedrock sessions
    /// plus every virtual (Java bridge) entry in the shared registry, so
    /// console `/list` counts Procatin0-like players too.
    fn online_players_snapshot(&self) -> Vec<OnlinePlayer> {
        use std::collections::HashSet;
        let mut seen: HashSet<String> = HashSet::new();
        let mut players: Vec<OnlinePlayer> = self
            .sessions
            .read()
            .values()
            .filter(|session| session.joined)
            .map(|session| {
                seen.insert(session.username.to_lowercase());
                OnlinePlayer {
                    name: session.username.clone(),
                    display_name: session.username.clone(),
                    position: (
                        session.position.x as f64,
                        session.position.y as f64,
                        session.position.z as f64,
                    ),
                    gamemode: session.gamemode,
                }
            })
            .collect();
        for entry in self.registry.all() {
            if seen.insert(entry.name.to_lowercase()) {
                players.push(OnlinePlayer {
                    display_name: java_bridge::display::bedrock_view_display_name(
                        &entry.name,
                        entry.is_virtual,
                    ),
                    name: entry.name,
                    position: (entry.x, entry.y, entry.z),
                    gamemode: entry.gamemode as i32,
                });
            }
        }
        players
    }

    /// Applies the side effects of native commands against the live sessions.
    pub fn apply_command_actions(&self, actions: &[CommandAction]) {
        for action in actions {
            match action {
                CommandAction::SetGamemode {
                    target,
                    gamemode,
                    message,
                    notify,
                } => {
                    if let Some(session_id) = self.session_id_for(target) {
                        let mut map = self.sessions.write();
                        let Some(session) = map.get_mut(&session_id) else {
                            continue;
                        };
                        session.gamemode = *gamemode;
                        if *gamemode != 1 {
                            session.is_flying = false;
                        }
                        session.pending_outgoing.push(OutgoingPacket::SetPlayerGameType(
                            SetPlayerGameTypePacket::new(*gamemode),
                        ));
                        let abilities = session.create_update_abilities_packet();
                        session.pending_outgoing.push(OutgoingPacket::RawWire(abilities));
                        registry_upsert(&self.registry, session);
                    } else if let Some(mut player) = self.registry.get(target) {
                        // Virtual Java player (bridge): no Bedrock session.
                        // Update both VirtualPlayerState and registry snapshot.
                        if let Some(vp) = self
                            .virtual_states
                            .write()
                            .get_mut(&target.to_lowercase())
                        {
                            vp.gamemode = *gamemode;
                            if *gamemode != 1 {
                                vp.is_flying = false;
                            }
                        }
                        player.gamemode = (*gamemode).max(0) as u32;
                        self.registry.upsert(player);
                    } else {
                        continue;
                    }
                    // Paper broadcasts verified command changes to operators and
                    // tells the affected player; PocketMine only messages the
                    // source, so the broadcast is additive parity.
                    self.broadcast_command_message(notify, message);
                    if !target.eq_ignore_ascii_case(notify) {
                        let changed = crate::command::lang::GAMEMODE_CHANGED.replace(
                            "{%0}",
                            crate::command::gamemode_translatable(*gamemode),
                        );
                        self.queue_packet(target, OutgoingPacket::Text(TextPacket::raw(&changed)));
                    }
                }
                CommandAction::Teleport { target, position, yaw, pitch } => {
                    self.teleport_player(target, position.0, position.1, position.2, *yaw, *pitch);
                }
                CommandAction::TeleportToSpawn { target } => {
                    let (spawn_x, spawn_y, spawn_z) = self.world.spawn();
                    self.teleport_player(
                        target,
                        spawn_x as f64 + 0.5,
                        spawn_y as f64,
                        spawn_z as f64 + 0.5,
                        None,
                        None,
                    );
                }
                CommandAction::Broadcast { message } => self.broadcast_text(message),
                CommandAction::TpsBar { target, notify } => self.toggle_tps_bar(target, notify),
                CommandAction::Message { target, message } => self.queue_packet(
                    target,
                    OutgoingPacket::Text(TextPacket::raw(message.clone())),
                ),
                CommandAction::Kick { target, reason } => {
                    self.queue_packet(
                        target,
                        OutgoingPacket::Disconnect(DisconnectPacket {
                            reason: 0,
                            skip_message: false,
                            message: Some(reason.clone()),
                        }),
                    );
                    debug!("Kicked {}: {}", target, crate::logging::to_ansi(reason));
                }
                CommandAction::SendTitle { target, action } => {
                    let packet = match action {
                        TitleAction::Clear => SetTitlePacket::clear_title(),
                        TitleAction::Reset => SetTitlePacket::reset_title_options(),
                        TitleAction::Title(text) => SetTitlePacket::title(text.clone()),
                        TitleAction::Subtitle(text) => SetTitlePacket::subtitle(text.clone()),
                        TitleAction::ActionBar(text) => {
                            SetTitlePacket::action_bar_message(text.clone())
                        }
                        TitleAction::Times {
                            fade_in,
                            stay,
                            fade_out,
                        } => SetTitlePacket::set_animation_times(*fade_in, *stay, *fade_out),
                    };
                    self.queue_packet(target, OutgoingPacket::SetTitle(packet));
                }
                CommandAction::Scoreboard { target, operation } => {
                    self.apply_scoreboard_operation(target, operation);
                }
                CommandAction::Transfer {
                    target,
                    address,
                    port,
                } => {
                    // `NetworkSession::transfer()` sends the packet and closes
                    // the session without a disconnect screen.
                    self.queue_packet(
                        target,
                        OutgoingPacket::Transfer(TransferPacket::new(
                            address.clone(),
                            *port,
                            false,
                        )),
                    );
                    if let Some(session_id) = self.session_id_for(target) {
                        if let Some(session) = self.sessions.write().get_mut(&session_id) {
                            session.state = SessionState::Disconnected;
                        }
                    }
                }
                CommandAction::SetTime(ticks) => {
                    let time = self.world.set_time(*ticks);
                    self.broadcast_time(time);
                }
                CommandAction::AddTime(ticks) => {
                    let time = self.world.add_time(*ticks);
                    self.broadcast_time(time);
                }
                CommandAction::SetWeather {
                    state,
                    duration_ticks,
                } => {
                    self.world.set_weather(state.as_i32());
                    for event_id in state.level_events() {
                        self.queue_all(OutgoingPacket::RawWire(level_event_wire(
                            *event_id,
                            *duration_ticks,
                        )));
                    }
                }
                CommandAction::Summon {
                    entity,
                    position,
                    yaw,
                    pitch,
                    name_tag,
                } => {
                    // `/summon`: `World::addEntity()` of the requested type.
                    self.world.spawn_mob_configured(
                        entity,
                        Vector3f::new(position.0, position.1, position.2),
                        *yaw,
                        *pitch,
                        Some(name_tag.as_str()),
                    );
                }
                CommandAction::SetWorldSpawn { x, y, z } => {
                    self.world.set_spawn(*x, *y, *z);
                    let position = BlockPos::new(*x, *y, *z);
                    self.queue_all(OutgoingPacket::SetSpawnPosition(
                        SetSpawnPositionPacket::new_player_spawn(position, 0),
                    ));
                }
                CommandAction::Kill {
                    target,
                    message,
                    broadcast,
                    notify,
                } => {
                    if let Some(session_id) = self.session_id_for(target) {
                        {
                            let mut map = self.sessions.write();
                            let Some(session) = map.get_mut(&session_id) else {
                                continue;
                            };
                            session.kill_player();
                            registry_upsert(&self.registry, session);
                        }
                        if *broadcast {
                            self.broadcast_command_message(notify, message);
                        }
                    } else {
                        let mut states = self.virtual_states.write();
                        let Some(vp) = states.get_mut(&target.to_lowercase()) else {
                            continue;
                        };
                        vp.kill();
                        if let Some(mut ctx) = self.registry.get(&vp.name) {
                            vp.sync_vitals_into_context(&mut ctx);
                            drop(states);
                            self.registry.upsert(ctx);
                        }
                        if *broadcast {
                            self.broadcast_command_message(notify, message);
                        }
                    }
                }
                CommandAction::Give {
                    target,
                    network_id,
                    meta,
                    count,
                    nbt,
                    message,
                    notify,
                } => {
                    let mut stack = ItemStack::new(*network_id, *count);
                    stack.meta = *meta;
                    stack.nbt = nbt.clone();
                    let leftover = if let Some(session_id) = self.session_id_for(target) {
                        let mut map = self.sessions.write();
                        let Some(session) = map.get_mut(&session_id) else {
                            continue;
                        };
                        let leftover = session.inventory.add_item(&stack);
                        session.sync_inventory();
                        leftover
                    } else {
                        let (leftover, pname, inv_snap) = {
                            let mut states = self.virtual_states.write();
                            let Some(vp) = states.get_mut(&target.to_lowercase()) else {
                                continue;
                            };
                            let leftover = vp.inventory.add_item(&stack);
                            vp.bump_player_inv();
                            (
                                leftover,
                                vp.name.clone(),
                                Self::inventory_snapshot(&vp.inventory),
                            )
                        };
                        self.registry.publish_inventory(&pname, inv_snap);
                        leftover
                    };
                    if leftover > 0 {
                        // PocketMine drops the overflow too ("TODO: overflow").
                        warn!("{} items did not fit in {}'s inventory", leftover, target);
                    }
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::ClearInventory {
                    target,
                    item,
                    max_count,
                    notify,
                } => {
                    let filter = item.map(|(network_id, meta)| {
                        let mut stack = ItemStack::new(network_id, 1);
                        stack.meta = meta;
                        stack
                    });
                    let (count, counted_only, name) = if let Some(session_id) =
                        self.session_id_for(target)
                    {
                        let mut map = self.sessions.write();
                        let Some(session) = map.get_mut(&session_id) else {
                            continue;
                        };
                        let (count, counted_only) =
                            session.inventory.clear_matching(filter.as_ref(), *max_count);
                        if !counted_only && count > 0 {
                            session.sync_inventory();
                        }
                        (count, counted_only, session.username.clone())
                    } else {
                        let (count, counted_only, name, inv_snap) = {
                            let mut states = self.virtual_states.write();
                            let Some(vp) = states.get_mut(&target.to_lowercase()) else {
                                continue;
                            };
                            let (count, counted_only) =
                                vp.inventory.clear_matching(filter.as_ref(), *max_count);
                            if !counted_only && count > 0 {
                                vp.bump_player_inv();
                            }
                            (
                                count,
                                counted_only,
                                vp.name.clone(),
                                (!counted_only && count > 0)
                                    .then(|| Self::inventory_snapshot(&vp.inventory)),
                            )
                        };
                        if let Some(inv) = inv_snap {
                            self.registry.publish_inventory(&name, inv);
                        }
                        (count, counted_only, name)
                    };

                    let count_text = count.to_string();
                    if counted_only {
                        if count > 0 {
                            self.notify_sender(
                                notify,
                                &crate::command::fill_template(
                                    crate::command::lang::CLEAR_TESTING,
                                    &[&name, &count_text],
                                ),
                            );
                        } else {
                            self.notify_sender(
                                notify,
                                &crate::command::red(crate::command::fill_template(
                                    crate::command::lang::CLEAR_FAILURE_NO_ITEMS,
                                    &[&name],
                                )),
                            );
                        }
                    } else if count > 0 {
                        self.broadcast_command_message(
                            notify,
                            &crate::command::fill_template(
                                crate::command::lang::CLEAR_SUCCESS,
                                &[&name, &count_text],
                            ),
                        );
                    } else {
                        self.notify_sender(
                            notify,
                            &crate::command::red(crate::command::fill_template(
                                crate::command::lang::CLEAR_FAILURE_NO_ITEMS,
                                &[&name],
                            )),
                        );
                    }
                }
                CommandAction::SaveAll { message, notify } => {
                    self.broadcast_command_message(notify, message);
                    let started = std::time::Instant::now();
                    if let Err(error) = self.save_all() {
                        warn!("Could not save the server: {}", error);
                    }
                    let elapsed = started.elapsed().as_secs_f64();
                    let success = crate::command::lang::SAVE_SUCCESS
                        .replace("{%0}", &format_seconds(elapsed));
                    self.broadcast_command_message(notify, &success);
                }
                CommandAction::SetAutoSave {
                    enabled,
                    message,
                    notify,
                } => {
                    self.auto_save
                        .store(*enabled, std::sync::atomic::Ordering::SeqCst);
                    // `SaveOnCommand`/`SaveOffCommand` persist `auto-save`.
                    self.persist_server_property(
                        "auto-save",
                        if *enabled { "on" } else { "off" },
                    );
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::BanName {
                    name,
                    reason,
                    message,
                    notify,
                } => {
                    self.access.ban_name(name, reason);
                    let kick_message = if reason.is_empty() {
                        crate::command::lang::DISCONNECT_BAN_NOREASON.to_string()
                    } else {
                        crate::command::lang::DISCONNECT_BAN.replace("{%reason}", reason)
                    };
                    self.kick_player(name, &kick_message);
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::BanIp {
                    ip,
                    reason,
                    message,
                    notify,
                } => {
                    self.access.ban_ip(ip, reason);
                    let kick_message = if reason.is_empty() {
                        crate::command::lang::DISCONNECT_BAN_IP.to_string()
                    } else {
                        crate::command::lang::DISCONNECT_BAN.replace("{%reason}", reason)
                    };
                    self.kick_ip(ip, &kick_message);
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::BanIpPlayer {
                    player,
                    reason,
                    notify,
                } => {
                    let Some(session_id) = self.session_id_for(player) else {
                        continue;
                    };
                    let ip = {
                        let map = self.sessions.read();
                        map.get(&session_id)
                            .map(|session| session.client_addr.ip().to_string())
                    };
                    let Some(ip) = ip else {
                        continue;
                    };
                    self.access.ban_ip(&ip, reason);
                    let kick_message = if reason.is_empty() {
                        crate::command::lang::DISCONNECT_BAN_IP.to_string()
                    } else {
                        crate::command::lang::DISCONNECT_BAN.replace("{%reason}", reason)
                    };
                    self.kick_ip(&ip, &kick_message);
                    let message = crate::command::lang::BANIP_SUCCESS_PLAYERS
                        .replace("{%0}", &ip)
                        .replace("{%1}", player);
                    self.broadcast_command_message(notify, &message);
                }
                CommandAction::UnbanName {
                    name,
                    message,
                    notify,
                } => {
                    self.access.pardon_name(name);
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::UnbanIp {
                    ip,
                    message,
                    notify,
                } => {
                    self.access.pardon_ip(ip);
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::SetWhitelist {
                    enabled,
                    message,
                    notify,
                } => {
                    self.access.set_whitelist_enabled(*enabled);
                    // `WhitelistCommand` persists the `white-list` property.
                    self.persist_server_property(
                        "white-list",
                        if *enabled { "on" } else { "off" },
                    );
                    if *enabled {
                        self.kick_non_whitelisted();
                    }
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::WhitelistReload { notify } => {
                    self.access.reload_whitelist();
                    if self.access.whitelist_enabled() {
                        self.kick_non_whitelisted();
                    }
                    self.broadcast_command_message(
                        notify,
                        crate::command::lang::WHITELIST_RELOADED,
                    );
                }
                CommandAction::AddWhitelist {
                    name,
                    message,
                    notify,
                } => {
                    self.access.add_whitelist(name);
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::RemoveWhitelist {
                    name,
                    message,
                    notify,
                } => {
                    self.access.remove_whitelist(name);
                    if !self.access.is_whitelisted(name) {
                        self.kick_player(
                            name,
                            &crate::command::lang::DISCONNECT_KICK.replace(
                                "{%reason}",
                                crate::command::lang::DISCONNECT_WHITELISTED,
                            ),
                        );
                    }
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::StopServer { message, notify } => {
                    self.broadcast_command_message(notify, message);
                    self.request_stop();
                }
                CommandAction::SetSpawnPoint {
                    target,
                    position,
                    message,
                    notify,
                } => {
                    if let Some(session_id) = self.session_id_for(target) {
                        if let Some(session) = self.sessions.write().get_mut(&session_id) {
                            session.spawn_point = Some(*position);
                        }
                        self.queue_packet(
                            target,
                            OutgoingPacket::SetSpawnPosition(
                                SetSpawnPositionPacket::new_player_spawn(
                                    BlockPos::new(
                                        position.0.floor() as i32,
                                        position.1.floor() as i32,
                                        position.2.floor() as i32,
                                    ),
                                    0,
                                ),
                            ),
                        );
                    } else {
                        let mut states = self.virtual_states.write();
                        let Some(vp) = states.get_mut(&target.to_lowercase()) else {
                            continue;
                        };
                        vp.spawn_point = Some(*position);
                        if let Some(mut ctx) = self.registry.get(&vp.name) {
                            vp.sync_vitals_into_context(&mut ctx);
                            drop(states);
                            self.registry.upsert(ctx);
                        }
                    }
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::SetDefaultGamemode(gamemode) => {
                    self.default_gamemode
                        .store(*gamemode, std::sync::atomic::Ordering::Relaxed);
                }
                CommandAction::SetDifficulty {
                    difficulty,
                    message,
                    notify,
                } => {
                    self.world.set_difficulty(*difficulty);
                    self.queue_all(OutgoingPacket::RawWire(set_difficulty_wire(
                        *difficulty as u32,
                    )));
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::SetOp { target, op } => {
                    let key = target.to_lowercase();
                    let names = {
                        let mut ops = self.ops.write();
                        if *op {
                            ops.insert(key.clone());
                        } else {
                            ops.remove(&key);
                        }
                        let mut names: Vec<String> = ops.iter().cloned().collect();
                        names.sort();
                        names
                    };
                    let mut contents = names.join("\n");
                    if !contents.is_empty() {
                        contents.push('\n');
                    }
                    if let Err(error) = std::fs::write("ops.txt", contents) {
                        warn!("Could not persist ops.txt: {}", error);
                    }
                    if let Some(mut player) = self.registry.get(target) {
                        player.is_op = *op;
                        self.registry.upsert(player);
                    }
                }
                CommandAction::SetTimeRunning {
                    running,
                    message,
                    notify,
                } => {
                    if *running {
                        self.world.start_time();
                    } else {
                        self.world.stop_time();
                    }
                    // Snap every client to the (now frozen / resumed)
                    // time immediately; the periodic `tick_world_time`
                    // broadcast would otherwise take up to 1 s, and a
                    // frozen client would keep drifting locally.
                    self.broadcast_time(self.world.time());
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::ApplyEffect {
                    target,
                    effect,
                    duration_secs,
                    amplifier,
                    particles,
                    remove,
                    message,
                    notify,
                } => {
                    if let Some(session_id) = self.session_id_for(target) {
                        let mut map = self.sessions.write();
                        if let Some(session) = map.get_mut(&session_id) {
                            if *remove {
                                if effect.is_empty() {
                                    session.clear_potion_effects();
                                } else if let Some(id) = effects::effect_id(effect) {
                                    session.remove_potion_effect(id);
                                }
                            } else if let Some(id) = effects::effect_id(effect) {
                                let duration = duration_secs
                                    .map(|secs| secs.saturating_mul(20))
                                    .unwrap_or(i32::MAX);
                                let potion = PotionEffect {
                                    id,
                                    duration,
                                    amplifier: (*amplifier).clamp(0, 255) as u8,
                                    // Bedrock `particles` is the inverse of PM's
                                    // `particles` command argument.
                                    visible: !particles,
                                };
                                session.add_potion_effect(potion);
                            }
                            registry_upsert(&self.registry, session);
                        }
                    } else {
                        debug!("Effect {} on virtual player {} is not supported", effect, target);
                    }
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::Enchant {
                    target,
                    enchantment,
                    level,
                    message,
                    notify,
                } => {
                    // Inventory enchantment NBT path is not implemented;
                    // log the request (session owns the inventory).
                    debug!("Enchant {} lvl {} on {}", enchantment, level, target);
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::AddXp {
                    target,
                    amount,
                    is_levels,
                    message,
                    notify,
                } => {
                    if let Some(session_id) = self.session_id_for(target) {
                        let mut map = self.sessions.write();
                        if let Some(session) = map.get_mut(&session_id) {
                            if *is_levels {
                                session.xp_level =
                                    session.xp_level.saturating_add(*amount).clamp(0, 24791);
                            } else {
                                crate::survival::add_xp_points(
                                    &mut session.xp_level,
                                    &mut session.xp_progress,
                                    *amount,
                                );
                            }
                            let attributes = session.create_update_attributes_packet();
                            session
                                .pending_outgoing
                                .push(OutgoingPacket::RawWire(attributes));
                            registry_upsert(&self.registry, session);
                        }
                    } else {
                        let mut states = self.virtual_states.write();
                        if let Some(vp) = states.get_mut(&target.to_lowercase()) {
                            if *is_levels {
                                vp.xp_level = vp.xp_level.saturating_add(*amount).clamp(0, 24791);
                            } else {
                                crate::survival::add_xp_points(
                                    &mut vp.xp_level,
                                    &mut vp.xp_progress,
                                    *amount,
                                );
                            }
                            if let Some(mut ctx) = self.registry.get(&vp.name) {
                                vp.sync_vitals_into_context(&mut ctx);
                                drop(states);
                                self.registry.upsert(ctx);
                            }
                        }
                    }
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::SpawnParticle {
                    name,
                    position,
                    delta,
                    count,
                    data,
                    message,
                } => {
                    debug!(
                        "Particle {} x{} at ({:.1},{:.1},{:.1}) delta ({:.1},{:.1},{:.1}) data={:?}",
                        name, count, position.0, position.1, position.2, delta.0, delta.1, delta.2, data
                    );
                    // The sender already got the success line as feedback;
                    // particles have no broadcast in PM either.
                    let _ = message;
                }
                CommandAction::Timings {
                    mode,
                    message,
                    notify,
                } => {
                    debug!("Timings mode: {}", mode);
                    self.broadcast_command_message(notify, message);
                }
                CommandAction::GarbageCollect { notify } => {
                    // Chunk/entity unload counting needs the world manager;
                    // report zeroes honestly until then.
                    debug!("Garbage collection requested by {}", notify);
                    self.notify_sender(
                        notify,
                        &crate::command::fill_named(
                            crate::command::lang::GC_CHUNKS,
                            &[("chunksCollected", "0")],
                        ),
                    );
                    self.notify_sender(
                        notify,
                        &crate::command::fill_named(
                            crate::command::lang::GC_ENTITIES,
                            &[("entitiesCollected", "0")],
                        ),
                    );
                    self.notify_sender(
                        notify,
                        &crate::command::fill_named(
                            crate::command::lang::GC_CYCLES,
                            &[("cyclesCollected", "0")],
                        ),
                    );
                    self.notify_sender(
                        notify,
                        &crate::command::fill_named(
                            crate::command::lang::GC_MEMORY_FREED,
                            &[("memoryFreed", "0.00")],
                        ),
                    );
                }
                CommandAction::DumpMemory { path } => {
                    let default_path = format!("memory_dumps/{}.txt", time_now_for_dump());
                    let output = path.clone().unwrap_or(default_path);
                    let _ = std::fs::create_dir_all(
                        std::path::Path::new(&output).parent().unwrap_or(std::path::Path::new(".")),
                    );
                    let body = format!(
                        "Axolotl-PM memory dump\nsessions: {}\nworld: {}\n",
                        self.session_count(),
                        self.world.name
                    );
                    if let Err(error) = std::fs::write(&output, body) {
                        warn!("Could not write memory dump to {}: {}", output, error);
                    } else {
                        debug!("Memory dump written to {}", output);
                    }
                }
            }
        }
    }

    /// Moves an online player and streams the chunks around the destination.
    fn teleport_player(
        &self,
        name: &str,
        x: f64,
        y: f64,
        z: f64,
        yaw: Option<f32>,
        pitch: Option<f32>,
    ) -> bool {
        if let Some(session_id) = self.session_id_for(name) {
            let mut map = self.sessions.write();
            let Some(session) = map.get_mut(&session_id) else {
                return false;
            };
            session.teleport(x, y, z, yaw, pitch);
            registry_upsert(&self.registry, session);
            self.drain_pending_broadcasts_locked(&mut map, session_id);
            return true;
        }
        // Virtual Java player (bridge): no Bedrock session. Keep the shared
        // registry snapshot in sync so the bridge polls it (via `player.get`)
        // and sends the Java position/teleport packet to the client.
        if let Some(mut player) = self.registry.get(name) {
            player.apply_position(
                x,
                y,
                z,
                yaw.map(|v| v as f64).unwrap_or(player.yaw),
                pitch.map(|v| v as f64).unwrap_or(player.pitch),
            );
            self.registry.upsert(player);
            // Bedrock viewers see the teleport as a `MoveActorAbsolute`.
            self.poll_virtual_players();
            return true;
        }
        false
    }

    fn broadcast_time(&self, time: i32) {
        self.last_time_broadcast
            .store(time, std::sync::atomic::Ordering::Relaxed);
        self.time_tick_counter
            .store(0, std::sync::atomic::Ordering::Relaxed);
        self.queue_all(OutgoingPacket::RawWire(set_time_wire(time)));
    }

    /// Advances the world clock by one tick and broadcasts `SetTime`
    /// to joined Bedrock sessions every
    /// [`TIME_BROADCAST_INTERVAL_TICKS`] ticks (1 s), or immediately
    /// when the time jumped by more than that interval since the last
    /// broadcast (`/time set`/`add` via a plugin/`world.set_time`
    /// host call, which does not go through `broadcast_time`).
    ///
    /// Called once per server tick from `main.rs`. Returns the
    /// current world time. The Java bridge polls the same
    /// `WorldState::time()` (via `world.get_time`) in its own tick,
    /// so both platforms share this single clock and stay synced:
    /// `/time set 6000` on Bedrock reaches Java within one Java tick
    /// (jump detection there) and vice versa.
    /// Hands the world the feet positions of every joined player so pressure
    /// plates can see who is standing on them (`World::$players` in the
    /// reference; a plate rechecks its own bounding box against them).
    fn publish_player_positions(&self) {
        let positions: Vec<(f32, f32, f32)> = {
            let map = self.sessions.read();
            map.values()
                .filter(|session| session.joined)
                .map(|session| (session.position.x, session.position.y, session.position.z))
                .collect()
        };
        self.world.set_player_positions(positions);
    }

    pub fn tick_world_time(&self) -> i32 {
        let time = self.world.tick();
        let elapsed = self
            .time_tick_counter
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        let last = self
            .last_time_broadcast
            .load(std::sync::atomic::Ordering::Relaxed);
        let jumped = last >= 0 && (time - last).abs() > TIME_BROADCAST_INTERVAL_TICKS;
        if elapsed >= TIME_BROADCAST_INTERVAL_TICKS || jumped {
            self.broadcast_time(time);
        }
        time
    }

    /// Random-tick pass over the simulation area of every in-game player
    /// (`World::actuallyDoTick()` -> `LevelChunk::randomTick()`).
    ///
    /// Bedrock's `simulation-distance` ([`crate::random_tick::SIMULATION_DISTANCE`]
    /// chunks) bounds the ticking set; columns nobody streamed are skipped by
    /// [`WorldState::random_tick`], so this never generates a column on the
    /// tick path and a server with no players ticks nothing. Returns how many
    /// blocks reacted.
    fn tick_random_blocks(&self) -> usize {
        let radius = crate::random_tick::SIMULATION_DISTANCE;
        let mut chunks: Vec<(i32, i32)> = Vec::new();
        let mut seen: HashSet<(i32, i32)> = HashSet::new();
        {
            let sessions = self.sessions.read();
            for session in sessions.values() {
                if session.state != SessionState::InGame || !session.terrain_ready {
                    continue;
                }
                let center_x = (session.position.x / 16.0).floor() as i32;
                let center_z = (session.position.z / 16.0).floor() as i32;
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        let chunk = (center_x + dx, center_z + dz);
                        if seen.insert(chunk) {
                            chunks.push(chunk);
                        }
                    }
                }
            }
        }
        if chunks.is_empty() {
            return 0;
        }
        self.world.random_tick(&chunks)
    }

    /// Current central tick number (0 before the first [`SessionManager::tick`]).
    pub fn current_tick(&self) -> u64 {
        self.tick_count.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The one Bedrock-side tick, driven by the central 20 TPS clock in
    /// `main.rs`.
    ///
    /// This is the *only* server tick: there is no second Tokio interval
    /// for Bedrock anymore (the old 20 Hz flush sidecar and the old Java
    /// `run_arc` interval are gone). `main.rs` calls this once per 50 ms
    /// and then drives the Java connector with the same tick number
    /// (`JavaServer::tick_at`), so both platforms mutate state on the
    /// same pulse.
    ///
    /// What runs here is state mutation and envelope queueing only — no
    /// socket I/O and no blocking IPC:
    /// - the world clock ([`SessionManager::tick_world_time`]: `SetTime`
    ///   is queued as `RawWire` envelope, not sent),
    /// - Fase 2 block forwarding ([`SessionManager::poll_block_changes`]:
    ///   Java `world.set_block` edits reach Bedrock viewers as
    ///   `UpdateBlockPacket`, queued in `pending_outgoing`),
    /// - virtual-player sync ([`SessionManager::poll_virtual_players`]:
    ///   Java registry moves/spawns become `MoveActorAbsolute` /
    ///   `AddPlayer` envelopes for Bedrock viewers),
    /// - chunk streaming ([`SessionManager::drive_chunk_requests`]:
    ///   `Player::doChunkRequests`, exactly `NetworkSession::tick()`'s
    ///   per-tick call in the reference — up to
    ///   `CHUNK_SENDING_PER_TICK` `LevelChunk`s per eligible session,
    ///   queued in `pending_outgoing`).
    ///
    /// Chunk streaming deliberately does *not* run in
    /// `dispatch_webrtc_packet` any more: it used to, so a client that
    /// sent nothing after `RequestChunkRadius` (Bedrock sits in
    /// "Locating/Generating the world" until it sees terrain and sends
    /// no `0x71`/`0x90`) stalled the stream after the first 4 chunks.
    /// There is also no prespawn-timeout spawn: PocketMine simply awaits
    /// `RequestChunkRadius` and the terrain-ready chunks.
    ///
    /// Envelopes sit in `pending_outgoing` until the transport flushes
    /// them: `main.rs`' tick loop calls
    /// [`SessionManager::drain_pending_outgoing_bytes`] right after this
    /// tick (the `NetworkSession::flushGamePacketQueue()` half of the
    /// reference tick) and writes the encoded batches to each peer's
    /// WebRTC data channel, so a slow network never stalls the clock.
    /// `dispatch_webrtc_packet` still drains `pending_outgoing` on its
    /// way through, so anything queued between ticks also goes out on
    /// the next inbound batch. Plugin IPC (`tick_sync`) is deliberately
    /// *not* here: `main.rs` queues the tick on a sidecar that
    /// `spawn_blocking`s it, exactly like the chunk prefetch.
    /// PM `World::broadcastPacketToViewers($blockPos, $packet)` for
    /// `LevelEventPacket` dig events: queue the raw wire for every joined
    /// session holding the block's chunk — same recipient rule as
    /// [`Self::broadcast_block_change_ref`]. Returns recipients count.
    /// `World::addSound()` for a non-actor sound: one `LevelSoundEventPacket`
    /// (0x7B) to every session that holds the chunk.
    pub(crate) fn broadcast_sound(
        &self,
        sound: &str,
        extra_data: i32,
        x: i32,
        y: i32,
        z: i32,
    ) -> usize {
        // PM plays the core's block sounds at the block centre.
        self.broadcast_sound_at(
            sound,
            extra_data,
            x as f32 + 0.5,
            y as f32 + 0.5,
            z as f32 + 0.5,
        )
    }

    /// `World::addSound()` at the exact `Vector3` a plugin passed
    /// (`LevelSoundEventPacket` at `x`/`y`/`z`, no block-centre offset).
    pub(crate) fn broadcast_sound_at(
        &self,
        sound: &str,
        extra_data: i32,
        x: f32,
        y: f32,
        z: f32,
    ) -> usize {
        self.broadcast_sound_at_to(sound, extra_data, x, y, z, &[])
    }

    /// [`Self::broadcast_sound_at`] restricted to `player_names` (empty =
    /// every viewer of the block's chunk, PM's `getViewersForPosition()`).
    pub(crate) fn broadcast_sound_at_to(
        &self,
        sound: &str,
        extra_data: i32,
        x: f32,
        y: f32,
        z: f32,
        player_names: &[String],
    ) -> usize {
        let chunk = ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);
        let mut wire = Vec::with_capacity(32);
        {
            let mut writer = Writer::new();
            writer.write_var_u32(LEVEL_SOUND_EVENT_PACKET_ID);
            wire.extend_from_slice(&writer.into_bytes());
        }
        wire.extend_from_slice(&level_sound_event_wire(sound, x, y, z, extra_data));
        let mut map = self.sessions.write();
        let mut recipients = 0usize;
        for session in map.values_mut() {
            if !session.joined || !session.sent_chunks.contains(&chunk) {
                continue;
            }
            if !player_names.is_empty()
                && !player_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&session.username))
            {
                continue;
            }
            session
                .pending_outgoing
                .push(OutgoingPacket::RawWire(wire.clone()));
            recipients += 1;
        }
        recipients
    }

    pub(crate) fn broadcast_level_event(
        &self,
        event_id: i32,
        event_data: i32,
        x: i32,
        y: i32,
        z: i32,
    ) -> usize {
        self.broadcast_level_event_at(event_id, event_data, x as f32, y as f32, z as f32)
    }

    /// `broadcast_level_event` for the fractional positions PocketMine passes
    /// to `World::addParticle()`/`World::addSound()` (block centre, +0.5).
    pub(crate) fn broadcast_level_event_at(
        &self,
        event_id: i32,
        event_data: i32,
        x: f32,
        y: f32,
        z: f32,
    ) -> usize {
        self.broadcast_level_event_at_to(event_id, event_data, x, y, z, &[])
    }

    /// [`Self::broadcast_level_event_at`] restricted to `player_names`
    /// (empty = every viewer of the block's chunk).
    pub(crate) fn broadcast_level_event_at_to(
        &self,
        event_id: i32,
        event_data: i32,
        x: f32,
        y: f32,
        z: f32,
        player_names: &[String],
    ) -> usize {
        let chunk = ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);
        // `RawWire` carries the packet id inside the buffer (same convention
        // as [`update_block_wire`]); the crate helper emits the payload only.
        let mut wire = Vec::with_capacity(16);
        {
            let mut writer = Writer::new();
            writer.write_var_u32(LEVEL_EVENT_PACKET_ID);
            wire.extend_from_slice(&writer.into_bytes());
        }
        wire.extend_from_slice(&level_packet_wire_at(event_id, event_data, x, y, z));
        let mut map = self.sessions.write();
        let mut recipients = 0usize;
        for session in map.values_mut() {
            if !session.joined || !session.sent_chunks.contains(&chunk) {
                continue;
            }
            if !player_names.is_empty()
                && !player_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&session.username))
            {
                continue;
            }
            session
                .pending_outgoing
                .push(OutgoingPacket::RawWire(wire.clone()));
            recipients += 1;
        }
        drop(map);
        if recipients > 0 {
            debug!(
                "level_event: id={} data={} at ({},{},{}) recipients={}",
                event_id, event_data, x, y, z, recipients
            );
        }
        recipients
    }

    /// Per-tick PM `SurvivalBlockBreakHandler::update()` (Player.php:1564
    /// runs it every server tick while spawned). The handler never breaks
    /// the block itself: it accumulates server-driven dig progress, and the
    /// digger's client forecasts the final break via `PREDICT_DESTROY_BLOCK`
    /// (`CREATIVE_PLAYER_DESTROY_BLOCK` needs no handling for the same
    /// reason). Drops on distance > `maxPlayerDistance`² and at completion,
    /// each drop broadcasting `LevelEvent::BLOCK_STOP_BREAK` (the PM
    /// handler's `__destruct`).
    pub fn update_break_handlers(&self) {
        let mut stops: Vec<(i32, i32, i32)> = Vec::new();
        let mut completed: Vec<(
            u64,
            String,
            i32,
            i32,
            i32,
            String,
            i32,
            ItemStack,
        )> = Vec::new();
        {
            let mut map = self.sessions.write();
            for session in map.values_mut() {
                if !session.joined || session.state != SessionState::InGame {
                    continue;
                }
                let Some(handler) = session.break_handler.as_mut() else {
                    continue;
                };
                // PM: position.distanceSquared(block + 0.5) >
                // maxPlayerDistance ** 2 stops the dig.
                let center = (
                    handler.pos.0 as f32 + 0.5,
                    handler.pos.1 as f32 + 0.5,
                    handler.pos.2 as f32 + 0.5,
                );
                let pos = session.position;
                let dist2 = (pos.x - center.0).powi(2)
                    + (pos.y - center.1).powi(2)
                    + (pos.z - center.2).powi(2);
                if dist2 > (handler.max_player_distance as f32).powi(2) {
                    let (x, y, z) = handler.pos;
                    session.break_handler = None;
                    debug!("break handler dropped: player walked away from ({},{},{})", x, y, z);
                    stops.push((x, y, z));
                    continue;
                }
                handler.break_progress += handler.break_speed;
                handler.fx_ticker += 1;
                if handler.break_progress < 1.0 {
                    continue;
                }
                // progress >= 1.0: PM `update()` returns false and `Player`
                // drops the handler. PM waits for the client's
                // `PREDICT_DESTROY_BLOCK`; this port breaks the block here
                // too (server-authoritative, like BDS in server-auth
                // breaking) so the world converges even if the client's
                // prediction never arrives. A later `PREDICT_DESTROY` for
                // the same position is a no-op (`set_block` sees AIR).
                let (x, y, z) = handler.pos;
                let world_name = session.world.name.clone();
                let username = session.username.clone();
                let gamemode = session.gamemode;
                let held_item = session.inventory.held_item();
                let session_id = session.session_id;
                session.break_handler = None;
                debug!("break handler complete: ({},{},{}) breaking server-side", x, y, z);
                completed.push((session_id, world_name, x, y, z, username, gamemode, held_item));
                stops.push((x, y, z));
            }
        }
        for (x, y, z) in stops {
            self.broadcast_level_event(LEVEL_EVENT_BLOCK_STOP_BREAK, 0, x, y, z);
        }
        // Authoritative edit: `set_block` enqueues for both sync consumers
        // (Bedrock broadcast queue + Java `take_block_changes`), so the
        // other clients converge from the next `poll_block_changes` pass.
        for (session_id, world_name, x, y, z, username, gamemode, held_item) in completed {
            if world_name.is_empty() || world_name.eq_ignore_ascii_case(&self.world.name) {
                let broken = self.world.block_at(x, y, z);
                if gamemode == 2
                    || gamemode == 3
                    || (gamemode == 0 && crate::survival::block_hardness(broken).is_none())
                {
                    continue;
                }
                if self.world.set_block(x, y, z, AIR) && gamemode == 0 && broken != AIR {
                    let tool = crate::block_info::BreakTool::from_item(&held_item);
                    self.world
                        .drop_block_item(x, y, z, broken, &tool, &username);
                    let xp_seed = (session_id)
                        ^ ((x as u64).wrapping_mul(0x9E37_79B1))
                        ^ ((y as u64).wrapping_mul(0x85EB_CA77))
                        ^ (z as u64);
                    let xp = crate::survival::ore_break_xp(broken, &held_item, xp_seed);
                    if xp > 0 {
                        self.world.spawn_experience_orb(
                            Vector3f::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5),
                            xp,
                        );
                    }
                    let mut map = self.sessions.write();
                    if let Some(session) = map.get_mut(&session_id) {
                        session.damage_held_tool_for_block(broken);
                        session.add_exhaustion(0.005);
                    }
                }
            }
        }
    }

    /// Ticks per-player survival timers, drowning/lava/fire/cactus/void hazards,
    /// natural food regeneration, starvation, open-furnace UI syncing, and PvP hits.
    fn tick_players_survival(&self) {
        use bedrock_protocol::packets::container_set_data::{
            PROPERTY_FURNACE_REMAINING_FUEL, PROPERTY_FURNACE_SMELT_PROGRESS,
            PROPERTY_FURNACE_TOTAL_FUEL,
        };
        use bedrock_world::block_states;
        use php_plugin_bridge::events::CAUSE_ENTITY_ATTACK;

        let mut pvp_hits: Vec<(u64, String, Vec<u8>, (f32, f32, f32), f32, serde_json::Value)> =
            Vec::new();
        let mut to_upsert: Vec<PlayerContext> = Vec::new();
        {
            let mut map = self.sessions.write();
            for session in map.values_mut() {
                if !session.joined || session.state != SessionState::InGame {
                    continue;
                }
                for (target_runtime, dmg) in std::mem::take(&mut session.survival.pending_player_attacks) {
                    pvp_hits.push((
                        target_runtime,
                        session.username.clone(),
                        session.entity_runtime_id.to_le_bytes().to_vec(),
                        session.position_tuple(),
                        dmg,
                        session.player_entity_json(),
                    ));
                }
                if session.survival.hurt_ticks > 0 {
                    session.survival.hurt_ticks -= 1;
                }
                if session.is_dead {
                    continue;
                }
                session.tick_potion_effects();
                if session.is_dead {
                    continue;
                }

                // Sync active furnace/blast-furnace/smoker viewer progress bars & slots.
                if let Some(ref open) = session.open_container {
                    if matches!(open.kind.as_str(), "furnace" | "blast_furnace" | "smoker") {
                        let pos = open.position;
                        let win_id = open.window_id;
                        if let Some(state) = self.world.furnace_state(pos) {
                            let cook = state.cook_time.max(1);
                            let scaled_prog = (state.smelt_progress * 200) / cook;
                            let triple = (scaled_prog, state.remaining_fuel, state.total_fuel);
                            if session.survival.last_furnace_sync != Some(triple) {
                                session.survival.last_furnace_sync = Some(triple);
                                session.pending_outgoing.push(OutgoingPacket::RawWire(
                                    crate::packets_wire::container_set_data_wire(
                                        win_id,
                                        PROPERTY_FURNACE_SMELT_PROGRESS,
                                        scaled_prog,
                                    ),
                                ));
                                session.pending_outgoing.push(OutgoingPacket::RawWire(
                                    crate::packets_wire::container_set_data_wire(
                                        win_id,
                                        PROPERTY_FURNACE_REMAINING_FUEL,
                                        state.remaining_fuel,
                                    ),
                                ));
                                session.pending_outgoing.push(OutgoingPacket::RawWire(
                                    crate::packets_wire::container_set_data_wire(
                                        win_id,
                                        PROPERTY_FURNACE_TOTAL_FUEL,
                                        state.total_fuel,
                                    ),
                                ));
                            }
                        }
                        let live_slots = self.world.container_slots(pos, 3);
                        let changed = session
                            .inventory
                            .block_container()
                            .map(|c| c.slots != live_slots)
                            .unwrap_or(false);
                        if changed {
                            for (idx, item) in live_slots.iter().enumerate() {
                                session.inventory.set_window_slot(
                                    u32::from(win_id),
                                    idx as u32,
                                    item.clone(),
                                );
                            }
                            session.pending_outgoing.push(OutgoingPacket::RawWire(
                                crate::packets_wire::inventory_content_wire(
                                    u32::from(win_id),
                                    &live_slots,
                                ),
                            ));
                        }
                    }
                } else {
                    session.survival.last_furnace_sync = None;
                }

                if session.is_dead || session.gamemode == 1 || session.gamemode == 3 {
                    continue;
                }

                let bx = session.position.x.floor() as i32;
                let feet_y = (session.position.y + 0.1).floor() as i32;
                let eye_y = (session.position.y + 1.62).floor() as i32;
                let bz = session.position.z.floor() as i32;
                let feet_name = block_states::state_name(self.world.block_at(bx, feet_y, bz))
                    .unwrap_or("air");
                let eye_name = block_states::state_name(self.world.block_at(bx, eye_y, bz))
                    .unwrap_or("air");

                let difficulty = self.world.difficulty();
                let tick_now = self.tick_count.load(std::sync::atomic::Ordering::Relaxed);
                let step = crate::survival::step_environment_tick(
                    &mut session.survival,
                    session.position.y,
                    WORLD_MIN_Y,
                    feet_name,
                    eye_name,
                    tick_now,
                    difficulty,
                    session.gamemode,
                    &mut session.health,
                    session.max_health,
                    &mut session.food,
                    &mut session.saturation,
                    &mut session.air,
                );
                if step.air_changed {
                    let meta_wire = {
                        let pkt = SetActorDataPacket::new(
                            session.entity_runtime_id,
                            vec![
                                MetadataEntry::new(7, MetadataValue::Short(session.air)),
                                MetadataEntry::new(42, MetadataValue::Short(session.air)),
                            ],
                            bedrock_protocol::PropertySyncData::empty(),
                            0,
                        );
                        let mut writer = Writer::new();
                        writer.write_var_u32(SetActorDataPacket::PACKET_ID);
                        pkt.encode_payload(&mut writer);
                        writer.into_bytes().to_vec()
                    };
                    session
                        .pending_outgoing
                        .push(OutgoingPacket::RawWire(meta_wire));
                }
                if step.vitals_changed {
                    session
                        .pending_outgoing
                        .push(OutgoingPacket::RawWire(set_health_wire(session.health)));
                    session.pending_outgoing.push(OutgoingPacket::RawWire(
                        session.create_update_attributes_packet(),
                    ));
                }
                if step.exhaustion_to_add > 0.0 {
                    session.add_exhaustion(step.exhaustion_to_add);
                }
                for &(dmg, cause) in step.damages_slice() {
                    if !session.is_dead {
                        session.damage_player_caused(dmg, cause, None);
                    }
                }
                to_upsert.push(session.player_context());
            }

            // Virtual (Java bridge) survival & furnace tick + cross-platform PvP!
            let difficulty = self.world.difficulty();
            let tick_now = self.tick_count.load(std::sync::atomic::Ordering::Relaxed);
            let mut virtual_pvp_hits: Vec<(u64, String, f32)> = Vec::new();
            {
                let mut states = self.virtual_states.write();
                for vp in states.values_mut() {
                    vp.tick_open_furnace(&self.world);
                    if vp.survival.hurt_ticks > 0 {
                        vp.survival.hurt_ticks -= 1;
                    }
                    if vp.is_dead {
                        if let Some(mut ctx) = self.registry.get(&vp.name) {
                            vp.sync_vitals_into_context(&mut ctx);
                            to_upsert.push(ctx);
                        }
                        continue;
                    }
                    let bx = vp.x.floor() as i32;
                    let feet_y = (vp.y + 0.1).floor() as i32;
                    let eye_y = (vp.y + 1.62).floor() as i32;
                    let bz = vp.z.floor() as i32;
                    let feet_name = block_states::state_name(self.world.block_at(bx, feet_y, bz))
                        .unwrap_or("air");
                    let eye_name = block_states::state_name(self.world.block_at(bx, eye_y, bz))
                        .unwrap_or("air");
                    let step = crate::survival::step_environment_tick(
                        &mut vp.survival,
                        vp.y as f32,
                        WORLD_MIN_Y,
                        feet_name,
                        eye_name,
                        tick_now,
                        difficulty,
                        vp.gamemode,
                        &mut vp.health,
                        vp.max_health,
                        &mut vp.food,
                        &mut vp.saturation,
                        &mut vp.air,
                    );
                    if step.exhaustion_to_add > 0.0 {
                        crate::survival::consume_exhaustion(
                            &mut vp.survival,
                            &mut vp.food,
                            &mut vp.saturation,
                            difficulty,
                            vp.is_dead,
                            vp.gamemode,
                            step.exhaustion_to_add,
                        );
                    }
                    for &(dmg, cause) in step.damages_slice() {
                        self.apply_virtual_damage(vp, dmg, cause, None);
                    }
                    if let Some(mut ctx) = self.registry.get(&vp.name) {
                        vp.sync_vitals_into_context(&mut ctx);
                        to_upsert.push(ctx);
                    }
                }
            }

            // Apply queued PvP hits to Bedrock or Virtual Java targets.
            // `pvp=false` blocks player-vs-player damage; mobs are unaffected.
            let pvp_enabled = self.pvp();
            for (target_runtime, attacker_name, _id_bytes, attacker_pos, damage, attacker_json) in pvp_hits {
                let mut hit_bedrock = false;
                for target in map.values_mut() {
                    if target.entity_runtime_id == target_runtime && !target.is_dead && target.joined {
                        hit_bedrock = true;
                        if !pvp_enabled {
                            break;
                        }
                        // PM `canInteract(getLocation(), 8)` from the attacker's
                        // eye; the target position is only known here because
                        // players are not world entities.
                        let eye = Vector3f::new(
                            attacker_pos.0,
                            attacker_pos.1 + EYE_HEIGHT,
                            attacker_pos.2,
                        );
                        if !can_reach_position(eye, target.position) {
                            break;
                        }
                        if target.damage_player_caused(
                            damage,
                            CAUSE_ENTITY_ATTACK,
                            Some(attacker_json.clone()),
                        ) {
                            target.knock_back_from(attacker_pos, 0.4);
                        }
                        break;
                    }
                }
                if !hit_bedrock && pvp_enabled {
                    virtual_pvp_hits.push((target_runtime, attacker_name, damage));
                }
            }
            if !virtual_pvp_hits.is_empty() {
                let mut states = self.virtual_states.write();
                for (target_runtime, attacker_name, damage) in virtual_pvp_hits {
                    if let Some(vp) = states.values_mut().find(|v| v.runtime_id == target_runtime) {
                        if vp.name.eq_ignore_ascii_case(&attacker_name) {
                            continue;
                        }
                        if self.apply_virtual_damage(
                            vp,
                            damage,
                            CAUSE_ENTITY_ATTACK,
                            Some(&attacker_name),
                        ) > 0.0 {
                            if let Some(mut ctx) = self.registry.get(&vp.name) {
                                vp.sync_vitals_into_context(&mut ctx);
                                to_upsert.push(ctx);
                            }
                        }
                    }
                }
            }
        }
        for ctx in to_upsert {
            self.registry.upsert(ctx);
        }
        // Java-player death messages were queued while the session map was
        // locked; broadcast them now that it is released.
        let virtual_death_messages: Vec<String> =
            std::mem::take(&mut *self.virtual_death_messages.lock());
        for message in virtual_death_messages {
            self.broadcast_text(&message);
        }
    }

    pub fn tick(&self) -> TickReport {
        // Mark this synchronous body as tick work: `/profiler` keeps tick time
        // apart from packet-dispatch and async work, so percentages and the
        // unattributed share only ever refer to the tick.
        let _tick_thread = crate::profiler::tick_thread();
        // Root of the per-tick section tree `/profiler` reports on. Every phase
        // below opens a child scope; a phase without one is charged to the root.
        let _tick_scope = crate::profiler::scope("tick");
        let tick = self
            .tick_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        // Pressure plates read the players of this world; the snapshot must be
        // in place before the world ticks redstone.
        {
            let _scope = crate::profiler::scope("tick.players");
            self.publish_player_positions();
        }
        let world_time = {
            let _scope = crate::profiler::scope("tick.world_time");
            self.tick_world_time()
        };
        // Sounds produced by scheduled block updates, e.g. a button releasing
        // itself (`onScheduledUpdate` -> `World::addSound`).
        {
            let _scope = crate::profiler::scope("tick.sounds");
            for (sound, extra_data, x, y, z) in self.world.take_pending_sounds() {
                self.broadcast_sound(&sound, extra_data, x, y, z);
            }
            // `World::addSound()` from PHP (`world.add_sound`): exact position.
            for (sound, extra_data, x, y, z) in self.world.take_pending_sounds_at() {
                self.broadcast_sound_at(&sound, extra_data, x, y, z);
            }
        }
        // Dig handlers first: a completed dig edits the world, and the
        // broadcast poll below must ship that edit in this same tick.
        {
            let _scope = crate::profiler::scope("tick.break_handlers");
            self.update_break_handlers();
        }
        // `Projectile::onHitEntity()` on mobs: the world only queues the hit,
        // so the event is decided here, before `tick_entities()` applies
        // damage, death and loot.
        {
            let _scope = crate::profiler::scope("tick.projectile_damage");
            self.apply_pending_projectile_damage();
        }
        // `PlayerInventory` de los plugins: aplica lo que encolaron en el tick
        // anterior y republica los snapshots una vez por segundo para que PHP
        // vea también los cambios del cliente.
        {
            let _scope = crate::profiler::scope("tick.plugin_inventory");
            self.apply_pending_inventory_edits();
            if tick % 20 == 0 {
                self.publish_inventories();
            }
        }
        // `World::actuallyDoTick()` -> entity ticks: falling blocks move a cell
        // per tick and turn back into blocks on landing, so run them before
        // the broadcast poll ships this tick's edits. Each entity opens its own
        // `entity.<type>` scope inside `tick_entities`.
        let landed = {
            let _scope = crate::profiler::scope("tick.entities");
            self.world.tick_entities()
        };
        // `minecraft:behavior.look_at_player`: after the entity tick (so the
        // body yaw is already this tick's) and before `sync_entities`, so the
        // new head yaw ships in this tick's move packet.
        {
            let _scope = crate::profiler::scope("tick.entity_ai");
            self.world.look_at_nearest_players();
        }
        // `Living::onDeath()`/`attack()` actor events (death and hurt
        // animations) produced by the entity tick.
        {
            let _scope = crate::profiler::scope("tick.entity_events");
            self.apply_entity_events();
            // `Projectile::onHitEntity()` against players (mobs are resolved by
            // the world tick) and `Explosion::explodeB()` player damage.
            self.apply_projectile_hits();
            self.apply_explosions();
            self.apply_firework_blasts();
        }
        {
            let _scope = crate::profiler::scope("tick.survival");
            self.tick_players_survival();
        }
        // Pociones arrojadizas que impactaron en un bloque y pulsos de las
        // nubes de pociones persistentes. Se aplican después del tick de
        // supervivencia para que el efecto recién añadido no pierda un tick.
        {
            let _scope = crate::profiler::scope("tick.potions");
            self.apply_pending_potion_splashes();
            self.apply_cloud_pulses();
        }
        // `WorldSaveEvent`/`SpawnChangeEvent`/`WorldDifficultyChangeEvent`
        // queued by host calls and commands (see `dispatch_world_events`).
        {
            let _scope = crate::profiler::scope("tick.world_events");
            self.dispatch_world_events();
        }
        // `WorldSoundEvent`/`WorldParticleEvent` for the effects PHP queued in
        // `world.add_sound`/`world.add_particle`; the survivors are broadcast
        // in this same tick.
        {
            let _scope = crate::profiler::scope("tick.world_effects");
            self.dispatch_world_effects();
        }
        // `World::addSound()` / `addParticle()` level events queued by the
        // world itself (e.g. `AnvilFallSound` when an anvil lands).
        // `World::addSound()`/`addParticle()` take a `Vector3`: the block
        // centre, not the cell corner.
        {
            let _scope = crate::profiler::scope("tick.level_events");
            for (event_id, event_data, x, y, z) in self.world.take_pending_level_events() {
                self.broadcast_level_event_at(
                    event_id,
                    event_data,
                    x as f32 + 0.5,
                    y as f32 + 0.5,
                    z as f32 + 0.5,
                );
            }
            // `World::addParticle()` from PHP (`world.add_particle`).
            for (event_id, event_data, x, y, z) in self.world.take_pending_level_events_at() {
                self.broadcast_level_event_at(event_id, event_data, x, y, z);
            }
        }
        {
            let _scope = crate::profiler::scope("tick.block_damage");
            self.apply_falling_block_damage(&landed);
            self.flush_actor_sounds();
        self.flush_emotes();
        self.flush_skins();
        }
        // `World::actuallyDoTick()` -> `LevelChunk::randomTick()`: grass
        // spread and decay, leaf decay, crop growth, saplings, sugar cane,
        // cactus and vines inside the simulation area. Runs before the
        // broadcast poll below so this tick's edits ship in the same tick.
        {
            let _scope = crate::profiler::scope("tick.random_blocks");
            self.tick_random_blocks();
        }
        // `World::actuallyDoTick()` -> `Entity::onUpdate()` for items/actors:
        // spawn, move and despawn them for every viewer.
        {
            let _scope = crate::profiler::scope("tick.sync_entities");
            self.sync_entities();
        }
        let block_changes = {
            let _scope = crate::profiler::scope("tick.block_changes");
            self.poll_block_changes()
        };
        let virtual_queued = {
            let _scope = crate::profiler::scope("tick.virtual_players");
            self.poll_virtual_players()
        };
        // `/tpsbar` refreshes once per second (`tick-interval: 20`).
        if tick % 20 == 0 {
            let _scope = crate::profiler::scope("tick.tpsbar");
            self.update_tps_bars();
        }
        let chunk_packets_queued = self.drive_chunk_requests();
        TickReport {
            tick,
            world_time,
            block_changes,
            virtual_queued,
            chunk_packets_queued,
            // Always 0: PocketMine has no prespawn-timeout spawn.
            prespawn_forced: 0,
        }
    }

    /// `NetworkSession::tick()` -> `Player::doChunkRequests()` for every
    /// session the reference would tick: `PreSpawn`/`InGame` with a view
    /// distance already received (`RequestChunkRadius` set it). Each
    /// [`PlayerSession::plan_chunk_requests`] pass queues its
    /// `NetworkChunkPublisherUpdate` (when an ordering pass runs) plus up
    /// to `CHUNK_SENDING_PER_TICK` `LevelChunk`s — and the terrain-ready
    /// `PLAYER_SPAWN` right after the threshold chunk — into that
    /// session's `pending_outgoing`, in queue order behind anything the
    /// tick already queued (`SetTime`, block forwards, virtual sync).
    ///
    /// Terrain generation never happens here: missing columns are requested
    /// from the shared `chunk_pipeline` and streamed on the tick after their
    /// payload lands in `WorldState`'s cache, so the tick thread never pays a
    /// generation cost and never holds `sessions.write()` while one runs.
    ///
    /// This runs on the central 50 ms clock (and in tests via
    /// [`SessionManager::tick`]), independently of inbound packets, so
    /// chunk streaming progresses while the client is still in
    /// "Locating/Generating the world" and sends nothing. Returns the
    /// total number of packets queued across all sessions. Sessions not
    /// eligible are skipped without touching `next_chunk_order_run`
    /// (`plan_chunk_requests` itself is a no-op for them, this guard just
    /// keeps the driver explicit).
    pub fn drive_chunk_requests(&self) -> usize {
        let started = std::time::Instant::now();
        let _scope = crate::profiler::scope("tick.chunk_stream");
        let queued = self.drive_chunk_requests_inner();
        self.lag.chunk_stream.record(started.elapsed());
        queued
    }

    fn drive_chunk_requests_inner(&self) -> usize {
        // 1) Ordering and selection under a short write lock. Bookkeeping only:
        //    no terrain work and no payload builds happen while this lock is
        //    held, so packet handlers (a break's particles/sound) are not
        //    delayed behind chunk streaming.
        let mut plans: Vec<(u64, ChunkRequestPlan)> = {
            let _scope = crate::profiler::scope("chunk.plan");
            let mut map = self.sessions.write();
            map.iter_mut()
                .filter(|(_, session)| session.wants_chunk_streaming())
                .map(|(id, session)| (*id, session.plan_chunk_requests()))
                .collect()
        };

        // 2) Build `LevelChunk`s outside every session lock, from payloads the
        //    pipeline already generated. Cold columns are requested for the
        //    shared queue and skipped this pass: they stream on a later tick.
        let mut requests: Vec<(i32, i32)> = Vec::new();
        {
            let _scope = crate::profiler::scope("chunk.packet");
            for (_, plan) in plans.iter_mut() {
                requests.extend(plan.prefetch.iter().copied());
                for &(cx, cz) in &plan.columns {
                    match self.world.cached_chunk_payload(cx, cz) {
                        Some((sub_chunk_count, payload)) => {
                            self.announce_chunk_load(cx, cz);
                            plan.ready.push((
                                cx,
                                cz,
                                LevelChunkPacket::new(
                                    cx,
                                    cz,
                                    0, // DimensionIds::OVERWORLD
                                    sub_chunk_count,
                                    None, // sub_chunk_request_limit
                                    false, // cache_enabled
                                    Vec::new(), // used_blob_hashes
                                    payload,
                                    false, // client_biome_update
                                ),
                            ));
                        }
                        None => requests.push((cx, cz)),
                    }
                }
            }
        }
        // One queue shared by warming and sending: the payload cache above is
        // its output, so the next pass finds exactly what the workers built.
        self.chunk_pipeline.request(&requests);

        // 3) Commit under a short write lock: queue the packets and advance
        //    the per-session streaming state.
        let mut queued = 0usize;
        {
            let _scope = crate::profiler::scope("chunk.commit");
            let mut map = self.sessions.write();
            for (id, plan) in plans {
                if let Some(session) = map.get_mut(&id) {
                    let out = session.commit_chunk_requests(plan);
                    queued += out.len();
                    session.pending_outgoing.extend(out);
                }
            }
        }
        queued
    }

    /// Generates `columns` synchronously into the payload cache.
    ///
    /// Test/bootstrap helper only: the tick path never generates, it requests
    /// columns from the shared pipeline and streams them once ready.
    pub fn warm_chunks(&self, columns: &[(i32, i32)]) {
        for &(cx, cz) in columns {
            self.world.chunk_payload(cx, cz);
        }
    }

    /// `NetworkSession::flushGamePacketQueue()` for every session:
    /// takes each session's `pending_outgoing` (everything the tick
    /// queued, chunks included), encodes it with
    /// [`SessionManager::encode_outgoing`] under that session's
    /// compression state (the same `0x8F` rule `dispatch_webrtc_packet`
    /// applies), and returns the encoded batches keyed by peer address
    /// for the caller (the `main.rs` tick loop) to write to each peer's
    /// WebRTC data channel.
    ///
    /// Taking under the session lock makes this exclusive with
    /// `dispatch_webrtc_packet`'s drain: a packet is encoded by exactly
    /// one of the two paths, never both. Sessions with an empty queue
    /// produce no entry.
    pub fn drain_pending_outgoing_bytes(&self) -> Vec<(SocketAddr, Vec<bytes::Bytes>)> {
        // Called from the tick loop (before and after `SessionManager::tick`),
        // so its encode cost is tick time even though it runs outside `tick`.
        let _tick_thread = crate::profiler::tick_thread();
        let started = std::time::Instant::now();
        let drained = self.drain_pending_outgoing_bytes_inner();
        self.lag.drain.record(started.elapsed());
        drained
    }

    fn drain_pending_outgoing_bytes_inner(&self) -> Vec<(SocketAddr, Vec<bytes::Bytes>)> {
        // Take the queues under the lock, encode/compress outside it: a
        // terrain chunk is ~62 KB and deflating it under `sessions.write()`
        // stalled every packet handler (and so every block break ack) for
        // milliseconds per batch.
        let taken: Vec<(SocketAddr, Vec<OutgoingPacket>, bool)> = {
            let mut map = self.sessions.write();
            map.values_mut()
                .filter(|session| !session.pending_outgoing.is_empty())
                .map(|session| {
                    let outgoing = std::mem::take(&mut session.pending_outgoing);
                    let compression_enabled = session.compression_enabled
                        || outgoing.iter().any(|packet| packet.packet_id() == 0x8F);
                    session.compression_enabled = compression_enabled;
                    (session.client_addr, outgoing, compression_enabled)
                })
                .collect()
        };
        let _encode_scope = crate::profiler::scope("net.encode");
        let mut drained = Vec::with_capacity(taken.len());
        for (peer, outgoing, compression_enabled) in taken {
            let bytes = self.encode_outgoing(outgoing, compression_enabled);
            if !bytes.is_empty() {
                drained.push((peer, bytes));
            }
        }
        drained
    }

    /// Resends a chunk to every session that already has it loaded.
    ///
    /// Kept as the `LevelChunk` fallback of
    /// [`SessionManager::broadcast_block_change`]: a whole chunk is only
    /// resent when the lightweight `UpdateBlockPacket` could not be
    /// delivered; the normal single-block path never resends a chunk.
    fn refresh_chunk_at(&self, x: i32, z: i32) -> usize {
        let chunk = (x >> 4, z >> 4);
        let mut map = self.sessions.write();
        let mut recipients = 0usize;
        for session in map.values_mut() {
            if !session.joined || !session.sent_chunks.contains(&chunk) {
                continue;
            }
            session.sent_chunks.remove(&chunk);
            session
                .pending_outgoing
                .push(OutgoingPacket::LevelChunk(session.create_chunk_packet(chunk.0, chunk.1)));
            recipients += 1;
        }
        recipients
    }

    /// Fase 2 (Java -> Bedrock): queues a single-block
    /// `UpdateBlockPacket` (0x15, [`UPDATE_BLOCK_PACKET_ID`]) for every
    /// joined Bedrock session that already has the affected chunk in view
    /// (`sent_chunks` contains `(x >> 4, z >> 4)`), via
    /// `OutgoingPacket::RawWire`. Sessions without that chunk get nothing:
    /// when they stream it, `chunk_payload` already includes the edit.
    ///
    /// Returns how many sessions received the packet. When nobody has the
    /// chunk there is no stale client to fix, so the `LevelChunk` fallback
    /// ([`SessionManager::refresh_chunk_at`], invoked by
    /// [`SessionManager::poll_block_changes`]) is a no-op by construction;
    /// a new viewer always gets a chunk generated from the edited world.
    pub fn broadcast_block_change(&self, x: i32, y: i32, z: i32, block_id: u32) -> usize {
        self.broadcast_block_change_ref(&BlockChange::new(x, y, z, block_id))
    }

    fn broadcast_block_change_ref(&self, change: &BlockChange) -> usize {
        let chunk = (change.x >> 4, change.z >> 4);
        let wire = update_block_wire(change.x, change.y, change.z, change.block_id);
        // Only the `UpdateBlock`: PM's `changedBlocks` flush never carries the
        // destroy particles. Whoever breaks the block broadcasts
        // `PARTICLE_DESTROY_BLOCK` itself (`Session::handle_block_actions` for a
        // Bedrock dig, `CoreHooks::break_block` for a Java one), exactly like
        // `World::useBreakOn`. Emitting it here as well sent the client two
        // particle bursts for the same block, one tick apart.
        let level_event_wire: Option<Vec<u8>> = None;
        let mut map = self.sessions.write();
        let mut recipients = 0usize;
        for session in map.values_mut() {
            if !session.joined || !session.sent_chunks.contains(&chunk) {
                continue;
            }
            session
                .pending_outgoing
                .push(OutgoingPacket::RawWire(wire.clone()));
            if let Some(ref le_wire) = level_event_wire {
                session
                    .pending_outgoing
                    .push(OutgoingPacket::RawWire(le_wire.clone()));
            }
            recipients += 1;
        }
        // Always log: `recipients=0` is the failure mode where the edit
        // exists but no viewer holds the chunk (nothing is sent, silently).
        tracing::debug!(
            "broadcast_block_change: x={} y={} z={} block_id={} chunk={:?} recipients={}",
            change.x, change.y, change.z, change.block_id, chunk, recipients
        );
        recipients
    }

    /// Fase 2 poll: drains the Bedrock broadcast queue
    /// ([`WorldState::take_broadcast_changes`]) and broadcasts every queued
    /// change as an `UpdateBlockPacket` (see
    /// [`SessionManager::broadcast_block_change`]). Changes with no viewer
    /// holding the chunk fall back to a `LevelChunk` refresh attempt
    /// ([`SessionManager::refresh_chunk_at`]), which is a no-op when, as
    /// usual, no session has that chunk yet.
    ///
    /// Returns the number of changes that reached at least one viewer.
    /// Safe to call when the queue is empty (the common case) and from the
    /// existing tick/message paths: `apply_actions` polls at its end (so a
    /// Bedrock break, a `PluginAction::SetBlock` or a core command is
    /// forwarded in the same dispatch), and `poll_prespawn_timeouts`
    /// polls them at the 20-tick cadence `main.rs` already drives — which
    /// is also how a Java edit made purely through the
    /// `world.set_block` host call (no plugin action) reaches Bedrock on
    /// the next tick/packet. The Java queue
    /// (`world.take_block_changes`) is independent and untouched here.
    pub fn poll_block_changes(&self) -> usize {
        let started = std::time::Instant::now();
        let delivered = self.poll_block_changes_inner();
        self.lag.poll.record(started.elapsed());
        delivered
    }

    fn poll_block_changes_inner(&self) -> usize {
        let changes = self.world.take_broadcast_changes();
        if !changes.is_empty() {
            tracing::debug!("poll_block_changes: drained {} changes", changes.len());
        }
        // `World::actuallyDoTick()` groups the edits per chunk and, above
        // `CHUNK_RESEND_THRESHOLD` edits in one column, resends the whole
        // `LevelChunk` instead of one `UpdateBlockPacket` per block. Same
        // final client state, dramatically fewer packets for a big cascade.
        let mut per_chunk: HashMap<(i32, i32), usize> = HashMap::new();
        for change in &changes {
            *per_chunk
                .entry((change.x >> 4, change.z >> 4))
                .or_insert(0) += 1;
        }
        let mut resent: HashSet<(i32, i32)> = HashSet::new();
        let mut delivered = 0usize;
        for change in &changes {
            let chunk = (change.x >> 4, change.z >> 4);
            if per_chunk.get(&chunk).copied().unwrap_or(0) > CHUNK_RESEND_THRESHOLD {
                // One resend per column, not one per edit.
                if resent.insert(chunk) {
                    delivered += self.refresh_chunk_at(change.x, change.z);
                }
                continue;
            }
            if self.broadcast_block_change_ref(change) > 0 {
                delivered += 1;
            } else {
                self.refresh_chunk_at(change.x, change.z);
            }
        }
        delivered
    }

    /// `FallingBlock::onHitGround()`: a falling anvil hurts the living entities
    /// it lands on by `min((round($fallDistance) - 1) * getFallDamagePerBlock(),
    /// getMaxFallDamage())`. Players are the only entities this server
    /// simulates, so they are the only victims.
    fn apply_falling_block_damage(&self, landed: &[crate::world_state::LandedBlock]) {
        if landed.is_empty() {
            return;
        }
        let mut map = self.sessions.write();
        for block in landed {
            let Some(name) = bedrock_world::block_states::state_name(block.block_id) else {
                continue;
            };
            let per_block = physics::fall_damage_per_block(name);
            if per_block <= 0.0 {
                continue;
            }
            let fallen_blocks = block.fall_distance.round() - 1.0;
            if fallen_blocks <= 0.0 {
                continue;
            }
            let damage = (fallen_blocks * per_block).min(physics::max_fall_damage(name));
            // `getCollidingEntities($this->getBoundingBox())`: the falling
            // block's 0.98-wide box at the landed cell.
            for session in map.values_mut() {
                if !session.joined || session.is_dead {
                    continue;
                }
                if (session.position.x - (block.x as f32 + 0.5)).abs() > 0.49
                    || (session.position.z - (block.z as f32 + 0.5)).abs() > 0.49
                    || session.position.y < block.y as f32
                    || session.position.y >= block.y as f32 + 0.98
                {
                    continue;
                }
                session.damage_player(damage);
            }
        }
    }

    /// `EntityDamageByEntityEvent` for the projectile hits queued by
    /// [`WorldState::tick_entities`].
    ///
    /// The shooter (if it is a player) is the damager, with
    /// `EntityDamageEvent::CAUSE_PROJECTILE`, like `Projectile::onHitEntity()`.
    fn apply_pending_projectile_damage(&self) {
        let pending = self.world.take_projectile_damage();
        if pending.is_empty() {
            return;
        }
        let Some(plugins) = self.plugins.read().clone() else {
            for hit in pending {
                self.world.damage_entity(hit.runtime_id, hit.damage);
            }
            return;
        };
        // Snapshot before dispatching: a PHP round-trip must not run while the
        // session map is locked.
        let shooters: std::collections::HashMap<u64, serde_json::Value> = {
            let sessions = self.sessions.read();
            sessions
                .values()
                .map(|session| {
                    (
                        session.entity_runtime_id,
                        serde_json::json!({
                            "unique_id": session.entity_unique_id,
                            "runtime_id": session.entity_runtime_id,
                            "type": "minecraft:player",
                            "x": session.position.x,
                            "y": session.position.y,
                            "z": session.position.z,
                            "name_tag": session.username,
                            "alive": !session.is_dead,
                        }),
                    )
                })
                .collect()
        };
        for hit in pending {
            let Some(target) = self.world.entity_by_id(hit.unique_id) else {
                continue;
            };
            // `Projectile::onHitEntity()`: the shooter is the damager and the
            // projectile is the child entity.
            let damager = shooters.get(&hit.owner_runtime_id).cloned();
            let child = hit
                .child
                .as_ref()
                .map(crate::plugin_host::entity_json);
            let Some(damage) = Self::damage_chain(
                &plugins,
                crate::plugin_host::entity_json(&target),
                CAUSE_PROJECTILE,
                hit.damage,
                damager,
                child,
            ) else {
                continue;
            };
            if damage <= 0.0 {
                continue;
            }
            self.world.damage_entity(hit.runtime_id, damage);
        }
    }

    /// Applies the inventory edits plugins queued through
    /// `inventory.set_slot` / `inventory.clear`, then resends every affected
    /// window (`InventoryContentPacket`) and republishes the snapshot.
    fn apply_pending_inventory_edits(&self) {
        let edits = self.registry.take_inventory_edits();
        if edits.is_empty() {
            return;
        }
        let mut sessions = self.sessions.write();
        let mut vstates = self.virtual_states.write();
        let mut touched: Vec<u64> = Vec::new();
        let mut touched_virtual: Vec<String> = Vec::new();
        for edit in edits {
            match edit {
                crate::plugin_host::InventoryEdit::SetSlot {
                    player,
                    window,
                    slot,
                    item,
                } => {
                    let mut matched = false;
                    for session in sessions.values_mut() {
                        if !session.username.eq_ignore_ascii_case(&player) {
                            continue;
                        }
                        if session.inventory.set_window_slot(window, slot, item.clone()) {
                            touched.push(session.session_id);
                        }
                        matched = true;
                        break;
                    }
                    if !matched {
                        let key = player.to_lowercase();
                        if let Some(vp) = vstates.get_mut(&key) {
                            if vp.inventory.set_window_slot(window, slot, item) {
                                vp.bump_player_inv();
                                touched_virtual.push(key);
                            }
                        }
                    }
                }
                crate::plugin_host::InventoryEdit::Clear { player } => {
                    let mut matched = false;
                    for session in sessions.values_mut() {
                        if !session.username.eq_ignore_ascii_case(&player) {
                            continue;
                        }
                        let _ = session.inventory.clear();
                        touched.push(session.session_id);
                        matched = true;
                        break;
                    }
                    if !matched {
                        let key = player.to_lowercase();
                        if let Some(vp) = vstates.get_mut(&key) {
                            let _ = vp.inventory.clear();
                            vp.bump_player_inv();
                            touched_virtual.push(key);
                        }
                    }
                }
            }
        }
        if touched.is_empty() && touched_virtual.is_empty() {
            return;
        }
        let mut snapshots = Vec::new();
        for session in sessions.values_mut() {
            if touched.contains(&session.session_id) {
                session.sync_inventory();
                snapshots.push((
                    session.username.clone(),
                    Self::inventory_snapshot(&session.inventory),
                ));
            }
        }
        for key in touched_virtual {
            if let Some(vp) = vstates.get(&key) {
                snapshots.push((vp.name.clone(), Self::inventory_snapshot(&vp.inventory)));
            }
        }
        drop(vstates);
        drop(sessions);
        for (name, windows) in snapshots {
            self.registry.publish_inventory(&name, windows);
        }
    }

    /// Republishes every online player's inventory.
    fn publish_inventories(&self) {
        let mut snapshots: Vec<(String, serde_json::Value)> = {
            let sessions = self.sessions.read();
            sessions
                .values()
                .map(|session| {
                    (
                        session.username.clone(),
                        Self::inventory_snapshot(&session.inventory),
                    )
                })
                .collect()
        };
        {
            let vstates = self.virtual_states.read();
            for vp in vstates.values() {
                snapshots.push((vp.name.clone(), Self::inventory_snapshot(&vp.inventory)));
            }
        }
        for (name, windows) in snapshots {
            self.registry.publish_inventory(&name, windows);
        }
    }

    /// `inventory.get` payload: one entry per modelled player window.
    fn inventory_snapshot(inventory: &crate::inventory::PlayerInventory) -> serde_json::Value {
        let windows: Vec<serde_json::Value> = inventory
            .windows()
            .into_iter()
            .map(|(window, items)| {
                serde_json::json!({
                    "window": window,
                    "slots": items
                        .iter()
                        .map(crate::plugin_host::item_json)
                        .collect::<Vec<_>>(),
                })
            })
            .collect();
        serde_json::Value::Array(windows)
    }

    /// Broadcasts the `ActorEventPacket`s the entity tick produced (hurt and
    /// death animations) to the entity's viewers, like
    /// `NetworkBroadcastUtils::broadcastEntityEvent()`.
    fn apply_entity_events(&self) -> usize {
        let events = self.world.take_entity_events();
        let mut map = self.sessions.write();
        let mut queued = 0usize;
        for event in events {
            let viewers = self
                .entity_views
                .read()
                .get(&event.unique_id)
                .map(|view| view.viewers.clone())
                .unwrap_or_default();
            let wire = actor_event_wire(event.runtime_id, event.event_id);
            for viewer_id in viewers {
                if let Some(viewer) = map.get_mut(&viewer_id) {
                    viewer
                        .pending_outgoing
                        .push(OutgoingPacket::RawWire(wire.clone()));
                    queued += 1;
                }
            }
        }
        // Player sessions are not world entities: their animation events are
        // queued on the player and broadcast here to `Player::$viewers`.
        let player_events: Vec<(u64, u64, u8)> = map
            .values_mut()
            .flat_map(|session| {
                let source_id = session.session_id;
                std::mem::take(&mut session.pending_viewer_events)
                    .into_iter()
                    .map(move |(runtime_id, event_id)| (source_id, runtime_id, event_id))
            })
            .collect();
        for (source_id, runtime_id, event_id) in player_events {
            let viewers = map
                .get(&source_id)
                .map(|session| session.viewers.clone())
                .unwrap_or_default();
            let wire = actor_event_wire(runtime_id, event_id);
            for viewer_id in viewers {
                if viewer_id == source_id {
                    continue;
                }
                if let Some(viewer) = map.get_mut(&viewer_id) {
                    if !viewer.can_see(source_id) {
                        continue;
                    }
                    viewer
                        .pending_outgoing
                        .push(OutgoingPacket::RawWire(wire.clone()));
                    queued += 1;
                }
            }
        }
        queued += self.dispatch_entity_lifecycle_events();
        queued
    }

    /// `EntitySpawnEvent` / `EntityDeathEvent` for the entities the world tick
    /// created or killed.
    ///
    /// PocketMine fires them from `World::addEntity()` and `Living::onDeath()`;
    /// here they are batched once per tick, after `tick_entities()` and before
    /// the network sync, because the world has no plugin manager.
    fn dispatch_entity_lifecycle_events(&self) -> usize {
        let Some(plugins) = self.plugins.read().clone() else {
            self.world.take_entity_spawns();
            self.world.take_entity_deaths();
            self.world.take_entity_despawns();
            return 0;
        };
        let mut dispatched = 0;
        for unique_id in self.world.take_entity_spawns() {
            if !plugins.has_listeners("EntitySpawnEvent") {
                continue;
            }
            let Some(entity) = self.world.entity_by_id(unique_id) else {
                continue;
            };
            let mut event = php_plugin_bridge::events::EntitySpawnEvent::new(
                crate::plugin_host::entity_json(&entity),
            );
            if let Err(error) = plugins.dispatch_event_sync(&mut event) {
                tracing::warn!("EntitySpawnEvent failed: {}", error);
                continue;
            }
            dispatched += 1;
        }
        for unique_id in self.world.take_entity_deaths() {
            if !plugins.has_listeners("EntityDeathEvent") {
                continue;
            }
            let Some(entity) = self.world.entity_by_id(unique_id) else {
                continue;
            };
            let drops: Vec<serde_json::Value> = entity
                .mob_loot()
                .into_iter()
                .map(|(name, min, max)| {
                    serde_json::json!({ "name": name, "min": min, "max": max })
                })
                .collect();
            let mut event = php_plugin_bridge::events::EntityDeathEvent::new(
                crate::plugin_host::entity_json(&entity),
                drops,
                entity.mob_xp(),
            );
            if let Err(error) = plugins.dispatch_event_sync(&mut event) {
                tracing::warn!("EntityDeathEvent failed: {}", error);
                continue;
            }
            dispatched += 1;
        }
        for entity in self.world.take_entity_despawns() {
            if !plugins.has_listeners("EntityDespawnEvent") {
                continue;
            }
            let mut event = php_plugin_bridge::events::EntityDespawnEvent::new(
                crate::plugin_host::entity_json(&entity),
            );
            if let Err(error) = plugins.dispatch_event_sync(&mut event) {
                tracing::warn!("EntityDespawnEvent failed: {}", error);
                continue;
            }
            dispatched += 1;
        }
        dispatched
    }

    /// `WorldSaveEvent`, `SpawnChangeEvent` and `WorldDifficultyChangeEvent`
    /// queued by the world (`WorldState::queue_world_event()`).
    ///
    /// PocketMine fires them from `World::save()`/`setSpawnLocation()`/
    /// `setDifficulty()`, but the world has no plugin manager here: host calls
    /// (PHP is blocked inside the call) and console commands run outside the
    /// dispatch, so the world queues them and the tick delivers them. All three
    /// are non-cancellable, so the deferral cannot change the outcome.
    fn dispatch_world_events(&self) -> usize {
        let queued = self.world.take_world_events();
        if queued.is_empty() {
            return 0;
        }
        let Some(plugins) = self.plugins.read().clone() else {
            return 0;
        };
        let mut dispatched = 0;
        for pending in queued {
            let name = match pending {
                crate::world_state::PendingWorldEvent::Saved => "WorldSaveEvent",
                crate::world_state::PendingWorldEvent::SpawnChanged { .. } => "SpawnChangeEvent",
                crate::world_state::PendingWorldEvent::DifficultyChanged { .. } => {
                    "WorldDifficultyChangeEvent"
                }
                crate::world_state::PendingWorldEvent::ChunkUnloaded { .. } => "ChunkUnloadEvent",
                crate::world_state::PendingWorldEvent::WorldInitialized => "WorldInitEvent",
                crate::world_state::PendingWorldEvent::WorldLoaded => "WorldLoadEvent",
                crate::world_state::PendingWorldEvent::WorldUnloaded => "WorldUnloadEvent",
            };
            if !plugins.has_listeners(name) {
                continue;
            }
            let mut event: Box<dyn Event> = match pending {
                crate::world_state::PendingWorldEvent::Saved => {
                    Box::new(php_plugin_bridge::WorldSaveEvent::new(self.world.name.clone()))
                }
                crate::world_state::PendingWorldEvent::SpawnChanged { previous } => {
                    Box::new(php_plugin_bridge::SpawnChangeEvent::new(
                        self.world.name.clone(),
                        previous.0 as f64,
                        previous.1 as f64,
                        previous.2 as f64,
                    ))
                }
                crate::world_state::PendingWorldEvent::DifficultyChanged { old, new } => Box::new(
                    php_plugin_bridge::WorldDifficultyChangeEvent::new(
                        self.world.name.clone(),
                        old,
                        new,
                    ),
                ),
                crate::world_state::PendingWorldEvent::ChunkUnloaded { chunk_x, chunk_z } => {
                    Box::new(php_plugin_bridge::ChunkUnloadEvent::new(
                        self.world.name.clone(),
                        chunk_x,
                        chunk_z,
                        true,
                    ))
                }
                crate::world_state::PendingWorldEvent::WorldInitialized => {
                    Box::new(php_plugin_bridge::WorldInitEvent::new(
                        self.world.name.clone(),
                    ))
                }
                crate::world_state::PendingWorldEvent::WorldLoaded => {
                    Box::new(php_plugin_bridge::WorldLoadEvent::new(
                        self.world.name.clone(),
                    ))
                }
                crate::world_state::PendingWorldEvent::WorldUnloaded => {
                    Box::new(php_plugin_bridge::WorldUnloadEvent::new(
                        self.world.name.clone(),
                    ))
                }
            };
            if let Err(error) = plugins.dispatch_event_sync(event.as_mut()) {
                warn!("{name} failed: {}", error);
                continue;
            }
            dispatched += 1;
        }
        dispatched
    }

    /// Dispatches the `WorldSoundEvent`/`WorldParticleEvent` queued by the PHP
    /// `World::addSound()`/`addParticle()` host calls and broadcasts the
    /// survivors.
    ///
    /// A host call cannot fire an event (the PHP runtime is already inside the
    /// call), so the effect waits for this tick; PM fires the event and sends
    /// the packet synchronously, one tick earlier. Cancelling drops the packet;
    /// `setSound()`/`setParticle()`/`setRecipients()` change what is sent.
    fn dispatch_world_effects(&self) -> usize {
        let queued = self.world.take_world_effects();
        if queued.is_empty() {
            return 0;
        }
        let plugins = self.plugins.read().clone();
        let mut dispatched = 0;
        for effect in queued {
            match effect {
                crate::world_state::PendingWorldEffect::Sound {
                    sound,
                    event_id,
                    extra_data,
                    x,
                    y,
                    z,
                    recipients,
                } => {
                    let mut event = php_plugin_bridge::WorldSoundEvent::new(
                        self.world.name.clone(),
                        sound,
                        event_id,
                        extra_data,
                        x as f64,
                        y as f64,
                        z as f64,
                        recipients,
                    );
                    if let Some(plugins) = &plugins {
                        if plugins.has_listeners("WorldSoundEvent") {
                            if let Err(error) = plugins.dispatch_event_sync(&mut event) {
                                warn!("WorldSoundEvent failed: {}", error);
                            }
                            dispatched += 1;
                        }
                    }
                    if event.is_cancelled() {
                        continue;
                    }
                    if let Some(sound) = &event.sound {
                        self.broadcast_sound_at_to(
                            sound,
                            event.extra_data,
                            event.x as f32,
                            event.y as f32,
                            event.z as f32,
                            &event.recipients,
                        );
                    } else if let Some(event_id) = event.event_id {
                        self.broadcast_level_event_at_to(
                            event_id,
                            event.extra_data,
                            event.x as f32,
                            event.y as f32,
                            event.z as f32,
                            &event.recipients,
                        );
                    }
                }
                crate::world_state::PendingWorldEffect::Particle {
                    event_id,
                    event_data,
                    x,
                    y,
                    z,
                    recipients,
                } => {
                    let mut event = php_plugin_bridge::WorldParticleEvent::new(
                        self.world.name.clone(),
                        event_id,
                        event_data,
                        x as f64,
                        y as f64,
                        z as f64,
                        recipients,
                    );
                    if let Some(plugins) = &plugins {
                        if plugins.has_listeners("WorldParticleEvent") {
                            if let Err(error) = plugins.dispatch_event_sync(&mut event) {
                                warn!("WorldParticleEvent failed: {}", error);
                            }
                            dispatched += 1;
                        }
                    }
                    if event.is_cancelled() || event.event_id == 0 {
                        continue;
                    }
                    self.broadcast_level_event_at_to(
                        event.event_id,
                        event.event_data,
                        event.x as f32,
                        event.y as f32,
                        event.z as f32,
                        &event.recipients,
                    );
                }
            }
        }
        dispatched
    }

    /// `Living::attack()`'s event chain, shared by the packet path (which owns
    /// a `&mut PlayerSession`) and the tick path (which only has the plugin
    /// manager). Returns the damage to apply, `None` when cancelled.
    fn damage_chain(
        plugins: &PluginManager,
        entity: serde_json::Value,
        cause: i32,
        damage: f32,
        damager: Option<serde_json::Value>,
        child: Option<serde_json::Value>,
    ) -> Option<f32> {
        let mut damage = damage;
        // Parent-class listeners (`EntityDamageEvent`) see every hit first,
        // like `instanceof` does in PocketMine.
        if plugins.has_listeners("EntityDamageEvent") {
            let mut event = EntityDamageEvent::new(entity.clone(), cause, damage);
            match plugins.dispatch_event_sync(&mut event) {
                Ok(_) => {
                    if event.cancelled {
                        return None;
                    }
                    damage = event.base_damage;
                }
                Err(error) => warn!("EntityDamageEvent failed: {}", error),
            }
        }
        let Some(damager) = damager else {
            return Some(damage);
        };
        if let Some(child) = child {
            if !plugins.has_listeners("EntityDamageByChildEntityEvent") {
                return Some(damage);
            }
            let mut event =
                EntityDamageByChildEntityEvent::new(entity, damager, child, cause, damage);
            return match plugins.dispatch_event_sync(&mut event) {
                Ok(_) if event.cancelled => None,
                Ok(_) => Some(event.base_damage),
                Err(error) => {
                    warn!("EntityDamageByChildEntityEvent failed: {}", error);
                    Some(damage)
                }
            };
        }
        if !plugins.has_listeners("EntityDamageByEntityEvent") {
            return Some(damage);
        }
        let mut event = EntityDamageByEntityEvent::new(entity, damager, cause, damage);
        match plugins.dispatch_event_sync(&mut event) {
            Ok(_) if event.cancelled => None,
            Ok(_) => Some(event.base_damage),
            Err(error) => {
                warn!("EntityDamageByEntityEvent failed: {}", error);
                Some(damage)
            }
        }
    }

    /// Splash potions that hit a block during the world tick.
    fn apply_pending_potion_splashes(&self) -> usize {
        let splashes = self.world.take_potion_splashes();
        let count = splashes.len();
        for splash in splashes {
            self.resolve_potion_splash(splash.position, splash.potion, None);
        }
        count
    }

    /// `Projectile::onHitEntity()` for players: every projectile segment traced
    /// this tick is checked against the players' bounding boxes. The first hit
    /// takes `Projectile::getResultDamage()` and the projectile is removed.
    fn apply_projectile_hits(&self) -> usize {
        let hits = self.world.take_projectile_hits();
        if hits.is_empty() {
            return 0;
        }
        let mut map = self.sessions.write();
        let mut vstates = self.virtual_states.write();
        let mut queued = 0usize;
        // Las pociones se resuelven después de soltar los locks: aplicar
        // efectos vuelve a recorrer sesiones y jugadores virtuales.
        let mut potion_hits: Vec<(Vector3f, crate::entity::PotionProjectile, Option<u64>)> =
            Vec::new();
        for hit in hits {
            let mut struck = false;
            for session in map.values_mut() {
                if !session.joined || session.is_dead {
                    continue;
                }
                if hit.ticks_lived < 5 && session.entity_runtime_id == hit.owner_runtime_id {
                    continue;
                }
                if (session.position.x - hit.to.x).abs() > 0.8
                    || (session.position.z - hit.to.z).abs() > 0.8
                    || hit.to.y < session.position.y - 0.2
                    || hit.to.y > session.position.y + 1.8
                {
                    continue;
                }
                if let Some(potion) = hit.potion {
                    potion_hits.push((hit.to, potion, Some(session.entity_runtime_id)));
                } else {
                    session.damage_player_caused(hit.damage, CAUSE_PROJECTILE, None);
                }
                struck = true;
                break;
            }
            if !struck {
                for vp in vstates.values_mut() {
                    if vp.is_dead {
                        continue;
                    }
                    if hit.ticks_lived < 5 && vp.runtime_id == hit.owner_runtime_id {
                        continue;
                    }
                    if (vp.x as f32 - hit.to.x).abs() > 0.8
                        || (vp.z as f32 - hit.to.z).abs() > 0.8
                        || hit.to.y < vp.y as f32 - 0.2
                        || hit.to.y > vp.y as f32 + 1.8
                    {
                        continue;
                    }
                    if let Some(potion) = hit.potion {
                        potion_hits.push((hit.to, potion, Some(vp.runtime_id)));
                    } else {
                        self.apply_virtual_damage(vp, hit.damage, CAUSE_PROJECTILE, None);
                    }
                    struck = true;
                    break;
                }
            }
            if struck && self.world.remove_entity(hit.unique_id) {
                queued += 1;
            }
        }
        drop(vstates);
        drop(map);
        for (position, potion, direct) in potion_hits {
            self.resolve_potion_splash(position, potion, direct);
        }
        queued
    }

    /// Applies a splash potion that hit a block or an entity: PM
    /// `SplashPotion::onHit()` for immediate potions and the
    /// `AreaEffectCloud` creation for lingering ones.
    fn resolve_potion_splash(
        &self,
        position: Vector3f,
        potion: crate::entity::PotionProjectile,
        direct_target: Option<u64>,
    ) {
        // PM `onHit()`: `PotionSplashSound` is broadcast before either the
        // splash or the lingering-cloud branch.
        self.broadcast_sound_at(
            bedrock_protocol::packets::level_sound_event::LEVEL_SOUND_GLASS,
            0,
            position.x,
            position.y,
            position.z,
        );
        if potion.linger {
            // PM `onHit()` spawns the cloud (and its splash particle) instead
            // of applying the potion effects to the hit entity.
            self.world
                .spawn_lingering_cloud(position, potion.potion_meta);
            return;
        }
        self.world.add_level_event_at(
            bedrock_protocol::packets::level_event::LEVEL_EVENT_PARTICLE_POTION_SPLASH,
            effects::potion_color(potion.potion_meta),
            position.x,
            position.y,
            position.z,
        );
        let mut map = self.sessions.write();
        for session in map.values_mut() {
            if !session.joined || session.is_dead {
                continue;
            }
            let eye = Vector3f::new(
                session.position.x,
                session.position.y + 1.62,
                session.position.z,
            );
            let dx = eye.x - position.x;
            let dy = eye.y - position.y;
            let dz = eye.z - position.z;
            // PM's expanded box: add(4.125, 2.125, 4.125) and an additional
            // 4-block eye-distance test.
            if dx.abs() > 4.125 || dy.abs() > 2.125 || dz.abs() > 4.125 {
                continue;
            }
            let distance_sq = dx.powi(2) + dy.powi(2) + dz.powi(2);
            if distance_sq > 16.0 {
                continue;
            }
            let multiplier = if direct_target == Some(session.entity_runtime_id) {
                1.0
            } else {
                1.0 - distance_sq.sqrt() / 4.0
            };
            session.apply_splash_effects(potion.potion_meta, multiplier);
        }
        drop(map);
        let mut vstates = self.virtual_states.write();
        for vp in vstates.values_mut() {
            if vp.is_dead {
                continue;
            }
            let eye_y = vp.y as f32 + 1.62;
            let dx = vp.x as f32 - position.x;
            let dy = eye_y - position.y;
            let dz = vp.z as f32 - position.z;
            if dx.abs() > 4.125 || dy.abs() > 2.125 || dz.abs() > 4.125 {
                continue;
            }
            let distance_sq = dx.powi(2) + dy.powi(2) + dz.powi(2);
            if distance_sq > 16.0 {
                continue;
            }
            let multiplier = if direct_target == Some(vp.runtime_id) {
                1.0
            } else {
                1.0 - distance_sq.sqrt() / 4.0
            };
            self.apply_splash_to_virtual(vp, potion.potion_meta, multiplier);
        }
    }

    /// Applies a splash potion or cloud effect to a Java (virtual) player.
    fn apply_splash_to_virtual(
        &self,
        vp: &mut crate::virtual_player::VirtualPlayerState,
        potion_meta: i32,
        distance_multiplier: f32,
    ) {
        for applied in effects::splash_effects(potion_meta, distance_multiplier) {
            self.add_virtual_effect(vp, applied.effect, applied.potency);
        }
    }

    /// Effect merge for virtual players. Instant damage is routed through
    /// `apply_virtual_damage` so a killing splash still drops inventory and XP.
    fn add_virtual_effect(
        &self,
        vp: &mut crate::virtual_player::VirtualPlayerState,
        effect: PotionEffect,
        potency: f32,
    ) {
        if effect.is_instant() {
            let level = effect.amplifier.min(30) as u32;
            match effect.id {
                effects::INSTANT_HEALTH => {
                    if vp.health < vp.max_health {
                        let amount = (4u64 << level) as f32 * potency;
                        vp.health = (vp.health + amount).min(vp.max_health);
                    }
                }
                effects::INSTANT_DAMAGE => {
                    let amount = (6u64 << level) as f32 * potency;
                    self.apply_virtual_damage(
                        vp,
                        amount,
                        php_plugin_bridge::events::CAUSE_MAGIC,
                        None,
                    );
                }
                _ => {}
            }
            return;
        }
        if let Some(active) = vp
            .survival
            .effects
            .iter_mut()
            .find(|active| active.id == effect.id)
        {
            if effect.amplifier > active.amplifier {
                *active = effect;
            } else {
                active.duration = active.duration.max(effect.duration);
                active.visible = active.visible || effect.visible;
            }
        } else {
            vp.survival.effects.push(effect);
        }
    }

    /// Applies the lingering clouds' queued pulses to every player inside
    /// their current radius.
    fn apply_cloud_pulses(&self) -> usize {
        let pulses = self.world.take_cloud_pulses();
        if pulses.is_empty() {
            return 0;
        }
        let now = self
            .tick_count
            .load(std::sync::atomic::Ordering::Relaxed);
        let mut immunity = self.cloud_immunity.lock();
        immunity.retain(|_, expiry| *expiry > now);
        let mut touched = 0usize;
        let mut map = self.sessions.write();
        for pulse in &pulses {
            for session in map.values_mut() {
                if !session.joined || session.is_dead {
                    continue;
                }
                let key = (pulse.cloud_id, session.entity_runtime_id);
                if immunity.get(&key).is_some_and(|expiry| *expiry > now) {
                    continue;
                }
                let dx = session.position.x - pulse.position.x;
                let dz = session.position.z - pulse.position.z;
                if dx * dx + dz * dz > pulse.radius * pulse.radius {
                    continue;
                }
                // Cloud bbox is 0.5 high (PM `getInitialSizeInfo`): the
                // player's box must overlap it vertically.
                if session.position.y > pulse.position.y + 0.25
                    || session.position.y + 1.8 < pulse.position.y - 0.25
                {
                    continue;
                }
                for applied in effects::cloud_effects(pulse.potion_meta) {
                    session.add_potion_effect_with_potency(applied.effect, applied.potency);
                }
                immunity.insert(key, now + 40);
                touched += 1;
            }
        }
        drop(map);
        let mut vstates = self.virtual_states.write();
        for pulse in &pulses {
            for vp in vstates.values_mut() {
                if vp.is_dead {
                    continue;
                }
                let key = (pulse.cloud_id, vp.runtime_id);
                if immunity.get(&key).is_some_and(|expiry| *expiry > now) {
                    continue;
                }
                let dx = vp.x as f32 - pulse.position.x;
                let dz = vp.z as f32 - pulse.position.z;
                if dx * dx + dz * dz > pulse.radius * pulse.radius {
                    continue;
                }
                if vp.y as f32 > pulse.position.y + 0.25
                    || vp.y as f32 + 1.8 < pulse.position.y - 0.25
                {
                    continue;
                }
                for applied in effects::cloud_effects(pulse.potion_meta) {
                    self.add_virtual_effect(vp, applied.effect, applied.potency);
                }
                immunity.insert(key, now + 40);
                touched += 1;
            }
        }
        touched
    }

    /// `Explosion::explodeB()`: falloff damage to every player inside the TNT
    /// blast radius. The blocks were already destroyed by the world tick.
    fn apply_explosions(&self) -> usize {
        let explosions = self.world.take_explosions();
        if explosions.is_empty() {
            return 0;
        }
        let plugins = self.plugins.read().clone();
        let mut queued = 0usize;
        for explosion in explosions {
            let radius = explosion.radius;
            let mut yield_pct = if radius > 0.0 { 100.0 / radius } else { 0.0 };
            let mut blocks = explosion.blocks;
            if let Some(plugins) = plugins.as_ref() {
                // PM fires `EntityExplodeEvent` only when the blast has an
                // entity source (`$what instanceof Entity`); a sourceless
                // `Explosion` (or one with a `Block`) fires `BlockExplodeEvent`,
                // which is not ported yet.
                if explosion.entity.is_some() && plugins.has_listeners("EntityExplodeEvent") {
                    let mut event = php_plugin_bridge::EntityExplodeEvent::new(
                        explosion.entity.clone().unwrap_or(serde_json::Value::Null),
                        self.world.name.clone(),
                        explosion.x as f64,
                        explosion.y as f64,
                        explosion.z as f64,
                        yield_pct as f64,
                        blocks
                            .iter()
                            .map(|&(x, y, z, block_id)| php_plugin_bridge::AffectedBlock {
                                x,
                                y,
                                z,
                                block_id,
                            })
                            .collect(),
                    );
                    match plugins.dispatch_event_sync(&mut event) {
                        // `Explosion::explodeB()`: a cancelled event means no
                        // blocks and no damage at all.
                        Ok(_) if event.cancelled => continue,
                        Ok(_) => {
                            yield_pct = event.yield_pct as f32;
                            blocks = event
                                .blocks
                                .iter()
                                .map(|block| (block.x, block.y, block.z, block.block_id))
                                .collect();
                        }
                        Err(error) => warn!("EntityExplodeEvent failed: {}", error),
                    }
                }
            }
            // `Explosion::explodeA()` after the event: destroy the blocks that
            // survived it and drop `yield`% of them.
            self.world.apply_explosion_blocks(&blocks, yield_pct);
            let cause = if explosion.entity.is_some() {
                CAUSE_ENTITY_EXPLOSION
            } else {
                CAUSE_BLOCK_EXPLOSION
            };
            let mut map = self.sessions.write();
            for session in map.values_mut() {
                if !session.joined || session.is_dead {
                    continue;
                }
                let dx = session.position.x - explosion.x;
                let dy = session.position.y + 0.9 - explosion.y;
                let dz = session.position.z - explosion.z;
                let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                if distance > radius {
                    continue;
                }
                let damage = (1.0 - distance / radius) * 14.0;
                if damage > 0.0 {
                    session.damage_player_caused(damage, cause, None);
                    queued += 1;
                }
            }
            drop(map);
            let mut vstates = self.virtual_states.write();
            for vp in vstates.values_mut() {
                if vp.is_dead {
                    continue;
                }
                let dx = vp.x as f32 - explosion.x;
                let dy = vp.y as f32 + 0.9 - explosion.y;
                let dz = vp.z as f32 - explosion.z;
                let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                if distance > radius {
                    continue;
                }
                let damage = (1.0 - distance / radius) * 14.0;
                if damage > 0.0 && self.apply_virtual_damage(vp, damage, cause, None) > 0.0 {
                    queued += 1;
                }
            }
        }
        queued
    }

    /// PM `FireworkRocket::explode()` entity damage:
    /// $force = ($explosionCount * 2) + 5;
    /// damage = $force * sqrt((5 - distance) / 5);
    fn apply_firework_blasts(&self) -> usize {
        let blasts = self.world.take_firework_blasts();
        if blasts.is_empty() {
            return 0;
        }
        let mut queued = 0usize;
        for blast in blasts {
            let pos = blast.position;
            let force = blast.force;

            // 1. Damage players
            let mut map = self.sessions.write();
            for session in map.values_mut() {
                if !session.joined || session.is_dead {
                    continue;
                }
                let dx = session.position.x - pos.x;
                let dy = (session.position.y + 0.9) - pos.y;
                let dz = session.position.z - pos.z;
                let distance_sq = dx * dx + dy * dy + dz * dz;
                if distance_sq > 25.0 {
                    continue;
                }
                let distance = distance_sq.sqrt();
                if distance < 5.0 {
                    let damage = force * ((5.0 - distance) / 5.0).sqrt();
                    if damage > 0.0 {
                        session.damage_player_caused(damage, CAUSE_ENTITY_EXPLOSION, None);
                        queued += 1;
                    }
                }
            }
            drop(map);
            let mut vstates = self.virtual_states.write();
            for vp in vstates.values_mut() {
                if vp.is_dead {
                    continue;
                }
                let dx = vp.x as f32 - pos.x;
                let dy = (vp.y as f32 + 0.9) - pos.y;
                let dz = vp.z as f32 - pos.z;
                let distance_sq = dx * dx + dy * dy + dz * dz;
                if distance_sq > 25.0 {
                    continue;
                }
                let distance = distance_sq.sqrt();
                if distance < 5.0 {
                    let damage = force * ((5.0 - distance) / 5.0).sqrt();
                    if damage > 0.0
                        && self.apply_virtual_damage(vp, damage, CAUSE_ENTITY_EXPLOSION, None) > 0.0
                    {
                        queued += 1;
                    }
                }
            }

            // 2. Damage living mobs in the world
            let mut mobs_to_damage = Vec::new();
            {
                let entities = self.world.entities_snapshot();
                for entity in entities {
                    if !entity.is_alive() {
                        continue;
                    }
                    let dx = entity.position.x - pos.x;
                    let dy = entity.position.y - pos.y;
                    let dz = entity.position.z - pos.z;
                    let distance_sq = dx * dx + dy * dy + dz * dz;
                    if distance_sq <= 25.0 {
                        let distance = distance_sq.sqrt();
                        if distance < 5.0 {
                            let damage = force * ((5.0 - distance) / 5.0).sqrt();
                            if damage > 0.0 {
                                mobs_to_damage.push((entity.runtime_id, damage));
                            }
                        }
                    }
                }
            }
            for (runtime_id, damage) in mobs_to_damage {
                self.world.damage_entity(runtime_id, damage);
                queued += 1;
            }
        }
        queued
    }

    /// `ChunkLoadEvent`: PM fires it once when the chunk enters memory, not per
    /// viewer. This port generates every column on demand (there is no chunk
    /// storage), so the first stream to a player is the load event.
    fn announce_chunk_load(&self, chunk_x: i32, chunk_z: i32) -> usize {
        if !self.loaded_chunks.lock().insert((chunk_x, chunk_z)) {
            return 0;
        }
        let Some(plugins) = self.plugins.read().clone() else {
            return 0;
        };
        if !plugins.has_listeners("ChunkLoadEvent") {
            return 0;
        }
        let mut event = php_plugin_bridge::ChunkLoadEvent::new(
            self.world.name.clone(),
            chunk_x,
            chunk_z,
            true,
        );
        match plugins.dispatch_event_sync(&mut event) {
            Ok(_) => 1,
            Err(error) => {
                warn!("ChunkLoadEvent failed: {}", error);
                0
            }
        }
    }

    /// `World::actuallyDoTick()` entity pass: spawns the entities a viewer can
    /// now see (`Entity::spawnTo`), despawns the ones that left its loaded
    /// chunks (`Entity::despawnFrom`) and forwards movement
    /// (`Entity::broadcastMovement`), then resolves item pickups
    /// (`ItemEntity::onCollideWithPlayer`).
    pub fn sync_entities(&self) -> usize {
        let mut map = self.sessions.write();
        let mut queued = self.sync_entities_locked(&mut map);
        queued += self.collect_item_pickups_locked(&mut map);
        queued += self.collect_xp_pickups_locked(&mut map);
        queued += self.collect_arrow_pickups_locked(&mut map);
        queued
    }

    fn sync_entities_locked(&self, map: &mut HashMap<u64, PlayerSession>) -> usize {
        let entities = self.world.entities_snapshot();
        if entities.is_empty() && self.entity_views.read().is_empty() {
            return 0;
        }
        let live: HashSet<i64> = entities.iter().map(|entity| entity.unique_id).collect();
        let mut views = self.entity_views.write();
        let mut queued = 0usize;

        // Entities that vanished (picked up, merged, despawned).
        let gone: Vec<i64> = views
            .keys()
            .filter(|id| !live.contains(id))
            .copied()
            .collect();
        for unique_id in gone {
            if let Some(view) = views.remove(&unique_id) {
                for viewer_id in view.viewers {
                    if let Some(viewer) = map.get_mut(&viewer_id) {
                        viewer
                            .pending_outgoing
                            .push(OutgoingPacket::RemoveActor(RemoveActorPacket::new(unique_id)));
                        queued += 1;
                    }
                }
            }
        }

        for entity in &entities {
            let chunk = (
                (entity.position.x.floor() as i32) >> 4,
                (entity.position.z.floor() as i32) >> 4,
            );
            let position = entity.offset_position();
            let view = views.entry(entity.unique_id).or_default();

            // `Entity::despawnFrom()`: a viewer that lost the chunk or left.
            let stale: Vec<u64> = view
                .viewers
                .iter()
                .copied()
                .filter(|viewer_id| {
                    map.get(viewer_id).map_or(true, |session| {
                        !session.joined || session.is_dead || !session.sent_chunks.contains(&chunk)
                    })
                })
                .collect();
            for viewer_id in stale {
                view.viewers.remove(&viewer_id);
                if let Some(viewer) = map.get_mut(&viewer_id) {
                    viewer
                        .pending_outgoing
                        .push(OutgoingPacket::RemoveActor(RemoveActorPacket::new(entity.unique_id)));
                    queued += 1;
                }
            }

            // `Entity::spawnTo()` for every session holding the chunk.
            for session in map.values_mut() {
                if !session.joined || session.is_dead || !session.sent_chunks.contains(&chunk) {
                    continue;
                }
                if view.viewers.contains(&session.session_id) {
                    continue;
                }
                match &entity.kind {
                    crate::entity::EntityKind::Item { item, .. } => {
                        session.pending_outgoing.push(OutgoingPacket::AddItemActor(
                            AddItemActorPacket::new(
                                entity.unique_id,
                                entity.runtime_id,
                                item.clone(),
                                position,
                                Some(entity.motion),
                                entity.metadata(),
                            ),
                        ));
                    }
                    _ => {
                        // `Entity::sendSpawnPacket()` for every other actor:
                        // falling blocks, mobs, projectiles, TNT and XP orbs.
                        let mut packet = AddActorPacket::new(
                            entity.unique_id,
                            entity.runtime_id,
                            entity.network_type_id(),
                            position,
                            Some(entity.motion),
                            entity.pitch,
                            entity.yaw,
                            entity.metadata(),
                        );
                        // `Living::sendSpawnPacket()` -> the health attribute
                        // (`AttributeFactory::HEALTH`); mobs have no health
                        // metadata in Bedrock.
                        if let (Some(health), Some(max)) = (entity.health(), entity.max_health()) {
                            packet.attributes.push(
                                bedrock_protocol::packets::add_actor::ActorAttribute::new(
                                    "minecraft:health",
                                    0.0,
                                    health,
                                    max,
                                ),
                            );
                        }
                        session
                            .pending_outgoing
                            .push(OutgoingPacket::AddActor(packet));
                    }
                }
                view.viewers.insert(session.session_id);
                queued += 1;
            }

            // `Entity::broadcastMovement()`: interpolated delta packets, like
            // the virtual-player path. Rotation alone also needs a packet:
            // a mob whose heading changed is already walking, but one blocked
            // by a wall changes its body yaw without moving, and looking at a
            // player only turns `head_yaw`.
            let rotation = (entity.pitch, entity.yaw, entity.head_yaw);
            if view.sent != Some(position) || view.sent_rotation != Some(rotation) {
                view.sent = Some(position);
                view.sent_rotation = Some(rotation);
                let mut packet = MoveActorDeltaPacket::full_move(
                    entity.runtime_id,
                    position,
                    entity.pitch,
                    entity.yaw,
                    entity.head_yaw,
                );
                // `Entity::broadcastMovement()` carries `onGround`. Without it
                // the client considers every actor airborne: chickens flap
                // their wings forever even standing on solid ground.
                packet.on_ground = entity.on_ground;
                for viewer_id in view.viewers.iter().copied() {
                    if let Some(viewer) = map.get_mut(&viewer_id) {
                        viewer
                            .pending_outgoing
                            .push(OutgoingPacket::MoveActorDelta(packet.clone()));
                        queued += 1;
                    }
                }
            }
        }

        views.retain(|unique_id, _| live.contains(unique_id));
        queued
    }

    fn broadcast_pickup_taken_locked(
        &self,
        map: &mut HashMap<u64, PlayerSession>,
        entity_unique_id: i64,
        entity_runtime_id: u64,
        taker_session_id: Option<u64>,
        taker_runtime_id: u64,
    ) -> usize {
        if !self.world.remove_entity(entity_unique_id) {
            return 0;
        }
        let packet = TakeItemActorPacket::new(entity_runtime_id, taker_runtime_id);
        let remove_packet = RemoveActorPacket::new(entity_unique_id);
        let mut recipients: HashSet<u64> = self
            .entity_views
            .write()
            .remove(&entity_unique_id)
            .map(|view| view.viewers)
            .unwrap_or_default();
        if let Some(id) = taker_session_id {
            recipients.insert(id);
        }
        let mut queued = 0usize;
        for viewer_id in recipients {
            if let Some(viewer) = map.get_mut(&viewer_id) {
                viewer
                    .pending_outgoing
                    .push(OutgoingPacket::TakeItemActor(packet));
                viewer
                    .pending_outgoing
                    .push(OutgoingPacket::RemoveActor(remove_packet.clone()));
                queued += 2;
            }
        }
        queued
    }

    /// `ItemEntity::onCollideWithPlayer()`: the first player whose box touches
    /// the item picks it up, `TakeItemActorPacket` goes to the item's viewers
    /// and the entity despawns. Items in creative still enter the inventory
    /// (`hasFiniteResources` only gates the "inventory full" cancellation).
    fn collect_item_pickups_locked(&self, map: &mut HashMap<u64, PlayerSession>) -> usize {
        let items: Vec<crate::entity::Entity> = self
            .world
            .entities_snapshot()
            .into_iter()
            .filter(|entity| {
                matches!(entity.kind, crate::entity::EntityKind::Item { .. })
                    && entity.pickup_delay() == 0
            })
            .collect();
        if items.is_empty() {
            return 0;
        }
        let mut queued = 0usize;
        let mut inv_updates: Vec<(String, serde_json::Value)> = Vec::new();
        for entity in items {
            let crate::entity::EntityKind::Item { item, .. } = &entity.kind else {
                continue;
            };
            let mut taker: Option<(Option<u64>, u64)> = None;
            for session in map.values_mut() {
                if !session.joined || session.is_dead {
                    continue;
                }
                let dx = (session.position.x - entity.position.x).abs();
                let dz = (session.position.z - entity.position.z).abs();
                let dy = session.position.y - entity.position.y;
                if dx > 0.9 || dz > 0.9 || dy < -0.5 || dy > 1.0 {
                    continue;
                }
                if session.inventory.add_item(item) != 0 {
                    continue;
                }
                session.sync_inventory();
                taker = Some((Some(session.session_id), session.entity_runtime_id));
                break;
            }
            if taker.is_none() {
                let mut vstates = self.virtual_states.write();
                for vp in vstates.values_mut() {
                    if vp.is_dead {
                        continue;
                    }
                    let dx = (vp.x as f32 - entity.position.x).abs();
                    let dz = (vp.z as f32 - entity.position.z).abs();
                    let dy = vp.y as f32 - entity.position.y;
                    if dx > 0.9 || dz > 0.9 || dy < -0.5 || dy > 1.0 {
                        continue;
                    }
                    if vp.inventory.add_item(item) != 0 {
                        continue;
                    }
                    vp.bump_player_inv();
                    vp.pending_pickups
                        .push((entity.runtime_id, i32::from(item.count)));
                    inv_updates.push((vp.name.clone(), Self::inventory_snapshot(&vp.inventory)));
                    taker = Some((None, vp.runtime_id));
                    break;
                }
            }
            let Some((taker_id, taker_runtime_id)) = taker else {
                continue;
            };
            queued += self.broadcast_pickup_taken_locked(
                map,
                entity.unique_id,
                entity.runtime_id,
                taker_id,
                taker_runtime_id,
            );
        }
        for (name, inv) in inv_updates {
            self.registry.publish_inventory(&name, inv);
        }
        queued
    }

    /// `ExperienceOrb::onCollideWithPlayer()`: absorbs nearby XP orbs after
    /// their pickup delay (`ticks_lived >= 5`), updating `xp_level` and
    /// `xp_progress`, broadcasting the take animation + orb removal, and
    /// syncing attributes.
    fn collect_xp_pickups_locked(&self, map: &mut HashMap<u64, PlayerSession>) -> usize {
        let orbs: Vec<crate::entity::Entity> = self
            .world
            .entities_snapshot()
            .into_iter()
            .filter(|entity| {
                matches!(entity.kind, crate::entity::EntityKind::ExperienceOrb { .. })
                    && entity.ticks_lived >= 5
            })
            .collect();
        if orbs.is_empty() {
            return 0;
        }
        let mut queued = 0usize;
        let mut ctx_updates = Vec::new();
        for entity in orbs {
            let crate::entity::EntityKind::ExperienceOrb { value } = entity.kind else {
                continue;
            };
            let mut taker: Option<(Option<u64>, u64)> = None;
            for session in map.values_mut() {
                if !session.joined || session.is_dead || session.gamemode == 3 {
                    continue;
                }
                let dx = (session.position.x - entity.position.x).abs();
                let dz = (session.position.z - entity.position.z).abs();
                let dy = session.position.y - entity.position.y;
                if dx > 1.5 || dz > 1.5 || dy < -0.5 || dy > 2.0 {
                    continue;
                }
                let prev_level = session.xp_level;
                crate::survival::add_xp_points(
                    &mut session.xp_level,
                    &mut session.xp_progress,
                    value,
                );
                let attributes = session.create_update_attributes_packet();
                session
                    .pending_outgoing
                    .push(OutgoingPacket::RawWire(attributes));
                if session.xp_level > prev_level {
                    session.pending_actor_sounds.push(ActorSound {
                        sound: "levelup".to_string(),
                        extra_data: -1,
                        x: session.position.x,
                        y: session.position.y,
                        z: session.position.z,
                        entity_type: "minecraft:player",
                        actor_unique_id: session.entity_runtime_id as i64,
                    });
                }
                taker = Some((Some(session.session_id), session.entity_runtime_id));
                break;
            }
            if taker.is_none() {
                let mut vstates = self.virtual_states.write();
                for vp in vstates.values_mut() {
                    if vp.is_dead || vp.gamemode == 3 {
                        continue;
                    }
                    let dx = (vp.x as f32 - entity.position.x).abs();
                    let dz = (vp.z as f32 - entity.position.z).abs();
                    let dy = vp.y as f32 - entity.position.y;
                    if dx > 1.5 || dz > 1.5 || dy < -0.5 || dy > 2.0 {
                        continue;
                    }
                    crate::survival::add_xp_points(&mut vp.xp_level, &mut vp.xp_progress, value);
                    vp.pending_pickups.push((entity.runtime_id, 1));
                    if let Some(mut ctx) = self.registry.get(&vp.name) {
                        vp.sync_vitals_into_context(&mut ctx);
                        ctx_updates.push(ctx);
                    }
                    taker = Some((None, vp.runtime_id));
                    break;
                }
            }
            let Some((taker_id, taker_runtime_id)) = taker else {
                continue;
            };
            queued += self.broadcast_pickup_taken_locked(
                map,
                entity.unique_id,
                entity.runtime_id,
                taker_id,
                taker_runtime_id,
            );
        }
        for ctx in ctx_updates {
            self.registry.upsert(ctx);
        }
        queued
    }

    /// `Arrow::onCollideWithPlayer()`: a stuck arrow is picked up by the first
    /// survival player whose box touches it (`PICKUP_ANY`); creative players
    /// keep `hasFiniteResources == false` and never pick arrows up.
    fn collect_arrow_pickups_locked(&self, map: &mut HashMap<u64, PlayerSession>) -> usize {
        let arrows: Vec<crate::entity::Entity> = self
            .world
            .entities_snapshot()
            .into_iter()
            .filter(|entity| entity.projectile_stuck() && entity.projectile_pickup_mode() == 1)
            .collect();
        if arrows.is_empty() {
            return 0;
        }
        let Some(arrow_item) = crate::inventory::item_network_id("minecraft:arrow") else {
            return 0;
        };
        let item = ItemStack {
            network_id: arrow_item,
            count: 1,
            ..ItemStack::empty()
        };
        let mut queued = 0usize;
        let mut inv_updates: Vec<(String, serde_json::Value)> = Vec::new();
        for entity in arrows {
            let mut taker: Option<(Option<u64>, u64)> = None;
            for session in map.values_mut() {
                if !session.joined || session.is_dead || session.gamemode == 1 {
                    continue;
                }
                if (session.position.x - entity.position.x).abs() > 0.9
                    || (session.position.z - entity.position.z).abs() > 0.9
                    || (session.position.y - entity.position.y).abs() > 1.0
                {
                    continue;
                }
                if session.inventory.add_item(&item) != 0 {
                    continue;
                }
                session.sync_inventory();
                taker = Some((Some(session.session_id), session.entity_runtime_id));
                break;
            }
            if taker.is_none() {
                let mut vstates = self.virtual_states.write();
                for vp in vstates.values_mut() {
                    if vp.is_dead || vp.gamemode == 1 {
                        continue;
                    }
                    if (vp.x as f32 - entity.position.x).abs() > 0.9
                        || (vp.z as f32 - entity.position.z).abs() > 0.9
                        || (vp.y as f32 - entity.position.y).abs() > 1.0
                    {
                        continue;
                    }
                    if vp.inventory.add_item(&item) != 0 {
                        continue;
                    }
                    vp.bump_player_inv();
                    vp.pending_pickups.push((entity.runtime_id, 1));
                    inv_updates.push((vp.name.clone(), Self::inventory_snapshot(&vp.inventory)));
                    taker = Some((None, vp.runtime_id));
                    break;
                }
            }
            let Some((taker_id, taker_runtime_id)) = taker else {
                continue;
            };
            queued += self.broadcast_pickup_taken_locked(
                map,
                entity.unique_id,
                entity.runtime_id,
                taker_id,
                taker_runtime_id,
            );
        }
        for (name, inv) in inv_updates {
            self.registry.publish_inventory(&name, inv);
        }
        queued
    }

    /// `Entity::broadcastSound()` for every sound queued by a session: one
    /// `LevelSoundEventPacket` carrying the actor's network type and runtime id
    /// to that actor's **viewers** (sessions with the chunk in view, self
    /// excluded - the player hears their own landing locally).
    fn flush_actor_sounds(&self) {
        let mut map = self.sessions.write();
        let mut queued: Vec<(u64, Vec<ActorSound>)> = Vec::new();
        for session in map.values_mut() {
            if session.pending_actor_sounds.is_empty() {
                continue;
            }
            queued.push((session.session_id, std::mem::take(&mut session.pending_actor_sounds)));
        }
        for (source_id, sounds) in queued {
            for sound in sounds {
                let chunk = (
                    (sound.x.floor() as i32) >> 4,
                    (sound.z.floor() as i32) >> 4,
                );
                let mut wire = Vec::with_capacity(64);
                {
                    let mut writer = Writer::new();
                    writer.write_var_u32(LEVEL_SOUND_EVENT_PACKET_ID);
                    wire.extend_from_slice(&writer.into_bytes());
                }
                wire.extend_from_slice(&level_sound_actor_event_wire(
                    &sound.sound,
                    sound.x,
                    sound.y,
                    sound.z,
                    sound.extra_data,
                    sound.entity_type,
                    sound.actor_unique_id,
                ));
                for session in map.values_mut() {
                    if session.session_id == source_id {
                        continue;
                    }
                    if !session.joined || !session.sent_chunks.contains(&chunk) {
                        continue;
                    }
                    session
                        .pending_outgoing
                        .push(OutgoingPacket::RawWire(wire.clone()));
                }
            }
        }
    }

    /// `Human::sendSkin()`: every online player receives the new
    /// `PlayerSkinPacket`, including the owner (PM passes all online players).
    fn flush_skins(&self) {
        let mut map = self.sessions.write();
        let queued: Vec<([u8; 16], SkinData)> = map
            .values_mut()
            .filter_map(|session| {
                if !session.pending_skin_update {
                    return None;
                }
                session.pending_skin_update = false;
                Some((session.uuid, session.skin.clone()))
            })
            .collect();

        for (uuid, skin) in queued {
            let wire = player_skin_wire(uuid, &skin);
            for session in map.values_mut() {
                if session.joined {
                    session
                        .pending_outgoing
                        .push(OutgoingPacket::RawWire(wire.clone()));
                }
            }
        }
    }

    /// `Human::emote()`: rebroadcasts each queued emote to the player's
    /// viewers with values chosen by the server. The sender is excluded (its
    /// own client plays the emote locally).
    fn flush_emotes(&self) {
        let mut map = self.sessions.write();
        let queued: Vec<(u64, u64, Vec<String>, HashSet<u64>)> = map
            .values_mut()
            .filter_map(|session| {
                if session.pending_emotes.is_empty() {
                    return None;
                }
                Some((
                    session.session_id,
                    session.entity_runtime_id,
                    std::mem::take(&mut session.pending_emotes),
                    session.viewers.clone(),
                ))
            })
            .collect();

        for (source_id, actor_runtime_id, emotes, viewers) in queued {
            for emote_id in emotes {
                let wire = emote_wire(actor_runtime_id, &emote_id);
                for viewer_id in &viewers {
                    if *viewer_id == source_id {
                        continue;
                    }
                    if let Some(viewer) = map.get_mut(viewer_id) {
                        if viewer.joined {
                            viewer
                                .pending_outgoing
                                .push(OutgoingPacket::RawWire(wire.clone()));
                        }
                    }
                }
            }
        }
    }
}

/// `date("D_M_j-H.i.s-T_Y")` equivalent for `/dumpmemory` default path.
fn time_now_for_dump() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("dump-{secs}")
}

/// Plain item stack with metadata 0 and no NBT.
fn picked_item_stack(name: &str) -> Option<ItemStack> {
    let network_id = crate::inventory::item_network_id(name)?;
    Some(ItemStack {
        network_id,
        count: 1,
        ..ItemStack::empty()
    })
}

/// PM `Block::asItem()` / `getPickedItem()` for the middle-click pick.
///
/// `block_id_to_item_id_map.json` also contains states that are not real
/// items (lit furnaces, farmland, candle cakes, ...). PM normalizes the block
/// to its default state before converting it, so those need an explicit
/// target here. When the target is not in the item registry, fall back to the
/// generic block-to-item map instead of dropping the pick entirely.
fn picked_item_for_block(block_id: u32) -> Option<ItemStack> {
    let name = bedrock_world::block_states::state_name(block_id)?;
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    let normalized = match bare {
        // `Farmland::getPickedItem()` returns dirt.
        "farmland" => Some("minecraft:dirt"),
        "lit_furnace" => Some("minecraft:furnace"),
        "lit_blast_furnace" => Some("minecraft:blast_furnace"),
        "lit_smoker" => Some("minecraft:smoker"),
        "lit_redstone_ore" => Some("minecraft:redstone_ore"),
        "lit_deepslate_redstone_ore" => Some("minecraft:deepslate_redstone_ore"),
        "lit_redstone_lamp" => Some("minecraft:redstone_lamp"),
        // `LitPumpkin` extends `CarvedPumpkin`.
        "lit_pumpkin" => Some("minecraft:carved_pumpkin"),
        "unlit_redstone_torch" => Some("minecraft:redstone_torch"),
        "wall_torch" => Some("minecraft:torch"),
        "unpowered_repeater" | "powered_repeater" => Some("minecraft:repeater"),
        "unpowered_comparator" | "powered_comparator" => Some("minecraft:comparator"),
        "redstone_wire" => Some("minecraft:redstone"),
        "reeds" => Some("minecraft:sugar_cane"),
        // Default oak form; Bedrock keeps the wood type in a block property
        // that this port does not expose yet.
        "standing_sign" | "wall_sign" => Some("minecraft:oak_sign"),
        // `CakeWithCandle::getPickedItem()` returns a plain cake.
        other if other == "candle_cake" || other.ends_with("_candle_cake") => {
            Some("minecraft:cake")
        }
        _ => None,
    };

    if let Some(item) = normalized.and_then(picked_item_stack) {
        return Some(item);
    }
    crate::entity::item_for_block_name(bare)
}

/// PM `Entity::getPickedItem()` for the entity classes this port simulates.
///
/// Only `Zombie`, `Squid`, `Villager`, `FallingBlock` and `PrimedTNT`
/// override it in PocketMine; every other entity returns null and the pick is
/// a no-op.
fn picked_item_for_entity(entity: &crate::entity::Entity) -> Option<ItemStack> {
    use crate::entity::EntityKind;

    match &entity.kind {
        EntityKind::FallingBlock { block_id } => picked_item_for_block(*block_id),
        EntityKind::PrimedTnt { .. } => picked_item_stack("minecraft:tnt"),
        EntityKind::Mob(mob) => {
            let bare = mob
                .type_id
                .strip_prefix("minecraft:")
                .unwrap_or(mob.type_id);
            match bare {
                "zombie" => picked_item_stack("minecraft:zombie_spawn_egg"),
                "squid" => picked_item_stack("minecraft:squid_spawn_egg"),
                "villager" => picked_item_stack("minecraft:villager_spawn_egg"),
                _ => None,
            }
        }
        _ => None,
    }
}

/// InventorySlotPacket (0x32) wire bytes.
fn inventory_slot_wire(window_id: u32, slot: u32, item: &ItemStack) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(InventorySlotPacket::PACKET_ID);
    InventorySlotPacket {
        window_id,
        inventory_slot: slot,
        container_id: None,
        dynamic_container_id: None,
        storage: None,
        item: item.clone(),
    }
    .encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// InventorySlot wire bytes from a `ContainerSlot` (ItemStackRequest
/// container id -> InventorySlot window id).
/// PHP's `(string) round($value, 3)`.
fn format_seconds(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded.fract() == 0.0 {
        return format!("{}", rounded as i64);
    }
    let mut text = format!("{:.3}", rounded);
    while text.ends_with('0') {
        text.pop();
    }
    text
}

/// SetDifficultyPacket (0x3C) wire bytes.
fn set_difficulty_wire(difficulty: u32) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(SetDifficultyPacket::PACKET_ID);
    SetDifficultyPacket::new(difficulty).encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// Vanilla death message shared by Bedrock sessions and Java (virtual)
/// players (`PlayerDeathEvent::deriveMessage()`, English locale).
fn death_message_for(name: &str, cause: i32, killer: Option<&str>) -> String {
    let lang = crate::translations::Translator::english();
    use php_plugin_bridge::events as causes;
    let key = match cause {
        causes::CAUSE_ENTITY_ATTACK => {
            if killer.is_some() {
                "death.attack.player"
            } else {
                "death.attack.generic"
            }
        }
        causes::CAUSE_PROJECTILE => {
            if killer.is_some() {
                "death.attack.arrow"
            } else {
                "death.attack.generic"
            }
        }
        causes::CAUSE_FALL => "death.attack.fall",
        causes::CAUSE_VOID => "death.attack.outOfWorld",
        causes::CAUSE_FIRE => "death.attack.onFire",
        causes::CAUSE_FIRE_TICK => "death.attack.inFire",
        causes::CAUSE_LAVA => "death.attack.lava",
        causes::CAUSE_DROWNING => "death.attack.drown",
        causes::CAUSE_SUFFOCATION => "death.attack.inWall",
        causes::CAUSE_CONTACT => "death.attack.cactus",
        causes::CAUSE_MAGIC => "death.attack.magic",
        causes::CAUSE_BLOCK_EXPLOSION => "death.attack.explosion",
        causes::CAUSE_ENTITY_EXPLOSION => {
            if killer.is_some() {
                "death.attack.explosion.player"
            } else {
                "death.attack.explosion"
            }
        }
        _ => "death.attack.generic",
    };
    match (key, killer) {
        (
            "death.attack.player" | "death.attack.arrow" | "death.attack.explosion.player",
            Some(killer),
        ) => lang.fill(key, &[name, killer]),
        _ => lang.fill(key, &[name]),
    }
    .unwrap_or_else(|| format!("{name} died"))
}

/// Alcance usado por el packet handler y la cola de golpes PvP diferidos:
/// `Player::canInteract()` con `MAX_REACH_DISTANCE_ENTITY_INTERACTION`
/// (8 bloques).
///
/// La distancia se mide desde los ojos del atacante hasta `getLocation()` del
/// objetivo (sus pies), no hasta sus ojos, igual que PM. Los 8 bloques son la
/// *tolerancia* anti-lag de PM, no el alcance vanilla: el alcance de entidades
/// en Bedrock survival ronda 2.9 bloques
/// (minecraft.wiki/w/Interaction_range). Se mantiene para no divergir de PM,
/// pero un cliente modificado puede golpear a ~2.7x la distancia vanilla.
fn can_reach_position(eye: Vector3f, target_position: Vector3f) -> bool {
    let dx = target_position.x - eye.x;
    let dy = target_position.y - eye.y;
    let dz = target_position.z - eye.z;
    dx * dx + dy * dy + dz * dz <= 8.0 * 8.0
}

/// SetHealthPacket (0x2A) wire bytes.
fn set_health_wire(health: f32) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(SetHealthPacket::PACKET_ID);
    SetHealthPacket::new(health.round() as i32).encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// ActorEventPacket (0x1B) wire bytes.
fn actor_event_wire(runtime_id: u64, event_id: u8) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(ActorEventPacket::PACKET_ID);
    ActorEventPacket::new(runtime_id, event_id, 0).encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// PM `Skin::__construct()` validation plus the `resource_patch` geometry
/// name check from `LegacySkinAdapter::fromSkinData()`.
fn valid_player_skin(skin: &SkinData) -> bool {
    let (width, height) = (skin.skin_image.width, skin.skin_image.height);
    let len = skin.skin_image.data.len();
    let valid_image = matches!(
        (width, height, len),
        (64, 32, 8192) | (64, 64, 16384) | (128, 128, 65536)
    );
    if !valid_image || skin.skin_id.is_empty() {
        return false;
    }
    if !skin.cape_image.data.is_empty() && skin.cape_image.data.len() != 8192 {
        return false;
    }
    if skin.geometry_data.len() > 1_048_576 || skin.resource_patch.len() > 65_535 {
        return false;
    }
    let Ok(patch) = serde_json::from_str::<serde_json::Value>(&skin.resource_patch) else {
        return false;
    };
    patch
        .get("geometry")
        .and_then(|geometry| geometry.get("default"))
        .and_then(|name| name.as_str())
        .is_some()
}

/// PlayerSkinPacket (0x5D) wire bytes.
fn player_skin_wire(uuid: [u8; 16], skin: &SkinData) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(PlayerSkinPacket::PACKET_ID);
    PlayerSkinPacket::new(uuid, skin.clone()).encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// EmotePacket (0x8A) wire bytes, with the server-selected values PM uses in
/// `StandardEntityEventBroadcaster::onEmote()`.
fn emote_wire(actor_runtime_id: u64, emote_id: &str) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(EmotePacket::PACKET_ID);
    EmotePacket::new(
        actor_runtime_id,
        emote_id,
        0,
        "",
        "",
        bedrock_protocol::packets::emote::FLAG_SERVER
            | bedrock_protocol::packets::emote::FLAG_MUTE_ANNOUNCEMENT,
    )
    .encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// RespawnPacket (0x2D) wire bytes.
fn respawn_wire(position: (f32, f32, f32), state: u8, runtime_id: u64) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(RespawnPacket::PACKET_ID);
    RespawnPacket::new(position, state, runtime_id).encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// AvailableCommandsPacket (0x4C) carrying the native command table plus the
/// commands the PHP plugins registered at `onEnable`.
fn available_commands_wire(plugin_commands: &[PhpCommandInfo]) -> Vec<u8> {
    let mut commands: Vec<CommandSpec> = crate::command::COMMANDS
        .iter()
        // The client ships its own /help, exactly like Axolotl skips it.
        .filter(|info| info.name != "help")
        .map(|info| CommandSpec {
            name: info.name.to_string(),
            description: info.description.to_string(),
            aliases: info.aliases.iter().map(|alias| alias.to_string()).collect(),
        })
        .collect();

    // Plugin command names and aliases must not carry a leading slash in
    // AvailableCommandsPacket: the Bedrock client UI prepends '/' in chat and
    // autocompletion, so a leading slash produces duplicate slashes (e.g. ///pos2).
    for command in plugin_commands {
        let name = command.name.trim().trim_start_matches('/');
        if name.is_empty() || commands.iter().any(|known| known.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        commands.push(CommandSpec {
            name: name.to_string(),
            description: command.description.clone(),
            aliases: command
                .aliases
                .iter()
                .map(|alias| alias.trim().trim_start_matches('/').to_string())
                .filter(|alias| !alias.is_empty() && !alias.eq_ignore_ascii_case(name))
                .collect(),
        });
    }

    let packet = AvailableCommandsPacket { commands };
    let mut writer = Writer::with_capacity(4096);
    writer.write_var_u32(AvailableCommandsPacket::PACKET_ID);
    packet.encode_payload(&mut writer);
    writer.into_bytes().to_vec()
}

/// SetTimePacket (0x0A): absolute world time in ticks.
fn set_time_wire(time: i32) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(0x0A);
    writer.write_var_i32(time);
    writer.into_bytes().to_vec()
}

/// LevelEventPacket (0x19) at the origin, used for weather changes.
fn level_event_wire(event_id: i32, duration_ticks: i32) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_var_u32(0x19);
    writer.write_var_i32(event_id);
    writer.write_f32_le(0.0);
    writer.write_f32_le(0.0);
    writer.write_f32_le(0.0);
    writer.write_var_i32(duration_ticks);
    writer.into_bytes().to_vec()
}

/// Updates the registry snapshot for a session (used after teleports).
fn registry_upsert(registry: &PlayerRegistry, session: &PlayerSession) {
    registry.upsert(session.player_context());
}

/// Builds a TextPacket of any category from public fields.
fn text_with_type(text_type: u8, message: &str) -> TextPacket {
    TextPacket {
        needs_translation: false,
        text_type,
        source_name: String::new(),
        message: message.to_string(),
        parameters: Vec::new(),
        xbox_user_id: String::new(),
        platform_chat_id: String::new(),
    }
}

#[cfg(test)]
mod block_sync_tests {
    use super::*;
    use std::net::SocketAddr;

    fn joined_session(id: u64, chunks: &[(i32, i32)]) -> PlayerSession {
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.sent_chunks = chunks.iter().copied().collect();
        session
    }

    /// `/tpsbar` (`TPSBarCommand` + `TPSBarTask`): one bar per player, created
    /// on the first run and destroyed on the second, with Purpur's
    /// `NOTCHED_20` overlay and the TPS/MSPT/ping title.
    #[test]
    fn tpsbar_toggles_a_bossbar_for_the_player() {
        let manager = SessionManager::new();
        let mut session = joined_session(1, &[(0, 0)]);
        session.username = "Steve".to_string();
        manager.add_session(session);

        let action = CommandAction::TpsBar {
            target: "Steve".to_string(),
            notify: "Steve".to_string(),
        };
        manager.apply_command_actions(&[action.clone()]);

        let boss_id = *manager
            .tps_bars
            .read()
            .get("steve")
            .expect("bar tracked for the player");
        let bar = manager.bossbar_get(boss_id).expect("bar created");
        assert!(bar.is_viewer("Steve"));
        assert_eq!(bar.overlay(), TPS_BAR_OVERLAY);
        assert!(bar.title().contains("TPS"));
        assert!(bar.title().contains("MSPT"));
        assert!(bar.title().contains("Ping"));
        // No tick body sampled yet: the bar starts empty and green.
        assert_eq!(bar.percentage(), 0.0);
        assert_eq!(bar.color(), BossBarColor::Green as u8);

        // The bar is queued for the client that turned it on.
        let queued = manager
            .sessions
            .read()
            .get(&1)
            .expect("session")
            .pending_outgoing
            .iter()
            .filter(|packet| matches!(packet, OutgoingPacket::BossEvent(_)))
            .count();
        assert!(queued > 0, "no BossEventPacket queued");

        // Running it again turns the bar off.
        manager.apply_command_actions(&[action]);
        assert!(manager.tps_bars.read().is_empty());
        assert!(manager.bossbar_get(boss_id).is_none());
    }

    /// Purpur's default `fill-mode: MSPT`: the bar fill is the tick body as a
    /// fraction of the 50 ms budget, and the colour follows the same value.
    #[test]
    fn tpsbar_fill_and_color_follow_the_mspt_budget() {
        let manager = SessionManager::new();
        let mut session = joined_session(1, &[(0, 0)]);
        session.username = "Steve".to_string();
        manager.add_session(session);

        manager
            .metrics()
            .record_tick_time(std::time::Duration::from_millis(20));
        manager.apply_command_actions(&[CommandAction::TpsBar {
            target: "Steve".to_string(),
            notify: "Steve".to_string(),
        }]);

        let boss_id = *manager.tps_bars.read().get("steve").expect("bar");
        let bar = manager.bossbar_get(boss_id).expect("bar");
        assert!(
            (bar.percentage() - 0.4).abs() < 0.001,
            "20 ms is 40% of the budget, got {}",
            bar.percentage()
        );
        assert_eq!(bar.color(), BossBarColor::Green as u8);
        // Every threshold is covered by the title/colour helpers.
        assert_eq!(tps_bar_bar_color(39.9), BossBarColor::Green as u8);
        assert_eq!(tps_bar_bar_color(45.0), BossBarColor::Yellow as u8);
        assert_eq!(tps_bar_bar_color(50.0), BossBarColor::Red as u8);
        let healthy = tps_bar_title(20.0, 12.5, 40);
        assert!(healthy.contains("§a20.00") && healthy.contains("§a12.50") && healthy.contains("§a40ms"));
        let lagging = tps_bar_title(10.0, 60.0, 250);
        assert!(lagging.contains("§c10.00") && lagging.contains("§c60.00") && lagging.contains("§c250ms"));
    }

    /// Chunk streaming must not hold the sessions lock while it builds
    /// columns: a block break's `UpdateBlock` and destroy particles are queued
    /// by a packet handler that needs that same lock, so a slow column used to
    /// delay them by the whole build (60-160 ms in the production log, where
    /// the tick held the lock while generating terrain).
    #[test]
    fn chunk_streaming_does_not_hold_the_sessions_lock() {
        struct SlowGenerator;

        impl WorldGenerator for SlowGenerator {
            fn generator_type(&self) -> i32 {
                1
            }
            fn spawn_position(&self) -> (i32, i32, i32) {
                (0, 64, 0)
            }
            fn player_position(&self) -> (f32, f32, f32) {
                (0.5, 64.0, 0.5)
            }
            fn generate_chunk(&self, _chunk_x: i32, _chunk_z: i32) -> (u32, Vec<u8>) {
                std::thread::sleep(std::time::Duration::from_millis(80));
                (0, Vec::new())
            }
        }

        let manager = Arc::new(SessionManager::with_generator(Arc::new(SlowGenerator)));
        let mut session = joined_session(1, &[]);
        session.world = Arc::clone(manager.world());
        session.view_distance_received = true;
        session.chunk_radius = 4;
        session.chunk_load_queue = vec![(0, 0), (1, 0)];
        manager.add_session(session);

        // Stand-in for a packet handler: it only needs the sessions lock.
        let waiter = {
            let manager = Arc::clone(&manager);
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(10));
                let started = std::time::Instant::now();
                let _guard = manager.sessions.write();
                started.elapsed()
            })
        };

        // With an 80 ms generator the pass cannot stream anything: it must not
        // generate on the tick thread, so it only requests the columns.
        let queued = manager.drive_chunk_requests();
        assert_eq!(queued, 0, "the tick never generates terrain");

        let waited = waiter.join().expect("waiter thread");
        assert!(
            waited < std::time::Duration::from_millis(40),
            "a packet handler waited {waited:?} for the sessions lock while chunks were built"
        );

        // Once the payloads exist, the next pass streams them.
        manager.warm_chunks(&[(0, 0), (1, 0)]);
        assert_eq!(manager.drive_chunk_requests(), 2);
    }

    /// The central tick never blocks on terrain generation, and the packets it
    /// sends come from payloads the shared pipeline already produced.
    #[test]
    fn tick_never_generates_chunks_on_its_thread() {
        struct SlowGenerator;

        impl WorldGenerator for SlowGenerator {
            fn generator_type(&self) -> i32 {
                1
            }
            fn spawn_position(&self) -> (i32, i32, i32) {
                (0, 64, 0)
            }
            fn player_position(&self) -> (f32, f32, f32) {
                (0.5, 64.0, 0.5)
            }
            fn generate_chunk(&self, _chunk_x: i32, _chunk_z: i32) -> (u32, Vec<u8>) {
                std::thread::sleep(std::time::Duration::from_millis(80));
                (0, Vec::new())
            }
        }

        let manager = SessionManager::with_generator(Arc::new(SlowGenerator));
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(1, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.view_distance_received = true;
        session.chunk_radius = 4;
        session.next_chunk_order_run = 0;
        session.world = Arc::clone(manager.world());
        manager.add_session(session);

        let started = std::time::Instant::now();
        let report = manager.tick();
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(40),
            "the tick sat on terrain generation for {elapsed:?}"
        );
        assert_eq!(
            report.chunk_packets_queued, 1,
            "only the PublisherUpdate is queued while the pipeline generates"
        );

        // Warming is the pipeline's job; the tick just streams what it built.
        let warm: Vec<(i32, i32)> = manager
            .sessions
            .read()
            .get(&1)
            .expect("session")
            .chunk_load_queue
            .iter()
            .take(CHUNK_SENDING_PER_TICK)
            .copied()
            .collect();
        manager.warm_chunks(&warm);
        let report = manager.tick();
        assert_eq!(report.chunk_packets_queued, CHUNK_SENDING_PER_TICK);
    }

    #[test]
    fn update_block_wire_is_0x15_blockpos_id_flags() {
        let wire = update_block_wire(1, 64, -3, 0xDEAD_BEEF);
        let mut reader = Reader::new(&wire);
        assert_eq!(reader.read_var_u32().unwrap(), UPDATE_BLOCK_PACKET_ID);
        // 0x15, not 0x0B (StartGame).
        assert_eq!(UPDATE_BLOCK_PACKET_ID, 21);
        assert_eq!(BlockPos::read(&mut reader).unwrap(), BlockPos::new(1, 64, -3));
        // `UpdateBlockPacket::encodePayload`: runtime id is an unsigned
        // var_u32, then flags and data layer as unsigned var_u32s.
        assert_eq!(reader.read_var_u32().unwrap(), 0xDEAD_BEEF);
        assert_eq!(reader.read_var_u32().unwrap(), UPDATE_BLOCK_FLAGS_NETWORK);
        assert_eq!(reader.read_var_u32().unwrap(), UPDATE_BLOCK_DATA_LAYER_NORMAL);
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn broadcast_only_reaches_sessions_holding_the_chunk() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));
        manager.add_session(joined_session(2, &[(9, 9)]));
        manager.add_session(joined_session(3, &[]));

        let recipients = manager.broadcast_block_change(1, 64, 2, 42);
        assert_eq!(recipients, 1);

        let map = manager.sessions.read();
        let viewer = &map[&1];
        assert_eq!(viewer.pending_outgoing.len(), 1);
        assert_eq!(viewer.pending_outgoing[0].packet_id(), UPDATE_BLOCK_PACKET_ID);
        let OutgoingPacket::RawWire(bytes) = &viewer.pending_outgoing[0] else {
            panic!("expected RawWire UpdateBlockPacket");
        };
        assert_eq!(bytes, &update_block_wire(1, 64, 2, 42));
        assert!(map[&2].pending_outgoing.is_empty());
        assert!(map[&3].pending_outgoing.is_empty());
    }

    #[test]
    fn poll_forwards_host_set_block_once_and_keeps_java_queue() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));

        // Java -> world.set_block (host call path, no plugin action).
        assert!(manager.world().set_block(2, 64, 3, 77));

        assert_eq!(manager.poll_block_changes(), 1);
        {
            let map = manager.sessions.read();
            assert_eq!(map[&1].pending_outgoing.len(), 1);
            assert_eq!(
                map[&1].pending_outgoing[0].packet_id(),
                UPDATE_BLOCK_PACKET_ID
            );
        }
        // Bedrock queue drained; a second poll sends nothing.
        assert_eq!(manager.poll_block_changes(), 0);
        // Fase 1 queue is independent: Java still gets the change.
        assert_eq!(
            manager.world().take_changes(),
            vec![BlockChange::new(2, 64, 3, 77)]
        );
    }

    #[test]
    fn apply_actions_set_block_sends_update_block_not_level_chunk() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));

        let actions = vec![PluginAction::SetBlock {
            world: "world".to_string(),
            x: 5,
            y: 64,
            z: 6,
            block_id: 123,
        }];
        manager.apply_actions(&actions, 0);

        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 1);
            assert!(matches!(
                viewer.pending_outgoing[0],
                OutgoingPacket::RawWire(_)
            ));
            assert_eq!(
                viewer.pending_outgoing[0].packet_id(),
                UPDATE_BLOCK_PACKET_ID
            );
        }
        // Fase 1: the same edit is queued for Java.
        assert_eq!(
            manager.world().take_changes(),
            vec![BlockChange::new(5, 64, 6, 123)]
        );
    }

    fn scoreboard_fixture() -> Scoreboard {
        use crate::scoreboard::{ScoreboardObjective, ScoreboardSlot};
        let mut objective =
            ScoreboardObjective::new("main", "Números", ScoreboardSlot::Sidebar);
        objective.add_score(100, "Oro");
        objective.add_score(10, "Cobre");
        let mut board = Scoreboard::new("Economía");
        board.add_objective(objective);
        board
    }

    #[test]
    fn set_scoreboard_queues_bedrock_packets_and_stores_the_board() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));
        // `joined_session` names the player `Player_1`.
        let board = scoreboard_fixture();
        manager.set_scoreboard("Player_1", Some(board.clone()));

        assert_eq!(manager.get_scoreboard("Player_1"), Some(board.clone()));
        let map = manager.sessions.read();
        let session = &map[&1];
        assert_eq!(session.scoreboard, Some(board));
        let ids: Vec<u32> = session
            .pending_outgoing
            .iter()
            .map(OutgoingPacket::packet_id)
            .collect();
        // ScoreFactory order: 1 remove + 1 display + 1 score batch (no 0x70).
        assert_eq!(ids, vec![0x6A, 0x6B, 0x6C]);
    }

    #[test]
    fn remove_scoreboard_queues_remove_objective_per_objective() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));
        manager.set_scoreboard("Player_1", Some(scoreboard_fixture()));
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1).unwrap().pending_outgoing.clear();
        }
        manager.set_scoreboard("Player_1", Some(Scoreboard::default()));
        let map = manager.sessions.read();
        let session = &map[&1];
        assert_eq!(session.pending_outgoing.len(), 1);
        assert_eq!(session.pending_outgoing[0].packet_id(), 0x6A);
    }

    #[test]
    fn plugin_action_set_scoreboard_applies_like_set_scoreboard() {
        use php_plugin_bridge::ScoreboardData;
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));
        let board = scoreboard_fixture();
        let actions = vec![PluginAction::SetScoreboard {
            target_player: "Player_1".to_string(),
            scoreboard: board.to_data(),
        }];
        manager.apply_actions(&actions, 0);
        assert_eq!(manager.get_scoreboard("Player_1"), Some(board));
        assert!(!manager.is_scoreboard_persisted("Player_1"));
        manager.remove_session(1);
        assert_eq!(manager.get_scoreboard("Player_1"), None);
        let _ = ScoreboardData::default();
    }

    #[test]
    fn java_frames_diff_modern_and_legacy_and_then_go_quiet() {
        let manager = SessionManager::new();
        manager.set_scoreboard("Steve", Some(scoreboard_fixture()));

        // Modern 777: objective + display + 2 scores = 4 frames.
        let modern777 = manager.take_scoreboard_java_frames("Steve", 777);
        assert_eq!(modern777.len(), 4, "{modern777:?}");
        assert!(manager.take_scoreboard_java_frames("Steve", 777).is_empty());

        // Modern 775: objective + display + 2 scores = 4 frames.
        let modern = manager.take_scoreboard_java_frames("Steve", 775);
        assert_eq!(modern.len(), 4, "{modern:?}");
        // No change: nothing more to send.
        assert!(manager.take_scoreboard_java_frames("Steve", 775).is_empty());
        // Legacy 340 tracks its own sent state.
        let legacy = manager.take_scoreboard_java_frames("Steve", 340);
        assert_eq!(legacy.len(), 4, "{legacy:?}");
        assert!(manager.take_scoreboard_java_frames("Steve", 340).is_empty());

        // Removing the board frames one objective removal per protocol.
        manager.set_scoreboard("Steve", Some(Scoreboard::default()));
        assert_eq!(manager.take_scoreboard_java_frames("Steve", 775).len(), 1);
        assert_eq!(manager.take_scoreboard_java_frames("Steve", 340).len(), 1);
    }

    #[test]
    fn java_frames_update_existing_objective_does_not_recreate() {
        let manager = SessionManager::new();
        let mut board = scoreboard_fixture();
        manager.set_scoreboard("Steve", Some(board.clone()));

        // Initial frames for modern 775: create objective (action 0) + display + 2 scores = 4 frames.
        let initial = manager.take_scoreboard_java_frames("Steve", 775);
        assert_eq!(initial.len(), 4);

        // Bedrock player joins or plugin updates scoreline -> objective already exists!
        board.get_objective_mut("main").unwrap().add_score(50, "Plata");
        manager.set_scoreboard("Steve", Some(board));

        let update_frames = manager.take_scoreboard_java_frames("Steve", 775);
        // Only the new score is sent (1 frame), NO duplicate objective create!
        assert_eq!(update_frames.len(), 1);
        let profile = java_protocol::ModernProfile::for_protocol(775).unwrap();
        let (id, _, _) = java_bridge::wire::try_split_frame(&update_frames[0]).expect("frame");
        assert_eq!(id, profile.id("scoreboard_score"));
        assert_ne!(id, profile.id("scoreboard_objective"));
    }

    #[test]
    fn scoreboard_file_roundtrips_global_and_players() {
        let dir = std::env::temp_dir().join(format!(
            "pocketmine-scoreboard-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let manager = SessionManager::new();
        manager.enable_persistence(dir.clone());
        manager.set_global_scoreboard(Some(scoreboard_fixture()));
        manager.set_scoreboard("Steve", Some(scoreboard_fixture()));
        manager.save_scoreboards().unwrap();
        assert!(dir.join("scoreboard.json").exists());

        let restored = SessionManager::new();
        restored.enable_persistence(dir.clone());
        let count = restored.load_scoreboards();
        assert_eq!(count, 1);
        assert_eq!(
            restored.get_scoreboard("Steve"),
            Some(scoreboard_fixture())
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn poll_with_no_viewers_falls_back_without_sending() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(9, 9)]));

        // Chunk (0,0) is held by nobody: UpdateBlock has no recipient and
        // the LevelChunk fallback must not invent a chunk for session 1.
        assert!(manager.world().set_block(1, 64, 1, 55));
        assert_eq!(manager.poll_block_changes(), 0);
        let map = manager.sessions.read();
        assert!(map[&1].pending_outgoing.is_empty());
        assert!(map[&1].sent_chunks.contains(&(9, 9)));
    }

    /// Dispatches the `UseItem` (CLICK_BLOCK) packet a client sends when it
    /// right-clicks a block and returns the actions the session queued.
    fn right_click_actions(
        manager: &SessionManager,
        block_position: (i32, i32, i32),
        face: u8,
        held: ItemStack,
    ) -> Vec<PluginAction> {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };

        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position,
                face,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: held,
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 0,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x1E, &writer.into_bytes())
            .expect("use item");
        let mut map = manager.sessions.write();
        let session = map.get_mut(&1).expect("session");
        std::mem::take(&mut session.pending_actions)
    }

    /// PM `Lever::onInteract()`: the click toggles the lever and plays the
    /// redstone sound; nothing is placed next to it.
    #[test]
    fn bedrock_click_on_a_lever_toggles_it() {
        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        // A floor lever on its support block (components now break when the
        // block they sit on disappears).
        let lever = bedrock_world::block_states::with_property(
            bedrock_world::block_states::network_id("lever").unwrap(),
            "lever_direction",
            "up_north_south",
        )
        .unwrap();
        manager.world().set_block(
            2,
            79,
            3,
            bedrock_world::block_states::network_id("stone").unwrap(),
        );
        assert!(manager.world().set_block(2, 80, 3, lever));
        let on = bedrock_world::block_states::with_property(lever, "open_bit", "true").unwrap();

        let actions = right_click_actions(&manager, (2, 80, 3), 1, ItemStack::new(1, 1));
        // `onInteract()` edits the world inline, like PM's `World::setBlock`.
        assert_eq!(manager.world().block_at(2, 80, 3), on);
        assert_eq!(
            actions,
            vec![PluginAction::BroadcastSound {
                sound: LEVEL_SOUND_POWER_ON.to_string(),
                extra_data: -1,
                x: 2,
                y: 80,
                z: 3,
            }]
        );

        // The held block was not placed on the face that was clicked.
        assert_eq!(manager.world().block_at(2, 81, 3), AIR);
    }

    /// PM `Door::onInteract()`: the clicked half swings, the other half follows
    /// (both share `open_bit`) and one door sound is queued.
    #[test]
    fn bedrock_click_on_a_door_swings_both_halves() {
        use bedrock_world::block_states;

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        let lower = block_states::network_id("spruce_door").unwrap();
        let upper = block_states::with_property(lower, "upper_block_bit", "true").unwrap();
        assert!(manager.world().set_block(2, 80, 3, lower));
        assert!(manager.world().set_block(2, 81, 3, upper));

        let actions = right_click_actions(&manager, (2, 80, 3), 1, ItemStack::new(1, 1));
        assert_eq!(block_states::bool_property(manager.world().block_at(2, 80, 3), "open_bit"), Some(true));
        assert_eq!(block_states::bool_property(manager.world().block_at(2, 81, 3), "open_bit"), Some(true));
        assert!(!actions.is_empty(), "the door sound must be queued");
        assert_eq!(manager.world().block_at(2, 81, 4), AIR, "nothing is placed");
    }

    /// PM `CraftingTable::onInteract()`: the click opens window 10 instead of
    /// placing the held block against the table.
    #[test]
    fn bedrock_click_on_a_crafting_table_opens_the_workbench() {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        let table = bedrock_world::block_states::network_id("crafting_table").unwrap();
        assert!(manager.world().set_block(2, 80, 3, table));

        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position: (2, 80, 3),
                face: 1,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: ItemStack::new(1, 1),
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 0,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let out = manager
            .handle_session_packet(1, 0x1E, &writer.into_bytes())
            .expect("use item");

        assert!(
            out.iter().any(|packet| packet.packet_id() == 0x2E),
            "ContainerOpenPacket must be sent"
        );
        assert_eq!(
            manager.sessions.read()[&1]
                .open_container
                .as_ref()
                .map(|c| c.kind.as_str()),
            Some("crafting_table")
        );
        // The held block was not placed against the table.
        assert!(manager.sessions.read()[&1].pending_actions.is_empty());
        assert_eq!(manager.world().block_at(2, 81, 3), AIR);
    }

    /// A container whose inventory is not modelled yet (loom, grindstone,
    /// enchanting table, ...) still consumes the click: nothing may be placed
    /// against it.
    #[test]
    fn bedrock_click_on_an_unmodelled_container_places_nothing() {
        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        let loom = bedrock_world::block_states::network_id("loom").unwrap();
        assert!(manager.world().set_block(2, 80, 3, loom));

        let actions = right_click_actions(&manager, (2, 80, 3), 1, ItemStack::new(1, 1));
        assert!(actions.is_empty(), "no placement: {actions:?}");
        assert_eq!(manager.world().block_at(2, 81, 3), AIR);
        let map = manager.sessions.read();
        assert!(map[&1].open_container.is_none());
    }

    /// Q (`ItemStackRequest` `Drop`): the block leaves the hotbar as an item
    /// entity thrown from the eye along the look direction, so it can be
    /// picked up again, instead of vanishing from the inventory.
    #[test]
    fn dropping_a_block_spawns_an_item_entity() {
        use bedrock_protocol::packets::item_stack_request::{
            ItemStackContainerSlot, ItemStackRequestAction, ItemStackRequestPacket,
        };

        let manager = SessionManager::new();
        let mut session = joined_session(1, &[(0, 0)]);
        session.world = Arc::clone(manager.world());
        session.position = Vector3f::new(8.5, 4.0, 8.5);
        session.yaw = 0.0;
        session.pitch = 0.0;
        manager.add_session(session);

        let sand = ItemStack::new(
            crate::inventory::item_network_id("minecraft:sand").unwrap(),
            2,
        );
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1)
                .unwrap()
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, sand.clone());
        }
        let request = ItemStackRequestPacket::new(
            9,
            vec![ItemStackRequestAction::Drop {
                count: 1,
                source: ItemStackContainerSlot::new(crate::crafting::UI_INVENTORY, 0),
                randomly: false,
            }],
        );
        let mut writer = Writer::new();
        request.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x93, &writer.into_bytes())
            .expect("item stack request");

        let entities = manager.world().entities_snapshot();
        let dropped = entities
            .iter()
            .find(|entity| entity.network_type_id() == "minecraft:item")
            .expect("the dropped block is an item entity");
        let crate::entity::EntityKind::Item { item, .. } = &dropped.kind else {
            panic!("the drop did not spawn an item entity");
        };
        assert_eq!(item.network_id, sand.network_id);
        assert_eq!(item.count, 1);
        assert!(
            dropped.position.y > 5.0,
            "thrown from the eye, not the feet: {:?}",
            dropped.position
        );
        assert!(
            (dropped.position.x - 8.5).abs() < 1e-3
                && (dropped.position.z - 8.5).abs() < 1e-3
        );
        assert!(dropped.motion.z > 0.0, "thrown along +Z at yaw 0");
        assert_eq!(
            manager.sessions.read()[&1]
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, 0)
                .unwrap()
                .count,
            1
        );
    }

    #[test]
    fn dropping_a_block_with_container_36_spawns_an_item_entity() {
        use bedrock_protocol::packets::item_stack_request::{
            ItemStackContainerSlot, ItemStackRequestAction, ItemStackRequestPacket, UI_HOTBAR_ALT,
        };

        let manager = SessionManager::new();
        let mut session = joined_session(1, &[(0, 0)]);
        session.world = Arc::clone(manager.world());
        session.position = Vector3f::new(8.5, 4.0, 8.5);
        session.yaw = 0.0;
        session.pitch = 0.0;
        manager.add_session(session);

        let stone = ItemStack::new(
            crate::inventory::item_network_id("minecraft:stone").unwrap(),
            5,
        );
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1)
                .unwrap()
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 3, stone.clone());
        }
        let request = ItemStackRequestPacket::new(
            15,
            vec![ItemStackRequestAction::Drop {
                count: 2,
                source: ItemStackContainerSlot::new(UI_HOTBAR_ALT, 3),
                randomly: false,
            }],
        );
        let mut writer = Writer::new();
        request.encode_payload(&mut writer);
        let responses = manager
            .handle_session_packet(1, 0x93, &writer.into_bytes())
            .expect("item stack request");

        assert!(responses.iter().any(|p| p.packet_id() == 0x94));

        let entities = manager.world().entities_snapshot();
        let dropped = entities
            .iter()
            .find(|entity| entity.network_type_id() == "minecraft:item")
            .expect("the dropped block is an item entity");
        let crate::entity::EntityKind::Item { item, .. } = &dropped.kind else {
            panic!("the drop did not spawn an item entity");
        };
        assert_eq!(item.network_id, stone.network_id);
        assert_eq!(item.count, 2);
        assert_eq!(
            manager.sessions.read()[&1]
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, 3)
                .unwrap()
                .count,
            3
        );
    }

    #[test]
    fn dropping_item_via_inventory_transaction_spawns_entity() {
        use bedrock_protocol::packets::inventory_transaction::{
            InventoryTransactionPacket, NetworkInventoryAction, TransactionData,
            ACTION_MAGIC_SLOT_DROP_ITEM, SOURCE_CONTAINER, SOURCE_WORLD,
        };

        let manager = SessionManager::new();
        let mut session = joined_session(1, &[(0, 0)]);
        session.world = Arc::clone(manager.world());
        session.position = Vector3f::new(8.5, 4.0, 8.5);
        manager.add_session(session);

        let stone = ItemStack::new(
            crate::inventory::item_network_id("minecraft:stone").unwrap(),
            4,
        );
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1)
                .unwrap()
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, stone.clone());
        }

        let packet = InventoryTransactionPacket {
            request_id: 20,
            request_changed_slots: None,
            actions: vec![
                NetworkInventoryAction {
                    source_type: SOURCE_CONTAINER,
                    window_id: Some(WINDOW_ID_INVENTORY as i8),
                    source_flags: None,
                    inventory_slot: 0,
                    old_item: stone.clone(),
                    new_item: ItemStack::new(stone.network_id, 3),
                },
                NetworkInventoryAction {
                    source_type: SOURCE_WORLD,
                    window_id: None,
                    source_flags: None,
                    inventory_slot: ACTION_MAGIC_SLOT_DROP_ITEM,
                    old_item: ItemStack::empty(),
                    new_item: ItemStack::new(stone.network_id, 1),
                },
            ],
            data: TransactionData::Normal,
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x1E, &writer.into_bytes())
            .expect("inventory transaction");

        let entities = manager.world().entities_snapshot();
        let dropped = entities
            .iter()
            .find(|entity| entity.network_type_id() == "minecraft:item")
            .expect("the dropped block is an item entity");
        let crate::entity::EntityKind::Item { item, .. } = &dropped.kind else {
            panic!("the drop did not spawn an item entity");
        };
        assert_eq!(item.count, 1);
        assert_eq!(
            manager.sessions.read()[&1]
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, 0)
                .unwrap()
                .count,
            3
        );
    }

    /// `Dispenser::onInteract()`: the click opens a window with the block's
    /// real 9 slots, and an `ItemStackRequest` moves an item from the hotbar
    /// into it. The slots are persisted in the world, so the same inventory a
    /// player edits is what the dispenser fires from, and reopening the block
    /// shows the same contents.
    #[test]
    fn a_dispenser_window_moves_items_and_keeps_them() {
        use bedrock_protocol::packets::inventory_content::InventoryContentPacket;
        use bedrock_protocol::packets::item_stack_request::{
            ItemStackContainerSlot, ItemStackRequestAction, ItemStackRequestPacket,
        };

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        let dispenser = bedrock_world::block_states::network_id("dispenser").unwrap();
        assert!(manager.world().set_block(2, 80, 3, dispenser));

        // `ContainerOpenPacket` (window 4, dispenser type) + `InventoryContent`.
        let out = use_item_packets(&manager, (2, 80, 3), 1, ItemStack::new(1, 1));
        assert!(out.iter().any(|packet| packet.packet_id() == 0x2E));
        let content = out
            .iter()
            .find(|packet| packet.packet_id() == 0x31)
            .expect("the window contents are sent");
        let bytes = content.to_bytes().unwrap();
        let mut reader = Reader::new(&bytes);
        assert_eq!(
            reader.read_var_u32().unwrap(),
            InventoryContentPacket::PACKET_ID
        );
        let contents = InventoryContentPacket::decode_payload(&mut reader).expect("decode");
        assert_eq!(contents.window_id, 4);
        assert_eq!(contents.items.len(), 9);

        // Move one stone from the hotbar into the dispenser.
        let stone = ItemStack::new(
            crate::inventory::item_network_id("minecraft:stone").unwrap(),
            1,
        );
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1)
                .unwrap()
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, stone.clone());
        }
        let request = ItemStackRequestPacket::new(
            7,
            vec![ItemStackRequestAction::Place {
                count: 1,
                source: ItemStackContainerSlot::new(crate::crafting::UI_INVENTORY, 0),
                destination: ItemStackContainerSlot::new(4, 0),
            }],
        );
        let mut writer = Writer::new();
        request.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x93, &writer.into_bytes())
            .expect("item stack request");

        assert_eq!(
            manager.world().container_slots((2, 80, 3), 9)[0].network_id,
            stone.network_id,
            "the block owns the slot the client moved the item into"
        );
        assert!(manager.sessions.read()[&1]
            .inventory
            .window_slot(WINDOW_ID_INVENTORY, 0)
            .unwrap()
            .is_empty());

        // Closing (`ContainerClosePacket` 0x2F) keeps the contents in the block.
        manager
            .handle_session_packet(1, 0x2F, &[4, 6, 0])
            .expect("close");
        assert!(manager.sessions.read()[&1].inventory.block_container().is_none());
        assert_eq!(
            manager.world().container_slots((2, 80, 3), 9)[0].network_id,
            stone.network_id
        );

        // Reopening sends the stored contents again.
        let out = use_item_packets(&manager, (2, 80, 3), 1, ItemStack::new(1, 1));
        let content = out
            .iter()
            .find(|packet| packet.packet_id() == 0x31)
            .expect("contents on reopen");
        let bytes = content.to_bytes().unwrap();
        let mut reader = Reader::new(&bytes);
        reader.read_var_u32().unwrap();
        let contents = InventoryContentPacket::decode_payload(&mut reader).expect("decode");
        assert_eq!(contents.items[0].network_id, stone.network_id);
    }

    /// Dispatches a `UseItem` CLICK_BLOCK transaction and returns the packets
    /// the session answered with (the open window included).
    fn use_item_packets(
        manager: &SessionManager,
        block_position: (i32, i32, i32),
        face: u8,
        held: ItemStack,
    ) -> Vec<OutgoingPacket> {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };

        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position,
                face,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: held,
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 0,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x1E, &writer.into_bytes())
            .expect("use item")
    }

    /// `Door::place()`: a door takes the player's facing, gets its hinge side
    /// from the blocks beside it and places the upper half in the cell above.
    #[test]
    fn placing_a_door_uses_the_player_facing_and_places_both_halves() {
        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        // Yaw 90 = west (Bedrock yaw grows clockwise from south).
        placer.yaw = 90.0;
        manager.add_session(placer);

        assert!(manager.world().set_block(
            2,
            80,
            3,
            bedrock_world::block_states::network_id("stone").unwrap()
        ));
        let door = bedrock_world::block_states::network_id("spruce_door").unwrap();
        let mut held = ItemStack::new(
            crate::inventory::item_network_id("minecraft:spruce_door").unwrap_or(1),
            1,
        );
        held.block_runtime_id = door;

        let actions = right_click_actions(&manager, (2, 80, 3), 1, held);
        let placed: Vec<(i32, u32)> = actions
            .iter()
            .filter_map(|action| match action {
                PluginAction::SetBlock {
                    x, y, z, block_id, ..
                } if *x == 2 && *z == 3 => Some((*y, *block_id)),
                _ => None,
            })
            .collect();
        assert_eq!(placed.len(), 2, "lower and upper halves: {actions:?}");
        let (lower_y, lower) = placed[0];
        let (upper_y, upper) = placed[1];
        assert_eq!((lower_y, upper_y), (81, 82));
        assert_eq!(
            bedrock_world::block_states::string_property(lower, "minecraft:cardinal_direction"),
            Some("north"),
            "the door faces where the player looks (a quarter turn behind the state)"
        );
        assert_eq!(
            bedrock_world::block_states::string_property(upper, "minecraft:cardinal_direction"),
            Some("north")
        );
        assert_eq!(
            bedrock_world::block_states::bool_property(upper, "upper_block_bit"),
            Some(true)
        );
        assert_eq!(
            bedrock_world::block_states::bool_property(lower, "upper_block_bit"),
            Some(false)
        );
    }

    /// PM `Button::onInteract()` + `onScheduledUpdate()`: press, `power.on`,
    /// and after `getActivationTime()` ticks the button releases itself with
    /// `power.off`.
    #[test]
    fn a_pressed_button_releases_itself_through_the_tick() {
        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        let button = bedrock_world::block_states::with_property(
            bedrock_world::block_states::network_id("stone_button").unwrap(),
            "facing_direction",
            "1",
        )
        .unwrap();
        manager.world().set_block(
            2,
            79,
            3,
            bedrock_world::block_states::network_id("stone").unwrap(),
        );
        let pressed =
            bedrock_world::block_states::with_property(button, "button_pressed_bit", "true")
                .unwrap();
        assert!(manager.world().set_block(2, 80, 3, button));

        let actions = right_click_actions(&manager, (2, 80, 3), 1, ItemStack::new(1, 1));
        assert_eq!(manager.world().block_at(2, 80, 3), pressed);
        assert_eq!(
            actions,
            vec![PluginAction::BroadcastSound {
                sound: LEVEL_SOUND_POWER_ON.to_string(),
                extra_data: -1,
                x: 2,
                y: 80,
                z: 3,
            }]
        );
        assert_eq!(manager.world().scheduled_block_update_count(), 1);

        for _ in 0..19 {
            manager.tick();
        }
        assert_eq!(manager.world().block_at(2, 80, 3), pressed);

        manager.tick();
        assert_eq!(manager.world().block_at(2, 80, 3), button);
        assert_eq!(manager.world().scheduled_block_update_count(), 0);
        let power_off = {
            let map = manager.sessions.read();
            map.get(&1)
                .map(|session| {
                    session.pending_outgoing.iter().any(|packet| match packet {
                        OutgoingPacket::RawWire(bytes) => {
                            bytes.windows(9).any(|window| window == b"power.off")
                        }
                        _ => false,
                    })
                })
                .unwrap_or(false)
        };
        assert!(power_off, "the release must broadcast RedstonePowerOffSound");
    }

    /// PM `useItemOn`: sneaking with an item in hand skips `onInteract()` and
    /// places the block instead.
    #[test]
    fn sneaking_with_a_block_places_against_a_lever() {
        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        placer.is_sneaking = true;
        manager.add_session(placer);

        // A floor lever on its support block (components now break when the
        // block they sit on disappears).
        let lever = bedrock_world::block_states::with_property(
            bedrock_world::block_states::network_id("lever").unwrap(),
            "lever_direction",
            "up_north_south",
        )
        .unwrap();
        manager.world().set_block(
            2,
            79,
            3,
            bedrock_world::block_states::network_id("stone").unwrap(),
        );
        assert!(manager.world().set_block(2, 80, 3, lever));

        let mut held = ItemStack::new(1, 1);
        held.block_runtime_id = 999;
        let actions = right_click_actions(&manager, (2, 80, 3), 1, held);
        assert_eq!(
            actions,
            vec![
                PluginAction::SetBlock {
                    world: "world".to_string(),
                    x: 2,
                    y: 81,
                    z: 3,
                    block_id: 999,
                },
                PluginAction::BroadcastSound {
                    sound: LEVEL_SOUND_PLACE.to_string(),
                    extra_data: 999,
                    x: 2,
                    y: 81,
                    z: 3,
                },
            ]
        );
    }

    #[test]
    fn a_block_can_be_placed_into_the_flowing_stream() {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };
        use bedrock_protocol::ItemStack;

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        // Flowing water (not a source) in the cell the click targets.
        manager.world().set_block(
            2,
            80,
            3,
            fluid::Liquid {
                water: true,
                decay: 2,
                falling: false,
                still: true,
            }
            .state(),
        );

        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        let mut held = ItemStack::new(1, 1);
        held.block_runtime_id = stone;
        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position: (2, 79, 3),
                face: 1,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: held,
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 123,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x1E, &writer.into_bytes().to_vec())
            .expect("use item");
        let actions: Vec<PluginAction> = {
            let mut map = manager.sessions.write();
            std::mem::take(&mut map.get_mut(&1).expect("session").pending_actions)
        };
        assert!(
            actions.iter().any(|action| matches!(
                action,
                PluginAction::SetBlock { x: 2, y: 80, z: 3, block_id, .. } if *block_id == stone
            )),
            "`Block::canBePlacedAt()` accepts a liquid cell, got {actions:?}"
        );
        manager.apply_actions(&actions, 0);
        assert_eq!(manager.world().block_at(2, 80, 3), stone);

        // The flow must not take it back while the area keeps ticking.
        for _ in 0..40 {
            manager.tick();
        }
        assert_eq!(
            manager.world().block_at(2, 80, 3),
            stone,
            "the placed block survives the water updates"
        );
    }

    #[test]
    fn water_bucket_fills_and_empties_like_the_reference() {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };
        use bedrock_protocol::ItemStack;

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        // The hotbar slot must hold the bucket: PM swaps the held item
        // (`Item::pop()` + `$returnedItems`), it does not invent one.
        placer
            .inventory
            .set_window_slot(WINDOW_ID_INVENTORY, 0, ItemStack::new(fluid::WATER_BUCKET_ITEM, 1));
        manager.add_session(placer);

        let click = |held: i16, block_position: (i32, i32, i32), face: u8| {
            let packet = InventoryTransactionPacket {
                request_id: 0,
                request_changed_slots: None,
                actions: vec![],
                data: TransactionData::UseItem(UseItemData {
                    action_type: ACTION_CLICK_BLOCK,
                    trigger_type: 0,
                    block_position,
                    face,
                    hotbar_slot: 0,
                    hand: 0,
                    item_in_hand: ItemStack::new(held, 1),
                    player_position: (2.5, 80.06, 3.5),
                    click_position: (2.5, 80.0, 3.5),
                    block_runtime_id: 123,
                    client_interact_prediction: 0,
                    client_cooldown_state: 0,
                }),
            };
            let mut writer = Writer::new();
            packet.encode_payload(&mut writer);
            let payload = writer.into_bytes().to_vec();
            manager
                .handle_session_packet(1, 0x1E, &payload)
                .expect("use item");
            let actions: Vec<PluginAction> = {
                let mut map = manager.sessions.write();
                std::mem::take(&mut map.get_mut(&1).expect("session").pending_actions)
            };
            manager.apply_actions(&actions, 0);
            actions
        };
        let held_after = |manager: &SessionManager| {
            manager.sessions.read()[&1]
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, 0)
                .map(|item| (item.network_id, item.count))
        };

        // Emptying: `LiquidBucket::onInteractBlock()` places the *flowing*
        // form into the cell the click points at.
        let actions = click(fluid::WATER_BUCKET_ITEM, (2, 79, 3), 1);
        let flowing = fluid::Liquid {
            water: true,
            decay: 0,
            falling: false,
            still: false,
        }
        .state();
        assert_eq!(
            manager.world().block_at(2, 80, 3),
            flowing,
            "a placed bucket is a flowing source"
        );
        assert!(
            actions.iter().any(|action| matches!(
                action,
                PluginAction::BroadcastSound { sound, .. } if sound == "bucket.empty.water"
            )),
            "PM plays `BucketEmptyWaterSound`"
        );
        assert_eq!(
            held_after(&manager),
            Some((fluid::BUCKET_ITEM, 1)),
            "the water bucket turns back into an empty bucket"
        );

        // Filling: `Bucket::onInteractBlock()` takes a source and gives the
        // matching liquid bucket back.
        let actions = click(fluid::BUCKET_ITEM, (2, 80, 3), 1);
        assert_eq!(manager.world().block_at(2, 80, 3), AIR);
        assert!(
            actions.iter().any(|action| matches!(
                action,
                PluginAction::BroadcastSound { sound, .. } if sound == "bucket.fill.water"
            )),
            "PM plays `BucketFillWaterSound`"
        );
        assert_eq!(
            held_after(&manager),
            Some((fluid::WATER_BUCKET_ITEM, 1)),
            "the empty bucket becomes a water bucket"
        );

        // A flowing cell is not a source: the bucket stays empty.
        manager
            .sessions
            .write()
            .get_mut(&1)
            .expect("session")
            .inventory
            .set_window_slot(WINDOW_ID_INVENTORY, 0, ItemStack::new(fluid::BUCKET_ITEM, 1));
        manager.world().set_block(
            2,
            80,
            3,
            fluid::Liquid {
                water: true,
                decay: 2,
                falling: false,
                still: true,
            }
            .state(),
        );
        let actions = click(fluid::BUCKET_ITEM, (2, 80, 3), 1);
        assert!(actions.is_empty());
        assert_eq!(
            held_after(&manager),
            Some((fluid::BUCKET_ITEM, 1)),
            "`isSource()` is required to fill a bucket"
        );
    }

    #[test]
    fn bedrock_use_item_place_reaches_both_queues_with_real_id() {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };
        use bedrock_protocol::ItemStack;

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        // Production shares one WorldState between the manager and every
        // session (dispatch_webrtc_packet re-points session.world): the
        // occupancy check needs the same world the manager edits.
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        // Clicked block (2,79,3) face 1 (up) -> target (2,80,3) in the sky,
        // air in both worlds. Placed id 999 is deliberately NOT stone/air:
        // both sync directions must forward the real id, never a fallback.
        let mut held = ItemStack::new(1, 1);
        held.block_runtime_id = 999;
        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position: (2, 79, 3),
                face: 1,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: held,
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 123, // clicked block's id, not the placed one
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let payload = writer.into_bytes().to_vec();
        manager
            .handle_session_packet(1, 0x1E, &payload)
            .expect("use item");

        // handle_session_packet holds the session lock and cannot apply
        // actions inline (what dispatch_webrtc_packet does after releasing
        // it): drain the queued SetBlock and apply it like dispatch does.
        let actions: Vec<PluginAction> = {
            let mut map = manager.sessions.write();
            let session = map.get_mut(&1).expect("placer session");
            std::mem::take(&mut session.pending_actions)
        };
        assert_eq!(
            actions,
            vec![
                PluginAction::SetBlock {
                    world: "world".to_string(),
                    x: 2,
                    y: 80,
                    z: 3,
                    block_id: 999,
                },
                // PM `BlockPlaceSound`: the place sound is broadcast too.
                PluginAction::BroadcastSound {
                    sound: LEVEL_SOUND_PLACE.to_string(),
                    extra_data: 999,
                    x: 2,
                    y: 80,
                    z: 3,
                },
            ]
        );
        manager.apply_actions(&actions, 0);

        // Manager world holds the real id.
        assert_eq!(manager.world().block_at(2, 80, 3), 999);
        // Fase 2 (Java -> Bedrock style, here Bedrock placer -> viewers):
        // exactly one UpdateBlock 0x15 with the real id, payload byte-exact.
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 2, "block + place sound");
            // The sound is broadcast while the action is applied, the block
            // update is flushed by the `poll_block_changes` at the end, so the
            // order is sound-then-update (assert by content, not index).
            assert!(viewer
                .pending_outgoing
                .contains(&OutgoingPacket::RawWire(update_block_wire(
                    2, 80, 3, 999
                ))));
            let mut sound = Vec::new();
            {
                let mut writer = Writer::new();
                writer.write_var_u32(LEVEL_SOUND_EVENT_PACKET_ID);
                sound.extend_from_slice(&writer.into_bytes());
            }
            sound.extend_from_slice(&level_sound_event_wire(
                LEVEL_SOUND_PLACE,
                2.5,
                80.5,
                3.5,
                999,
            ));
            assert!(viewer.pending_outgoing.contains(&OutgoingPacket::RawWire(sound)));
        }
        // Fase 1: the same real id is queued for the Java bridge.
        assert_eq!(
            manager.world().take_changes(),
            vec![BlockChange::new(2, 80, 3, 999)]
        );
        // A second poll re-sends nothing (no echo duplication).
        assert_eq!(manager.poll_block_changes(), 0);
    }

    /// PM `World::useItemOn` refuses a placement whose block boxes intersect an
    /// entity: a player standing inside the target cell must not be able to
    /// place a block into itself (the reported "player trapped inside the
    /// block"). The client's prediction is undone by resending the column.
    #[test]
    fn bedrock_use_item_place_inside_the_player_is_refused() {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };
        use bedrock_protocol::ItemStack;

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        // Standing in (2,80,3): the own hitbox overlaps the target cell.
        placer.position = Vector3f::new(2.5, 80.0, 3.5);
        manager.add_session(placer);

        let mut held = ItemStack::new(1, 1);
        held.block_runtime_id = bedrock_world::block_id::STONE;
        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position: (2, 79, 3),
                face: 1,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: held,
                player_position: (2.5, 80.0, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 123,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let payload = writer.into_bytes().to_vec();
        let out = manager
            .handle_session_packet(1, 0x1E, &payload)
            .expect("use item");

        {
            let mut map = manager.sessions.write();
            let session = map.get_mut(&1).expect("placer session");
            assert!(
                session.pending_actions.is_empty(),
                "no SetBlock/sound for a refused placement: {:?}",
                session.pending_actions
            );
            // The refused cell is no longer marked as sent, so the column is
            // streamed again and the client's predicted block disappears.
            assert!(!session.sent_chunks.contains(&(0, 0)));
        }
        assert!(
            out.iter()
                .any(|outgoing| matches!(outgoing, OutgoingPacket::LevelChunk(_))),
            "the predicted ghost block is undone with the column"
        );
    }

    #[test]
    fn bedrock_use_item_place_into_occupied_cell_is_ignored() {
        use bedrock_protocol::packets::inventory_transaction::{
            TransactionData, ACTION_CLICK_BLOCK, UseItemData,
        };
        use bedrock_protocol::ItemStack;

        let manager = SessionManager::new();
        let mut placer = joined_session(1, &[(0, 0)]);
        placer.world = Arc::clone(manager.world());
        manager.add_session(placer);

        // Occupy the target first (direct edit, both queues drained).
        assert!(manager.world().set_block(2, 80, 3, 111));
        assert_eq!(manager.poll_block_changes(), 1);
        assert!(manager.world().take_changes().len() == 1);
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1).unwrap().pending_outgoing.clear();
        }

        let mut held = ItemStack::new(1, 1);
        held.block_runtime_id = 999;
        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position: (2, 79, 3),
                face: 1,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: held,
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 123,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let payload = writer.into_bytes().to_vec();
        manager
            .handle_session_packet(1, 0x1E, &payload)
            .expect("use item");

        // Occupied -> no SetBlock queued, world keeps 111, no UpdateBlock.
        let actions: Vec<PluginAction> = {
            let mut map = manager.sessions.write();
            let session = map.get_mut(&1).expect("placer session");
            std::mem::take(&mut session.pending_actions)
        };
        assert!(actions.is_empty());
        assert_eq!(manager.world().block_at(2, 80, 3), 111);
        assert_eq!(manager.poll_block_changes(), 0);
        assert!(manager.world().take_changes().is_empty());
    }

    /// Java's `set_time` carries the game time as the "world age" and the
    /// client animates the clouds from it, so it must count every tick and
    /// ignore `/time set` (a constant age made the clouds snap back).
    #[test]
    fn game_time_counts_ticks_and_ignores_time_set() {
        let manager = SessionManager::new();
        let world = manager.world().clone();
        let start = world.game_time();
        world.tick();
        world.tick();
        assert_eq!(world.game_time(), start + 2);
        world.set_time(6000);
        assert_eq!(world.game_time(), start + 2, "game time is not the time of day");
    }

    #[test]
    fn tick_world_time_advances_and_broadcasts_every_interval_and_on_jump() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));
        let start = manager.world().time();

        // No broadcast before the interval elapses.
        for _ in 0..(TIME_BROADCAST_INTERVAL_TICKS - 1) {
            manager.tick_world_time();
        }
        assert!(manager.sessions.read()[&1].pending_outgoing.is_empty());
        assert_eq!(manager.world().time(), start + TIME_BROADCAST_INTERVAL_TICKS - 1);

        // Interval reached: one SetTime (0x0A) with the current time.
        let time = manager.tick_world_time();
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 1);
            assert_eq!(viewer.pending_outgoing[0].packet_id(), 0x0A);
            let OutgoingPacket::RawWire(bytes) = &viewer.pending_outgoing[0] else {
                panic!("expected RawWire SetTime");
            };
            assert_eq!(bytes, &set_time_wire(time));
        }

        // A jump (`/time set` via host/plugin) broadcasts on the next
        // tick, without waiting for the interval.
        manager.world().set_time(6_000);
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1).unwrap().pending_outgoing.clear();
        }
        let time = manager.tick_world_time();
        assert_eq!(time, 6_001);
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 1);
            let OutgoingPacket::RawWire(bytes) = &viewer.pending_outgoing[0] else {
                panic!("expected RawWire SetTime after jump");
            };
            assert_eq!(bytes, &set_time_wire(6_001));
        }

        // Stopped time does not advance, but the periodic broadcast
        // still re-sends it (clients would otherwise drift locally).
        manager.world().stop_time();
        for _ in 0..TIME_BROADCAST_INTERVAL_TICKS {
            assert_eq!(manager.tick_world_time(), 6_001);
        }
        let map = manager.sessions.read();
        assert!(!map[&1].pending_outgoing.is_empty());
    }

    #[test]
    fn unified_tick_advances_world_and_forwards_block_once() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, &[(0, 0)]));
        let start_tick = manager.current_tick();
        let start_time = manager.world().time();

        // A Java-style host edit with no plugin action must reach the
        // Bedrock viewer on the unified tick, exactly once.
        assert!(manager.world().set_block(2, 64, 3, 77));
        let report = manager.tick();
        assert_eq!(report.tick, start_tick + 1);
        assert_eq!(manager.current_tick(), report.tick);
        assert_eq!(report.world_time, start_time + 1);
        assert_eq!(manager.world().time(), start_time + 1);
        assert_eq!(report.block_changes, 1);
        assert_eq!(report.virtual_queued, 0);
        assert_eq!(report.prespawn_forced, 0);
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 1);
            assert_eq!(viewer.pending_outgoing[0].packet_id(), UPDATE_BLOCK_PACKET_ID);
            assert_eq!(
                viewer.pending_outgoing[0],
                OutgoingPacket::RawWire(update_block_wire(2, 64, 3, 77))
            );
        }
        // Second tick with no new edits sends nothing (idempotent poll).
        let report = manager.tick();
        assert_eq!(report.block_changes, 0);
        assert_eq!(report.world_time, start_time + 2);
        // Fase 1 queue untouched by the Bedrock tick: Java still gets it.
        assert_eq!(
            manager.world().take_changes(),
            vec![BlockChange::new(2, 64, 3, 77)]
        );
    }

    #[test]
    fn java_break_via_hooks_reaches_bedrock_viewer_on_tick() {
        use crate::java_hooks::CoreHooks;
        use java_bridge::ServerHooks;

        let manager = Arc::new(SessionManager::new());
        manager.add_session(joined_session(1, &[(0, 0)]));
        let hooks = CoreHooks::new(
            Arc::clone(&manager),
            "test".to_string(),
            12,
            0,
            "flat".to_string(),
        );

        // Seed a solid block and drain both sync queues, so only the
        // break below is forwarded.
        assert!(manager.world().set_block(2, 64, 3, 999));
        assert_eq!(manager.poll_block_changes(), 1);
        assert_eq!(manager.world().take_changes().len(), 1);
        manager
            .sessions
            .write()
            .get_mut(&1)
            .unwrap()
            .pending_outgoing
            .clear();

        // Java breaks it through the production hook (`world.set_block`).
        assert!(hooks.break_block(2, 64, 3));
        assert_eq!(manager.world().block_at(2, 64, 3), AIR);

        // `World::useBreakOn` order: the destroy particles go out with the
        // break itself, and the tick forwards the AIR edit as a single
        // `UpdateBlockPacket` (the `changedBlocks` flush never repeats the
        // particles, which used to arrive twice, one tick apart).
        let report = manager.tick();
        assert_eq!(report.block_changes, 1);
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 2);
            assert_eq!(
                viewer.pending_outgoing[0].packet_id(),
                LEVEL_EVENT_PACKET_ID
            );
            assert_eq!(
                viewer.pending_outgoing[1],
                OutgoingPacket::RawWire(update_block_wire(2, 64, 3, AIR))
            );
        }
        // Fase 1 queue untouched by the Bedrock tick: Java viewers still
        // get the same edit through `drain_block_changes`.
        let drained = hooks.drain_block_changes();
        assert_eq!(drained.len(), 1);
        assert_eq!((drained[0].x, drained[0].y, drained[0].z), (2, 64, 3));
        assert_eq!(drained[0].network_id, Some(AIR));
        assert_eq!(drained[0].kind, "air");
    }

    #[test]
    fn bedrock_break_reaches_java_drain_with_air_id() {
        use crate::java_hooks::CoreHooks;
        use java_bridge::ServerHooks;

        let manager = Arc::new(SessionManager::new());
        manager.add_session(joined_session(1, &[(0, 0)]));
        let hooks = CoreHooks::new(
            Arc::clone(&manager),
            "test".to_string(),
            12,
            0,
            "flat".to_string(),
        );

        assert!(manager.world().set_block(2, 64, 3, 999));
        assert_eq!(manager.poll_block_changes(), 1);
        assert_eq!(hooks.drain_block_changes().len(), 1);

        // Bedrock breaks it (`handle_block_actions` -> `SetBlock(AIR)`).
        let actions = vec![PluginAction::SetBlock {
            world: "world".to_string(),
            x: 2,
            y: 64,
            z: 3,
            block_id: AIR,
        }];
        manager.apply_actions(&actions, 0);
        assert_eq!(manager.world().block_at(2, 64, 3), AIR);

        // The Java-facing queue carries the same edit with the AIR id.
        let drained = hooks.drain_block_changes();
        assert_eq!(drained.len(), 1);
        assert_eq!((drained[0].x, drained[0].y, drained[0].z), (2, 64, 3));
        assert_eq!(drained[0].network_id, Some(AIR));
        assert_eq!(drained[0].kind, "air");
    }

    #[test]
    fn viewer_without_chunk_misses_update_but_chunk_carries_edit() {
        let manager = SessionManager::new();
        // Session 1 only holds chunk (9, 9); the edit lands in (0, 0).
        manager.add_session(joined_session(1, &[(9, 9)]));

        assert!(manager.world().set_block(1, 64, 1, 999));
        assert_eq!(manager.poll_block_changes(), 0);
        assert_eq!(manager.world().take_changes().len(), 1);

        // Break it while session 1 has no (0, 0) in view: no UpdateBlock
        // recipient and no LevelChunk fallback (same gate), so nothing is
        // queued for the viewer right now.
        assert!(manager.world().set_block(1, 64, 1, AIR));
        assert_eq!(manager.poll_block_changes(), 0);
        assert!(manager.sessions.read()[&1].pending_outgoing.is_empty());
        assert_eq!(manager.world().take_changes().len(), 1);

        // The chunk generated afterwards (what the viewer will stream)
        // already carries the edit, so the viewer converges without ever
        // receiving an UpdateBlockPacket.
        let chunk = manager.world().get_chunk(0, 0);
        assert_eq!(chunk.get_block(1, 64, 1), AIR);
    }

    fn action(action_type: i32, pos: (i32, i32, i32), face: i32) -> PlayerBlockAction {
        PlayerBlockAction {
            action_type,
            position: Some(pos),
            face: Some(face),
        }
    }

    /// PM `Player::attackBlock` (survival): START_BREAK creates the
    /// `SurvivalBlockBreakHandler` and broadcasts `BLOCK_START_BREAK` with
    /// `65535 * breakSpeed`, which is what lets the client render the dig
    /// progress and eventually send `PREDICT_DESTROY_BLOCK`.
    #[test]
    fn survival_start_break_creates_handler_and_broadcasts_start_break() {
        let mut session = joined_session(1, &[(0, 0)]);
        session.gamemode = 0; // survival
        session.position = Vector3f::new(0.5, 4.62, 0.5);

        session.apply_block_actions(vec![action(BLOCK_ACTION_START_BREAK, (0, 3, 0), 1)]);

        let handler = session
            .break_handler
            .as_ref()
            .expect("survival START_BREAK must create the dig handler");
        assert_eq!(handler.pos, (0, 3, 0));
        // Grass (hardness 0.6), bare hand compatible (x1.5) -> 0.9 s = 18
        // ticks -> 1/18 progress per tick.
        assert!((handler.break_speed - 1.0 / 18.0).abs() < 1e-6);

        let queued = session
            .pending_actions
            .iter()
            .find_map(|action| match action {
                PluginAction::BroadcastLevelEvent {
                    event_id,
                    event_data,
                    x,
                    y,
                    z,
                } => Some((*event_id, *event_data, *x, *y, *z)),
                _ => None,
            })
            .expect("BLOCK_START_BREAK must be queued");
        assert_eq!(queued.0, LEVEL_EVENT_BLOCK_START_BREAK);
        assert_eq!(queued.1, (65535.0 / 18.0) as i32);
        assert_eq!((queued.2, queued.3, queued.4), (0, 3, 0));
    }

    /// A creative client that still *digs* (instead of predicting the break
    /// immediately) must get instabuild progress: the handler is created with
    /// `break_speed = 1.0` and `BLOCK_START_BREAK` carries the maximum speed.
    /// PM skips the handler in creative because its client predicts the
    /// break; a client whose creative abilities have not settled digs, and
    /// dropping the dig left every break unsynced.
    #[test]
    fn creative_start_break_serves_instant_dig_progress() {
        let mut session = joined_session(1, &[(0, 0)]);
        session.gamemode = 1; // creative

        session.apply_block_actions(vec![action(BLOCK_ACTION_START_BREAK, (0, 3, 0), 1)]);

        let handler = session
            .break_handler
            .as_ref()
            .expect("creative dig must still get a handler");
        assert!((handler.break_speed - 1.0).abs() < 1e-6);
        let speed = session
            .pending_actions
            .iter()
            .find_map(|action| match action {
                PluginAction::BroadcastLevelEvent {
                    event_id,
                    event_data,
                    ..
                } if *event_id == LEVEL_EVENT_BLOCK_START_BREAK => Some(*event_data),
                _ => None,
            })
            .expect("BLOCK_START_BREAK must be queued");
        assert_eq!(speed, 65535);
    }

    /// CONTINUE_DESTROY on the same target does not restart the dig and does
    /// not fire a second left-click (PM `$lastBlockAttacked` dedup).
    #[test]
    fn continue_destroy_on_same_block_is_ignored() {
        let mut session = joined_session(1, &[(0, 0)]);
        session.gamemode = 0;
        session.position = Vector3f::new(0.5, 4.62, 0.5);

        session.apply_block_actions(vec![action(BLOCK_ACTION_START_BREAK, (0, 3, 0), 1)]);
        session.break_handler.as_mut().unwrap().break_progress = 0.4;
        session.pending_actions.clear();

        session.apply_block_actions(vec![action(
            BLOCK_ACTION_CONTINUE_DESTROY,
            (0, 3, 0),
            1,
        )]);

        let handler = session.break_handler.as_ref().expect("dig continues");
        assert!((handler.break_progress - 0.4).abs() < 1e-6);
        assert!(session.pending_actions.is_empty());
    }

    /// STOP_BREAK drops the handler and queues `BLOCK_STOP_BREAK`
    /// (PM handler `__destruct`), resetting the client's crack.
    #[test]
    fn stop_break_drops_handler_and_broadcasts_stop_break() {
        let mut session = joined_session(1, &[(0, 0)]);
        session.gamemode = 0;
        session.break_handler = Some(BreakHandlerState {
            pos: (0, 3, 0),
            targeted_face: 1,
            break_speed: 0.5,
            break_progress: 0.2,
            fx_ticker: 0,
            max_player_distance: 16,
        });

        session.apply_block_actions(vec![action(BLOCK_ACTION_STOP_BREAK, (0, 3, 0), 1)]);

        assert!(session.break_handler.is_none());
        assert!(session.pending_actions.iter().any(|action| matches!(
            action,
            PluginAction::BroadcastLevelEvent { event_id, .. }
                if *event_id == LEVEL_EVENT_BLOCK_STOP_BREAK
        )));
    }

    /// PREDICT_DESTROY is the authoritative break: it queues AIR for the
    /// world and drops the handler, broadcasting `BLOCK_STOP_BREAK`
    /// (PM `breakBlock` calls `stopBreakBlock` first).
    #[test]
    fn predict_destroy_sets_air_and_stops_handler() {
        let mut session = joined_session(1, &[(0, 0)]);
        session.gamemode = 0;
        session.break_handler = Some(BreakHandlerState {
            pos: (0, 3, 0),
            targeted_face: 1,
            break_speed: 0.5,
            break_progress: 0.9,
            fx_ticker: 0,
            max_player_distance: 16,
        });

        session.apply_block_actions(vec![action(
            BLOCK_ACTION_PREDICT_DESTROY,
            (0, 3, 0),
            1,
        )]);

        assert!(session.break_handler.is_none());
        assert!(session
            .pending_actions
            .iter()
            .any(|action| matches!(action, PluginAction::SetBlock { block_id, .. } if *block_id == AIR)));
        assert!(session.pending_actions.iter().any(|action| matches!(
            action,
            PluginAction::BroadcastLevelEvent { event_id, .. }
                if *event_id == LEVEL_EVENT_BLOCK_STOP_BREAK
        )));
        assert!(session.pending_actions.iter().any(|action| matches!(
            action,
            PluginAction::BroadcastLevelEvent { event_id, .. }
                if *event_id == LEVEL_EVENT_PARTICLE_DESTROY_BLOCK
        )));
    }

    /// The central tick advances dig progress and drops the handler at
    /// completion (PM `update()` returns false -> `$blockBreakHandler =
    /// null` -> `__destruct` broadcasts `BLOCK_STOP_BREAK`).
    #[test]
    fn tick_advances_break_handler_and_stops_at_completion() {
        let manager = SessionManager::new();
        let mut session = joined_session(1, &[(0, 0)]);
        session.gamemode = 0;
        session.position = Vector3f::new(0.5, 4.62, 0.5);
        session.break_handler = Some(BreakHandlerState {
            pos: (0, 3, 0),
            targeted_face: 1,
            break_speed: 0.5,
            break_progress: 0.0,
            fx_ticker: 0,
            max_player_distance: 16,
        });
        manager.add_session(session);

        manager.tick(); // +0.5
        {
            let map = manager.sessions.read();
            let handler = map[&1].break_handler.as_ref().expect("still digging");
            assert!((handler.break_progress - 0.5).abs() < 1e-6);
        }
        manager.tick(); // +0.5 -> complete
        {
            let map = manager.sessions.read();
            assert!(map[&1].break_handler.is_none());
            assert!(map[&1].pending_outgoing.iter().any(|packet| {
                let OutgoingPacket::RawWire(bytes) = packet else {
                    return false;
                };
                bytes.first() == Some(&(LEVEL_EVENT_PACKET_ID as u8))
            }));
        }
        // Completion is server-authoritative: the block is gone in the world
        // (and therefore enqueued for both Bedrock and Java sync).
        assert_eq!(manager.world().block_at(0, 3, 0), AIR);
    }

    /// Walking away drops the handler (PM distance gate).
    #[test]
    fn tick_drops_break_handler_when_player_walks_away() {
        let manager = SessionManager::new();
        let mut session = joined_session(1, &[(0, 0)]);
        session.gamemode = 0;
        session.position = Vector3f::new(500.0, 4.62, 500.0);
        session.break_handler = Some(BreakHandlerState {
            pos: (0, 3, 0),
            targeted_face: 1,
            break_speed: 0.5,
            break_progress: 0.0,
            fx_ticker: 0,
            max_player_distance: 16,
        });
        manager.add_session(session);
        manager.tick();
        let map = manager.sessions.read();
        assert!(map[&1].break_handler.is_none());
        assert!(map[&1].pending_outgoing.iter().any(|packet| {
            let OutgoingPacket::RawWire(bytes) = packet else {
                return false;
            };
            bytes.first() == Some(&(LEVEL_EVENT_PACKET_ID as u8))
        }));
    }

    #[test]
    fn tick_drives_chunk_requests_without_inbound_packets() {
        // `NetworkSession::tick()` -> `Player::doChunkRequests()`: a
        // PreSpawn session that received `RequestChunkRadius` (radius 10
        // clamped from the client's 80) must stream PublisherUpdate +
        // `CHUNK_SENDING_PER_TICK` LevelChunks per central tick, with no
        // inbound packet ever arriving (the client sits in
        // "Locating/Generating the world" until it sees terrain).
        let manager = SessionManager::new();
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(1, addr);
        session.state = SessionState::PreSpawn;
        session.view_distance_received = true;
        session.chunk_radius = 10;
        session.next_chunk_order_run = 0;
        manager.add_session(session);
        // A session that never received a view distance is skipped.
        let idle_addr: SocketAddr = "127.0.0.1:19133".parse().unwrap();
        let mut idle = PlayerSession::new(2, idle_addr);
        idle.state = SessionState::PreSpawn;
        manager.add_session(idle);

        // First pass: ordering only. Terrain comes from the off-tick pipeline,
        // so the tick queues the PublisherUpdate and sends no chunk yet.
        let report = manager.tick();
        assert_eq!(report.chunk_packets_queued, 1);
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 1);
            // PublisherUpdate precedes the chunks it unlocks.
            assert!(matches!(
                viewer.pending_outgoing[0],
                OutgoingPacket::NetworkChunkPublisherUpdate(_)
            ));
            assert!(viewer.sent_chunks.is_empty());
            assert!(map[&2].pending_outgoing.is_empty());
            assert!(map[&2].sent_chunks.is_empty());
        }

        // The pipeline warms the columns the ordering pass selected (on rayon
        // in production; synchronously here); the tick then streams them.
        let warm: Vec<(i32, i32)> = manager
            .sessions
            .read()
            .get(&1)
            .expect("session")
            .chunk_load_queue
            .iter()
            .take(2 * CHUNK_SENDING_PER_TICK)
            .copied()
            .collect();
        manager.warm_chunks(&warm);

        let report = manager.tick();
        assert_eq!(report.chunk_packets_queued, CHUNK_SENDING_PER_TICK);
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(
                viewer.pending_outgoing
                    .iter()
                    .filter(|p| matches!(p, OutgoingPacket::LevelChunk(_)))
                    .count(),
                CHUNK_SENDING_PER_TICK
            );
            assert_eq!(viewer.sent_chunks.len(), CHUNK_SENDING_PER_TICK);
        }

        // The tick flush (`flushGamePacketQueue`) encodes what the tick
        // queued and empties the queue; the next tick queues the next
        // batch of 4 with no inbound packet in between.
        let drained = manager.drain_pending_outgoing_bytes();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].0, addr);
        assert!(!drained[0].1.is_empty());
        assert!(manager.sessions.read()[&1].pending_outgoing.is_empty());

        let report = manager.tick();
        assert_eq!(report.chunk_packets_queued, CHUNK_SENDING_PER_TICK);
        let map = manager.sessions.read();
        assert_eq!(map[&1].sent_chunks.len(), 2 * CHUNK_SENDING_PER_TICK);
        assert_eq!(
            map[&1]
                .pending_outgoing
                .iter()
                .filter(|p| matches!(p, OutgoingPacket::LevelChunk(_)))
                .count(),
            CHUNK_SENDING_PER_TICK
        );
    }
}

#[cfg(test)]
mod mob_look_sync_tests {
    use super::*;
    use std::net::SocketAddr;

    /// A mob standing on solid ground must be reported as such: the client
    /// animates falling actors (chicken wing flap) from this flag.
    #[test]
    fn a_mob_on_the_ground_is_reported_as_on_ground() {
        let manager = SessionManager::with_generator(Arc::new(FlatGenerator::new()));
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(1, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.position = Vector3f::new(2.5, 4.0, 4.5);
        session.sent_chunks = [(0, 0)].into_iter().collect();
        session.world = Arc::clone(manager.world());
        manager.add_session(session);
        manager
            .world()
            .spawn_mob("chicken", Vector3f::new(4.5, 4.0, 4.5))
            .expect("chicken is spawnable");
        manager.sync_entities();

        // Let it fall to the flat surface first.
        for _ in 0..20 {
            manager.tick();
            let mut map = manager.sessions.write();
            map.get_mut(&1).unwrap().pending_outgoing.clear();
        }

        let mut deltas = 0;
        for _ in 0..100 {
            manager.tick();
            let queued: Vec<OutgoingPacket> = {
                let mut map = manager.sessions.write();
                std::mem::take(&mut map.get_mut(&1).expect("session").pending_outgoing)
            };
            for packet in queued {
                if let OutgoingPacket::MoveActorDelta(packet) = packet {
                    deltas += 1;
                    assert!(
                        packet.on_ground,
                        "a walking mob on flat ground is airborne on the wire"
                    );
                }
            }
        }
        assert!(deltas > 0, "the chicken moved and sent packets");
    }

    /// `look_at_player` only turns the head; the wire must carry it: the
    /// move packet's `head_yaw` differs from its body `yaw` once the mob
    /// looks at the player.
    #[test]
    fn a_mob_looking_at_a_player_sends_its_head_yaw() {
        let manager = SessionManager::with_generator(Arc::new(FlatGenerator::new()));
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(1, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.position = Vector3f::new(2.5, 4.0, 4.5);
        session.sent_chunks = [(0, 0)].into_iter().collect();
        session.world = Arc::clone(manager.world());
        manager.add_session(session);
        manager
            .world()
            .spawn_mob("cow", Vector3f::new(4.5, 4.0, 4.5))
            .expect("cow is spawnable");
        assert!(manager.sync_entities() > 0, "the cow spawns for the viewer");

        let mut saw_head_yaw = false;
        for _ in 0..2000 {
            manager.tick();
            let queued: Vec<OutgoingPacket> = {
                let mut map = manager.sessions.write();
                std::mem::take(&mut map.get_mut(&1).expect("session").pending_outgoing)
            };
            for packet in queued {
                if let OutgoingPacket::MoveActorDelta(packet) = packet {
                    if let (Some(yaw), Some(head_yaw)) = (packet.yaw, packet.head_yaw) {
                        let delta = (head_yaw - yaw).abs();
                        if delta.min(360.0 - delta) > 5.0 {
                            saw_head_yaw = true;
                        }
                    }
                }
            }
            if saw_head_yaw {
                break;
            }
        }
        assert!(
            saw_head_yaw,
            "the mob's head yaw must reach its viewers"
        );
    }
}

#[cfg(test)]
mod virtual_visibility_tests {
    use super::*;
    use std::net::SocketAddr;

    fn joined_session(id: u64, username: &str) -> PlayerSession {
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.username = username.to_string();
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.position = Vector3f::new(0.5, 63.0, 0.5);
        session
    }

    fn register_virtual(manager: &SessionManager, name: &str, x: f64, y: f64, z: f64) {
        let mut player =
            PlayerContext::new(name, "127.0.0.1:25565".parse().unwrap());
        player.is_virtual = true;
        player.x = x;
        player.y = y;
        player.z = z;
        manager.registry().upsert(player);
    }

    fn move_virtual(manager: &SessionManager, name: &str, x: f64, y: f64, z: f64) {
        let mut player = manager.registry().get(name).expect("virtual registered");
        player.apply_position(x, y, z, player.yaw, player.pitch);
        manager.registry().upsert(player);
    }

    #[test]
    fn virtual_spawn_emits_player_list_and_add_player() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);

        // PlayerList addition + AddPlayer for the single Bedrock viewer.
        assert_eq!(manager.poll_virtual_players(), 2);
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            assert_eq!(viewer.pending_outgoing.len(), 2);
            assert!(matches!(
                &viewer.pending_outgoing[0],
                OutgoingPacket::PlayerList(packet)
                    if packet.entries.len() == 1
                        && packet.entries[0].username == ".Procatin0"
            ));
            let OutgoingPacket::AddPlayer(packet) = &viewer.pending_outgoing[1] else {
                panic!("expected AddPlayer for virtual");
            };
            assert_eq!(packet.username, ".Procatin0");
            assert_eq!(packet.actor_runtime_id, 10_000_000);
            // Feet position straight from the virtual snapshot.
            assert_eq!(packet.position, Vector3f::new(2.5, 63.0, -1.5));
            assert_eq!(packet.game_mode, 0);
        }
        // Idempotent: a second poll without changes queues nothing.
        assert_eq!(manager.poll_virtual_players(), 0);
    }

    #[test]
    fn virtual_move_emits_move_actor_absolute() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 2);

        // Small moves go on the interpolated delta channel
        // (`MoveActorDeltaPacket`, `ticks = 1`), not the snap absolute one.
        move_virtual(&manager, "Procatin0", 4.5, 64.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 1);
        let map = manager.sessions.read();
        let viewer = &map[&1];
        let OutgoingPacket::MoveActorDelta(packet) = &viewer.pending_outgoing[2] else {
            panic!("expected MoveActorDelta for virtual move");
        };
        assert_eq!(packet.actor_runtime_id, 10_000_000);
        assert_eq!(packet.ticks, 1);
        assert!(!packet.teleport);
        // Eye position (feet + 1.62), like Bedrock players.
        assert_eq!(packet.x_pos, Some(4.5));
        assert_eq!(packet.y_pos, Some(64.0 + EYE_HEIGHT));
        assert_eq!(packet.z_pos, Some(-1.5));

        // Long jumps stay on the absolute channel (teleport).
        drop(map);
        move_virtual(&manager, "Procatin0", 40.5, 64.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 1);
        let map = manager.sessions.read();
        let viewer = &map[&1];
        let OutgoingPacket::MoveActorAbsolute(packet) = &viewer.pending_outgoing[3] else {
            panic!("expected MoveActorAbsolute for virtual teleport");
        };
        assert_eq!(packet.actor_runtime_id, 10_000_000);
        assert_eq!(
            packet.position,
            Vector3f::new(40.5, 64.0 + EYE_HEIGHT, -1.5)
        );
        // No change, no packet.
        assert_eq!(manager.poll_virtual_players(), 0);
    }

    #[test]
    fn virtual_unregister_emits_remove_actor() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 2);

        // `player.unregister` drops the registry entry.
        assert!(manager.registry().remove_if_virtual("Procatin0"));
        assert_eq!(manager.poll_virtual_players(), 2);
        let map = manager.sessions.read();
        let viewer = &map[&1];
        assert_eq!(viewer.pending_outgoing.len(), 4);
        assert!(matches!(
            &viewer.pending_outgoing[2],
            OutgoingPacket::RemoveActor(packet)
                if packet.actor_unique_id == 10_000_000
        ));
        assert!(matches!(
            &viewer.pending_outgoing[3],
            OutgoingPacket::PlayerList(packet)
                if packet.entries.len() == 1
                    && packet.entries[0].entry_type == PlayerListPacket::TYPE_REMOVE
        ));
        assert_eq!(manager.poll_virtual_players(), 0);
    }

    #[test]
    fn bedrock_join_sees_existing_virtual_and_vice_versa() {
        let manager = SessionManager::new();
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        manager.add_session(joined_session(1, "Steve"));
        // No other Bedrock player yet: Bedrock->Bedrock broadcast is empty,
        // but the virtual sync inside it must spawn the Java body.
        manager.broadcast_add_player(1);
        let map = manager.sessions.read();
        let viewer = &map[&1];
        assert!(viewer
            .pending_outgoing
            .iter()
            .any(|packet| matches!(packet, OutgoingPacket::PlayerList(_))));
        assert!(viewer
            .pending_outgoing
            .iter()
            .any(|packet| matches!(
                packet,
                OutgoingPacket::AddPlayer(packet) if packet.username == ".Procatin0"
            )));
    }

    #[test]
    fn unspawned_viewer_gets_no_virtual_spawn() {
        let manager = SessionManager::new();
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(1, addr);
        session.username = "Steve".to_string();
        session.state = SessionState::PreSpawn;
        // joined/spawned stay false.
        manager.add_session(session);
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 0);
        assert!(manager.sessions.read()[&1].pending_outgoing.is_empty());
    }

    #[test]
    fn same_name_bedrock_session_wins_over_virtual_snapshot() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Procatin0"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        // One name, one entity: the live Bedrock session owns it.
        assert_eq!(manager.poll_virtual_players(), 0);
    }

    #[test]
    fn virtual_move_reaches_every_bedrock_viewer() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        manager.add_session(joined_session(2, "Alex"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);

        // Two viewers: PlayerList + AddPlayer for each.
        assert_eq!(manager.poll_virtual_players(), 4);
        {
            let map = manager.sessions.read();
            for id in [1, 2] {
                assert_eq!(map[&id].pending_outgoing.len(), 2, "spawn for viewer {id}");
            }
        }

        // One Java move must emit one movement packet for EVERY viewer,
        // not just the first one (`mark_sent` used to run per-viewer, so
        // the second Bedrock client kept seeing a frozen Java body).
        // Small moves use the interpolated delta channel.
        move_virtual(&manager, "Procatin0", 4.5, 64.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 2);
        let map = manager.sessions.read();
        for id in [1, 2] {
            let viewer = &map[&id];
            assert_eq!(
                viewer.pending_outgoing.len(),
                3,
                "viewer {id} must get exactly one move packet"
            );
            let OutgoingPacket::MoveActorDelta(packet) = &viewer.pending_outgoing[2] else {
                panic!("expected MoveActorDelta for viewer {id}");
            };
            assert_eq!(packet.actor_runtime_id, 10_000_000);
            assert_eq!(packet.x_pos, Some(4.5));
            assert_eq!(packet.y_pos, Some(64.0 + EYE_HEIGHT));
            assert_eq!(packet.z_pos, Some(-1.5));
        }
        // Idempotent: the move was delivered to all viewers.
        assert_eq!(manager.poll_virtual_players(), 0);
    }

    #[test]
    fn virtual_sneak_toggle_emits_set_actor_data_with_sneak_flag() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 2);

        let set_sneak = |manager: &SessionManager, sneaking: bool| {
            let mut player = manager.registry().get("Procatin0").expect("virtual registered");
            player.is_sneaking = sneaking;
            manager.registry().upsert(player);
            manager.poll_virtual_players()
        };
        let flags_of = |manager: &SessionManager| -> i64 {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            let packet = viewer
                .pending_outgoing
                .iter()
                .rev()
                .find_map(|packet| match packet {
                    OutgoingPacket::SetActorData(packet) => Some(packet),
                    _ => None,
                })
                .expect("SetActorData for sneak toggle");
            let flags = packet
                .metadata
                .iter()
                .find(|entry| entry.key == 0)
                .expect("flags metadata entry");
            match flags.value {
                MetadataValue::Long(value) => value,
                _ => panic!("flags must be Long"),
            }
        };

        // Java holds shift: one SetActorData carrying the sneak flag.
        assert_eq!(set_sneak(&manager, true), 1);
        // SNEAKING is bit 1 (value 2) of the data-flags long.
        assert_eq!(flags_of(&manager) & FLAG_SNEAKING, FLAG_SNEAKING);
        assert_eq!(manager.poll_virtual_players(), 0);

        // Releasing shift: one more without the flag.
        assert_eq!(set_sneak(&manager, false), 1);
        assert_eq!(flags_of(&manager) & FLAG_SNEAKING, 0);
        assert_eq!(manager.poll_virtual_players(), 0);
    }

    #[test]
    fn bedrock_view_names_are_verbatim_for_both_platforms() {
        // Geyser/Floodgate-style: Java -> Bedrock TAB/AddPlayer/nametag
        // carry the Java nick as-is (no prefix), and a Bedrock player's own
        // packets are equally verbatim for Bedrock viewers. Only the Java
        // viewer side prefixes Bedrock names (see `java_bridge::display`).
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        assert_eq!(manager.poll_virtual_players(), 2);
        let map = manager.sessions.read();
        let viewer = &map[&1];
        // Virtual Java player: PlayerList + AddPlayer both verbatim.
        let OutgoingPacket::PlayerList(list) = &viewer.pending_outgoing[0] else {
            panic!("expected PlayerList for virtual");
        };
        assert_eq!(list.entries[0].username, ".Procatin0");
        assert!(list.entries[0].username.starts_with('.'));
        let OutgoingPacket::AddPlayer(add) = &viewer.pending_outgoing[1] else {
            panic!("expected AddPlayer for virtual");
        };
        assert_eq!(add.username, ".Procatin0");
        let nametag = add
            .metadata
            .iter()
            .find(|entry| entry.key == 4)
            .expect("metadata 4 nametag");
        assert!(matches!(&nametag.value, MetadataValue::String(s) if s == ".Procatin0"));
        // Bedrock player's own PlayerList/AddPlayer are verbatim too.
        let session = PlayerSession::new(7, "127.0.0.1:19132".parse().unwrap());
        let mut bedrock = session;
        bedrock.username = "Alex".to_string();
        assert_eq!(bedrock.player_list_addition().username, "Alex");
        let bedrock_add = bedrock.add_player_packet();
        assert_eq!(bedrock_add.username, "Alex");
        let nametag = bedrock_add
            .metadata
            .iter()
            .find(|entry| entry.key == 4)
            .expect("metadata 4 nametag (bedrock)");
        assert!(matches!(&nametag.value, MetadataValue::String(s) if s == "Alex"));
        assert_eq!(bedrock.bedrock_display_name(), "Alex");
    }

    #[test]
    fn broadcast_text_delivers_verbatim_to_all() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        register_virtual(&manager, "Procatin0", 2.5, 63.0, -1.5);
        // Bedrock sender chat: Bedrock sees raw, Java sees raw (Bedrock has no prefix).
        manager.broadcast_text("<Steve> hola");
        {
            let map = manager.sessions.read();
            let viewer = &map[&1];
            let text = viewer
                .pending_outgoing
                .iter()
                .find_map(|packet| match packet {
                    OutgoingPacket::Text(text) => Some(text.message.clone()),
                    _ => None,
                })
                .expect("bedrock text packet");
            assert_eq!(text, "<Steve> hola");
        }
        assert_eq!(
            crate::chat::deliver_plugin_messages(&manager, "Procatin0"),
            vec!["<Steve> hola".to_string()]
        );
        // Join/scoreboard-style lines follow the same rule.
        manager.broadcast_text("Steve joined the game");
        manager.broadcast_text("Nombre: Steve");
        assert_eq!(
            crate::chat::deliver_plugin_messages(&manager, "Procatin0"),
            vec![
                "Steve joined the game".to_string(),
                "Nombre: Steve".to_string()
            ]
        );
        // Java sender: verbatim for both audiences.
        manager.broadcast_text("<.Procatin0> hey");
        assert_eq!(
            crate::chat::deliver_plugin_messages(&manager, "Procatin0"),
            vec!["<.Procatin0> hey".to_string()]
        );
    }

    #[test]
    fn java_scoreboard_frames_and_bedrock_packets_keep_bedrock_names_verbatim() {
        use crate::scoreboard::{Scoreboard, ScoreboardObjective, ScoreboardSlot};
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        let mut objective = ScoreboardObjective::new("main", "Números", ScoreboardSlot::Sidebar);
        objective.add_score(100, "Nombre: Steve");
        let mut board = Scoreboard::new("Economía");
        board.add_objective(objective);
        manager.set_scoreboard("Procatin0", Some(board.clone()));
        // Bedrock packets for a Bedrock viewer keep the verbatim line.
        let bedrock_board = board.clone();
        let bedrock_packets = bedrock_board.bedrock_packets();
        let bedrock_texts: Vec<String> = match &bedrock_packets[2] {
            crate::scoreboard::PacketBytes::SetScore(packet) => packet
                .entries
                .iter()
                .map(|entry| entry.custom_name.clone().unwrap_or_default())
                .collect(),
            other => panic!("expected SetScore, got {other:?}"),
        };
        assert_eq!(bedrock_texts, vec!["Nombre: Steve".to_string()]);
        // Java frames for the virtual viewer also keep the verbatim line (no dot for Bedrock).
        let frames = manager.take_scoreboard_java_frames("Procatin0", 775);
        let joined: Vec<u8> = frames.concat();
        assert!(
            joined
                .windows(b"Nombre: Steve".len())
                .any(|window| window == b"Nombre: Steve"),
            "java frames must contain the verbatim line: {frames:?}"
        );
        assert!(
            manager.take_scoreboard_java_frames("Procatin0", 775).is_empty(),
            "no change: no more frames"
        );
    }
}

#[cfg(test)]
mod attributes_tests {
    use super::*;
    use std::net::SocketAddr;

    /// Decodes the ids written by `create_update_attributes_packet`:
    /// packet id, runtime id, count, then per attribute six f32s, id and
    /// a trailing var_u32 flag.
    fn attribute_ids(wire: &[u8]) -> Vec<String> {
        let mut reader = Reader::new(wire);
        assert_eq!(reader.read_var_u32().unwrap(), 0x1d);
        reader.read_var_u64().unwrap();
        let count = reader.read_var_u32().unwrap();
        let mut ids = Vec::new();
        for _ in 0..count {
            for _ in 0..6 {
                reader.read_f32_le().unwrap();
            }
            ids.push(reader.read_string().unwrap());
            reader.read_var_u32().unwrap();
        }
        assert_eq!(reader.read_var_u64().unwrap(), 0);
        assert_eq!(reader.remaining(), 0);
        ids
    }

    #[test]
    fn update_attributes_never_sends_air() {
        // Regression: `minecraft:air` is not a Bedrock attribute (BDS syncs
        // breath via SetActorData 7/42). Sending it made the client log
        // `Cannot find attribute minecraft:air`.
        let session = PlayerSession::new(7, "127.0.0.1:19132".parse::<SocketAddr>().unwrap());
        let ids = attribute_ids(&session.create_update_attributes_packet());
        assert_eq!(
            ids,
            vec![
                "minecraft:health",
                "minecraft:player.hunger",
                "minecraft:player.saturation",
                "minecraft:movement",
                "minecraft:player.level",
                "minecraft:player.experience",
            ]
        );
        assert!(!ids.contains(&"minecraft:air".to_string()));
        assert!(!ids.iter().any(|id| id.ends_with("air")));
    }

    #[test]
    fn breaching_air_still_syncs_via_set_actor_data() {
        // The breath value must keep reaching the client through metadata
        // 7 (DATA_AIR) and 42 (max air) after dropping the attribute.
        let session = PlayerSession::new(7, "127.0.0.1:19132".parse::<SocketAddr>().unwrap());
        let wire = session.create_set_actor_data_packet();
        let mut reader = Reader::new(&wire);
        assert_eq!(reader.read_var_u32().unwrap(), SetActorDataPacket::PACKET_ID);
        let packet = SetActorDataPacket::decode_payload(&mut reader).expect("decode");
        let air = packet.metadata.iter().find(|entry| entry.key == 7).expect("air");
        assert_eq!(air.value, MetadataValue::Short(session.air));
        let max_air = packet
            .metadata
            .iter()
            .find(|entry| entry.key == 42)
            .expect("max air");
        assert_eq!(max_air.value, MetadataValue::Short(session.air));
        assert_eq!(reader.remaining(), 0);
    }
}

/// Deterministic offline UUID for a session when the client did not send a
/// parseable `identity` claim. Uses FNV-1a over `<session_id>:<name>` so the
/// same name always yields the same UUID across restarts.
fn derive_uuid_for_session(session_id: u64, name: &str) -> [u8; 16] {
    let seed = format!("{}:{}", session_id, name);
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in seed.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&hash.to_le_bytes());
    let mut hash2 = hash ^ 0x9e3779b97f4a7c15;
    // Second mix for the low half so both halves differ.
    for byte in seed.as_bytes().iter().rev() {
        hash2 ^= *byte as u64;
        hash2 = hash2.wrapping_mul(0x100000001b3);
    }
    out[8..16].copy_from_slice(&hash2.to_le_bytes());
    out
}

/// Deterministic UUID for a virtual (Java bridge) entity. The `virtual:`
/// prefix keeps it disjoint from Bedrock session UUIDs derived from
/// `<session_id>:<name>`.
fn virtual_uuid_for(name: &str) -> [u8; 16] {
    derive_uuid_for_session(0, &format!("virtual:{}", name.to_lowercase()))
}

#[cfg(test)]
mod bossbar_tests {
    use super::*;
    use std::net::SocketAddr;

    fn joined_session(id: u64, username: &str) -> PlayerSession {
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.username = username.to_string();
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.position = Vector3f::new(0.5, 63.0, 0.5);
        session
    }

    fn boss_event_ids(session: &PlayerSession) -> Vec<(u8, i64)> {
        session
            .pending_outgoing
            .iter()
            .filter_map(|packet| match packet {
                OutgoingPacket::BossEvent(packet) => {
                    Some((packet.event_type, packet.boss_actor_unique_id))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn bossbar_create_add_set_remove_flows_bedrock_packets() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        let boss_id = manager.bossbar_create();
        assert!(manager.bossbar_manager().contains(boss_id));

        assert!(manager.bossbar_add_player(boss_id, "Steve"));
        assert!(manager.bossbar_set_title(boss_id, "Hello world!"));
        assert!(manager.bossbar_set_subtitle(boss_id, "Foo Bar"));
        assert!(manager.bossbar_set_percentage(boss_id, 0.5));
        assert!(manager.bossbar_set_color(boss_id, 2));
        assert!(manager.bossbar_remove_player(boss_id, "Steve"));

        let map = manager.sessions.read();
        let session = &map[&1];
        // show, title, title, health, show (setColor re-sends show), hide.
        assert_eq!(
            boss_event_ids(session),
            vec![
                (BossEventPacket::TYPE_SHOW, boss_id),
                (BossEventPacket::TYPE_TITLE, boss_id),
                (BossEventPacket::TYPE_TITLE, boss_id),
                (BossEventPacket::TYPE_HEALTH_PERCENT, boss_id),
                (BossEventPacket::TYPE_SHOW, boss_id),
                (BossEventPacket::TYPE_HIDE, boss_id),
            ]
        );
        let bar = manager.bossbar_get(boss_id).expect("bar stored");
        assert_eq!(bar.full_title(), "Hello world!\n\nFoo Bar");
        assert_eq!(bar.percentage(), 0.5);
        assert_eq!(bar.color(), 2);
        assert!(bar.viewers().is_empty());
    }

    #[test]
    fn bossbar_style_flags_entity_and_queries() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        let boss_id = manager.bossbar_create_for_entity(77, "Steve");
        assert_eq!(boss_id, 77);

        assert!(manager.bossbar_add_player(boss_id, "Steve"));
        assert!(manager.bossbar_set_style(boss_id, 7, 5));
        assert!(manager.bossbar_set_flags(boss_id, 0x01));
        assert!(manager.bossbar_set_entity(boss_id, Some("Boss".to_string())));
        assert_eq!(
            manager.bossbar_get(boss_id).expect("bar").entity(),
            Some("Boss")
        );
        assert!(manager.bossbar_reset_entity(boss_id, false));
        assert_eq!(manager.bossbar_get(boss_id).expect("bar").entity(), None);

        // TYPE_QUERY resends the whole bar; register just logs.
        let query = manager.handle_boss_event(
            1,
            BossEventPacket::query(boss_id, manager.sessions.read()[&1].entity_unique_id),
        );
        assert_eq!(query.len(), 1);
        assert!(matches!(
            &query[0],
            OutgoingPacket::BossEvent(packet)
                if packet.event_type == BossEventPacket::TYPE_SHOW
                    && packet.boss_actor_unique_id == boss_id
        ));
        let register = manager.handle_boss_event(
            1,
            BossEventPacket::register_player(boss_id, 1),
        );
        assert!(register.is_empty());
        assert!(!manager.bossbar_add_player(9_999_999, "Steve"));
    }

    #[test]
    fn bossbar_diverse_per_player_overrides_reach_each_viewer() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        manager.add_session(joined_session(2, "Alex"));
        let boss_id = manager.bossbar_create_diverse();
        manager.bossbar_get_diverse(boss_id); // exists as diverse
        assert!(manager.bossbar_add_player(boss_id, "Steve"));
        assert!(manager.bossbar_add_player(boss_id, "Alex"));
        assert!(manager.bossbar_set_title_for(
            boss_id,
            &["Steve".to_string()],
            "Steve's bar"
        ));
        assert!(manager.bossbar_set_percentage_for(
            boss_id,
            &["Steve".to_string()],
            0.25
        ));

        let map = manager.sessions.read();
        let steve = &map[&1];
        let titles: Vec<String> = steve
            .pending_outgoing
            .iter()
            .filter_map(|packet| match packet {
                OutgoingPacket::BossEvent(packet)
                    if packet.event_type == BossEventPacket::TYPE_TITLE =>
                {
                    Some(packet.title.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(titles, vec!["Steve's bar".to_string()]);
        let health: Vec<f32> = steve
            .pending_outgoing
            .iter()
            .filter_map(|packet| match packet {
                OutgoingPacket::BossEvent(packet)
                    if packet.event_type == BossEventPacket::TYPE_HEALTH_PERCENT =>
                {
                    Some(packet.health_percent)
                }
                _ => None,
            })
            .collect();
        assert_eq!(health, vec![0.25]);
        // Alex never received Steve's override title.
        let alex = &map[&2];
        assert!(alex
            .pending_outgoing
            .iter()
            .all(|packet| !matches!(
                packet,
                OutgoingPacket::BossEvent(packet)
                    if packet.event_type == BossEventPacket::TYPE_TITLE
                        && packet.title == "Steve's bar"
            )));
        drop(map);
        // resetFor(steve) re-shows Steve with shared defaults.
        assert!(manager.bossbar_reset_for(boss_id, "Steve"));
    }

    #[test]
    fn bossbar_apply_data_diffs_and_java_poll_delivers_frames() {
        let manager = SessionManager::new();
        // Virtual (Java) player: no Bedrock session, registry only.
        let mut virtual_player =
            PlayerContext::new("Procatin0", "127.0.0.1:25565".parse().unwrap());
        virtual_player.is_virtual = true;
        manager.registry().upsert(virtual_player);

        let data = BossBarData {
            boss_id: 424242,
            title: "Boss".to_string(),
            percentage: 0.75,
            color: 2,
            players: vec!["Procatin0".to_string()],
            ..Default::default()
        };
        manager.bossbar_apply_data(&data);
        // Legacy 340: first poll ADDs, second poll is silent.
        let first = manager.take_bossbar_java_frames("Procatin0", 340);
        assert_eq!(first.len(), 1);
        let (id, _, _) =
            java_bridge::wire::try_split_frame(&first[0].frame).expect("frame");
        assert_eq!(id, 0x0C);
        assert!(manager.take_bossbar_java_frames("Procatin0", 340).is_empty());
        // Update percentage: UPDATE_HEALTH (action 2) delta.
        let mut updated = data.clone();
        updated.percentage = 0.5;
        manager.bossbar_apply_data(&updated);
        let delta = manager.take_bossbar_java_frames("Procatin0", 340);
        assert_eq!(delta.len(), 1);
        let (_, payload, _) =
            java_bridge::wire::try_split_frame(&delta[0].frame).expect("frame");
        assert_eq!(payload[16], 2, "UPDATE_HEALTH action");
        // Modern protocol ids differ (775 -> 0x09).
        manager.bossbar_destroy(424242);
        let removal = manager.take_bossbar_java_frames("Procatin0", 775);
        assert_eq!(removal.len(), 1);
        let (id, _, _) =
            java_bridge::wire::try_split_frame(&removal[0].frame).expect("frame");
        assert_eq!(id, 0x09);
        assert!(!manager.bossbar_manager().contains(424242));
    }

    #[test]
    fn bossbar_quit_cleanup_hides_every_bar() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(1, "Steve"));
        let boss_id = manager.bossbar_create();
        assert!(manager.bossbar_add_player(boss_id, "Steve"));
        manager.bossbar_remove_viewer("Steve");
        let bar = manager.bossbar_get(boss_id).expect("bar stored");
        assert!(bar.viewers().is_empty());
        let map = manager.sessions.read();
        let events = boss_event_ids(&map[&1]);
        assert!(events.contains(&(BossEventPacket::TYPE_HIDE, boss_id)));
    }

    #[test]
    fn boss_event_packet_decodes_from_0x4a_payload() {
        let packet = BossEventPacket::show(
            42,
            "Hi",
            0.5,
            bedrock_protocol::BossBarColor::Red as u8,
            0,
        );
        let mut writer = Writer::new();
        packet.encode(&mut writer).expect("encode");
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        let decoded = BossEventPacket::decode(&mut reader).expect("decode");
        assert_eq!(decoded, packet);
        assert_eq!(reader.remaining(), 0);
    }

    #[test]
    fn create_boss_event_wire_is_0x4a_plus_payload() {
        let session = joined_session(1, "Steve");
        let packet = BossEventPacket::hide(42);
        let wire = session.create_boss_event_wire(&packet);
        let mut reader = Reader::new(&wire);
        assert_eq!(reader.read_var_u32().expect("id"), 0x4A);
        let decoded = BossEventPacket::decode(&mut reader).expect("decode");
        assert_eq!(decoded, packet);
        assert_eq!(reader.remaining(), 0);
    }
}

/// Fall damage, translated from `Entity::updateFallState()`,
/// `Living::onHitGround()`/`calculateFallDamage()` and
/// `Player::checkGroundState()`/`calculateFallDamage()`.
#[cfg(test)]
mod fall_damage_tests {
    use super::*;

    fn session() -> PlayerSession {
        PlayerSession::new(1, "127.0.0.1:19132".parse().expect("addr"))
    }

    #[test]
    fn landing_from_four_blocks_costs_one_heart() {
        let mut session = session();
        session.health = 20.0;
        // The flat world's surface is at y = 3, so y = 4 puts the feet on it.
        session.position = Vector3f::new(0.5, 4.0, 0.5);
        session.update_fall_state(-4.0);
        assert!(session.on_ground);
        assert_eq!(session.fall_distance, 0.0);
        // `ceil(4 - 3)`
        assert_eq!(session.health, 19.0);
        // SetHealthPacket (0x2A) reaches the client.
        assert!(session.pending_outgoing.iter().any(|packet| {
            matches!(packet, OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x2A))
        }));
        // `EntityShortFallSound` (damage <= 4).
        let sounds = session.take_actor_sounds();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].sound, LEVEL_SOUND_FALL_SMALL);
        assert_eq!(sounds[0].extra_data, -1);
    }

    #[test]
    fn a_fall_of_three_blocks_or_less_is_free() {
        let mut session = session();
        session.position = Vector3f::new(0.5, 4.0, 0.5);
        session.update_fall_state(-3.0);
        assert_eq!(session.health, 20.0);
        assert!(session.pending_outgoing.is_empty());
        // `EntityLandSound` for a harmless landing, as an actor sound for the
        // player's viewers (`Entity::broadcastSound()`).
        let sounds = session.take_actor_sounds();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].sound, LEVEL_SOUND_LAND);
        assert_eq!(sounds[0].entity_type, "minecraft:player");
        assert_eq!(sounds[0].actor_unique_id as u64, session.entity_runtime_id);
    }

    #[test]
    fn landing_in_water_cancels_the_fall() {
        let mut session = session();
        let water = bedrock_world::block_states::network_id("water").unwrap();
        session.world.set_block(0, 4, 0, water);
        session.position = Vector3f::new(0.5, 4.0, 0.5);
        session.update_fall_state(-20.0);
        assert_eq!(session.health, 20.0);
        assert_eq!(session.fall_distance, 0.0);
    }

    #[test]
    fn a_hay_bale_softens_the_landing() {
        let mut session = session();
        let hay = bedrock_world::block_states::network_id("hay_block").unwrap();
        session.world.set_block(0, 3, 0, hay);
        session.position = Vector3f::new(0.5, 4.0, 0.5);
        // 10 blocks * 0.2 = 2, which is below the 3-block threshold.
        session.update_fall_state(-10.0);
        assert_eq!(session.health, 20.0);
    }

    #[test]
    fn creative_players_take_no_fall_damage() {
        let mut session = session();
        session.gamemode = 1;
        session.position = Vector3f::new(0.5, 4.0, 0.5);
        session.update_fall_state(-30.0);
        assert_eq!(session.health, 20.0);
        session.damage_player(10.0);
        assert_eq!(session.health, 20.0);
    }

    #[test]
    fn a_lethal_fall_enters_the_death_flow() {
        let mut session = session();
        session.position = Vector3f::new(0.5, 4.0, 0.5);
        // ceil(40 - 3) = 37, more than the 20 HP pool.
        session.update_fall_state(-40.0);
        assert_eq!(session.health, 0.0);
        assert!(session.is_dead);
        // `EntityLongFallSound` (damage > 4).
        let sounds = session.take_actor_sounds();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].sound, LEVEL_SOUND_FALL_BIG);
    }
}

/// `SetPlayerGameTypePacket` is a client report, not a permission grant:
/// PM resends the authoritative mode instead of applying the requested one.
#[cfg(test)]
mod game_mode_packet_tests {
    use super::*;

    fn session() -> PlayerSession {
        PlayerSession::new(1, "127.0.0.1:19132".parse().expect("addr"))
    }

    #[test]
    fn a_client_cannot_switch_itself_to_creative() {
        let mut session = session();
        session.gamemode = 0;

        let out = session
            .handle_set_player_game_type(SetPlayerGameTypePacket::new(1))
            .expect("handler");

        assert_eq!(session.gamemode, 0, "the client must not mutate the mode");
        assert_eq!(out.len(), 2, "authoritative mode + abilities");
        match &out[0] {
            OutgoingPacket::SetPlayerGameType(packet) => assert_eq!(packet.gamemode, 0),
            other => panic!("expected SetPlayerGameType, got {other:?}"),
        }
        match &out[1] {
            OutgoingPacket::RawWire(bytes) => {
                let mut reader = Reader::new(bytes);
                assert_eq!(reader.read_var_u32().expect("packet id"), 0xBB);
            }
            other => panic!("expected UpdateAbilities, got {other:?}"),
        }
    }

    #[test]
    fn a_matching_game_mode_is_a_noop() {
        let mut session = session();
        session.gamemode = 0;

        let out = session
            .handle_set_player_game_type(SetPlayerGameTypePacket::new(0))
            .expect("handler");

        assert!(out.is_empty());
        assert_eq!(session.gamemode, 0);
    }
}

/// `BlockPickRequestPacket` / `ActorPickRequestPacket`: PM `Player::pickBlock()`
/// and `Player::pickEntity()` plus the inventory slot choice of
/// `equipOrAddPickedItem()`.
#[cfg(test)]
mod pick_request_tests {
    use super::*;

    const PICKED: (i32, i32, i32) = (2, 64, 0);

    fn add_session(manager: &SessionManager, id: u64, gamemode: i32) -> PlayerSession {
        let addr: std::net::SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.gamemode = gamemode;
        session.position = Vector3f::new(PICKED.0 as f32 + 0.5, PICKED.1 as f32, 0.5);
        session.world = Arc::clone(manager.world());
        session
    }

    fn send_block_pick(
        manager: &SessionManager,
        id: u64,
        position: (i32, i32, i32),
    ) -> Vec<OutgoingPacket> {
        let packet = BlockPickRequestPacket::new(position, false, 0);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(id, BlockPickRequestPacket::PACKET_ID, &writer.into_bytes())
            .expect("block pick")
    }

    fn send_actor_pick(
        manager: &SessionManager,
        id: u64,
        actor_unique_id: i64,
    ) -> Vec<OutgoingPacket> {
        let packet = ActorPickRequestPacket::new(actor_unique_id, 0, false);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(id, ActorPickRequestPacket::PACKET_ID, &writer.into_bytes())
            .expect("actor pick")
    }

    fn slot(manager: &SessionManager, id: u64, index: u32) -> ItemStack {
        manager.sessions.read()[&id]
            .inventory
            .window_slot(WINDOW_ID_INVENTORY, index)
            .cloned()
            .unwrap_or_else(ItemStack::empty)
    }

    fn item(name: &str, count: u16) -> ItemStack {
        ItemStack {
            network_id: crate::inventory::item_network_id(name).expect("item"),
            count,
            ..ItemStack::empty()
        }
    }

    #[test]
    fn creative_pick_uses_the_block_item_not_the_raw_state() {
        let manager = SessionManager::new();
        manager.add_session(add_session(&manager, 1, 1));
        let farmland = bedrock_world::block_states::network_id("farmland").unwrap();
        assert!(manager.world().set_block(PICKED.0, PICKED.1, PICKED.2, farmland));

        let out = send_block_pick(&manager, 1, PICKED);

        let held = slot(&manager, 1, 0);
        assert_eq!(held.network_id, crate::inventory::item_network_id("minecraft:dirt").unwrap());
        assert_eq!(held.count, 1);
        assert!(out.iter().any(|packet| matches!(
            packet,
            OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x1F)
        )));
        assert!(out.iter().any(|packet| matches!(
            packet,
            OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x32)
        )));
    }

    #[test]
    fn an_existing_storage_stack_is_swapped_into_the_hand() {
        let manager = SessionManager::new();
        let mut session = add_session(&manager, 1, 0);
        session.inventory.set_window_slot(
            WINDOW_ID_INVENTORY,
            0,
            item("minecraft:stone", 7),
        );
        session.inventory.set_window_slot(
            WINDOW_ID_INVENTORY,
            20,
            item("minecraft:dirt", 3),
        );
        manager.add_session(session);
        let farmland = bedrock_world::block_states::network_id("farmland").unwrap();
        assert!(manager.world().set_block(PICKED.0, PICKED.1, PICKED.2, farmland));

        let _ = send_block_pick(&manager, 1, PICKED);

        assert_eq!(slot(&manager, 1, 0).network_id, crate::inventory::item_network_id("minecraft:dirt").unwrap());
        assert_eq!(slot(&manager, 1, 0).count, 3);
        assert_eq!(slot(&manager, 1, 20).network_id, crate::inventory::item_network_id("minecraft:stone").unwrap());
        assert_eq!(slot(&manager, 1, 20).count, 7);
    }

    #[test]
    fn survival_without_an_existing_stack_cancels_the_pick() {
        let manager = SessionManager::new();
        manager.add_session(add_session(&manager, 1, 0));
        let farmland = bedrock_world::block_states::network_id("farmland").unwrap();
        assert!(manager.world().set_block(PICKED.0, PICKED.1, PICKED.2, farmland));

        let out = send_block_pick(&manager, 1, PICKED);

        assert!(out.is_empty(), "PM cancels a finite-resource pick with no slot");
        assert!(manager.sessions.read()[&1].inventory.is_empty());
    }

    #[test]
    fn survival_selects_an_existing_hotbar_stack() {
        let manager = SessionManager::new();
        let mut session = add_session(&manager, 1, 0);
        session.inventory.set_window_slot(
            WINDOW_ID_INVENTORY,
            0,
            item("minecraft:stone", 1),
        );
        session.inventory.set_window_slot(
            WINDOW_ID_INVENTORY,
            4,
            item("minecraft:dirt", 2),
        );
        manager.add_session(session);
        let farmland = bedrock_world::block_states::network_id("farmland").unwrap();
        assert!(manager.world().set_block(PICKED.0, PICKED.1, PICKED.2, farmland));

        let _ = send_block_pick(&manager, 1, PICKED);

        assert_eq!(manager.sessions.read()[&1].inventory.selected_hotbar_slot(), 4);
        assert_eq!(slot(&manager, 1, 0).count, 1);
        assert_eq!(slot(&manager, 1, 4).count, 2);
    }

    #[test]
    fn zombie_pick_gives_its_spawn_egg() {
        let manager = SessionManager::new();
        manager.add_session(add_session(&manager, 1, 1));
        let zombie = manager
            .world()
            .spawn_mob(
                "minecraft:zombie",
                Vector3f::new(PICKED.0 as f32 + 0.5, PICKED.1 as f32, 0.5),
            )
            .expect("zombie");

        let _ = send_actor_pick(&manager, 1, zombie);

        assert_eq!(
            slot(&manager, 1, 0).network_id,
            crate::inventory::item_network_id("minecraft:zombie_spawn_egg").unwrap()
        );
    }

    #[test]
    fn an_entity_without_a_picked_item_is_a_noop() {
        let manager = SessionManager::new();
        manager.add_session(add_session(&manager, 1, 1));
        let cow = manager
            .world()
            .spawn_mob(
                "minecraft:cow",
                Vector3f::new(PICKED.0 as f32 + 0.5, PICKED.1 as f32, 0.5),
            )
            .expect("cow");

        let out = send_actor_pick(&manager, 1, cow);

        assert!(out.is_empty());
        assert!(manager.sessions.read()[&1].inventory.is_empty());
    }
}

/// Emotes are relayed to the sender's viewers with server-selected fields
/// (PM `StandardEntityEventBroadcaster::onEmote()`).
#[cfg(test)]
mod emote_tests {
    use super::*;
    use bedrock_protocol::{FLAG_MUTE_ANNOUNCEMENT, FLAG_SERVER};

    fn joined_session(manager: &SessionManager, id: u64) -> PlayerSession {
        let addr: std::net::SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.position = Vector3f::new(0.5, 4.0, 0.5);
        session.world = Arc::clone(manager.world());
        session
    }

    fn emote_payload(packet: &EmotePacket) -> Vec<u8> {
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        writer.into_bytes().to_vec()
    }

    #[test]
    fn an_emote_is_rebroadcast_to_viewers_with_server_values() {
        let manager = SessionManager::new();
        let mut source = joined_session(&manager, 1);
        source.viewers.insert(2);
        manager.add_session(source);
        manager.add_session(joined_session(&manager, 2));

        // The client controls every field; the server must only keep the id
        // and rebuild actor, duration, ids and flags itself.
        let sent = EmotePacket::new(999, "emote:wave", 77, "xuid", "platform", 0xFF);
        manager
            .handle_session_packet(1, EmotePacket::PACKET_ID, &emote_payload(&sent))
            .expect("emote");
        manager.flush_emotes();

        let map = manager.sessions.read();
        assert!(
            map[&1]
                .pending_outgoing
                .iter()
                .all(|packet| !matches!(packet, OutgoingPacket::RawWire(bytes)
                    if bytes.first() == Some(&0x8A))),
            "the sender plays its own emote locally"
        );

        let wire = map[&2]
            .pending_outgoing
            .iter()
            .find_map(|packet| match packet {
                OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x8A) => Some(bytes.clone()),
                _ => None,
            })
            .expect("the viewer receives the emote");
        let mut reader = Reader::new(&wire);
        assert_eq!(reader.read_var_u32().expect("id"), EmotePacket::PACKET_ID);
        let received = EmotePacket::decode_payload(&mut reader).expect("decode");
        assert_eq!(received.actor_runtime_id, 1);
        assert_eq!(received.emote_id, "emote:wave");
        assert_eq!(received.emote_length_ticks, 0);
        assert_eq!(received.xbox_user_id, "");
        assert_eq!(received.platform_chat_id, "");
        assert_eq!(received.flags, FLAG_SERVER | FLAG_MUTE_ANNOUNCEMENT);
    }

    #[test]
    fn a_second_emote_within_five_ticks_is_dropped() {
        let manager = SessionManager::new();
        let mut source = joined_session(&manager, 1);
        source.viewers.insert(2);
        manager.add_session(source);
        manager.add_session(joined_session(&manager, 2));

        let sent = EmotePacket::new(1, "emote:wave", 0, "", "", 0);
        for _ in 0..2 {
            manager
                .handle_session_packet(1, EmotePacket::PACKET_ID, &emote_payload(&sent))
                .expect("emote");
            manager.flush_emotes();
        }

        let map = manager.sessions.read();
        let emotes = map[&2]
            .pending_outgoing
            .iter()
            .filter(|packet| matches!(packet, OutgoingPacket::RawWire(bytes)
                if bytes.first() == Some(&0x8A)))
            .count();
        assert_eq!(emotes, 1);
    }

    #[test]
    fn an_oversized_emote_is_dropped() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(&manager, 1));
        let packet = EmotePacket::new(1, "x".repeat(257), 0, "", "", 0);
        manager
            .handle_session_packet(1, EmotePacket::PACKET_ID, &emote_payload(&packet))
            .expect("emote");
        manager.flush_emotes();
        assert!(manager.sessions.read()[&1].pending_outgoing.is_empty());
    }
}

/// `PlayerSkinPacket` replaces the player's skin after validation and is
/// relayed to every online player (PM `Human::sendSkin()`).
#[cfg(test)]
mod player_skin_tests {
    use super::*;

    fn joined_session(manager: &SessionManager, id: u64) -> PlayerSession {
        let addr: std::net::SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.world = Arc::clone(manager.world());
        session
    }

    fn send_skin(manager: &SessionManager, id: u64, packet: &PlayerSkinPacket) {
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(id, PlayerSkinPacket::PACKET_ID, &writer.into_bytes())
            .expect("skin");
    }

    fn skin_update(uuid: [u8; 16], id: &str, full_id: &str) -> PlayerSkinPacket {
        let mut skin = SkinData::default_for(&uuid);
        skin.skin_id = id.to_string();
        skin.full_skin_id = full_id.to_string();
        PlayerSkinPacket::new(uuid, skin)
    }

    #[test]
    fn a_valid_skin_is_stored_and_sent_to_every_online_player() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(&manager, 1));
        manager.add_session(joined_session(&manager, 2));
        let uuid = manager.sessions.read()[&1].uuid;

        let packet = skin_update(uuid, "custom_skin", "full-custom-skin");
        send_skin(&manager, 1, &packet);
        manager.flush_skins();

        assert_eq!(manager.sessions.read()[&1].skin.skin_id, "custom_skin");
        let map = manager.sessions.read();
        for session_id in [1, 2] {
            let wire = map[&session_id]
                .pending_outgoing
                .iter()
                .find_map(|packet| match packet {
                    OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x5D) => {
                        Some(bytes.clone())
                    }
                    _ => None,
                })
                .expect("the skin packet reaches every online player");
            let mut reader = Reader::new(&wire);
            assert_eq!(
                reader.read_var_u32().expect("id"),
                PlayerSkinPacket::PACKET_ID
            );
            let received = PlayerSkinPacket::decode_payload(&mut reader).expect("decode");
            assert_eq!(received.uuid, uuid);
            assert_eq!(received.skin.skin_id, "custom_skin");
            assert_eq!(received.new_skin_name, "");
            assert_eq!(received.old_skin_name, "");
        }
    }

    #[test]
    fn an_invalid_skin_is_rejected_without_changing_the_current_one() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(&manager, 1));
        let uuid = manager.sessions.read()[&1].uuid;
        let before = manager.sessions.read()[&1].skin.clone();
        let mut packet = skin_update(uuid, "broken", "broken-id");
        packet.skin.skin_image = bedrock_protocol::SkinImage::new(64, 32, vec![0u8; 100]);

        send_skin(&manager, 1, &packet);
        manager.flush_skins();

        let map = manager.sessions.read();
        assert_eq!(map[&1].skin, before);
        assert!(map[&1].pending_outgoing.is_empty());
    }

    #[test]
    fn the_same_full_skin_id_is_ignored() {
        let manager = SessionManager::new();
        manager.add_session(joined_session(&manager, 1));
        let uuid = manager.sessions.read()[&1].uuid;
        let packet = skin_update(uuid, "custom_skin", "same-full-id");

        send_skin(&manager, 1, &packet);
        manager.flush_skins();
        manager.sessions.write().get_mut(&1).unwrap().pending_outgoing.clear();
        send_skin(&manager, 1, &packet);
        manager.flush_skins();

        assert!(manager.sessions.read()[&1].pending_outgoing.is_empty());
    }
}

/// Engine-level physics parity: recipient rules for actor sounds, the falling
/// anvil (`Anvil::getLandSound()`, `FallingBlock::onHitGround()`) and the
/// `> 512 edits per chunk` `LevelChunk` resend of `World::actuallyDoTick()`.
#[cfg(test)]
mod engine_physics_tests {
    use super::*;
    use std::net::SocketAddr;

    fn joined(id: u64, chunks: &[(i32, i32)]) -> PlayerSession {
        let addr: SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.sent_chunks = chunks.iter().copied().collect();
        session
    }

    fn has_packet_id(session: &PlayerSession, id: u8) -> bool {
        session.pending_outgoing.iter().any(|packet| {
            matches!(packet, OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&id))
        })
    }

    #[test]
    fn a_fall_sound_reaches_viewers_but_not_the_falling_player() {
        let manager = Arc::new(SessionManager::with_generator(Arc::new(FlatGenerator::new())));
        let mut faller = joined(1, &[(0, 0)]);
        faller.world = Arc::clone(manager.world());
        faller.position = Vector3f::new(0.5, 4.0, 0.5);
        let mut viewer = joined(2, &[(0, 0)]);
        viewer.world = Arc::clone(manager.world());
        manager.add_session(faller);
        manager.add_session(viewer);

        // The real landing path (`Living::onHitGround()`).
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1).unwrap().update_fall_state(-4.0);
        }
        manager.flush_actor_sounds();

        let map = manager.sessions.read();
        // `Entity::broadcastSound()` uses `$this->hasSpawned`: the faller's own
        // client plays the landing sound locally, so it gets no packet.
        assert!(!has_packet_id(&map[&1], LEVEL_SOUND_EVENT_PACKET_ID as u8));
        let wire = map[&2]
            .pending_outgoing
            .iter()
            .find_map(|packet| match packet {
                OutgoingPacket::RawWire(bytes)
                    if bytes.first() == Some(&(LEVEL_SOUND_EVENT_PACKET_ID as u8)) =>
                {
                    Some(bytes.clone())
                }
                _ => None,
            })
            .expect("viewer receives the actor sound");
        // Actor fields, not the non-actor `":"` / -1 form.
        let text = String::from_utf8_lossy(&wire);
        assert!(text.contains("fall.small"));
        assert!(text.contains("minecraft:player"));
    }

    #[test]
    fn a_falling_anvil_hurts_the_player_it_lands_on() {
        let manager = Arc::new(SessionManager::with_generator(Arc::new(FlatGenerator::new())));
        let mut victim = joined(1, &[(0, 0)]);
        victim.world = Arc::clone(manager.world());
        // Standing on the flat surface (grass at y = 3).
        victim.position = Vector3f::new(0.5, 4.0, 0.5);
        victim.health = 20.0;
        manager.add_session(victim);

        // 10 blocks above the victim, in the air: it falls on its own.
        let anvil = bedrock_world::block_states::network_id("anvil").unwrap();
        assert!(manager.world().set_block(0, 14, 0, anvil));
        // Gravity/drag reaches ~0.98 blocks per tick, so 10 blocks take a
        // couple of dozen ticks (the old one-cell-per-tick port needed 10).
        for _ in 0..40 {
            manager.tick();
        }

        let map = manager.sessions.read();
        let victim = &map[&1];
        assert_eq!(manager.world().block_at(0, 4, 0), anvil, "the anvil landed");
        assert!(
            victim.health < 20.0,
            "FallingBlock::onHitGround(): 2 HP per block (health {})",
            victim.health
        );
        // `AnvilFallSound` -> LevelEventPacket(SOUND_ANVIL_FALL) for viewers.
        assert!(has_packet_id(victim, LEVEL_EVENT_PACKET_ID as u8));
    }

    #[test]
    fn more_than_512_edits_in_one_chunk_resend_the_whole_column() {
        let manager = Arc::new(SessionManager::with_generator(Arc::new(FlatGenerator::new())));
        let mut viewer = joined(1, &[(0, 0)]);
        viewer.world = Arc::clone(manager.world());
        manager.add_session(viewer);

        // 600 distinct edits, all inside chunk (0, 0) (16x16 cells per layer).
        for i in 0..600i32 {
            manager
                .world()
                .set_block(i % 16, 20 + i / 256, (i / 16) % 16, 42);
        }
        assert!(manager.poll_block_changes() > 0);

        let map = manager.sessions.read();
        let viewer = &map[&1];
        assert!(
            viewer
                .pending_outgoing
                .iter()
                .any(|packet| matches!(packet, OutgoingPacket::LevelChunk(_))),
            "World::actuallyDoTick(): above 512 edits the chunk is resent"
        );
        assert!(
            !has_packet_id(viewer, UPDATE_BLOCK_PACKET_ID as u8),
            "no per-block UpdateBlockPacket once the column is resent"
        );
    }

    #[test]
    fn a_survival_break_drops_an_item_the_player_can_pick_up() {
        let manager = Arc::new(SessionManager::with_generator(Arc::new(FlatGenerator::new())));
        let mut player = joined(1, &[(0, 0)]);
        player.world = Arc::clone(manager.world());
        player.gamemode = 0;
        player.position = Vector3f::new(2.5, 4.0, 2.5);
        manager.add_session(player);

        // `World::useBreakOn()` asks `$block->getDrops($item)`: stone needs a
        // pickaxe (`Stone::getDropsForCompatibleTool()` -> cobblestone), a bare
        // hand gets nothing. Put a wooden pickaxe in the held slot.
        let cobblestone = crate::inventory::item_network_id("minecraft:cobblestone").unwrap();
        let pickaxe = crate::inventory::item_network_id("minecraft:wooden_pickaxe").unwrap();
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1)
                .unwrap()
                .inventory
                .add_item(&crate::inventory::ItemStack::new(pickaxe, 1));
        }

        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        assert!(manager.world().set_block(2, 4, 2, stone));
        manager.poll_block_changes();
        // `PREDICT_DESTROY_BLOCK` -> `World::useBreakOn()` -> `dropItem()`.
        {
            let mut map = manager.sessions.write();
            map.get_mut(&1).unwrap().apply_block_actions(vec![PlayerBlockAction {
                action_type: BLOCK_ACTION_PREDICT_DESTROY,
                position: Some((2, 4, 2)),
                face: Some(1),
            }]);
        }
        assert_eq!(manager.world().entity_count(), 1, "an ItemEntity was spawned");

        // The spawn reaches the viewer holding the chunk...
        manager.sync_entities();
        let drop_id = {
            let map = manager.sessions.read();
            let add = map[&1]
                .pending_outgoing
                .iter()
                .find_map(|packet| match packet {
                    OutgoingPacket::AddItemActor(packet) => Some(packet.clone()),
                    _ => None,
                })
                .expect("AddItemActorPacket for the drop");
            assert_eq!(add.item.network_id, cobblestone, "stone breaks into cobblestone");
            assert_eq!(add.item.count, 1);
            assert_eq!(
                add.actor_unique_id, add.actor_runtime_id as i64,
                "actor_unique_id and actor_runtime_id must match"
            );
            add.actor_unique_id
        };

        // ...and after its 10-tick pickup delay it enters the inventory.
        for _ in 0..20 {
            manager.tick();
        }
        assert_eq!(manager.world().entity_count(), 0, "the item was picked up");
        let map = manager.sessions.read();
        assert!(map[&1]
            .inventory
            .slots()
            .iter()
            .any(|slot| slot.network_id == cobblestone && slot.count == 1));
        assert!(map[&1]
            .pending_outgoing
            .iter()
            .any(|packet| matches!(packet, OutgoingPacket::TakeItemActor(_))));
        assert!(map[&1].pending_outgoing.iter().any(|packet| match packet {
            OutgoingPacket::RemoveActor(r) => r.actor_unique_id == drop_id,
            _ => false,
        }));
    }

    #[test]
    fn a_placed_floor_torch_breaks_when_its_support_is_removed() {
        let manager = Arc::new(SessionManager::with_generator(Arc::new(FlatGenerator::new())));
        let mut viewer = joined(1, &[(0, 0)]);
        viewer.world = Arc::clone(manager.world());
        manager.add_session(viewer);

        // `handle_use_item_place` state: clicking the top face of the grass
        // block at y = 3, with the new cell at y = 4.
        let torch = bedrock_world::block_states::network_id("torch").unwrap();
        let state = physics::state_for_placement(torch, physics::UP, |dx, dy, dz| {
            manager.world().block_at(1 + dx, 4 + dy, 1 + dz)
        })
        .expect("a torch can stand on grass");
        assert_eq!(
            Some(state),
            bedrock_world::block_states::with_property(
                torch,
                "torch_facing_direction",
                "top"
            ),
            "a torch placed on the ground is the `top` variant, not `unknown`"
        );
        assert!(manager.world().set_block(1, 4, 1, state));
        manager.tick();

        // `StaticSupportTrait::onNearbyBlockChange()` after the player breaks
        // the block it stands on.
        assert!(manager.world().set_block(1, 3, 1, AIR));
        assert_eq!(
            manager.world().block_at(1, 4, 1),
            AIR,
            "the torch must fall off with its support"
        );
    }

    #[test]
    fn a_support_break_reaches_viewers_as_a_destroy_event() {
        let manager = Arc::new(SessionManager::with_generator(Arc::new(FlatGenerator::new())));
        let mut viewer = joined(1, &[(0, 0)]);
        viewer.world = Arc::clone(manager.world());
        manager.add_session(viewer);

        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        let torch = bedrock_world::block_states::network_id("torch").unwrap();
        assert!(manager.world().set_block(5, 20, 5, stone));
        assert!(manager.world().set_block(5, 21, 5, torch));
        manager.tick();
        // `StaticSupportTrait::onNearbyBlockChange()` breaks the torch.
        assert!(manager.world().set_block(5, 20, 5, AIR));
        assert_eq!(manager.world().block_at(5, 21, 5), AIR);
        manager.tick();

        let map = manager.sessions.read();
        let mut found = false;
        for packet in &map[&1].pending_outgoing {
            let OutgoingPacket::RawWire(bytes) = packet else {
                continue;
            };
            let mut reader = Reader::new(bytes);
            if reader.read_var_u32().ok() != Some(LEVEL_EVENT_PACKET_ID) {
                continue;
            }
            let event_id = reader.read_var_i32().expect("event id");
            let x = reader.read_f32_le().expect("x");
            let y = reader.read_f32_le().expect("y");
            let z = reader.read_f32_le().expect("z");
            let data = reader.read_var_i32().expect("event data");
            if event_id == LEVEL_EVENT_PARTICLE_DESTROY_BLOCK && data == torch as i32 {
                // `World::addParticle($pos->add(0.5, 0.5, 0.5), ...)`.
                assert_eq!((x, y, z), (5.5, 21.5, 5.5));
                found = true;
            }
        }
        assert!(found, "the destroyed torch must reach the viewer as 2001");
    }

    #[test]
    fn a_falling_block_is_an_actor_and_turns_back_into_a_block() {
        let manager = Arc::new(SessionManager::with_generator(Arc::new(FlatGenerator::new())));
        let mut viewer = joined(1, &[(0, 0)]);
        viewer.world = Arc::clone(manager.world());
        manager.add_session(viewer);

        let sand = bedrock_world::block_states::network_id("sand").unwrap();
        // Placing it in the air makes `FallableTrait::onNearbyBlockChange()`
        // spawn the entity immediately.
        assert!(manager.world().set_block(0, 14, 0, sand));
        assert_eq!(manager.world().entity_count(), 1);

        manager.tick();
        {
            let map = manager.sessions.read();
            let add = map[&1]
                .pending_outgoing
                .iter()
                .find_map(|packet| match packet {
                    OutgoingPacket::AddActor(packet) => Some(packet.clone()),
                    _ => None,
                })
                .expect("AddActorPacket for the falling block");
            assert_eq!(add.type_id, "minecraft:falling_block");
            assert!(add
                .metadata
                .iter()
                .any(|entry| entry.key == 2
                    && entry.value == MetadataValue::Int(sand as i32)));
        }

        for _ in 0..40 {
            manager.tick();
        }
        assert_eq!(manager.world().entity_count(), 0);
        assert_eq!(manager.world().block_at(0, 4, 0), sand, "it landed");
        {
            let map = manager.sessions.read();
            assert!(
                map[&1]
                    .pending_outgoing
                    .iter()
                    .any(|packet| matches!(packet, OutgoingPacket::RemoveActor(_))),
                "the actor is despawned once it turns back into a block"
            );
        }
    }
}

#[cfg(test)]
mod placement_item_tests {
    use super::*;

    fn resolve(network_id: i16) -> Option<u32> {
        PlayerSession::resolve_block_id_from_item(network_id)
    }

    /// Redstone dust used to hit the `id > 0 => STONE` fallback and place
    /// stone; every redstone item must resolve to its own block.
    #[test]
    fn redstone_items_resolve_to_their_blocks() {
        let wire = bedrock_world::block_states::network_id("redstone_wire").unwrap();
        assert_eq!(resolve(405), Some(wire), "redstone dust");
        assert_eq!(
            resolve(451),
            bedrock_world::block_states::network_id("unpowered_repeater"),
            "repeater item"
        );
        assert_eq!(
            resolve(561),
            bedrock_world::block_states::network_id("unpowered_comparator"),
            "comparator item"
        );
        assert_eq!(
            resolve(76),
            bedrock_world::block_states::network_id("redstone_torch"),
            "redstone torch item"
        );
        assert_eq!(
            resolve(152),
            bedrock_world::block_states::network_id("redstone_block"),
            "block of redstone"
        );
        // Non-block items place nothing (they used to place stone).
        assert_eq!(resolve(0), None);
        assert_eq!(resolve(280), None, "stick is not a block");
    }

    use bedrock_protocol::packets::inventory_transaction::{
        NetworkInventoryAction, TransactionData, ACTION_CLICK_BLOCK, SOURCE_CONTAINER, UseItemData,
    };

    const CLICKED: (i32, i32, i32) = (2, 79, 3);
    const SPAWNED: (i32, i32, i32) = (2, 80, 3);

    fn egg_stack(network_id: i16, count: u16) -> ItemStack {
        ItemStack {
            network_id,
            count,
            ..ItemStack::empty()
        }
    }

    fn container_action(old: ItemStack, new: ItemStack) -> NetworkInventoryAction {
        NetworkInventoryAction {
            source_type: SOURCE_CONTAINER,
            window_id: Some(0),
            source_flags: None,
            inventory_slot: 0,
            old_item: old,
            new_item: new,
        }
    }

    /// A joined session holding `held` in hotbar slot 0, over a stone block
    /// at [`CLICKED`] with air above it for the mob.
    fn spawn_egg_session(manager: &SessionManager, held: ItemStack, gamemode: i32) {
        let addr: std::net::SocketAddr = "127.0.0.1:19132".parse().unwrap();
        let mut session = PlayerSession::new(1, addr);
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.gamemode = gamemode;
        session.world = Arc::clone(manager.world());
        session.inventory.set_window_slot(WINDOW_ID_INVENTORY, 0, held);
        manager.add_session(session);
        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        manager.world().set_block(CLICKED.0, CLICKED.1, CLICKED.2, stone);
    }

    /// The right-click `UseItem` transaction for the top face of [`CLICKED`],
    /// carrying the inventory `actions` the client sent with it.
    fn use_spawn_egg(manager: &SessionManager, held: ItemStack, actions: Vec<NetworkInventoryAction>) {
        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions,
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position: CLICKED,
                face: 1,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: held,
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 0,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x1E, &writer.into_bytes())
            .expect("use item");
    }

    fn slot_zero(manager: &SessionManager) -> ItemStack {
        manager.sessions.read()[&1]
            .inventory
            .window_slot(WINDOW_ID_INVENTORY, 0)
            .cloned()
            .expect("hotbar slot 0")
    }

    /// The egg summons its mob in the adjacent cell and never places the
    /// egg's `block_runtime_id` (0 = air) there.
    #[test]
    fn a_spawn_egg_summons_its_mob_and_places_no_block() {
        let manager = SessionManager::new();
        let egg = crate::inventory::item_network_id("minecraft:zombie_spawn_egg").unwrap();
        spawn_egg_session(&manager, egg_stack(egg, 1), 1);

        use_spawn_egg(&manager, egg_stack(egg, 1), vec![]);

        assert_eq!(manager.world().entity_count(), 1);
        let entity = manager
            .world()
            .entities_snapshot()
            .pop()
            .expect("the egg summoned a mob");
        assert_eq!(entity.network_type_id(), "minecraft:zombie");
        // Adjacent to the clicked top face, centred in the cell.
        assert_eq!(entity.position.x, 2.5);
        assert_eq!(entity.position.y, 80.0);
        assert_eq!(entity.position.z, 3.5);
        assert_eq!(
            manager.world().block_at(SPAWNED.0, SPAWNED.1, SPAWNED.2),
            bedrock_world::block_id::AIR
        );
    }

    /// In survival the inventory action of the transaction removes one egg
    /// and the server summons one mob; neither side does it twice.
    #[test]
    fn survival_spawn_eggs_spawn_one_mob_per_egg_consumed() {
        let manager = SessionManager::new();
        let egg = crate::inventory::item_network_id("minecraft:zombie_spawn_egg").unwrap();
        spawn_egg_session(&manager, egg_stack(egg, 2), 0);

        use_spawn_egg(
            &manager,
            egg_stack(egg, 2),
            vec![container_action(egg_stack(egg, 2), egg_stack(egg, 1))],
        );
        assert_eq!(manager.world().entity_count(), 1);
        assert_eq!(slot_zero(&manager), egg_stack(egg, 1));

        use_spawn_egg(
            &manager,
            egg_stack(egg, 1),
            vec![container_action(egg_stack(egg, 1), ItemStack::empty())],
        );
        assert_eq!(manager.world().entity_count(), 2);
        assert!(slot_zero(&manager).is_empty());

        // A transaction whose old stack no longer matches is rejected whole:
        // no egg is consumed and no mob appears.
        use_spawn_egg(
            &manager,
            egg_stack(egg, 2),
            vec![container_action(egg_stack(egg, 2), egg_stack(egg, 1))],
        );
        assert_eq!(manager.world().entity_count(), 2);
        assert!(slot_zero(&manager).is_empty());
    }

    /// Creative does not decrement the stack (the server never edits it).
    #[test]
    fn creative_spawn_eggs_are_not_consumed() {
        let manager = SessionManager::new();
        let egg = crate::inventory::item_network_id("minecraft:cow_spawn_egg").unwrap();
        spawn_egg_session(&manager, egg_stack(egg, 2), 1);

        use_spawn_egg(&manager, egg_stack(egg, 2), vec![]);

        assert_eq!(manager.world().entity_count(), 1);
        assert_eq!(slot_zero(&manager), egg_stack(egg, 2));
    }

    #[test]
    fn firework_rocket_use_on_block_spawns_rocket_and_plays_launch_sound() {
        let manager = SessionManager::new();
        let firework = crate::inventory::item_network_id("minecraft:firework_rocket").unwrap();
        spawn_egg_session(&manager, egg_stack(firework, 1), 1);

        use_spawn_egg(&manager, egg_stack(firework, 1), vec![]);

        assert_eq!(manager.world().entity_count(), 1);
        let entity = manager
            .world()
            .entities_snapshot()
            .pop()
            .expect("the rocket was spawned");
        assert_eq!(entity.network_type_id(), "minecraft:fireworks_rocket");
        assert!(entity.motion.y > 0.0);

        let sounds = manager.world().take_pending_sounds_at();
        assert!(
            sounds.iter().any(|(s, _, _, _, _)| s == "launch"),
            "launch sound was emitted"
        );
    }

    #[test]
    fn firework_rocket_acceleration_and_detonation() {
        use bedrock_protocol::nbt::{write_network_nbt, Tag};
        let manager = SessionManager::new();
        let firework = crate::inventory::item_network_id("minecraft:firework_rocket").unwrap();

        // Rocket with 1 explosion layer
        let nbt_tag = Tag::Compound(vec![(
            "Fireworks".to_string(),
            Tag::Compound(vec![
                ("Flight".to_string(), Tag::Byte(1)),
                (
                    "Explosions".to_string(),
                    Tag::List(vec![Tag::Compound(vec![
                        ("FireworkType".to_string(), Tag::Byte(0)),
                        ("FireworkColor".to_string(), Tag::ByteArray(vec![14])),
                        ("FireworkFlicker".to_string(), Tag::Byte(1)),
                    ])]),
                ),
            ]),
        )]);
        let mut stack = egg_stack(firework, 1);
        stack.nbt = write_network_nbt(&nbt_tag);

        spawn_egg_session(&manager, stack.clone(), 0);

        use_spawn_egg(&manager, stack, vec![]);
        assert_eq!(manager.world().entity_count(), 1);

        // Advance 1 tick -> acceleration upward
        let initial_motion_y = manager.world().entities_snapshot()[0].motion.y;
        manager.tick();
        let next_motion_y = manager.world().entities_snapshot()[0].motion.y;
        assert!(next_motion_y > initial_motion_y, "rocket accelerates upward");

        // Advance until explosion (duration for flight 1 is ~20..32 ticks)
        let mut heard_blast = false;
        let mut heard_twinkle = false;
        for _ in 0..40 {
            let sounds = manager.world().take_pending_sounds_at();
            if sounds.iter().any(|(s, _, _, _, _)| s == "blast") {
                heard_blast = true;
            }
            if sounds.iter().any(|(s, _, _, _, _)| s == "twinkle") {
                heard_twinkle = true;
            }
            manager.tick();
        }

        // Entity despawned after detonation
        assert_eq!(manager.world().entity_count(), 0);
        assert!(heard_blast, "blast sound was emitted during ticks");
        assert!(heard_twinkle, "twinkle sound was emitted during ticks");
    }

    #[test]
    fn firework_rocket_elytra_boost_in_air() {
        let manager = SessionManager::new();
        let firework = crate::inventory::item_network_id("minecraft:firework_rocket").unwrap();
        spawn_egg_session(&manager, egg_stack(firework, 1), 1);

        // Set player to gliding state
        manager.sessions.write().get_mut(&1).unwrap().is_gliding = true;

        let packet = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_AIR,
                trigger_type: 0,
                block_position: (0, 0, 0),
                face: 0,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: egg_stack(firework, 1),
                player_position: (2.5, 80.06, 3.5),
                click_position: (2.5, 80.0, 3.5),
                block_runtime_id: 0,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        manager
            .handle_session_packet(1, 0x1E, &writer.into_bytes())
            .expect("use item in air");

        // Player motion was boosted and rocket spawned
        assert_eq!(manager.world().entity_count(), 1);
        let rocket = manager.world().entities_snapshot().pop().unwrap();
        assert_eq!(rocket.network_type_id(), "minecraft:fireworks_rocket");
    }

    #[test]
    fn dropped_item_spawns_at_mouth_height_with_pm_velocity_and_delay() {
        let manager = SessionManager::new();
        let stone = 1;
        spawn_egg_session(&manager, egg_stack(stone, 1), 1);

        {
            let mut map = manager.sessions.write();
            let session = map.get_mut(&1).unwrap();
            session.position = Vector3f::new(10.0, 64.0, 10.0);
            session.yaw = 0.0;
            session.pitch = 0.0; // looking straight ahead
            session.drop_item_entity(egg_stack(stone, 1));
        }

        assert_eq!(manager.world().entity_count(), 1);
        let item_entity = manager.world().entities_snapshot().pop().unwrap();
        // Spawns at feet + 1.3 (mouth/chest height, matching PM5 Player.php:2192)
        assert_eq!(item_entity.position.y, 65.3);
        // Motion matches direction * 0.4 without upward bias: pitch 0 means motion.y == 0
        assert_eq!(item_entity.motion.y, 0.0);
        assert!((item_entity.motion.z - 0.4).abs() < 1e-4);
        // Pickup delay matches PocketMine-MP 5 (40 ticks = 2.0 seconds)
        assert_eq!(item_entity.pickup_delay(), 40);
    }

    fn spawn_survival_test_player(manager: &SessionManager, id: u64, name: &str) -> u64 {
        let addr: std::net::SocketAddr = format!("127.0.0.1:{}", 55500 + id).parse().unwrap();
        let mut session = PlayerSession::new(id, addr);
        session.username = name.to_string();
        session.state = SessionState::InGame;
        session.joined = true;
        session.spawned = true;
        session.gamemode = 0;
        session.position = Vector3f::new(2.5, 80.0, 3.5);
        session.on_ground = true;
        session.world = Arc::clone(manager.world());
        let runtime = session.entity_runtime_id;
        manager.add_session(session);
        runtime
    }

    #[test]
    fn poison_effect_pulses_ticks_and_expires() {
        let manager = SessionManager::new();
        spawn_survival_test_player(&manager, 1, "Poisoned");
        {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            session.health = 10.0;
            session.add_potion_effect(crate::effects::PotionEffect::new(
                crate::effects::POISON,
                25,
                0,
            ));
            assert!(session.pending_outgoing.iter().any(|packet| matches!(
                packet,
                OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x1C)
            )));
            session.tick_potion_effects();
        }
        {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            assert_eq!(session.health, 9.0, "poison pulse at duration 25");
            assert_eq!(session.survival.effects[0].duration, 24);
            for _ in 0..24 {
                session.tick_potion_effects();
            }
            assert!(session.survival.effects.is_empty(), "effect expired");
            assert!(session.pending_outgoing.iter().any(|packet| matches!(
                packet,
                OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x1C)
            )));
        }
    }

    #[test]
    fn drinking_speed_potion_applies_effect_and_returns_bottle() {
        let manager = SessionManager::new();
        spawn_survival_test_player(&manager, 1, "Drinker");
        let potion = crate::inventory::item_network_id("minecraft:potion").unwrap();
        let bottle = crate::inventory::item_network_id("minecraft:glass_bottle").unwrap();
        {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            session.inventory.clear_contents();
            session.inventory.set_selected_hotbar_slot(0);
            let mut stack = ItemStack::new(potion, 1);
            stack.meta = 14; // Speed 3600 ticks
            session
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, stack);
            assert!(session.handle_potion_use());
            let speed = session
                .survival
                .effects
                .iter()
                .find(|effect| effect.id == crate::effects::SPEED)
                .expect("speed active");
            assert_eq!(speed.duration, 3600);
            assert_eq!(session.inventory.count_item(bottle, None), 1);
            assert_eq!(session.inventory.held_item().network_id, bottle);
        }
    }

    #[test]
    fn splash_potion_scales_timed_effects_and_instant_damage() {
        let manager = SessionManager::new();
        spawn_survival_test_player(&manager, 1, "Splashed");
        {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            session.apply_splash_effects(14, 0.5);
            let speed = session
                .survival
                .effects
                .iter()
                .find(|effect| effect.id == crate::effects::SPEED)
                .expect("speed active");
            assert_eq!(speed.duration, 1350, "3600 * 0.75 * 0.5");

            session.health = 20.0;
            session.apply_splash_effects(23, 0.5);
            assert_eq!(session.health, 17.0, "instant damage 6 * 0.5");
        }
    }

    #[test]
    fn a_thrown_splash_potion_applies_distance_scaled_effects() {
        let manager = SessionManager::new();
        spawn_survival_test_player(&manager, 1, "Splashed");
        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        manager.world().set_block(2, 79, 3, stone);
        manager.world().set_block(4, 79, 3, stone);
        manager
            .world()
            .spawn_potion_projectile(
                Vector3f::new(4.5, 81.0, 3.5),
                Vector3f::new(0.0, -0.2, 0.0),
                "Thrower",
                99,
                crate::entity::PotionProjectile {
                    potion_meta: 14,
                    linger: false,
                },
            )
            .expect("potion spawned");
        for _ in 0..40 {
            manager.tick();
        }
        let sessions = manager.sessions.read();
        let session = sessions.get(&1).unwrap();
        let speed = session
            .survival
            .effects
            .iter()
            .find(|effect| effect.id == crate::effects::SPEED)
            .expect("the splash reached the player");
        assert!(
            speed.duration > 20 && speed.duration < 3600,
            "distance reduces the duration, got {}",
            speed.duration
        );
    }

    #[test]
    fn a_splash_potion_uses_full_potency_for_the_direct_target() {
        let manager = SessionManager::new();
        let direct = spawn_survival_test_player(&manager, 1, "Direct");
        let nearby = spawn_survival_test_player(&manager, 2, "Nearby");
        {
            let mut sessions = manager.sessions.write();
            sessions.get_mut(&2).unwrap().position = Vector3f::new(4.5, 80.0, 3.5);
        }
        manager.resolve_potion_splash(
            Vector3f::new(2.5, 80.0, 3.5),
            crate::entity::PotionProjectile {
                potion_meta: 14,
                linger: false,
            },
            Some(direct),
        );
        let sessions = manager.sessions.read();
        let direct_speed = sessions
            .get(&1)
            .unwrap()
            .survival
            .effects
            .iter()
            .find(|effect| effect.id == crate::effects::SPEED)
            .unwrap()
            .duration;
        let nearby_speed = sessions
            .get(&2)
            .unwrap()
            .survival
            .effects
            .iter()
            .find(|effect| effect.id == crate::effects::SPEED)
            .unwrap()
            .duration;
        assert_eq!(direct_speed, 2700, "3600 * 0.75 * 1.0");
        assert!(nearby_speed > 20 && nearby_speed < direct_speed);
        assert_ne!(nearby, direct);
    }

    #[test]
    fn a_lingering_potion_creates_a_cloud_that_reapplies_quarter_duration() {
        let manager = SessionManager::new();
        spawn_survival_test_player(&manager, 1, "Lingered");
        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        manager.world().set_block(2, 79, 3, stone);
        manager.world().set_block(4, 79, 3, stone);
        manager
            .world()
            .spawn_potion_projectile(
                Vector3f::new(4.5, 81.0, 3.5),
                Vector3f::new(0.0, -0.2, 0.0),
                "Thrower",
                99,
                crate::entity::PotionProjectile {
                    potion_meta: 14,
                    linger: true,
                },
            )
            .expect("potion spawned");
        for _ in 0..60 {
            manager.tick();
        }
        let sessions = manager.sessions.read();
        let session = sessions.get(&1).unwrap();
        let speed = session
            .survival
            .effects
            .iter()
            .find(|effect| effect.id == crate::effects::SPEED)
            .expect("the cloud applied the effect");
        assert!(speed.duration > 0 && speed.duration <= 900);
    }

    #[test]
    fn mob_equipment_syncs_hotbar_tool_speeds_durability_and_bedrock_guard() {
        use bedrock_protocol::packets::mob_equipment::{MobEquipmentPacket, HAND_MAIN};
        use bedrock_protocol::packets::player_auth_input::{
            PlayerBlockAction, BLOCK_ACTION_PREDICT_DESTROY, BLOCK_ACTION_START_BREAK,
        };
        use bedrock_protocol::packets::LEVEL_EVENT_BLOCK_START_BREAK;

        let manager = SessionManager::new();
        let runtime = spawn_survival_test_player(&manager, 1, "Miner");
        let stone = bedrock_world::block_states::network_id("stone").unwrap();
        let bedrock = bedrock_world::block_states::network_id("bedrock").unwrap();
        manager.world().set_block(2, 79, 3, stone);
        manager.world().set_block(2, 78, 3, bedrock);

        let wood_pick = crate::inventory::item_network_id("minecraft:wooden_pickaxe").unwrap();
        let iron_pick = crate::inventory::item_network_id("minecraft:iron_pickaxe").unwrap();
        {
            let mut sessions = manager.sessions.write();
            let s = sessions.get_mut(&1).unwrap();
            s.inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, ItemStack::new(wood_pick, 1));
            s.inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 2, ItemStack::new(iron_pick, 1));
        }

        // Select hotbar slot 2 via MobEquipmentPacket (0x1F).
        let pkt = MobEquipmentPacket::new(runtime, ItemStack::new(iron_pick, 1), 2, HAND_MAIN, 0);
        let mut writer = Writer::new();
        pkt.encode_payload(&mut writer);
        let out = manager
            .handle_session_packet(1, 0x1F, &writer.into_bytes())
            .expect("0x1F handled");
        assert!(!out.is_empty(), "MobEquipment echoed to client");

        {
            let sessions = manager.sessions.read();
            let s = sessions.get(&1).unwrap();
            assert_eq!(s.inventory.selected_hotbar_slot(), 2);
            assert_eq!(s.inventory.held_item().network_id, iron_pick);
        }

        let hand_t =
            crate::survival::break_time_secs(stone, &ItemStack::empty(), false, true, 0, 0).unwrap();
        let wood_t = crate::survival::break_time_secs(
            stone,
            &ItemStack::new(wood_pick, 1),
            false,
            true,
            0,
            0,
        )
        .unwrap();
        let iron_t = crate::survival::break_time_secs(
            stone,
            &ItemStack::new(iron_pick, 1),
            false,
            true,
            0,
            0,
        )
        .unwrap();
        assert!(hand_t > wood_t && wood_t > iron_t);
        assert_eq!(crate::survival::block_hardness(bedrock), None);

        let mut sessions = manager.sessions.write();
        let s = sessions.get_mut(&1).unwrap();
        // Survival cannot start breaking unbreakable bedrock.
        s.apply_block_actions(vec![PlayerBlockAction {
            action_type: BLOCK_ACTION_START_BREAK,
            position: Some((2, 78, 3)),
            face: Some(1),
        }]);
        assert!(s.break_handler.is_none());

        // Survival starts breaking stone and emits LEVEL_EVENT_BLOCK_START_BREAK.
        s.apply_block_actions(vec![PlayerBlockAction {
            action_type: BLOCK_ACTION_START_BREAK,
            position: Some((2, 79, 3)),
            face: Some(1),
        }]);
        assert!(s.pending_actions.iter().any(|a| matches!(
            a,
            PluginAction::BroadcastLevelEvent { event_id, .. }
                if *event_id == LEVEL_EVENT_BLOCK_START_BREAK
        )));

        // PREDICT_DESTROY on bedrock refuses and leaves bedrock intact.
        s.apply_block_actions(vec![PlayerBlockAction {
            action_type: BLOCK_ACTION_PREDICT_DESTROY,
            position: Some((2, 78, 3)),
            face: Some(1),
        }]);
        assert_eq!(manager.world().block_at(2, 78, 3), bedrock);

        // PREDICT_DESTROY on stone emits SetBlock(AIR) and consumes 1 durability on iron pickaxe.
        s.pending_actions.clear();
        s.apply_block_actions(vec![PlayerBlockAction {
            action_type: BLOCK_ACTION_PREDICT_DESTROY,
            position: Some((2, 79, 3)),
            face: Some(1),
        }]);
        assert!(s.pending_actions.iter().any(|a| matches!(
            a,
            PluginAction::SetBlock { x: 2, y: 79, z: 3, block_id, .. }
                if *block_id == bedrock_world::block_id::AIR
        )));
        assert_eq!(s.inventory.held_item().meta, 1);
    }

    #[test]
    fn breaking_ore_spawns_xp_orb_collects_and_levels_up() {
        let manager = SessionManager::new();
        let _rt = spawn_survival_test_player(&manager, 1, "XpPlayer");
        let diamond_ore = bedrock_world::block_states::network_id("diamond_ore").unwrap();
        let iron_pick = crate::inventory::item_network_id("minecraft:iron_pickaxe").unwrap();

        assert_eq!(
            crate::survival::ore_break_xp(diamond_ore, &ItemStack::empty(), 42),
            0
        );
        let xp = crate::survival::ore_break_xp(diamond_ore, &ItemStack::new(iron_pick, 1), 42);
        assert!((3..=7).contains(&xp));

        manager
            .world()
            .spawn_experience_orb(Vector3f::new(2.5, 80.0, 3.5), 10);
        for _ in 0..6 {
            manager.world().tick_entities();
        }
        manager.sync_entities();
        {
            let sessions = manager.sessions.read();
            let s = sessions.get(&1).unwrap();
            assert_eq!(s.xp_level, 1);
            assert!(s.xp_progress > 0.0);
        }

        manager
            .execute_console_command("/xp 2L XpPlayer")
            .expect("/xp command succeeds");
        let sessions = manager.sessions.read();
        assert_eq!(sessions.get(&1).unwrap().xp_level, 3);
    }

    #[test]
    fn furnace_extract_awards_smelting_xp_to_player() {
        use bedrock_protocol::packets::item_stack_request::{
            ItemStackContainerSlot, ItemStackRequest, ItemStackRequestAction, ItemStackRequestPacket,
            UI_FURNACE_RESULT, UI_HOTBAR,
        };

        let manager = SessionManager::new();
        let _rt = spawn_survival_test_player(&manager, 1, "Smelter");
        let furnace = bedrock_world::block_states::network_id("furnace").unwrap();
        let raw_iron = crate::inventory::item_network_id("minecraft:raw_iron").unwrap();
        let coal = crate::inventory::item_network_id("minecraft:coal").unwrap();

        manager.world().set_block(2, 80, 4, furnace);
        manager.world().set_container_slots(
            (2, 80, 4),
            vec![
                ItemStack::new(raw_iron, 2),
                ItemStack::new(coal, 1),
                ItemStack::empty(),
            ],
        );
        for _ in 0..400 {
            manager.world().tick();
        }

        let click_pkt = InventoryTransactionPacket {
            request_id: 0,
            request_changed_slots: None,
            actions: vec![],
            data: TransactionData::UseItem(UseItemData {
                action_type: ACTION_CLICK_BLOCK,
                trigger_type: 0,
                block_position: (2, 80, 4),
                face: 1,
                hotbar_slot: 0,
                hand: 0,
                item_in_hand: ItemStack::empty(),
                player_position: (2.5, 80.0, 3.5),
                click_position: (2.5, 80.5, 4.5),
                block_runtime_id: 0,
                client_interact_prediction: 0,
                client_cooldown_state: 0,
            }),
        };
        let mut cw = Writer::new();
        click_pkt.encode_payload(&mut cw);
        manager
            .handle_session_packet(1, 0x1E, &cw.into_bytes())
            .expect("open furnace");
        manager.tick();

        let take_req = ItemStackRequestPacket::with_requests(vec![ItemStackRequest::new(
            701,
            vec![ItemStackRequestAction::Take {
                count: 2,
                source: ItemStackContainerSlot::new(UI_FURNACE_RESULT, 2),
                destination: ItemStackContainerSlot::new(UI_HOTBAR, 0),
            }],
        )]);
        let mut rw = Writer::new();
        take_req.encode_payload(&mut rw);
        manager
            .handle_session_packet(1, 0x93, &rw.into_bytes())
            .expect("extract smelted iron");

        let sessions = manager.sessions.read();
        let s = sessions.get(&1).unwrap();
        assert!(s.xp_progress > 0.0 || s.xp_level > 0, "smelting awards XP");
    }

    #[test]
    fn food_bow_armor_combat_and_drowning_work_end_to_end() {
        use bedrock_protocol::packets::inventory_transaction::{
            ReleaseItemData, UseItemOnEntityData, ACTION_ATTACK, ACTION_CONSUME, ACTION_RELEASE,
        };

        let manager = SessionManager::new();
        let _rt1 = spawn_survival_test_player(&manager, 1, "Knight");
        let _rt2 = spawn_survival_test_player(&manager, 2, "Target");
        let bread = crate::inventory::item_network_id("minecraft:bread").unwrap();
        let d_sword = crate::inventory::item_network_id("minecraft:diamond_sword").unwrap();
        let chest = crate::inventory::item_network_id("minecraft:diamond_chestplate").unwrap();
        let arrow = crate::inventory::item_network_id("minecraft:arrow").unwrap();
        let bow = crate::inventory::item_network_id("minecraft:bow").unwrap();

        {
            let mut sessions = manager.sessions.write();
            let rt2 = sessions.get(&2).unwrap().entity_runtime_id;
            sessions.get_mut(&2).unwrap().inventory.armor_slots_mut()[1] = ItemStack::new(chest, 1);

            let knight = sessions.get_mut(&1).unwrap();
            knight.food = 10.0;
            knight.saturation = 0.0;
            knight
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, ItemStack::new(bread, 2));
            knight
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 1, ItemStack::new(d_sword, 1));
            knight
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 2, ItemStack::new(bow, 1));
            knight
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 3, ItemStack::new(arrow, 1));

            // Consume bread -> +5 food, 1 bread left.
            knight.handle_inventory_transaction(InventoryTransactionPacket {
                request_id: 0,
                request_changed_slots: None,
                actions: vec![],
                data: TransactionData::ReleaseItem(ReleaseItemData {
                    action_type: ACTION_CONSUME,
                    hotbar_slot: 0,
                    item_in_hand: ItemStack::new(bread, 2),
                    head_position: (2.5, 81.62, 3.5),
                    hand: 0,
                }),
            });
            assert_eq!(knight.food, 15.0);
            assert_eq!(knight.inventory.held_item().count, 1);

            // Release bow -> consumes 1 arrow and 1 bow durability.
            knight.handle_inventory_transaction(InventoryTransactionPacket {
                request_id: 0,
                request_changed_slots: None,
                actions: vec![],
                data: TransactionData::ReleaseItem(ReleaseItemData {
                    action_type: ACTION_RELEASE,
                    hotbar_slot: 2,
                    item_in_hand: ItemStack::new(bow, 1),
                    head_position: (2.5, 81.62, 3.5),
                    hand: 0,
                }),
            });
            assert_eq!(knight.inventory.count_item(arrow, None), 0);
            assert_eq!(knight.inventory.held_item().meta, 1);

            // Attack player 2 with diamond sword (8.0 raw damage).
            knight.handle_inventory_transaction(InventoryTransactionPacket {
                request_id: 0,
                request_changed_slots: None,
                actions: vec![],
                data: TransactionData::UseItemOnEntity(UseItemOnEntityData {
                    actor_runtime_id: rt2,
                    action_type: ACTION_ATTACK,
                    hotbar_slot: 1,
                    hand: 0,
                    item_in_hand: ItemStack::new(d_sword, 1),
                    player_position: (2.5, 80.0, 3.5),
                    click_position: (2.5, 81.0, 3.5),
                }),
            });
            assert_eq!(knight.inventory.held_item().meta, 1);
        }

        // Flush PvP hit -> diamond chestplate (8 def = 32% reduction) turns 8.0 into 5.44.
        manager.tick();
        {
            let sessions = manager.sessions.read();
            let target = sessions.get(&2).unwrap();
            assert!((target.health - 14.56).abs() < 0.05, "hp={}", target.health);
            assert_eq!(target.inventory.armor_slots()[1].meta, 2);
            assert_eq!(target.survival.hurt_ticks, 10);
        }

        // Immediate second hit while hurt_ticks > 0 must be blocked by invulnerability frames.
        {
            let mut sessions = manager.sessions.write();
            let rt2 = sessions.get(&2).unwrap().entity_runtime_id;
            let knight = sessions.get_mut(&1).unwrap();
            knight.handle_inventory_transaction(InventoryTransactionPacket {
                request_id: 0,
                request_changed_slots: None,
                actions: vec![],
                data: TransactionData::UseItemOnEntity(UseItemOnEntityData {
                    actor_runtime_id: rt2,
                    action_type: ACTION_ATTACK,
                    hotbar_slot: 1,
                    hand: 0,
                    item_in_hand: ItemStack::new(d_sword, 1),
                    player_position: (2.5, 80.0, 3.5),
                    click_position: (2.5, 81.0, 3.5),
                }),
            });
        }
        manager.tick();
        {
            let sessions = manager.sessions.read();
            let target = sessions.get(&2).unwrap();
            assert!((target.health - 14.56).abs() < 0.05, "iframe blocked second hit");
        }

        // Underwater drowning deals 2.0 drowning damage once air reaches 0 and timer expires.
        let water = bedrock_world::block_states::network_id("water").unwrap();
        manager.world().set_block(2, 81, 3, water);
        {
            let mut sessions = manager.sessions.write();
            let s = sessions.get_mut(&1).unwrap();
            s.air = 1;
            s.survival.drown_timer = 19;
        }
        manager.tick();
        {
            let sessions = manager.sessions.read();
            let s = sessions.get(&1).unwrap();
            assert_eq!(s.air, 0);
            assert_eq!(s.health, 18.0);
        }
    }

    #[test]
    fn pvp_toggle_reach_check_and_client_knockback() {
        use bedrock_protocol::packets::inventory_transaction::{
            UseItemOnEntityData, ACTION_ATTACK,
        };

        let manager = SessionManager::new();
        let _attacker = spawn_survival_test_player(&manager, 1, "Attacker");
        let defender_runtime = spawn_survival_test_player(&manager, 2, "Defender");
        let sword = crate::inventory::item_network_id("minecraft:diamond_sword").unwrap();
        manager.sessions.write().get_mut(&1).unwrap().inventory.set_window_slot(
            WINDOW_ID_INVENTORY,
            0,
            ItemStack::new(sword, 1),
        );

        let attack = |manager: &SessionManager| {
            manager.sessions.write().get_mut(&1).unwrap().handle_inventory_transaction(
                InventoryTransactionPacket {
                    request_id: 0,
                    request_changed_slots: None,
                    actions: vec![],
                    data: TransactionData::UseItemOnEntity(UseItemOnEntityData {
                        actor_runtime_id: defender_runtime,
                        action_type: ACTION_ATTACK,
                        hotbar_slot: 0,
                        hand: 0,
                        item_in_hand: ItemStack::new(sword, 1),
                        player_position: (2.5, 80.0, 3.5),
                        click_position: (2.5, 81.0, 3.5),
                    }),
                },
            );
        };

        // `pvp=false` blocks player-vs-player damage.
        manager.set_pvp(false);
        attack(&manager);
        manager.tick();
        assert_eq!(
            manager.sessions.read().get(&2).unwrap().health,
            20.0,
            "pvp=false must block player damage"
        );

        // Re-enabled, but the target is 20 blocks away: outside the 8-block
        // `MAX_REACH_DISTANCE_ENTITY_INTERACTION`.
        manager.set_pvp(true);
        manager.sessions.write().get_mut(&2).unwrap().position =
            Vector3f::new(22.5, 80.0, 3.5);
        attack(&manager);
        manager.tick();
        assert_eq!(
            manager.sessions.read().get(&2).unwrap().health,
            20.0,
            "hits beyond 8 blocks must be rejected"
        );

        // In range: damage lands and the client receives the knockback
        // velocity (SetActorMotionPacket 0x28).
        manager.sessions.write().get_mut(&2).unwrap().position =
            Vector3f::new(3.5, 80.0, 3.5);
        attack(&manager);
        manager.tick();
        let sessions = manager.sessions.read();
        let target = sessions.get(&2).unwrap();
        assert!(target.health < 20.0, "in-range hit must damage");
        let knockback = target
            .pending_outgoing
            .iter()
            .find_map(|packet| match packet {
                OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x28) => Some(bytes),
                _ => None,
            })
            .expect("SetActorMotion knockback packet");
        // runtime id varint + three little-endian floats.
        assert!(knockback.len() > 4);
    }

    #[test]
    fn critical_hits_add_half_damage_while_falling_even_sprinting() {
        use bedrock_protocol::packets::inventory_transaction::{
            UseItemOnEntityData, ACTION_ATTACK,
        };

        let manager = SessionManager::new();
        let _attacker = spawn_survival_test_player(&manager, 1, "Faller");
        let defender_runtime = spawn_survival_test_player(&manager, 2, "Victim");
        let sword = crate::inventory::item_network_id("minecraft:diamond_sword").unwrap();

        {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            session.inventory.set_window_slot(
                WINDOW_ID_INVENTORY,
                0,
                ItemStack::new(sword, 1),
            );
            // Falling and not on the ground -> critical hit.
            session.fall_distance = 2.0;
            session.on_ground = false;
            session.is_sprinting = false;
        }
        let attack = |manager: &SessionManager| {
            manager.sessions.write().get_mut(&1).unwrap().handle_inventory_transaction(
                InventoryTransactionPacket {
                    request_id: 0,
                    request_changed_slots: None,
                    actions: vec![],
                    data: TransactionData::UseItemOnEntity(UseItemOnEntityData {
                        actor_runtime_id: defender_runtime,
                        action_type: ACTION_ATTACK,
                        hotbar_slot: 0,
                        hand: 0,
                        item_in_hand: ItemStack::new(sword, 1),
                        player_position: (2.5, 80.0, 3.5),
                        click_position: (2.5, 81.0, 3.5),
                    }),
                },
            );
        };
        attack(&manager);
        manager.tick();
        assert!(
            (manager.sessions.read().get(&2).unwrap().health - 8.0).abs() < 0.01,
            "crit multiplies the 8.0 sword hit by 1.5"
        );

        // Bedrock allows crits together with sprint-knockback attacks.
        {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            session.is_sprinting = true;
            let target = sessions.get_mut(&2).unwrap();
            target.health = 20.0;
            target.survival.hurt_ticks = 0;
        }
        attack(&manager);
        manager.tick();
        assert!(
            (manager.sessions.read().get(&2).unwrap().health - 8.0).abs() < 0.01,
            "sprinting still crits in Bedrock"
        );

        // On the ground there is no critical modifier.
        {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            session.fall_distance = 0.0;
            session.on_ground = true;
            session.is_sprinting = false;
            let target = sessions.get_mut(&2).unwrap();
            target.health = 20.0;
            target.survival.hurt_ticks = 0;
        }
        attack(&manager);
        manager.tick();
        assert!(
            (manager.sessions.read().get(&2).unwrap().health - 12.0).abs() < 0.01,
            "no crit without falling"
        );
    }

    #[test]
    fn death_animation_reaches_the_players_viewers() {
        let manager = SessionManager::new();
        let victim_runtime = spawn_survival_test_player(&manager, 1, "Victim");
        spawn_survival_test_player(&manager, 2, "Observer");
        {
            let mut sessions = manager.sessions.write();
            sessions.get_mut(&2).unwrap().pending_outgoing.clear();
            // The spawn broadcast normally fills both sets; this helper only
            // registers the sessions, so wire the view relation by hand.
            sessions.get_mut(&1).unwrap().viewers.insert(2);
            sessions.get_mut(&2).unwrap().viewers.insert(1);
            let victim = sessions.get_mut(&1).unwrap();
            victim.kill_player();
        }
        // The manager turns the session queue into the viewers' packets.
        manager.apply_entity_events();
        let sessions = manager.sessions.read();
        let observer = sessions.get(&2).unwrap();
        let wire = observer
            .pending_outgoing
            .iter()
            .find_map(|packet| match packet {
                OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x1B) => {
                    Some(bytes.clone())
                }
                _ => None,
            })
            .expect("observer receives ActorEventPacket");
        let mut reader = Reader::new(&wire);
        assert_eq!(reader.read_var_u32().unwrap(), 0x1B);
        assert_eq!(reader.read_var_u64().unwrap(), victim_runtime);
        assert_eq!(reader.read_byte().unwrap(), EVENT_DEATH_ANIMATION);
    }

    #[test]
    fn the_death_screen_respawn_action_revives_the_player() {
        let manager = SessionManager::new();
        let runtime = spawn_survival_test_player(&manager, 1, "Victim");
        {
            let mut sessions = manager.sessions.write();
            sessions.get_mut(&1).unwrap().kill_player();
        }
        let packet = PlayerActionPacket::new(runtime, ACTION_RESPAWN, (0, 0, 0), (0, 0, 0), 0);
        let mut writer = Writer::new();
        packet.encode_payload(&mut writer);
        let out = manager
            .handle_session_packet(1, PlayerActionPacket::PACKET_ID, &writer.into_bytes())
            .expect("respawn action");
        let sessions = manager.sessions.read();
        let victim = sessions.get(&1).unwrap();
        assert!(!victim.is_dead, "the respawn action clears the death state");
        assert_eq!(victim.health, victim.max_health);
        let has_ready = out.iter().any(|packet| {
            let OutgoingPacket::RawWire(bytes) = packet else {
                return false;
            };
            if bytes.first() != Some(&0x2D) {
                return false;
            }
            let mut reader = Reader::new(&bytes[1..]);
            RespawnPacket::decode_payload(&mut reader)
                .map(|response| response.state == RespawnPacket::READY_TO_SPAWN)
                .unwrap_or(false)
        });
        assert!(
            !has_ready,
            "PM waits for CLIENT_READY_TO_SPAWN before confirming"
        );
        drop(sessions);

        // The client follows with RespawnPacket::CLIENT_READY_TO_SPAWN (2).
        let ready = RespawnPacket::new(
            (0.0, 0.0, 0.0),
            RespawnPacket::CLIENT_READY_TO_SPAWN,
            runtime,
        );
        let mut writer = Writer::new();
        ready.encode_payload(&mut writer);
        let out = manager
            .handle_session_packet(1, RespawnPacket::PACKET_ID, &writer.into_bytes())
            .expect("client ready to spawn");
        let respawn = out
            .iter()
            .find_map(|packet| match packet {
                OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x2D) => {
                    Some(bytes.clone())
                }
                _ => None,
            })
            .expect("READY_TO_SPAWN is sent");
        let mut reader = Reader::new(&respawn);
        assert_eq!(reader.read_var_u32().unwrap(), 0x2D);
        let response = RespawnPacket::decode_payload(&mut reader).expect("decode respawn");
        assert_eq!(response.state, RespawnPacket::READY_TO_SPAWN);
    }

    #[test]
    fn death_drops_inventory_and_xp_and_announces_the_killer() {
        let manager = SessionManager::new();
        let _ = spawn_survival_test_player(&manager, 1, "Victim");
        let diamond = crate::inventory::item_network_id("minecraft:diamond").unwrap();
        {
            let mut sessions = manager.sessions.write();
            let victim = sessions.get_mut(&1).unwrap();
            victim.inventory.set_window_slot(
                WINDOW_ID_INVENTORY,
                0,
                ItemStack::new(diamond, 3),
            );
            victim.xp_level = 2;
            victim.xp_progress = 0.5;
            victim.last_damage_by = Some("Knight".to_string());
            victim.last_damage_cause = CAUSE_ENTITY_ATTACK;
            victim.kill_player();
            assert!(victim.is_dead);
            assert!(victim.inventory.contents().iter().all(ItemStack::is_empty));
            assert_eq!(victim.xp_level, 0);
            assert!(victim
                .pending_broadcasts
                .iter()
                .any(|line| line == "Victim was slain by Knight"));
            assert!(victim
                .pending_outgoing
                .iter()
                .any(|packet| packet.packet_id() == 0x31));
        }

        let entities = manager.world().entities_snapshot();
        let dropped: Vec<ItemStack> = entities
            .iter()
            .filter_map(|entity| match &entity.kind {
                crate::entity::EntityKind::Item { item, .. } => Some(item.clone()),
                _ => None,
            })
            .collect();
        assert!(dropped
            .iter()
            .any(|item| item.network_id == diamond && item.count == 3));
        let orbs: Vec<i32> = entities
            .iter()
            .filter_map(|entity| match &entity.kind {
                crate::entity::EntityKind::ExperienceOrb { value } => Some(*value),
                _ => None,
            })
            .collect();
        assert_eq!(orbs, vec![7, 7], "min(100, 7 * level) split into vanilla orbs");
    }

    #[test]
    fn virtual_player_death_drops_loot_and_announces_the_killer() {
        let manager = SessionManager::new();
        manager.join_virtual_player("JavaVictim", 1.5, 70.0, 1.5, 0, 20.0);
        let diamond = crate::inventory::item_network_id("minecraft:diamond").unwrap();
        {
            let mut states = manager.virtual_states.write();
            let victim = states.get_mut("javavictim").unwrap();
            victim.inventory.set_window_slot(
                WINDOW_ID_INVENTORY,
                0,
                ItemStack::new(diamond, 2),
            );
            victim.xp_level = 1;
            let applied =
                manager.apply_virtual_damage(victim, 40.0, CAUSE_ENTITY_ATTACK, Some("Knight"));
            assert!(applied > 0.0);
            assert!(victim.is_dead);
            assert!(victim.inventory.contents().iter().all(ItemStack::is_empty));
            assert_eq!(victim.xp_level, 0);
        }
        let entities = manager.world().entities_snapshot();
        assert!(entities.iter().any(|entity| matches!(
            &entity.kind,
            crate::entity::EntityKind::Item { item, .. }
                if item.network_id == diamond && item.count == 2
        )));
        assert_eq!(
            entities
                .iter()
                .filter(|entity| matches!(entity.kind, crate::entity::EntityKind::ExperienceOrb { .. }))
                .count(),
            1,
            "7 * level 1 XP drops as one orb"
        );
        assert!(manager
            .virtual_death_messages
            .lock()
            .iter()
            .any(|line| line == "JavaVictim was slain by Knight"));
    }

    /// Paquetes `SetActorMotion` (0x28) acumulados en una sesión.
    fn client_knockbacks(session: &PlayerSession) -> usize {
        session
            .pending_outgoing
            .iter()
            .filter(|packet| {
                matches!(packet, OutgoingPacket::RawWire(bytes) if bytes.first() == Some(&0x28))
            })
            .count()
    }

    /// Última velocidad de knockback enviada al cliente, si la hay.
    fn last_knockback_motion(session: &PlayerSession) -> Option<Vector3f> {
        session
            .pending_outgoing
            .iter()
            .rev()
            .find_map(|packet| {
                let OutgoingPacket::RawWire(bytes) = packet else {
                    return None;
                };
                if bytes.first() != Some(&0x28) {
                    return None;
                }
                let mut reader = bedrock_protocol::binary::Reader::new(&bytes[1..]);
                let _runtime = reader.read_var_u64().ok()?;
                Vector3f::read(&mut reader).ok()
            })
    }

    #[test]
    fn pvp_invulnerability_applies_the_excess_and_knocks_back_only_on_damage() {
        use bedrock_protocol::packets::inventory_transaction::{
            UseItemOnEntityData, ACTION_ATTACK,
        };

        let manager = SessionManager::new();
        let _attacker = spawn_survival_test_player(&manager, 1, "Attacker");
        let defender_runtime = spawn_survival_test_player(&manager, 2, "Defender");
        let sword = crate::inventory::item_network_id("minecraft:diamond_sword").unwrap();

        let attack = |manager: &SessionManager, critical: bool| {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            // Atacante un bloque al oeste: el knockback tiene dirección.
            session.position = Vector3f::new(1.5, 80.0, 3.5);
            session
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, ItemStack::new(sword, 1));
            session.fall_distance = if critical { 2.0 } else { 0.0 };
            session.on_ground = !critical;
            session.handle_inventory_transaction(InventoryTransactionPacket {
                request_id: 0,
                request_changed_slots: None,
                actions: vec![],
                data: TransactionData::UseItemOnEntity(UseItemOnEntityData {
                    actor_runtime_id: defender_runtime,
                    action_type: ACTION_ATTACK,
                    hotbar_slot: 0,
                    hand: 0,
                    item_in_hand: ItemStack::new(sword, 1),
                    player_position: (1.5, 80.0, 3.5),
                    click_position: (2.5, 81.0, 3.5),
                }),
            });
        };

        // Primer golpe normal: 8.0 al defensor sin armadura.
        attack(&manager, false);
        manager.tick();
        {
            let sessions = manager.sessions.read();
            let target = sessions.get(&2).unwrap();
            assert!((target.health - 12.0).abs() < 0.01);
            assert_eq!(
                target.survival.hurt_ticks,
                crate::survival::HURT_INVULNERABILITY_TICKS
            );
            assert_eq!(client_knockbacks(target), 1, "el primer golpe empuja");
        }

        // El mismo daño dentro de la ventana se cancela: no daña ni empuja.
        attack(&manager, false);
        manager.tick();
        {
            let sessions = manager.sessions.read();
            let target = sessions.get(&2).unwrap();
            assert!(
                (target.health - 12.0).abs() < 0.01,
                "el golpe igual no debe dañar"
            );
            assert_eq!(client_knockbacks(target), 1, "sin daño no hay knockback");
            assert!(target.survival.hurt_ticks > 0);
        }

        // El crítico (12.0) supera el daño recordado (8.0): aplica el exceso
        // de 4.0, renueva la ventana y vuelve a empujar.
        attack(&manager, true);
        manager.tick();
        {
            let sessions = manager.sessions.read();
            let target = sessions.get(&2).unwrap();
            assert!((target.health - 8.0).abs() < 0.01);
            assert_eq!(client_knockbacks(target), 2, "el exceso sí empuja");
            assert_eq!(
                target.survival.hurt_ticks,
                crate::survival::HURT_INVULNERABILITY_TICKS
            );
            assert!((target.survival.last_hurt_damage - 12.0).abs() < 1e-4);
        }
    }

    #[test]
    fn absorbed_hits_do_not_wear_armor_or_kill() {
        let manager = SessionManager::new();
        let _ = spawn_survival_test_player(&manager, 1, "Tank");
        let chest = crate::inventory::item_network_id("minecraft:diamond_chestplate").unwrap();
        let mut sessions = manager.sessions.write();
        let target = sessions.get_mut(&1).unwrap();
        target
            .inventory
            .set_window_slot(WINDOW_ID_ARMOR, 1, ItemStack::new(chest, 1));

        // 8.0 con 8 puntos de defensa -> 5.44 finales y 2 de desgaste.
        assert!(target.damage_player_caused(8.0, CAUSE_ENTITY_ATTACK, None));
        assert!((target.health - 14.56).abs() < 0.01);
        assert_eq!(
            target.survival.hurt_ticks,
            crate::survival::HURT_INVULNERABILITY_TICKS
        );
        assert_eq!(target.inventory.armor_slots()[1].meta, 2);

        // Golpe igual con la vida al mínimo: absorbido, sin desgaste ni muerte.
        target.health = 1.0;
        assert!(!target.damage_player_caused(8.0, CAUSE_ENTITY_ATTACK, None));
        assert_eq!(target.health, 1.0);
        assert_eq!(target.inventory.armor_slots()[1].meta, 2);
        assert!(!target.is_dead);

        // El exceso atraviesa la ventana y esta vez sí mata.
        assert!(target.damage_player_caused(12.0, CAUSE_ENTITY_ATTACK, None));
        assert!(target.is_dead);
    }

    #[test]
    fn critical_hits_are_suppressed_inside_climbable_blocks() {
        use bedrock_protocol::packets::inventory_transaction::{
            UseItemOnEntityData, ACTION_ATTACK,
        };
        use bedrock_world::block_states;

        let manager = SessionManager::new();
        let _attacker = spawn_survival_test_player(&manager, 1, "Climber");
        let defender_runtime = spawn_survival_test_player(&manager, 2, "Victim");
        let sword = crate::inventory::item_network_id("minecraft:diamond_sword").unwrap();

        let attack = |manager: &SessionManager| {
            let mut sessions = manager.sessions.write();
            let session = sessions.get_mut(&1).unwrap();
            session
                .inventory
                .set_window_slot(WINDOW_ID_INVENTORY, 0, ItemStack::new(sword, 1));
            session.fall_distance = 2.0;
            session.on_ground = false;
            session.handle_inventory_transaction(InventoryTransactionPacket {
                request_id: 0,
                request_changed_slots: None,
                actions: vec![],
                data: TransactionData::UseItemOnEntity(UseItemOnEntityData {
                    actor_runtime_id: defender_runtime,
                    action_type: ACTION_ATTACK,
                    hotbar_slot: 0,
                    hand: 0,
                    item_in_hand: ItemStack::new(sword, 1),
                    player_position: (2.5, 80.0, 3.5),
                    click_position: (2.5, 81.0, 3.5),
                }),
            });
        };
        let reset_target = |manager: &SessionManager| {
            let mut sessions = manager.sessions.write();
            let target = sessions.get_mut(&2).unwrap();
            target.health = 20.0;
            target.survival.hurt_ticks = 0;
            target.survival.last_hurt_damage = 0.0;
        };
        let damage_of_next_hit = |manager: &SessionManager| -> f32 {
            attack(manager);
            manager.tick();
            20.0 - manager.sessions.read().get(&2).unwrap().health
        };

        // Control en el aire: el crítico suma el 50%.
        manager.world().set_block(2, 80, 3, AIR);
        manager.world().set_block(2, 81, 3, AIR);
        // Escaleras y enredaderas necesitan un bloque sólido al lado; sin él
        // la física de soporte las rompe antes del golpe.
        let stone = block_states::network_id("stone").unwrap();
        manager.world().set_block(2, 80, 4, stone);
        manager.world().set_block(2, 79, 4, stone);
        reset_target(&manager);
        assert!(
            (damage_of_next_hit(&manager) - 12.0).abs() < 0.01,
            "en el aire el crítico aplica 12.0"
        );

        for name in ["ladder", "vine", "web"] {
            let block = block_states::network_id(name).unwrap();
            manager.world().set_block(2, 80, 3, block);
            assert_eq!(
                block_states::state_name(manager.world().block_at(2, 80, 3)),
                Some(name),
                "el bloque debe seguir siendo {name} antes del golpe"
            );
            reset_target(&manager);
            let damage = damage_of_next_hit(&manager);
            assert!(
                (damage - 8.0).abs() < 0.01,
                "{name} debe cancelar el crítico (daño={damage}, bloque={:?}, pos={:?})",
                block_states::state_name(manager.world().block_at(2, 80, 3)),
                manager.sessions.read().get(&1).unwrap().position
            );
        }

        // Trampilla abierta con escalera en la misma columna: tampoco critica.
        let trapdoor = block_states::network_id("trapdoor").unwrap();
        let open_trapdoor = block_states::with_property(trapdoor, "open_bit", "true").unwrap();
        let ladder = block_states::network_id("ladder").unwrap();
        manager.world().set_block(2, 80, 3, open_trapdoor);
        manager.world().set_block(2, 79, 3, ladder);
        reset_target(&manager);
        assert!(
            (damage_of_next_hit(&manager) - 8.0).abs() < 0.01,
            "trampilla abierta con escalera cancela el crítico"
        );

        // Trampilla cerrada: no es escalable aunque haya escalera debajo.
        manager.world().set_block(2, 80, 3, trapdoor);
        reset_target(&manager);
        assert!(
            (damage_of_next_hit(&manager) - 12.0).abs() < 0.01,
            "la trampilla cerrada no es escalable"
        );

        // Trampilla abierta sin escalera: sigue sin ser escalable.
        manager.world().set_block(2, 80, 3, open_trapdoor);
        manager.world().set_block(2, 79, 3, AIR);
        reset_target(&manager);
        assert!(
            (damage_of_next_hit(&manager) - 12.0).abs() < 0.01,
            "la trampilla abierta sola no es escalable"
        );
    }

    #[test]
    fn player_knockback_uses_pm_normalized_horizontal_force() {
        let manager = SessionManager::new();
        let _ = spawn_survival_test_player(&manager, 1, "Victim");
        let mut sessions = manager.sessions.write();
        let victim = sessions.get_mut(&1).unwrap();

        // Atacante al oeste: el empuje va hacia +X con fuerza 0.4.
        victim.pending_outgoing.clear();
        victim.knock_back_from((0.5, 80.0, 3.5), 0.4);
        let motion = last_knockback_motion(victim).expect("knockback");
        assert!((motion.x - 0.4).abs() < 1e-5);
        assert!((motion.y - 0.4).abs() < 1e-5);
        assert!(motion.z.abs() < 1e-5);

        // Diagonal: la horizontal se normaliza antes de multiplicar por 0.4.
        victim.pending_outgoing.clear();
        victim.knock_back_from((1.5, 80.0, 2.5), 0.4);
        let diagonal = last_knockback_motion(victim).expect("knockback diagonal");
        assert!((diagonal.x - 0.282_842_7).abs() < 1e-4);
        assert!((diagonal.z - 0.282_842_7).abs() < 1e-4);

        // Sin dirección horizontal PM no aplica empuje.
        victim.pending_outgoing.clear();
        victim.knock_back_from((2.5, 80.0, 3.5), 0.4);
        assert!(
            last_knockback_motion(victim).is_none(),
            "sin dirección horizontal no hay knockback"
        );
    }

    #[test]
    fn reach_check_goes_from_the_eyes_to_the_target_feet_with_pm_tolerance() {
        let eye = Vector3f::new(0.5, 81.62, 0.5);

        // 8 bloques exactos entran (<= 8) y 8.01 no.
        assert!(can_reach_position(eye, Vector3f::new(8.5, 81.62, 0.5)));
        assert!(!can_reach_position(eye, Vector3f::new(8.51, 81.62, 0.5)));

        // La tolerancia de PM (8) no es el alcance vanilla (~2.9): 5 bloques
        // también se aceptan.
        assert!(can_reach_position(eye, Vector3f::new(5.5, 81.62, 0.5)));

        // Se mide hasta los pies del objetivo, no hasta sus ojos: a 7.95
        // horizontales los pies (1.62 por debajo) quedan fuera de 8, mientras
        // que un punto a la altura de los ojos sí entraría.
        assert!(!can_reach_position(eye, Vector3f::new(8.45, 80.0, 0.5)));
        assert!(can_reach_position(eye, Vector3f::new(8.45, 81.62, 0.5)));
    }

    #[test]
    fn climbable_block_detection_reads_the_world_state() {
        use bedrock_world::block_states;

        let manager = SessionManager::new();
        let _ = spawn_survival_test_player(&manager, 1, "Climber");
        let stone = block_states::network_id("stone").unwrap();
        assert!(manager.world().set_block(2, 80, 4, stone));
        let ladder = block_states::network_id("ladder").unwrap();
        assert!(manager.world().set_block(2, 80, 3, ladder));
        let sessions = manager.sessions.read();
        let session = sessions.get(&1).unwrap();
        assert_eq!(
            block_states::state_name(session.world.block_at(2, 80, 3)),
            Some("ladder")
        );
        assert!(
            session.is_in_climbable_block(),
            "pos={:?}, block={:?}",
            session.position,
            block_states::state_name(session.world.block_at(2, 80, 3))
        );
    }
}

/// `BlockEventHook` backed by the plugin manager.
///
/// The world tick (fluid and random-tick passes) calls it synchronously before
/// applying a change and with no world lock held, so a listener can call back
/// into the world. It reads the same plugin slot [`SessionManager`] installs in
/// [`SessionManager::set_plugin_manager`]; holding a `WorldState` here instead
/// would create a reference cycle (the hook lives inside that world).
struct SessionBlockEvents {
    plugins: Arc<RwLock<Option<Arc<PluginManager>>>>,
    world_name: String,
}

impl crate::world_state::BlockEventHook for SessionBlockEvents {
    fn spread(
        &self,
        x: i32,
        y: i32,
        z: i32,
        block_id: u32,
        source_id: u32,
        new_id: u32,
    ) -> bool {
        let Some(plugins) = self.plugins.read().clone() else {
            return true;
        };
        if !plugins.has_listeners("BlockSpreadEvent") {
            return true;
        }
        let mut event = php_plugin_bridge::BlockSpreadEvent::new(
            self.world_name.clone(),
            x,
            y,
            z,
            block_id,
            source_id,
            new_id,
        );
        match plugins.dispatch_event_sync(&mut event) {
            Ok(_) => !event.cancelled,
            Err(error) => {
                warn!("BlockSpreadEvent failed: {}", error);
                true
            }
        }
    }

    fn form(
        &self,
        x: i32,
        y: i32,
        z: i32,
        block_id: u32,
        causing_id: u32,
        new_id: u32,
    ) -> bool {
        let Some(plugins) = self.plugins.read().clone() else {
            return true;
        };
        if !plugins.has_listeners("BlockFormEvent") {
            return true;
        }
        let mut event = php_plugin_bridge::BlockFormEvent::new(
            self.world_name.clone(),
            x,
            y,
            z,
            block_id,
            causing_id,
            new_id,
        );
        match plugins.dispatch_event_sync(&mut event) {
            Ok(_) => !event.cancelled,
            Err(error) => {
                warn!("BlockFormEvent failed: {}", error);
                true
            }
        }
    }
}

fn parse_firework_nbt(
    nbt_bytes: &[u8],
) -> (u8, Vec<crate::entity::FireworkExplosion>, Vec<u8>) {
    if nbt_bytes.is_empty() {
        return (1, Vec::new(), Vec::new());
    }
    use bedrock_protocol::nbt::{read_network_nbt, write_network_nbt, Tag};
    let Ok(root) = read_network_nbt(nbt_bytes) else {
        return (1, Vec::new(), Vec::new());
    };

    let fw_tag = root.get_compound("Fireworks").unwrap_or(&root);
    let flight = fw_tag.get_byte("Flight").unwrap_or(1).clamp(1, 127) as u8;

    let mut explosions = Vec::new();
    let mut explosions_tags = Vec::new();

    if let Some(exp_list) = fw_tag.get_list("Explosions") {
        for exp in exp_list {
            let firework_type = exp.get_byte("FireworkType").unwrap_or(0).clamp(0, 4) as u8;
            let colors = exp.get_byte_array("FireworkColor").unwrap_or(&[]).to_vec();
            let fade_colors = exp.get_byte_array("FireworkFade").unwrap_or(&[]).to_vec();
            let flicker = exp.get_byte("FireworkFlicker").unwrap_or(0) != 0;
            let trail = exp.get_byte("FireworkTrail").unwrap_or(0) != 0;

            explosions.push(crate::entity::FireworkExplosion {
                firework_type,
                colors,
                fade_colors,
                flicker,
                trail,
            });
            explosions_tags.push(exp.clone());
        }
    }

    // Build the entity metadata tag: Compound { "Fireworks": Compound { "Explosions": List } }
    let metadata_tag = Tag::Compound(vec![(
        "Fireworks".to_string(),
        Tag::Compound(vec![("Explosions".to_string(), Tag::List(explosions_tags))]),
    )]);
    let metadata_bytes = write_network_nbt(&metadata_tag);

    (flight, explosions, metadata_bytes)
}
