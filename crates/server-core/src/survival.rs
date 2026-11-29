//! Clean-room survival gameplay formulas and tables (tool break times & wear,
//! ore XP, XP level progression, weapon damage, armor defense, food nutrition,
//! and furnace fuel/smelting state).
//!
//! All values come from standard documented PocketMine-MP / public game mechanics
//! and the workspace's `data/block_properties_table.json`.

use bedrock_protocol::packets::item_stack::ItemStack;
use bedrock_world::block_id::AIR;
use bedrock_world::block_states;
use php_plugin_bridge::events::{
    CAUSE_DROWNING, CAUSE_FALL, CAUSE_STARVATION, CAUSE_SUICIDE, CAUSE_VOID,
};

use crate::anvil::max_durability;
use crate::block_drops::{is_speed_compatible, is_tool_compatible};
use crate::block_info::BreakTool;
use crate::inventory::item_canonical_name;

/// Ticks de invulnerabilidad que abre cada golpe aceptado
/// (`Entity::$noDamageTicks = 10`).
pub const HURT_INVULNERABILITY_TICKS: i32 = 10;

/// Per-player runtime survival timers and status not yet persisted in player JSON.
#[derive(Debug, Clone, Default)]
pub struct PlayerSurvivalState {
    /// Invulnerability ticks remaining after taking damage (`Entity::$noDamageTicks`).
    pub hurt_ticks: i32,
    /// Daño final (post-armadura) del último golpe aceptado. La ventana de
    /// invulnerabilidad solo absorbe golpes hasta este valor; el exceso se
    /// vuelve a aplicar y renueva el timer.
    pub last_hurt_damage: f32,
    /// Accumulated hunger exhaustion (`0.0..4.0`).
    pub exhaustion: f32,
    /// Tick accumulator for natural health regeneration (`0..80`).
    pub regen_timer: i32,
    /// Tick accumulator for starvation damage when hunger is 0 (`0..80`).
    pub starve_timer: i32,
    /// Tick accumulator for drowning damage once `air <= 0` (`0..20`).
    pub drown_timer: i32,
    /// Remaining fire ticks (`> 0` burns 1 HP every 20 ticks).
    pub fire_ticks: i32,
    /// Tick accumulator for lava damage cooldown.
    pub lava_timer: i32,
    /// Tick accumulator for cactus contact damage cooldown.
    pub contact_timer: i32,
    /// Last furnace state pushed via `ContainerSetData` to an open viewer.
    pub last_furnace_sync: Option<(i32, i32, i32)>,
    /// Queued PvP attacks `(target_runtime_id, damage)` flushed by `SessionManager::tick`.
    pub pending_player_attacks: Vec<(u64, f32)>,
    /// Efectos de estado activos del jugador (pociones, `/effect`, etc.).
    /// Se tickean en `SessionManager::tick_players_survival`.
    pub effects: Vec<crate::effects::PotionEffect>,
}

impl PlayerSurvivalState {
    /// Filtra un golpe a través de la ventana de invulnerabilidad y devuelve
    /// el daño que corresponde aplicar, o `None` si el golpe queda absorbido.
    ///
    /// Bedrock/vanilla no descartan el golpe entero: durante la inmunidad solo
    /// se aplica el exceso sobre el daño final del último golpe y la ventana
    /// se renueva. El daño recordado pasa a ser el del golpe nuevo (no el
    /// exceso), igual que `LivingEntity::$lastHurt` en Java. El llamador ya
    /// aplicó la reducción de armadura y excluye las causas que ignoran la
    /// inmunidad (vacío/suicidio).
    pub fn absorb_hurt(&mut self, final_damage: f32) -> Option<f32> {
        if !(final_damage > 0.0) {
            return None;
        }
        if self.hurt_ticks > 0 {
            if final_damage <= self.last_hurt_damage {
                return None;
            }
            let excess = final_damage - self.last_hurt_damage;
            self.last_hurt_damage = final_damage;
            self.hurt_ticks = HURT_INVULNERABILITY_TICKS;
            Some(excess)
        } else {
            self.last_hurt_damage = final_damage;
            self.hurt_ticks = HURT_INVULNERABILITY_TICKS;
            Some(final_damage)
        }
    }
}

/// Complete durability limit of `network_id` (`anvil::max_durability` plus full
/// wood/stone/gold/netherite/utility coverage).
pub fn item_max_durability(network_id: i16) -> Option<u32> {
    let base = max_durability(network_id);
    if base > 0 {
        return Some(u32::from(base));
    }
    let raw = item_canonical_name(network_id)?;
    let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
    let dur = if name.starts_with("wooden_")
        && (name.ends_with("_pickaxe")
            || name.ends_with("_axe")
            || name.ends_with("_shovel")
            || name.ends_with("_hoe")
            || name.ends_with("_sword"))
    {
        59
    } else if name.starts_with("stone_")
        && (name.ends_with("_pickaxe")
            || name.ends_with("_axe")
            || name.ends_with("_shovel")
            || name.ends_with("_hoe")
            || name.ends_with("_sword"))
    {
        131
    } else if name.starts_with("iron_")
        && (name.ends_with("_pickaxe")
            || name.ends_with("_axe")
            || name.ends_with("_shovel")
            || name.ends_with("_hoe")
            || name.ends_with("_sword"))
    {
        250
    } else if name.starts_with("golden_")
        && (name.ends_with("_pickaxe")
            || name.ends_with("_axe")
            || name.ends_with("_shovel")
            || name.ends_with("_hoe")
            || name.ends_with("_sword"))
    {
        32
    } else if name.starts_with("diamond_")
        && (name.ends_with("_pickaxe")
            || name.ends_with("_axe")
            || name.ends_with("_shovel")
            || name.ends_with("_hoe")
            || name.ends_with("_sword"))
    {
        1561
    } else if name.starts_with("netherite_")
        && (name.ends_with("_pickaxe")
            || name.ends_with("_axe")
            || name.ends_with("_shovel")
            || name.ends_with("_hoe")
            || name.ends_with("_sword"))
    {
        2031
    } else {
        match name {
            "leather_helmet" => 55,
            "leather_chestplate" => 80,
            "leather_leggings" => 75,
            "leather_boots" => 65,
            "golden_helmet" => 77,
            "golden_chestplate" => 112,
            "golden_leggings" => 105,
            "golden_boots" => 91,
            "chainmail_helmet" | "iron_helmet" => 165,
            "chainmail_chestplate" | "iron_chestplate" => 240,
            "chainmail_leggings" | "iron_leggings" => 225,
            "chainmail_boots" | "iron_boots" => 195,
            "diamond_helmet" => 363,
            "diamond_chestplate" => 528,
            "diamond_leggings" => 495,
            "diamond_boots" => 429,
            "netherite_helmet" => 407,
            "netherite_chestplate" => 592,
            "netherite_leggings" => 555,
            "netherite_boots" => 481,
            "turtle_helmet" => 275,
            "elytra" => 432,
            "shears" => 238,
            "flint_and_steel" | "fishing_rod" => 64,
            "bow" => 384,
            "crossbow" => 464,
            "shield" => 336,
            "trident" => 250,
            _ => return None,
        }
    };
    Some(dur)
}

