//! Disk persistence codecs, `level.dat` mapping, and legacy `world.json`
//! migration helpers for [`WorldState`].

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use bedrock_protocol::types::Vector3f;
use bedrock_protocol::ItemStack;
use bedrock_world::nbt_le::LEVEL_DAT_STORAGE_VERSION;
use bedrock_world::{LevelDat, RegionWorldProvider};
use serde::{Deserialize, Serialize};

use crate::entity::{
    Entity, EntityKind, FireworkExplosion, FireworkRocketData, Mob, MobAi, Projectile,
    ProjectileKind,
};
use crate::entity_types;
use crate::survival::FurnaceState;
use crate::world_state::{ActiveEffect, WorldState, TICKS_PER_DAY};

const TILES_BLOB_VERSION: u8 = 1;
const ENTITIES_BLOB_VERSION: u8 = 1;

/// Decoded per-chunk container inventories and furnace burn/cook states.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DecodedTiles {
    pub containers: Vec<((i32, i32, i32), Vec<ItemStack>)>,
    pub furnaces: Vec<((i32, i32, i32), FurnaceState)>,
}

/// Default world creation parameters applied when initializing a new world
/// directory without an existing `level.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldInitDefaults {
    pub seed: u64,
    pub difficulty: i32,
    pub spawn: Option<(i32, i32, i32)>,
    pub auto_save: bool,
    pub auto_save_interval: i32,
    pub game_type: i32,
}