/// Returns `true` when `name` can be broken by a survival player.
pub fn is_breakable_block_name(name: &str) -> bool {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    if matches!(
        bare,
        "air"
            | "water"
            | "flowing_water"
            | "lava"
            | "flowing_lava"
            | "fire"
            | "soul_fire"
            | "bubble_column"
            | "bedrock"
            | "barrier"
            | "command_block"
            | "chain_command_block"
            | "repeating_command_block"
            | "structure_block"
            | "jigsaw"
            | "end_portal"
            | "end_portal_frame"
            | "end_gateway"
    ) || bare.starts_with("light_block")
    {
        return false;
    }
    match block_states::hardness(bare) {
        Some(h) if h < 0.0 => false,
        _ => true,
    }
}

/// Canonical hardness of `block_id`, returning `None` for air, liquids, and
/// unbreakable blocks.
pub fn block_hardness(block_id: u32) -> Option<f32> {
    if block_id == AIR {
        return None;
    }
    let name = block_states::state_name(block_id)?;
    if !is_breakable_block_name(name) {
        return None;
    }
    if let Some(h) = block_states::hardness(name) {
        return (h >= 0.0).then_some(h);
    }
    // Check common runtime-variant aliases (lit_*, powered_*, tallgrass...).
    let alias = match name {
        "lit_furnace" => "furnace",
        "lit_blast_furnace" => "blast_furnace",
        "lit_smoker" => "smoker",
        "lit_redstone_ore" => "redstone_ore",
        "lit_deepslate_redstone_ore" => "deepslate_redstone_ore",
        "lit_redstone_lamp" => "redstone_lamp",
        "powered_repeater" | "unpowered_repeater" => "repeater",
        "powered_comparator" | "unpowered_comparator" => "comparator",
        "unlit_redstone_torch" => "redstone_torch",
        "mob_spawner" | "spawner" => return Some(5.0),
        "tallgrass" | "short_grass" => return Some(0.0),
        _ => name.strip_prefix("lit_").unwrap_or(name),
    };
    block_states::hardness(alias)
        .filter(|h| *h >= 0.0)
        .or(Some(1.5))
}

/// Mining speed multiplier contributed by `tool_item` when digging `block_name`.
pub fn tool_speed_for_block(block_name: &str, tool_item: &ItemStack) -> f32 {
    let Some(raw) = item_canonical_name(tool_item.network_id) else {
        return 1.0;
    };
    let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
    let block = block_name.strip_prefix("minecraft:").unwrap_or(block_name);

    if name == "shears" {
        if block == "web"
            || block == "cobweb"
            || block.ends_with("_leaves")
            || block == "leaves"
            || block == "leaves2"
            || block == "vine"
            || block == "glow_lichen"
        {
            return 15.0;
        }
        if block == "wool" || block.ends_with("_wool") {
            return 5.0;
        }
        return 2.0;
    }

    if name.ends_with("_sword") {
        if block == "web" || block == "cobweb" || block.starts_with("bamboo") {
            return 15.0;
        }
        return 1.5;
    }

    let tier_speed = if name.starts_with("netherite_") {
        9.0
    } else if name.starts_with("diamond_") {
        8.0
    } else if name.starts_with("iron_") {
        6.0
    } else if name.starts_with("stone_") {
        4.0
    } else if name.starts_with("golden_") {
        12.0
    } else if name.starts_with("wooden_") {
        2.0
    } else {
        return 1.0;
    };

    let preferred = preferred_tool_suffix(block);
    if preferred.is_some_and(|suffix| name.ends_with(suffix)) {
        tier_speed
    } else {
        1.0
    }
}

fn preferred_tool_suffix(block: &str) -> Option<&'static str> {
    if block.contains("leaves")
        || block == "hay_block"
        || block == "sponge"
        || block == "wet_sponge"
        || block == "target"
        || block.starts_with("sculk")
        || block == "moss_block"
        || block == "moss_carpet"
        || block.ends_with("_wart_block")
    {
        return Some("_hoe");
    }
    if block == "dirt"
        || block == "coarse_dirt"
        || block == "rooted_dirt"
        || block == "grass"
        || block == "grass_block"
        || block == "podzol"
        || block == "mycelium"
        || block == "farmland"
        || block == "dirt_path"
        || block == "grass_path"
        || block == "mud"
        || block == "muddy_mangrove_roots"
        || block.contains("sand")
        || block == "gravel"
        || block == "clay"
        || block == "soul_soil"
        || block == "snow"
        || block == "snow_layer"
        || block.ends_with("_concrete_powder")
    {
        return Some("_shovel");
    }
    if block.ends_with("_log")
        || block.ends_with("_wood")
        || block.ends_with("_stem")
        || block.ends_with("_hyphae")
        || block.ends_with("_planks")
        || block.ends_with("_fence")
        || block.ends_with("_fence_gate")
        || block.ends_with("_door")
        || block.ends_with("_trapdoor")
        || block.ends_with("_sign")
        || block.ends_with("_hanging_sign")
        || block == "crafting_table"
        || block == "chest"
        || block == "trapped_chest"
        || block == "barrel"
        || block == "bookshelf"
        || block == "lectern"
        || block == "loom"
        || block == "composter"
        || block == "note_block"
        || block == "noteblock"
        || block == "jukebox"
        || block == "ladder"
        || block == "melon_block"
        || block == "pumpkin"
        || block == "carved_pumpkin"
        || block == "lit_pumpkin"
        || block == "jack_o_lantern"
        || (block.starts_with("oak_")
            || block.starts_with("spruce_")
            || block.starts_with("birch_")
            || block.starts_with("jungle_")
            || block.starts_with("acacia_")
            || block.starts_with("dark_oak_")
            || block.starts_with("mangrove_")
            || block.starts_with("cherry_")
            || block.starts_with("bamboo_")
            || block.starts_with("crimson_")
            || block.starts_with("warped_")
            || block.starts_with("wooden_"))
            && (block.ends_with("_stairs")
                || block.ends_with("_slab")
                || block.ends_with("_button")
                || block.ends_with("_pressure_plate"))
    {
        return Some("_axe");
    }
    if block == "glass"
        || block.ends_with("_glass")
        || block.ends_with("_pane")
        || block == "wool"
        || block.ends_with("_wool")
        || block.ends_with("_carpet")
        || block == "bed"
        || block == "web"
        || block == "cobweb"
    {
        return None;
    }
    Some("_pickaxe")
}

/// Computes survival break time in seconds for `block_id` with `tool_item`.
/// Returns `None` for unbreakable blocks / air / liquids.
pub fn break_time_secs(
    block_id: u32,
    tool_item: &ItemStack,
    in_water: bool,
    on_ground: bool,
    haste_level: i32,
    fatigue_level: i32,
) -> Option<f32> {
    let hardness = block_hardness(block_id)?;
    if hardness == 0.0 {
        return Some(0.0);
    }
    let name = block_states::state_name(block_id)?;
    let tool = BreakTool::from_item(tool_item);
    let compatible = is_speed_compatible(name, &tool);
    let mut seconds = hardness * if compatible { 1.5 } else { 5.0 };
    let speed = tool_speed_for_block(name, tool_item);
    seconds /= speed.max(0.01);

    if haste_level > 0 {
        seconds /= 1.0 + 0.2 * haste_level as f32;
    }
    if fatigue_level > 0 {
        seconds /= 0.3_f32.powi(fatigue_level.min(4)).max(0.0027);
    }
    if in_water {
        seconds *= 5.0;
    }
    if !on_ground {
        seconds *= 5.0;
    }
    let ticks = (seconds * 20.0).ceil().max(1.0);
    Some(ticks / 20.0)
}

/// Applies `damage_amount` of durability wear to a damageable tool/weapon/armor
/// item. Returns `true` when the item shattered (and becomes `ItemStack::empty()`).
pub fn damage_item(item: &mut ItemStack, damage_amount: u32) -> bool {
    if item.is_empty() || damage_amount == 0 {
        return false;
    }
    let Some(max) = item_max_durability(item.network_id) else {
        return false;
    };
    let next = item.meta.saturating_add(damage_amount);
    if next >= max {
        *item = ItemStack::empty();
        true
    } else {
        item.meta = next;
        false
    }
}

/// Amount of durability consumed when breaking a block in survival:
/// 0 on instant-break blocks (hardness 0), 1 on normal tools, 2 when digging
/// blocks with a sword.
pub fn block_break_durability_cost(block_id: u32, tool_item: &ItemStack) -> u32 {
    if block_hardness(block_id).unwrap_or(0.0) <= 0.0 {
        return 0;
    }
    let Some(raw) = item_canonical_name(tool_item.network_id) else {
        return 0;
    };
    let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
    if name.ends_with("_sword") {
        2
    } else if item_max_durability(tool_item.network_id).is_some() {
        1
    } else {
        0
    }
}

/// Melee attack damage dealt by `tool_item` (bare hand = 1.0).
pub fn weapon_attack_damage(tool_item: &ItemStack) -> f32 {
    let Some(raw) = item_canonical_name(tool_item.network_id) else {
        return 1.0;
    };
    let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
    // Bedrock tiers: wood/gold 5, stone/copper 6, iron 7, diamond 8,
    // netherite 9. Swords use the tier, axes -1, pickaxes -2, shovels -3
    // (`Sword::getAttackPoints()`, `Axe.php`, `Pickaxe.php`, `Shovel.php`
    // and `ToolTier`). Bedrock hits 1 higher than Java because it has no
    // attack cooldown. Hoe and mace values come from the Bedrock melee table.
    match name {
        "wooden_sword" | "golden_sword" => 5.0,
        "stone_sword" | "copper_sword" => 6.0,
        "iron_sword" => 7.0,
        "diamond_sword" => 8.0,
        "netherite_sword" => 9.0,
        "wooden_axe" | "golden_axe" => 4.0,
        "stone_axe" | "copper_axe" => 5.0,
        "iron_axe" => 6.0,
        "diamond_axe" => 7.0,
        "netherite_axe" => 8.0,
        "wooden_pickaxe" | "golden_pickaxe" => 3.0,
        "stone_pickaxe" | "copper_pickaxe" => 4.0,
        "iron_pickaxe" => 5.0,
        "diamond_pickaxe" => 6.0,
        "netherite_pickaxe" => 7.0,
        "wooden_shovel" | "golden_shovel" => 2.0,
        "stone_shovel" | "copper_shovel" => 3.0,
        "iron_shovel" => 4.0,
        "diamond_shovel" => 5.0,
        "netherite_shovel" => 6.0,
        // Bedrock hoes are real weapons (3..7), unlike Java/PMMP (1).
        "wooden_hoe" | "golden_hoe" => 3.0,
        "stone_hoe" | "copper_hoe" => 4.0,
        "iron_hoe" => 5.0,
        "diamond_hoe" => 6.0,
        "netherite_hoe" => 7.0,
        "trident" => 9.0,
        "mace" => 6.0,
        _ => 1.0,
    }
}