impl Default for WorldInitDefaults {
    fn default() -> Self {
        Self {
            seed: 0,
            difficulty: 2,
            spawn: None,
            auto_save: true,
            auto_save_interval: 6000,
            game_type: 0,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ItemStackDto {
    network_id: i16,
    count: u16,
    #[serde(default)]
    meta: u32,
    #[serde(default)]
    stack_id: i32,
    #[serde(default)]
    block_runtime_id: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    nbt: Vec<u8>,
}

impl From<&ItemStack> for ItemStackDto {
    fn from(item: &ItemStack) -> Self {
        Self {
            network_id: item.network_id,
            count: item.count,
            meta: item.meta,
            stack_id: item.stack_id,
            block_runtime_id: item.block_runtime_id,
            nbt: item.nbt.clone(),
        }
    }
}

impl From<ItemStackDto> for ItemStack {
    fn from(dto: ItemStackDto) -> Self {
        Self {
            network_id: dto.network_id,
            count: dto.count,
            meta: dto.meta,
            stack_id: dto.stack_id,
            block_runtime_id: dto.block_runtime_id,
            nbt: dto.nbt,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct ContainerDto {
    pos: [i32; 3],
    slots: Vec<ItemStackDto>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FurnaceDto {
    pos: [i32; 3],
    remaining_fuel: i32,
    total_fuel: i32,
    smelt_progress: i32,
    cook_time: i32,
    stored_xp: f32,
}

#[derive(Debug, Serialize, Deserialize)]
struct TilesBlobDto {
    version: u8,
    #[serde(default)]
    containers: Vec<ContainerDto>,
    #[serde(default)]
    furnaces: Vec<FurnaceDto>,
}

/// Encodes chunk container slots and furnace states into `tiles_blob` bytes.
pub fn encode_chunk_tiles(
    containers: &[((i32, i32, i32), Vec<ItemStack>)],
    furnaces: &[((i32, i32, i32), FurnaceState)],
) -> Vec<u8> {
    if containers.is_empty() && furnaces.is_empty() {
        return Vec::new();
    }
    let dto = TilesBlobDto {
        version: TILES_BLOB_VERSION,
        containers: containers
            .iter()
            .map(|((x, y, z), slots)| ContainerDto {
                pos: [*x, *y, *z],
                slots: slots.iter().map(ItemStackDto::from).collect(),
            })
            .collect(),
        furnaces: furnaces
            .iter()
            .map(|((x, y, z), state)| FurnaceDto {
                pos: [*x, *y, *z],
                remaining_fuel: state.remaining_fuel,
                total_fuel: state.total_fuel,
                smelt_progress: state.smelt_progress,
                cook_time: state.cook_time,
                stored_xp: state.stored_xp,
            })
            .collect(),
    };
    serde_json::to_vec(&dto).unwrap_or_default()
}

/// Decodes `tiles_blob` bytes back into container inventories and furnace states.
pub fn decode_chunk_tiles(bytes: &[u8]) -> Result<DecodedTiles, String> {
    if bytes.is_empty() {
        return Ok(DecodedTiles::default());
    }
    let dto: TilesBlobDto =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid tiles_blob JSON: {e}"))?;
    if dto.version != TILES_BLOB_VERSION {
        return Err(format!("unsupported tiles_blob version {}", dto.version));
    }
    let containers = dto
        .containers
        .into_iter()
        .map(|c| {
            (
                (c.pos[0], c.pos[1], c.pos[2]),
                c.slots.into_iter().map(ItemStack::from).collect(),
            )
        })
        .collect();
    let furnaces = dto
        .furnaces
        .into_iter()
        .map(|f| {
            (
                (f.pos[0], f.pos[1], f.pos[2]),
                FurnaceState {
                    remaining_fuel: f.remaining_fuel,
                    total_fuel: f.total_fuel,
                    smelt_progress: f.smelt_progress,
                    cook_time: f.cook_time,
                    stored_xp: f.stored_xp,
                },
            )
        })
        .collect();
    Ok(DecodedTiles {
        containers,
        furnaces,
    })
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum EntityKindDto {
    Item {
        item: ItemStackDto,
        pickup_delay: i32,
        despawn_delay: i32,
        #[serde(default)]
        owner: String,
    },
    FallingBlock {
        block_id: u32,
    },
    Projectile {
        projectile_kind: String,
        #[serde(default)]
        owner: String,
        #[serde(default)]
        owner_runtime_id: u64,
        damage: f32,
        #[serde(default)]
        critical: bool,
        #[serde(default)]
        stuck: bool,
        #[serde(default)]
        pickup_mode: i32,
        /// `Some` for a splash/lingering potion (PM `SplashPotion`).
        #[serde(default)]
        potion_meta: Option<i32>,
        #[serde(default)]
        linger: bool,
    },
    PrimedTnt {
        fuse: i32,
        #[serde(default)]
        works_underwater: bool,
    },
    ExperienceOrb {
        value: i32,
    },
    Mob {
        type_id: String,
        health: f32,
        max_health: f32,
        #[serde(default)]
        dead_ticks: i32,
        #[serde(default)]
        hurt_ticks: i32,
        #[serde(default)]
        loot_dropped: bool,
        ai: MobAiDto,
    },
    FireworkRocket {
        max_flight_time_ticks: u32,
        #[serde(default)]
        explosions: Vec<FireworkExplosionDto>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        metadata_tag_bytes: Vec<u8>,
        #[serde(default)]
        owner_runtime_id: u64,
    },
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct MobAiDto {
    timer: i32,
    direction: f32,
    look_ticks: i32,
    look_yaw: f32,
}

#[derive(Debug, Serialize, Deserialize)]
struct FireworkExplosionDto {
    firework_type: u8,
    #[serde(default)]
    colors: Vec<u8>,
    #[serde(default)]
    fade_colors: Vec<u8>,
    #[serde(default)]
    flicker: bool,
    #[serde(default)]
    trail: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct ActiveEffectDto {
    id: u32,
    amplifier: u8,
    duration: i32,
    visible: bool,
    ambient: bool,
    infinite: bool,
}

impl From<&ActiveEffect> for ActiveEffectDto {
    fn from(effect: &ActiveEffect) -> Self {
        Self {
            id: effect.id,
            amplifier: effect.amplifier,
            duration: effect.duration,
            visible: effect.visible,
            ambient: effect.ambient,
            infinite: effect.infinite,
        }
    }
}

impl From<ActiveEffectDto> for ActiveEffect {
    fn from(dto: ActiveEffectDto) -> Self {
        Self {
            id: dto.id,
            amplifier: dto.amplifier,
            duration: dto.duration,
            visible: dto.visible,
            ambient: dto.ambient,
            infinite: dto.infinite,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct EntityDto {
    unique_id: i64,
    runtime_id: u64,
    data: EntityKindDto,
    position: [f32; 3],
    motion: [f32; 3],
    #[serde(default)]
    yaw: f32,
    #[serde(default)]
    pitch: f32,
    #[serde(default)]
    head_yaw: f32,
    #[serde(default)]
    on_ground: bool,
    #[serde(default)]
    fall_distance: f32,
    #[serde(default)]
    landed_fall_distance: f32,
    #[serde(default)]
    ticks_lived: u32,
    #[serde(default)]
    name_tag: String,
    #[serde(default)]
    closed: bool,
}

impl From<&Entity> for EntityDto {
    fn from(entity: &Entity) -> Self {
        let data = match &entity.kind {
            EntityKind::Item {
                item,
                pickup_delay,
                despawn_delay,
                owner,
            } => EntityKindDto::Item {
                item: ItemStackDto::from(item),
                pickup_delay: *pickup_delay,
                despawn_delay: *despawn_delay,
                owner: owner.clone(),
            },
            EntityKind::FallingBlock { block_id } => EntityKindDto::FallingBlock {
                block_id: *block_id,
            },
            EntityKind::Projectile(p) => EntityKindDto::Projectile {
                projectile_kind: p.kind.network_type_id().to_string(),
                owner: p.owner.clone(),
                owner_runtime_id: p.owner_runtime_id,
                damage: p.damage,
                critical: p.critical,
                stuck: p.stuck,
                pickup_mode: p.pickup_mode,
                potion_meta: p.potion.map(|potion| potion.potion_meta),
                linger: p.potion.is_some_and(|potion| potion.linger),
            },
            EntityKind::PrimedTnt {
                fuse,
                works_underwater,
            } => EntityKindDto::PrimedTnt {
                fuse: *fuse,
                works_underwater: *works_underwater,
            },
            EntityKind::ExperienceOrb { value } => EntityKindDto::ExperienceOrb { value: *value },
            EntityKind::Mob(m) => EntityKindDto::Mob {
                type_id: m.type_id.to_string(),
                health: m.health,
                max_health: m.max_health,
                dead_ticks: m.dead_ticks,
                hurt_ticks: m.hurt_ticks,
                loot_dropped: m.loot_dropped,
                ai: MobAiDto {
                    timer: m.ai.timer,
                    direction: m.ai.direction,
                    look_ticks: m.ai.look_ticks,
                    look_yaw: m.ai.look_yaw,
                },
            },
            EntityKind::FireworkRocket(fw) => EntityKindDto::FireworkRocket {
                max_flight_time_ticks: fw.max_flight_time_ticks,
                explosions: fw
                    .explosions
                    .iter()
                    .map(|ex| FireworkExplosionDto {
                        firework_type: ex.firework_type,
                        colors: ex.colors.clone(),
                        fade_colors: ex.fade_colors.clone(),
                        flicker: ex.flicker,
                        trail: ex.trail,
                    })
                    .collect(),
                metadata_tag_bytes: fw.metadata_tag_bytes.clone(),
                owner_runtime_id: fw.owner_runtime_id,
            },
        };
        Self {
            unique_id: entity.unique_id,
            runtime_id: entity.runtime_id,
            data,
            position: [entity.position.x, entity.position.y, entity.position.z],
            motion: [entity.motion.x, entity.motion.y, entity.motion.z],
            yaw: entity.yaw,
            pitch: entity.pitch,
            head_yaw: entity.head_yaw,
            on_ground: entity.on_ground,
            fall_distance: entity.fall_distance,
            landed_fall_distance: entity.landed_fall_distance,
            ticks_lived: entity.ticks_lived,
            name_tag: entity.name_tag.clone(),
            closed: entity.closed,
        }
    }
}

impl TryFrom<EntityDto> for Entity {
    type Error = String;

    fn try_from(dto: EntityDto) -> Result<Self, Self::Error> {
        let kind = match dto.data {
            EntityKindDto::Item {
                item,
                pickup_delay,
                despawn_delay,
                owner,
            } => EntityKind::Item {
                item: ItemStack::from(item),
                pickup_delay,
                despawn_delay,
                owner,
            },
            EntityKindDto::FallingBlock { block_id } => EntityKind::FallingBlock { block_id },
            EntityKindDto::Projectile {
                projectile_kind,
                owner,
                owner_runtime_id,
                damage,
                critical,
                stuck,
                pickup_mode,
                potion_meta,
                linger,
            } => {
                let kind = ProjectileKind::from_network_type_id(&projectile_kind)
                    .ok_or_else(|| format!("unknown projectile kind '{projectile_kind}'"))?;
                EntityKind::Projectile(Projectile {
                    kind,
                    owner,
                    owner_runtime_id,
                    damage,
                    critical,
                    stuck,
                    pickup_mode,
                    potion: potion_meta.map(|potion_meta| {
                        crate::entity::PotionProjectile {
                            potion_meta,
                            linger,
                        }
                    }),
                })
            }
            EntityKindDto::PrimedTnt {
                fuse,
                works_underwater,
            } => EntityKind::PrimedTnt {
                fuse,
                works_underwater,
            },
            EntityKindDto::ExperienceOrb { value } => EntityKind::ExperienceOrb { value },
            EntityKindDto::Mob {
                type_id,
                health,
                max_health,
                dead_ticks,
                hurt_ticks,
                loot_dropped,
                ai,
            } => {
                let entity_type = entity_types::lookup(&type_id)
                    .filter(|et| et.is_mob)
                    .ok_or_else(|| format!("unknown mob type_id '{type_id}'"))?;
                EntityKind::Mob(Mob {
                    type_id: entity_type.id,
                    health,
                    max_health,
                    dead_ticks,
                    hurt_ticks,
                    loot_dropped,
                    ai: MobAi {
                        timer: ai.timer,
                        direction: ai.direction,
                        look_ticks: ai.look_ticks,
                        look_yaw: ai.look_yaw,
                    },
                })
            }
            EntityKindDto::FireworkRocket {
                max_flight_time_ticks,
                explosions,
                metadata_tag_bytes,
                owner_runtime_id,
            } => EntityKind::FireworkRocket(FireworkRocketData {
                max_flight_time_ticks,
                explosions: explosions
                    .into_iter()
                    .map(|ex| FireworkExplosion {
                        firework_type: ex.firework_type,
                        colors: ex.colors,
                        fade_colors: ex.fade_colors,
                        flicker: ex.flicker,
                        trail: ex.trail,
                    })
                    .collect(),
                metadata_tag_bytes,
                owner_runtime_id,
            }),
        };
        Ok(Entity {
            unique_id: dto.unique_id,
            runtime_id: dto.runtime_id,
            kind,
            position: Vector3f::new(dto.position[0], dto.position[1], dto.position[2]),
            motion: Vector3f::new(dto.motion[0], dto.motion[1], dto.motion[2]),
            yaw: dto.yaw,
            pitch: dto.pitch,
            head_yaw: dto.head_yaw,
            on_ground: dto.on_ground,
            fall_distance: dto.fall_distance,
            landed_fall_distance: dto.landed_fall_distance,
            ticks_lived: dto.ticks_lived,
            name_tag: dto.name_tag,
            closed: dto.closed,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct EntityEffectsDto {
    entity_id: i64,
    effects: Vec<ActiveEffectDto>,
}

#[derive(Debug, Serialize, Deserialize)]
struct EntitiesBlobDto {
    version: u8,
    #[serde(default)]
    entities: Vec<EntityDto>,
    #[serde(default)]
    effects: Vec<EntityEffectsDto>,
}

/// Encodes chunk entities and their active status effects into `entities_blob` bytes.
pub fn encode_chunk_entities(
    entities: &[Entity],
    effects: &HashMap<i64, Vec<ActiveEffect>>,
) -> Vec<u8> {
    if entities.is_empty() && effects.is_empty() {
        return Vec::new();
    }
    let mut effect_entries: Vec<EntityEffectsDto> = effects
        .iter()
        .filter(|(_, list)| !list.is_empty())
        .map(|(&entity_id, list)| EntityEffectsDto {
            entity_id,
            effects: list.iter().map(ActiveEffectDto::from).collect(),
        })
        .collect();
    effect_entries.sort_unstable_by_key(|entry| entry.entity_id);

    let dto = EntitiesBlobDto {
        version: ENTITIES_BLOB_VERSION,
        entities: entities.iter().map(EntityDto::from).collect(),
        effects: effect_entries,
    };
    serde_json::to_vec(&dto).unwrap_or_default()
}

/// Decodes `entities_blob` bytes back into [`Entity`] values and per-entity status effects.
pub fn decode_chunk_entities(
    bytes: &[u8],
) -> Result<(Vec<Entity>, HashMap<i64, Vec<ActiveEffect>>), String> {
    if bytes.is_empty() {
        return Ok((Vec::new(), HashMap::new()));
    }
    let dto: EntitiesBlobDto =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid entities_blob JSON: {e}"))?;
    if dto.version != ENTITIES_BLOB_VERSION {
        return Err(format!("unsupported entities_blob version {}", dto.version));
    }
    let mut entities = Vec::with_capacity(dto.entities.len());
    for entry in dto.entities {
        entities.push(Entity::try_from(entry)?);
    }
    let mut effects = HashMap::with_capacity(dto.effects.len());
    for entry in dto.effects {
        effects.insert(
            entry.entity_id,
            entry.effects.into_iter().map(ActiveEffect::from).collect(),
        );
    }
    Ok((entities, effects))
}

/// Builds a [`LevelDat`] snapshot from live [`WorldState`] metadata.
pub fn world_to_level_dat(
    world: &WorldState,
    generator_name: &str,
    generator_options: &str,
) -> LevelDat {
    let (spawn_x, spawn_y, spawn_z) = world.spawn();
    let weather = world.weather();
    LevelDat {
        level_name: world.name.clone(),
        random_seed: world.seed() as i64,
        time: world.time() as i64,
        current_tick: world.game_time() as i64,
        spawn_x,
        spawn_y,
        spawn_z,
        difficulty: world.difficulty(),
        game_type: world.game_type(),
        generator: world.generator().generator_type(),
        generator_name: generator_name.to_string(),
        generator_options: generator_options.to_string(),
        rain_level: if weather >= 1 { 1.0 } else { 0.0 },
        lightning_level: if weather >= 2 { 1.0 } else { 0.0 },
        weather,
        do_daylight_cycle: world.is_time_running(),
        auto_save: world.auto_save(),
        auto_save_interval: world.auto_save_interval(),
        format_version: LEVEL_DAT_STORAGE_VERSION,
        extra_tags: world.level_dat_extras(),
    }
}

/// Applies persisted [`LevelDat`] metadata onto `world` without emitting
/// plugin mutation events.
pub fn apply_level_dat(world: &WorldState, dat: &LevelDat) {
    let wrapped_time = dat.time.rem_euclid(i64::from(TICKS_PER_DAY)) as i32;
    world.set_time(wrapped_time);
    world.set_weather(dat.weather);
    world.restore_loaded_metadata(
        (dat.spawn_x, dat.spawn_y, dat.spawn_z),
        dat.difficulty,
        dat.game_type,
        dat.current_tick,
        dat.do_daylight_cycle,
        dat.auto_save,
        dat.auto_save_interval,
        &dat.generator_name,
        &dat.generator_options,
        dat.extra_tags.clone(),
    );
}

/// Normalizes a generator identifier saved in `level.dat` for [`bedrock_world::create_generator`].
pub(crate) fn normalize_generator_name(raw: &str, generator_type: i32) -> &str {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("horizon 26.3") {
        return "horizon";
    }
    if trimmed.is_empty() {
        return if generator_type == 1 {
            "flat"
        } else {
            "default"
        };
    }
    trimmed
}

/// Reads the saved `"seed"` from a legacy `world.json` file if present.
pub(crate) fn read_legacy_world_seed(path: &Path) -> Option<u64> {
    let bytes = std::fs::read(path).ok()?;
    let value = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
    value
        .get("seed")
        .and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|n| n as u64)))
}

/// Imports a legacy `world.json` snapshot into a freshly opened `pmregion`
/// [`WorldState`] and flushes all affected chunks plus `level.dat` to disk.
pub fn migrate_legacy_world_json(
    world: &WorldState,
    provider: &RegionWorldProvider,
    legacy_path: &Path,
) -> std::io::Result<usize> {
    let bytes = std::fs::read(legacy_path)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    if !world.load_from(legacy_path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("failed to parse legacy world.json at {}", legacy_path.display()),
        ));
    }

    // Optional legacy biome overrides (`"biomes": [[x, z, biome_id], ...]`).
    if let Some(biomes) = value.get("biomes").and_then(|v| v.as_array()) {
        for entry in biomes {
            let Some(nums) = entry.as_array() else {
                continue;
            };
            if nums.len() != 3 {
                continue;
            }
            if let (Some(x), Some(z), Some(id)) = (
                nums[0].as_i64(),
                nums[1].as_i64(),
                nums[2].as_u64(),
            ) {
                world.set_biome(x as i32, 0, z as i32, id.min(u8::MAX as u64) as u8);
            }
        }
    }

    let mut affected: BTreeSet<(i32, i32)> = BTreeSet::new();
    affected.extend(world.edited_chunk_coords());
    affected.extend(world.biome_override_chunk_coords());
    let coords: Vec<(i32, i32)> = affected.into_iter().collect();

    let flushed = if coords.is_empty() {
        0
    } else {
        world.flush_chunks_to_disk(&coords)?
    };
    let dat = world_to_level_dat(world, &world.generator_name(), &world.generator_options());
    provider
        .save_level_dat(&dat)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    tracing::info!(
        world = %world.name,
        path = %legacy_path.display(),
        chunks = flushed,
        "Migrated legacy world.json into pmregion storage"
    );
    Ok(flushed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bedrock_world::FlatGenerator;
    use std::sync::Arc;

    #[test]
    fn chunk_tiles_roundtrip_containers_and_furnaces() {
        assert_eq!(encode_chunk_tiles(&[], &[]), Vec::<u8>::new());
        assert_eq!(decode_chunk_tiles(&[]).unwrap(), DecodedTiles::default());

        let mut special_item = ItemStack::new(278, 1);
        special_item.meta = 12;
        special_item.stack_id = 99;
        special_item.block_runtime_id = 0x1234_5678;
        special_item.nbt = vec![10, 0, 0];

        let containers = vec![(
            (3, 65, 7),
            vec![ItemStack::empty(), special_item.clone(), ItemStack::new(263, 16)],
        )];
        let furnaces = vec![(
            (4, 65, 7),
            FurnaceState {
                remaining_fuel: 1200,
                total_fuel: 1600,
                smelt_progress: 85,
                cook_time: 200,
                stored_xp: 2.1,
            },
        )];

        let encoded = encode_chunk_tiles(&containers, &furnaces);
        assert!(!encoded.is_empty());
        let decoded = decode_chunk_tiles(&encoded).unwrap();
        assert_eq!(decoded.containers, containers);
        assert_eq!(decoded.furnaces, furnaces);
    }

    #[test]
    fn chunk_entities_roundtrip_all_variants_and_effects() {
        assert_eq!(encode_chunk_entities(&[], &HashMap::new()), Vec::<u8>::new());
        let (empty_ents, empty_fx) = decode_chunk_entities(&[]).unwrap();
        assert!(empty_ents.is_empty());
        assert!(empty_fx.is_empty());

        let mut mob = Entity::mob(1006, 1006, "zombie", Vector3f::new(5.0, 64.0, 5.0)).unwrap();
        if let EntityKind::Mob(ref mut m) = mob.kind {
            m.health = 12.5;
            m.dead_ticks = 1;
            m.hurt_ticks = 4;
            m.loot_dropped = false;
            m.ai = MobAi {
                timer: 15,
                direction: 1.25,
                look_ticks: 8,
                look_yaw: 90.0,
            };
        }
        mob.name_tag = "Grumpy".to_string();

        let entities = vec![
            Entity::item(
                1001,
                1001,
                Vector3f::new(1.5, 64.0, 2.5),
                ItemStack::new(1, 32),
                Vector3f::new(0.1, 0.2, -0.1),
                "Steve",
            ),
            Entity::falling_block(1002, 1002, Vector3f::new(2.5, 70.0, 3.5), 12345),
            Entity::projectile(
                1003,
                1003,
                ProjectileKind::Arrow,
                Vector3f::new(3.0, 68.0, 4.0),
                Vector3f::new(0.5, 0.1, 0.0),
                "Alex",
                42,
                2.5,
                true,
            ),
            Entity::primed_tnt(1004, 1004, Vector3f::new(4.5, 65.0, 4.5), 55),
            Entity::experience_orb(1005, 1005, Vector3f::new(6.0, 64.0, 6.0), 17),
            mob,
            Entity::firework_rocket(
                1007,
                1007,
                Vector3f::new(7.5, 72.0, 7.5),
                Vector3f::new(0.0, 0.5, 0.0),
                45.0,
                80.0,
                FireworkRocketData {
                    max_flight_time_ticks: 40,
                    explosions: vec![FireworkExplosion {
                        firework_type: 1,
                        colors: vec![1, 4],
                        fade_colors: vec![15],
                        flicker: true,
                        trail: true,
                    }],
                    metadata_tag_bytes: vec![1, 2, 3, 4],
                    owner_runtime_id: 9,
                },
            ),
        ];

        let mut effects = HashMap::new();
        effects.insert(1006, vec![ActiveEffect::new(1, 200, 2)]);

        let encoded = encode_chunk_entities(&entities, &effects);
        let (decoded_entities, decoded_effects) = decode_chunk_entities(&encoded).unwrap();
        assert_eq!(decoded_entities, entities);
        assert_eq!(decoded_effects, effects);
    }

    #[test]
    fn level_dat_roundtrips_world_metadata() {
        let world = WorldState::new("custom_world", Arc::new(FlatGenerator::new()));
        world.set_time(12345);
        world.set_weather(2);
        world.set_difficulty(3);
        world.set_spawn(12, 75, -34);
        world.set_auto_save(false);
        world.set_auto_save_interval(1200);
        world.stop_time();
        world.set_game_type(1);

        let dat = world_to_level_dat(&world, "flat", "2;7,2x3,2;1;");
        assert_eq!(dat.level_name, "custom_world");
        assert_eq!(dat.difficulty, 3);
        assert_eq!(dat.game_type, 1);
        assert_eq!(dat.weather, 2);
        assert!(!dat.do_daylight_cycle);
        assert!(!dat.auto_save);
        assert_eq!(dat.auto_save_interval, 1200);

        let restored = WorldState::new("custom_world", Arc::new(FlatGenerator::new()));
        apply_level_dat(&restored, &dat);
        assert_eq!(restored.time(), 12345);
        assert_eq!(restored.weather(), 2);
        assert_eq!(restored.difficulty(), 3);
        assert_eq!(restored.spawn(), (12, 75, -34));
        assert!(!restored.auto_save());
        assert_eq!(restored.auto_save_interval(), 1200);
        assert!(!restored.is_time_running());
        assert_eq!(restored.game_type(), 1);
        assert_eq!(restored.generator_name(), "flat");
        assert_eq!(restored.generator_options(), "2;7,2x3,2;1;");
        // Applying level.dat must not emit plugin events.
        assert!(restored.take_world_events().is_empty());
    }
}