/// XP points dropped when mining an ore/spawner without Silk Touch.
pub fn ore_break_xp(block_id: u32, tool_item: &ItemStack, seed: u64) -> i32 {
    let Some(name) = block_states::state_name(block_id) else {
        return 0;
    };
    let tool = BreakTool::from_item(tool_item);
    if !is_tool_compatible(name, &tool) {
        return 0;
    }
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    let range = match bare {
        "coal_ore" | "deepslate_coal_ore" => Some((0, 2)),
        "diamond_ore"
        | "deepslate_diamond_ore"
        | "emerald_ore"
        | "deepslate_emerald_ore" => Some((3, 7)),
        "lapis_ore" | "deepslate_lapis_ore" | "quartz_ore" | "nether_quartz_ore" => Some((2, 5)),
        "redstone_ore"
        | "lit_redstone_ore"
        | "deepslate_redstone_ore"
        | "lit_deepslate_redstone_ore" => Some((1, 5)),
        "nether_gold_ore" => Some((0, 1)),
        "sculk" => Some((1, 1)),
        "mob_spawner" | "spawner" => Some((15, 43)),
        _ => None,
    };
    let Some((min, max)) = range else {
        return 0;
    };
    if min == max {
        return min;
    }
    let mix = seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(block_id as u64);
    let span = (max - min + 1) as u64;
    min + (mix % span) as i32
}

/// XP required to advance from `level` to `level + 1`.
pub fn xp_to_next_level(level: i32) -> i32 {
    let lvl = level.max(0);
    if lvl >= 30 {
        9 * lvl - 158
    } else if lvl >= 15 {
        5 * lvl - 38
    } else {
        2 * lvl + 7
    }
}

/// Applies `points` (positive or negative) to `(level, progress)` cleanly.
pub fn add_xp_points(level: &mut i32, progress: &mut f32, points: i32) {
    if points == 0 {
        return;
    }
    let mut current_lvl = (*level).max(0);
    let mut current_in_lvl =
        ((*progress).clamp(0.0, 0.9999) * xp_to_next_level(current_lvl) as f32).round() as i32;
    current_in_lvl += points;

    while current_in_lvl >= xp_to_next_level(current_lvl) {
        current_in_lvl -= xp_to_next_level(current_lvl);
        current_lvl = current_lvl.saturating_add(1).min(24791);
    }
    while current_in_lvl < 0 && current_lvl > 0 {
        current_lvl -= 1;
        current_in_lvl += xp_to_next_level(current_lvl);
    }
    if current_in_lvl < 0 {
        current_in_lvl = 0;
    }
    let needed = xp_to_next_level(current_lvl).max(1) as f32;
    *level = current_lvl;
    *progress = (current_in_lvl as f32 / needed).clamp(0.0, 0.9999);
}

/// Cumulative XP points corresponding to `(level, progress)` for Java `set_experience`.
pub fn total_xp_points(level: i32, progress: f32) -> i32 {
    let l = level.max(0);
    let base = if l <= 16 {
        l * l + 6 * l
    } else if l <= 31 {
        ((5 * l * l - 81 * l) / 2) + 360
    } else {
        ((9 * l * l - 325 * l) / 2) + 2220
    };
    let in_level = (progress.clamp(0.0, 1.0) * xp_to_next_level(l) as f32).round() as i32;
    base.saturating_add(in_level).max(0)
}

/// `ExperienceOrb::ORB_SPLIT_SIZES`, biggest first (`ExperienceOrb.php:50`).
pub const ORB_SPLIT_SIZES: [i32; 11] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];

/// `ExperienceOrb::splitIntoOrbSizes($amount)`: greedy split into vanilla
/// orb sizes, used by `World::dropExperience()` on player death.
pub fn experience_orb_sizes(amount: i32) -> Vec<i32> {
    let mut remaining = amount.max(0);
    let mut sizes = Vec::new();
    while remaining > 0 {
        let size = ORB_SPLIT_SIZES
            .iter()
            .copied()
            .find(|&split| remaining >= split)
            .unwrap_or(1);
        sizes.push(size);
        remaining -= size;
    }
    sizes
}

/// Shared exhaustion drain (`saturation` first, then `food`). Returns `true` if `food` or `saturation` changed.
pub fn consume_exhaustion(
    survival: &mut PlayerSurvivalState,
    food: &mut f32,
    saturation: &mut f32,
    difficulty: i32,
    is_dead: bool,
    gamemode: i32,
    amount: f32,
) -> bool {
    if amount <= 0.0 || is_dead || gamemode == 1 || gamemode == 3 || difficulty == 0 {
        return false;
    }
    survival.exhaustion += amount;
    let mut changed = false;
    while survival.exhaustion >= 4.0 {
        survival.exhaustion -= 4.0;
        if *saturation > 0.0 {
            *saturation = (*saturation - 1.0).max(0.0);
            changed = true;
        } else if *food > 0.0 {
            *food = (*food - 1.0).max(0.0);
            changed = true;
        }
    }
    changed
}

/// Checks if `item` can be eaten in `gamemode` at `food` level, returning its [`FoodStats`].
pub fn can_eat_food(item: &ItemStack, gamemode: i32, food: f32) -> Option<FoodStats> {
    let stats = food_stats(item)?;
    let raw = item_canonical_name(item.network_id).unwrap_or("");
    let bare = raw.strip_prefix("minecraft:").unwrap_or(raw);
    let always_edible = matches!(
        bare,
        "golden_apple" | "enchanted_golden_apple" | "chorus_fruit" | "honey_bottle"
    );
    if gamemode == 0 && !always_edible && food >= 20.0 {
        return None;
    }
    Some(stats)
}

/// Maps throwable/bow items to `(ProjectileKind, damage, launch_speed)`.
pub fn projectile_for_item(item: &ItemStack) -> Option<(crate::entity::ProjectileKind, f32, f32)> {
    use crate::entity::ProjectileKind;
    let raw = item_canonical_name(item.network_id)?;
    let bare = raw.strip_prefix("minecraft:").unwrap_or(raw);
    match bare {
        "bow" => Some((ProjectileKind::Arrow, 2.0, 3.0)),
        "snowball" => Some((ProjectileKind::Snowball, 0.0, 1.5)),
        "egg" => Some((ProjectileKind::Egg, 0.0, 1.5)),
        "ender_pearl" => Some((ProjectileKind::EnderPearl, 0.0, 1.5)),
        "experience_bottle" => Some((ProjectileKind::ExperienceBottle, 0.0, 1.5)),
        "splash_potion" | "lingering_potion" => {
            Some((ProjectileKind::SplashPotion, 0.0, 1.5))
        }
        "trident" => Some((ProjectileKind::Trident, 8.0, 2.5)),
        _ => None,
    }
}

/// Per-tick environmental hazard + regen/starvation step shared by Bedrock and Java sessions.
#[derive(Debug, Clone, Copy, Default)]
pub struct EnvironmentStepOutcome {
    pub damages: [(f32, i32); 2],
    pub damage_count: usize,
    pub vitals_changed: bool,
    pub air_changed: bool,
    pub exhaustion_to_add: f32,
}

impl EnvironmentStepOutcome {
    fn push_damage(&mut self, amount: f32, cause: i32) {
        if self.damage_count < self.damages.len() {
            self.damages[self.damage_count] = (amount, cause);
            self.damage_count += 1;
        }
    }

    pub fn damages_slice(&self) -> &[(f32, i32)] {
        &self.damages[..self.damage_count]
    }
}

/// Advances drowning, lava/fire/cactus contact, fire burn ticks, natural food regen, and starvation.
#[allow(clippy::too_many_arguments)]
pub fn step_environment_tick(
    survival: &mut PlayerSurvivalState,
    pos_y: f32,
    world_min_y: i32,
    feet_name: &str,
    eye_name: &str,
    tick_count: u64,
    difficulty: i32,
    gamemode: i32,
    health: &mut f32,
    max_health: f32,
    food: &mut f32,
    saturation: &mut f32,
    air: &mut i16,
) -> EnvironmentStepOutcome {
    use php_plugin_bridge::events::{CAUSE_CONTACT, CAUSE_FIRE, CAUSE_FIRE_TICK, CAUSE_LAVA};

    let mut out = EnvironmentStepOutcome::default();
    if gamemode == 1 || gamemode == 3 {
        return out;
    }

    if pos_y < (world_min_y as f32 - 4.0) {
        if survival.hurt_ticks == 0 {
            out.push_damage(4.0, CAUSE_VOID);
        }
        return out;
    }

    let old_air = *air;
    let in_water = matches!(eye_name, "water" | "flowing_water");
    if in_water {
        *air = (*air - 1).max(0);
        if *air == 0 {
            survival.drown_timer += 1;
            if survival.drown_timer >= 20 {
                survival.drown_timer = 0;
                out.push_damage(2.0, CAUSE_DROWNING);
            }
        }
    } else if *air < 300 {
        survival.drown_timer = 0;
        *air = (*air + 4).min(300);
    }
    if (old_air / 15) != (*air / 15) || (old_air != *air && (*air == 300 || *air == 0)) {
        out.air_changed = true;
    }

    let in_lava = matches!(feet_name, "lava" | "flowing_lava")
        || matches!(eye_name, "lava" | "flowing_lava");
    if in_lava {
        survival.fire_ticks = 300;
        if survival.lava_timer == 0 {
            survival.lava_timer = 10;
            out.push_damage(4.0, CAUSE_LAVA);
        } else {
            survival.lava_timer -= 1;
        }
    } else {
        survival.lava_timer = 0;
        if matches!(feet_name, "fire" | "soul_fire" | "campfire" | "soul_campfire") {
            let dmg = if matches!(feet_name, "soul_fire" | "soul_campfire") {
                2.0
            } else {
                1.0
            };
            survival.fire_ticks = survival.fire_ticks.max(160);
            out.push_damage(dmg, CAUSE_FIRE);
        } else if feet_name == "cactus" {
            if survival.contact_timer == 0 {
                survival.contact_timer = 10;
                out.push_damage(1.0, CAUSE_CONTACT);
            } else {
                survival.contact_timer -= 1;
            }
        } else {
            survival.contact_timer = 0;
        }
    }

    if matches!(feet_name, "water" | "flowing_water") {
        survival.fire_ticks = 0;
    } else if survival.fire_ticks > 0 {
        survival.fire_ticks -= 1;
        if survival.fire_ticks % 20 == 0 {
            out.push_damage(1.0, CAUSE_FIRE_TICK);
        }
    }

    if difficulty == 0 {
        if *food < 20.0 {
            *food = 20.0;
            out.vitals_changed = true;
        }
        if *health < max_health && tick_count % 20 == 0 {
            *health = (*health + 1.0).min(max_health);
            out.vitals_changed = true;
        }
    } else {
        if *food >= 18.0 && *health < max_health {
            survival.regen_timer += 1;
            let fast = *food >= 20.0 && *saturation > 0.0;
            let interval = if fast { 10 } else { 80 };
            if survival.regen_timer >= interval {
                survival.regen_timer = 0;
                *health = (*health + 1.0).min(max_health);
                out.vitals_changed = true;
                out.exhaustion_to_add = if fast { 4.0 } else { 6.0 };
            }
        } else {
            survival.regen_timer = 0;
        }

        if *food <= 0.0 {
            survival.starve_timer += 1;
            if survival.starve_timer >= 80 {
                survival.starve_timer = 0;
                let floor_hp = match difficulty {
                    1 => 10.0,
                    2 => 1.0,
                    _ => 0.0,
                };
                if *health > floor_hp {
                    out.push_damage(1.0, CAUSE_STARVATION);
                }
            }
        } else {
            survival.starve_timer = 0;
        }
    }

    out
}

/// Defense points contributed by worn armor (`WINDOW_ID_ARMOR` slots 0..4).
pub fn armor_defense_points(armor_slots: &[ItemStack]) -> i32 {
    let mut defense = 0;
    for item in armor_slots.iter().take(4) {
        let Some(raw) = item_canonical_name(item.network_id) else {
            continue;
        };
        let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
        defense += match name {
            "leather_helmet" | "leather_boots" | "golden_boots" | "chainmail_boots" => 1,
            "leather_leggings" | "golden_helmet" | "chainmail_helmet" | "iron_helmet"
            | "iron_boots" | "turtle_helmet" => 2,
            "leather_chestplate" | "golden_leggings" | "diamond_helmet" | "diamond_boots"
            | "netherite_helmet" | "netherite_boots" => 3,
            "chainmail_leggings" => 4,
            "golden_chestplate" | "chainmail_chestplate" | "iron_leggings" => 5,
            "iron_chestplate" | "diamond_leggings" | "netherite_leggings" => 6,
            "diamond_chestplate" | "netherite_chestplate" => 8,
            _ => 0,
        };
    }
    defense
}

/// Whether `cause` bypasses armor protection.
pub fn cause_bypasses_armor(cause: i32) -> bool {
    matches!(
        cause,
        CAUSE_FALL | CAUSE_VOID | CAUSE_DROWNING | CAUSE_STARVATION | CAUSE_SUICIDE
    )
}

/// Applies armor defense mitigation (up to 80% at 20 defense points).
pub fn apply_armor_damage_reduction(damage: f32, armor_slots: &[ItemStack], cause: i32) -> f32 {
    if damage <= 0.0 || cause_bypasses_armor(cause) {
        return damage;
    }
    let defense = armor_defense_points(armor_slots).min(20) as f32;
    if defense <= 0.0 {
        return damage;
    }
    damage * (1.0 - defense * 0.04)
}

/// Applies durability wear to every worn armor piece when taking non-bypassed damage.
/// Returns `true` if any armor slot changed.
pub fn damage_worn_armor(armor_slots: &mut [ItemStack], raw_damage: f32, cause: i32) -> bool {
    if raw_damage <= 0.0 || cause_bypasses_armor(cause) {
        return false;
    }
    let wear = ((raw_damage / 4.0).floor() as u32).max(1);
    let mut changed = false;
    for slot in armor_slots.iter_mut().take(4) {
        if !slot.is_empty() && item_max_durability(slot.network_id).is_some() {
            let before = slot.clone();
            damage_item(slot, wear);
            if *slot != before {
                changed = true;
            }
        }
    }
    changed
}

/// Food attributes returned when consuming an edible item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodStats {
    pub nutrition: f32,
    pub saturation: f32,
    pub container: Option<&'static str>,
}

/// Standard nutrition & saturation gained by eating `item`.
pub fn food_stats(item: &ItemStack) -> Option<FoodStats> {
    let raw = item_canonical_name(item.network_id)?;
    let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
    let stats = match name {
        "apple" => FoodStats { nutrition: 4.0, saturation: 2.4, container: None },
        "baked_potato" => FoodStats { nutrition: 5.0, saturation: 6.0, container: None },
        "beef" | "porkchop" | "rabbit" => FoodStats { nutrition: 3.0, saturation: 1.8, container: None },
        "beetroot" => FoodStats { nutrition: 1.0, saturation: 1.2, container: None },
        "beetroot_soup" | "mushroom_stew" | "suspicious_stew" => {
            FoodStats { nutrition: 6.0, saturation: 7.2, container: Some("minecraft:bowl") }
        }
        "bread" => FoodStats { nutrition: 5.0, saturation: 6.0, container: None },
        "carrot" => FoodStats { nutrition: 3.0, saturation: 3.6, container: None },
        "chicken" | "cod" | "mutton" | "salmon" => FoodStats { nutrition: 2.0, saturation: 1.2, container: None },
        "chorus_fruit" => FoodStats { nutrition: 4.0, saturation: 2.4, container: None },
        "cooked_beef" | "steak" | "cooked_porkchop" => {
            FoodStats { nutrition: 8.0, saturation: 12.8, container: None }
        }
        "cooked_chicken" | "cooked_mutton" => {
            FoodStats { nutrition: 6.0, saturation: 7.2, container: None }
        }
        "cooked_cod" | "cooked_rabbit" => {
            FoodStats { nutrition: 5.0, saturation: 6.0, container: None }
        }
        "cooked_salmon" => FoodStats { nutrition: 6.0, saturation: 9.6, container: None },
        "cookie" | "melon_slice" | "sweet_berries" | "glow_berries" => {
            FoodStats { nutrition: 2.0, saturation: 0.4, container: None }
        }
        "dried_kelp" => FoodStats { nutrition: 1.0, saturation: 0.6, container: None },
        "golden_apple" | "enchanted_golden_apple" => {
            FoodStats { nutrition: 4.0, saturation: 9.6, container: None }
        }
        "golden_carrot" => FoodStats { nutrition: 6.0, saturation: 14.4, container: None },
        "honey_bottle" => FoodStats { nutrition: 6.0, saturation: 1.2, container: Some("minecraft:glass_bottle") },
        "poisonous_potato" | "spider_eye" => FoodStats { nutrition: 2.0, saturation: 1.2, container: None },
        "potato" | "tropical_fish" | "pufferfish" => {
            FoodStats { nutrition: 1.0, saturation: 0.6, container: None }
        }
        "pumpkin_pie" => FoodStats { nutrition: 8.0, saturation: 4.8, container: None },
        "rabbit_stew" => FoodStats { nutrition: 10.0, saturation: 12.0, container: Some("minecraft:bowl") },
        "rotten_flesh" => FoodStats { nutrition: 4.0, saturation: 0.8, container: None },
        _ => return None,
    };
    Some(stats)
}

/// Burn duration in ticks for furnace fuels (0 = not fuel).
pub fn fuel_burn_ticks(item: &ItemStack) -> i32 {
    if item.is_empty() {
        return 0;
    }
    let Some(raw) = item_canonical_name(item.network_id) else {
        return 0;
    };
    let name = raw.strip_prefix("minecraft:").unwrap_or(raw);
    match name {
        "lava_bucket" => 20_000,
        "coal_block" => 16_000,
        "dried_kelp_block" => 4_000,
        "blaze_rod" => 2_400,
        "coal" | "charcoal" => 1_600,
        "bamboo_mosaic"
        | "bamboo_mosaic_stairs"
        | "bamboo_mosaic_slab"
        | "crafting_table"
        | "chest"
        | "trapped_chest"
        | "barrel"
        | "bookshelf"
        | "lectern"
        | "loom"
        | "composter"
        | "note_block"
        | "noteblock"
        | "jukebox"
        | "ladder" => 300,
        "wooden_sword" | "wooden_pickaxe" | "wooden_axe" | "wooden_shovel" | "wooden_hoe"
        | "bow" | "crossbow" | "fishing_rod" | "bowl" => 200,
        "stick" | "bamboo" | "scaffolding" => 100,
        _ if name.ends_with("_boat") || name.ends_with("_chest_boat") => 1_200,
        _ if name.ends_with("_log")
            || name.ends_with("_wood")
            || name.ends_with("_planks")
            || name.ends_with("_fence")
            || name.ends_with("_fence_gate")
            || (name.starts_with("oak_")
                || name.starts_with("spruce_")
                || name.starts_with("birch_")
                || name.starts_with("jungle_")
                || name.starts_with("acacia_")
                || name.starts_with("dark_oak_")
                || name.starts_with("mangrove_")
                || name.starts_with("cherry_")
                || name.starts_with("bamboo_")) =>
        {
            if name.ends_with("_slab") {
                150
            } else if name.ends_with("_sapling")
                || name.ends_with("_button")
                || name.ends_with("_sign")
            {
                if name.ends_with("_sign") {
                    200
                } else {
                    100
                }
            } else {
                300
            }
        }
        _ if name == "wool" || name.ends_with("_wool") || name.ends_with("_sapling") => 100,
        _ if name == "carpet" || name.ends_with("_carpet") => 67,
        _ => 0,
    }
}

/// Runtime burn/cook state for a furnace, blast furnace, or smoker at one position.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FurnaceState {
    pub remaining_fuel: i32,
    pub total_fuel: i32,
    pub smelt_progress: i32,
    pub cook_time: i32,
    pub stored_xp: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::item_network_id;
    use php_plugin_bridge::events::CAUSE_ENTITY_ATTACK;

    #[test]
    fn break_times_scale_by_tool_and_enforce_bedrock_unbreakable() {
        let bedrock = block_states::network_id("bedrock").unwrap();
        let stone = block_states::network_id("stone").unwrap();
        let dirt = block_states::network_id("dirt").unwrap();
        let torch = block_states::network_id("torch").unwrap();

        assert_eq!(break_time_secs(bedrock, &ItemStack::empty(), false, true, 0, 0), None);
        assert_eq!(break_time_secs(torch, &ItemStack::empty(), false, true, 0, 0), Some(0.0));

        let hand_stone = break_time_secs(stone, &ItemStack::empty(), false, true, 0, 0).unwrap();
        let pick_id = item_network_id("minecraft:iron_pickaxe").unwrap();
        let iron_stone =
            break_time_secs(stone, &ItemStack::new(pick_id, 1), false, true, 0, 0).unwrap();
        assert!((hand_stone - 7.5).abs() < 0.06, "hand stone={hand_stone}");
        assert!(iron_stone < 0.5, "iron pickaxe stone={iron_stone}");

        // Airborne applies 5x penalty.
        let airborne_dirt =
            break_time_secs(dirt, &ItemStack::empty(), false, false, 0, 0).unwrap();
        let ground_dirt =
            break_time_secs(dirt, &ItemStack::empty(), false, true, 0, 0).unwrap();
        assert!(airborne_dirt > ground_dirt * 4.0);
    }

    #[test]
    fn tool_durability_wears_and_breaks() {
        let pick_id = item_network_id("minecraft:wooden_pickaxe").unwrap();
        let mut pick = ItemStack::new(pick_id, 1);
        let max = item_max_durability(pick_id).unwrap();
        assert!(!damage_item(&mut pick, max - 1));
        assert_eq!(pick.meta, max - 1);
        assert!(damage_item(&mut pick, 1));
        assert!(pick.is_empty());
    }

    #[test]
    fn weapon_attack_damage_matches_bedrock_tool_tiers() {
        // PM `ToolTier` base attack points and the per-tool offsets.
        let cases = [
            ("wooden_sword", 5.0),
            ("golden_sword", 5.0),
            ("stone_sword", 6.0),
            ("copper_sword", 6.0),
            ("iron_sword", 7.0),
            ("diamond_sword", 8.0),
            ("netherite_sword", 9.0),
            ("wooden_axe", 4.0),
            ("stone_axe", 5.0),
            ("copper_axe", 5.0),
            ("iron_axe", 6.0),
            ("diamond_axe", 7.0),
            ("netherite_axe", 8.0),
            ("wooden_pickaxe", 3.0),
            ("stone_pickaxe", 4.0),
            ("iron_pickaxe", 5.0),
            ("diamond_pickaxe", 6.0),
            ("netherite_pickaxe", 7.0),
            ("wooden_shovel", 2.0),
            ("golden_shovel", 2.0),
            ("stone_shovel", 3.0),
            ("iron_shovel", 4.0),
            ("diamond_shovel", 5.0),
            ("netherite_shovel", 6.0),
            ("trident", 9.0),
            ("mace", 6.0),
            ("wooden_hoe", 3.0),
            ("golden_hoe", 3.0),
            ("stone_hoe", 4.0),
            ("copper_hoe", 4.0),
            ("iron_hoe", 5.0),
            ("diamond_hoe", 6.0),
            ("netherite_hoe", 7.0),
        ];
        for (name, want) in cases {
            let id = item_network_id(&format!("minecraft:{name}"))
                .unwrap_or_else(|| panic!("missing item {name}"));
            assert_eq!(
                weapon_attack_damage(&ItemStack::new(id, 1)),
                want,
                "{name}"
            );
        }
        assert_eq!(weapon_attack_damage(&ItemStack::empty()), 1.0);
    }

    #[test]
    fn xp_progression_rolls_over_levels() {
        let mut lvl = 0;
        let mut prog = 0.0;
        add_xp_points(&mut lvl, &mut prog, 7);
        assert_eq!(lvl, 1);
        assert!(prog.abs() < 1e-4);
        add_xp_points(&mut lvl, &mut prog, 9);
        assert_eq!(lvl, 2);
    }

    #[test]
    fn armor_mitigates_combat_damage_and_skips_fall_and_void() {
        let chest_id = item_network_id("minecraft:iron_chestplate").unwrap();
        let legs_id = item_network_id("minecraft:iron_leggings").unwrap();
        let mut armor = vec![
            ItemStack::empty(),
            ItemStack::new(chest_id, 1),
            ItemStack::new(legs_id, 1),
            ItemStack::empty(),
        ];
        // 6 + 5 = 11 defense -> 44% reduction.
        let reduced = apply_armor_damage_reduction(10.0, &armor, CAUSE_ENTITY_ATTACK);
        assert!((reduced - 5.6).abs() < 0.01);
        assert_eq!(apply_armor_damage_reduction(10.0, &armor, CAUSE_FALL), 10.0);
        assert_eq!(apply_armor_damage_reduction(10.0, &armor, CAUSE_VOID), 10.0);
        assert!(damage_worn_armor(&mut armor, 10.0, CAUSE_ENTITY_ATTACK));
        assert_eq!(armor[1].meta, 2);
    }

    #[test]
    fn invulnerability_window_applies_only_the_excess_and_renews_the_timer() {
        let mut survival = PlayerSurvivalState::default();

        // Primer golpe: daño final completo y ventana de 10 ticks.
        let first = survival.absorb_hurt(5.44).expect("primer golpe aplica");
        assert!((first - 5.44).abs() < 1e-5);
        assert_eq!(survival.hurt_ticks, HURT_INVULNERABILITY_TICKS);
        assert!((survival.last_hurt_damage - 5.44).abs() < 1e-5);

        // Un golpe igual o menor se cancela y no renueva la ventana.
        survival.hurt_ticks = 3;
        assert_eq!(survival.absorb_hurt(5.0), None);
        assert_eq!(survival.absorb_hurt(5.44), None);
        assert_eq!(survival.hurt_ticks, 3, "un golpe absorbido no renueva el timer");
        assert!((survival.last_hurt_damage - 5.44).abs() < 1e-5);

        // Un golpe mayor solo aplica el exceso, renueva el timer y recuerda
        // el daño nuevo completo.
        let excess = survival.absorb_hurt(8.0).expect("el exceso se aplica");
        assert!((excess - 2.56).abs() < 1e-4);
        assert_eq!(survival.hurt_ticks, HURT_INVULNERABILITY_TICKS);
        assert!((survival.last_hurt_damage - 8.0).abs() < 1e-6);

        // Repetir el mismo golpe ahora queda absorbido.
        assert_eq!(survival.absorb_hurt(8.0), None);

        // Cerrada la ventana, vuelve el daño completo.
        survival.hurt_ticks = 0;
        assert_eq!(survival.absorb_hurt(8.0), Some(8.0));
        assert_eq!(survival.hurt_ticks, HURT_INVULNERABILITY_TICKS);

        // Daño no positivo nunca aplica.
        assert_eq!(survival.absorb_hurt(0.0), None);
        assert_eq!(survival.absorb_hurt(-1.0), None);
    }
}
