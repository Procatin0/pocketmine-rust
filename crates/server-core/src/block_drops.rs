//! `Block::getDrops()` — the per-block drop tables of PocketMine / Axolotl.
//!
//! Ported from the PHP classes in `crates/php-plugin-bridge/php/block*.php`
//! (`Block`, `Ore`, `Leaves`, `Gravel`, `Clay`, `SnowLayer`, `TallGrassTrait`,
//! `DeadBush`, `FortuneDropHelper`, ...):
//!
//! ```php
//! public function getDrops(Item $item) : array{
//!     if($this->getBreakInfo()->isToolCompatible($item)){
//!         return $this->isAffectedBySilkTouch() && $item->hasEnchantment(VanillaEnchantments::SILK_TOUCH())
//!             ? $this->getSilkTouchDrops($item)
//!             : $this->getDropsForCompatibleTool($item);
//!     }
//!     return $this->getDropsForIncompatibleTool($item);
//! }
//! ```
//!
//! The `Block` defaults are kept: a compatible tool (or silk touch) drops the
//! block's own item (`$block->asItem()`), an incompatible one drops nothing.
//! Families override those defaults — stone gives cobblestone, grass gives
//! dirt, ores give their resource, leaves give saplings/sticks by chance, ...
//!
//! `FortuneDropHelper` (`weighted`, `discrete`, `binomial`,
//! `bonusChanceDivisor`) is ported with a deterministic RNG. The RNG seed comes
//! from the break ([`crate::world_state::WorldState::drop_block_item`]), so a
//! replay of the same break yields the same drops.

use bedrock_protocol::ItemStack;
use bedrock_world::{block_id::AIR, block_states};

use crate::block_info::{tool_type, BreakTool};
use crate::entity::{block_item, item_for_block_name};

/// `Block::getDrops($item)`: the stacks a broken block leaves on the ground.
///
/// `seed` drives the chance-based entries (`mt_rand` in PM); the same seed and
/// tool always produce the same list.
pub fn drops(block_id: u32, tool: &BreakTool, seed: u64) -> Vec<ItemStack> {
    if block_id == AIR {
        return Vec::new();
    }
    let Some(name) = block_states::state_name(block_id) else {
        return Vec::new();
    };
    let mut rng = Rng::new(seed);
    if is_tool_compatible(name, tool) {
        if affected_by_silk_touch(name) && tool.silk_touch {
            // `Block::getSilkTouchDrops()`: `[$this->asItem()]`.
            return block_item(block_id).into_iter().collect();
        }
        compatible_drops(name, block_id, tool, &mut rng)
    } else {
        incompatible_drops(name, tool, &mut rng)
    }
}

/// `BlockBreakInfo::isToolCompatible($item)` for a block name.
///
/// `false` only for unbreakable blocks; a required harvest level of `0` (or no
/// tool type at all) is compatible with a bare hand, exactly like PM.
pub fn is_tool_compatible(name: &str, tool: &BreakTool) -> bool {
    let Some((required_type, required_level)) = harvest_requirement(name) else {
        return false;
    };
    if required_type == tool_type::NONE || required_level == 0 {
        return true;
    }
    tool.tool_type & required_type != 0 && tool.harvest_level >= required_level
}

/// Whether `tool` earns the `1.5x` mining-speed multiplier (vs `5.0x` penalty).
///
/// Pickaxe blocks (stone, ores, obsidian, etc.) require a pickaxe of the right
/// harvest tier; hand/shovel/axe blocks with harvest level 0 still break at
/// `1.5x` by hand, matching Bedrock/PocketMine break times.
pub fn is_speed_compatible(name: &str, tool: &BreakTool) -> bool {
    let Some((required_type, required_level)) = harvest_requirement(name) else {
        return false;
    };
    if tool.tool_type & required_type != 0 {
        return tool.harvest_level >= required_level;
    }
    required_level == 0 && (required_type & tool_type::PICKAXE) == 0
}

/// `BlockBreakInfo` tool requirement per block family:
/// `(BlockToolType mask, toolHarvestLevel)`. `None` means `isBreakable()`
/// returns false.
///
/// Blocks outside the table are hand-harvestable: PM only gates the families
/// whose `BlockBreakInfo` carries a non-zero harvest level.
fn harvest_requirement(name: &str) -> Option<(u16, i32)> {
    use tool_type::{AXE, NONE, PICKAXE, SHOVEL, SHEARS, SWORD};

    let spec = match name {
        "air" | "bedrock" | "water" | "flowing_water" | "lava" | "flowing_lava" | "barrier" => {
            return None
        }
        // Pickaxe families (`Stone`, `Ore` classes). PM's harvest levels are
        // the `ToolTier` numbers: wood 0, stone 1, iron 2, diamond 3.
        "stone" | "cobblestone" | "mossy_cobblestone" | "smooth_stone" | "stonebrick"
        | "stone_bricks" | "deepslate" | "cobbled_deepslate" | "sandstone" | "red_sandstone" => {
            (PICKAXE, 0)
        }
        "coal_ore" | "deepslate_coal_ore" | "nether_quartz_ore" | "quartz_ore" => (PICKAXE, 0),
        "iron_ore" | "deepslate_iron_ore" | "copper_ore" | "deepslate_copper_ore" | "lapis_ore"
        | "deepslate_lapis_ore" => (PICKAXE, 1),
        "gold_ore" | "deepslate_gold_ore" | "redstone_ore" | "lit_redstone_ore"
        | "deepslate_redstone_ore" | "lit_deepslate_redstone_ore" | "diamond_ore"
        | "deepslate_diamond_ore" | "emerald_ore" | "deepslate_emerald_ore" => (PICKAXE, 2),
        "obsidian" => (PICKAXE, 3),
        // Harvest level 0: any tool of the family (or a bare hand) harvests.
        "ice" | "frosted_ice" | "packed_ice" | "blue_ice" => (PICKAXE, 0),
        "dirt" | "coarse_dirt" | "podzol" | "rooted_dirt" | "grass_block" | "mycelium"
        | "farmland" | "sand" | "red_sand" | "gravel" | "clay" | "snow_layer" | "snow" => {
            (SHOVEL, 0)
        }
        "short_grass" | "tall_grass" | "fern" | "large_fern" | "dandelion" | "poppy"
        | "deadbush" | "dead_bush" | "sugar_cane" | "seagrass" | "seagrass_double_bot"
        | "seagrass_double_top" => (NONE, 0),
        "web" | "cobweb" => (SWORD | SHEARS, 0),
        _ if name.ends_with("_leaves") => (SHEARS, 0),
        _ if name.ends_with("_log") || name.ends_with("_wood") || name.ends_with("_planks") => {
            (AXE, 0)
        }
        _ => (NONE, 0),
    };
    Some(spec)
}

/// `Block::isAffectedBySilkTouch()` for the families that override it.
fn affected_by_silk_touch(name: &str) -> bool {
    if name.ends_with("_leaves")
        || name.ends_with("_stained_glass")
        || name.ends_with("_stained_glass_pane")
    {
        return true;
    }
    matches!(
        name,
        "stone"
            | "grass_block"
            | "mycelium"
            | "gravel"
            | "clay"
            | "bookshelf"
            | "melon_block"
            | "melon"
            | "glass"
            | "glass_pane"
            | "ice"
            | "packed_ice"
            | "blue_ice"
            | "frosted_ice"
            | "coal_ore"
            | "deepslate_coal_ore"
            | "iron_ore"
            | "deepslate_iron_ore"
            | "copper_ore"
            | "deepslate_copper_ore"
            | "gold_ore"
            | "deepslate_gold_ore"
            | "nether_gold_ore"
            | "lapis_ore"
            | "deepslate_lapis_ore"
            | "redstone_ore"
            | "lit_redstone_ore"
            | "deepslate_redstone_ore"
            | "lit_deepslate_redstone_ore"
            | "diamond_ore"
            | "deepslate_diamond_ore"
            | "emerald_ore"
            | "deepslate_emerald_ore"
            | "nether_quartz_ore"
            | "quartz_ore"
    )
}

/// `getDropsForCompatibleTool()`: the family overrides, defaulting to
/// `[$this->asItem()]` like `Block` does.
fn compatible_drops(
    name: &str,
    block_id: u32,
    tool: &BreakTool,
    rng: &mut Rng,
) -> Vec<ItemStack> {
    use crate::block_info::tool_type::SHEARS;

    match name {
        // `Stone`: cobblestone; `Grass`/`Mycelium`/`Farmland`: dirt.
        "stone" => stack("minecraft:cobblestone", 1),
        "grass_block" | "mycelium" | "farmland" => stack("minecraft:dirt", 1),
        // Ores (`Ore` subclasses + `FortuneDropHelper`).
        "coal_ore" | "deepslate_coal_ore" => stack("minecraft:coal", weighted(tool, rng, 1, 1)),
        "iron_ore" | "deepslate_iron_ore" => {
            stack("minecraft:raw_iron", weighted(tool, rng, 1, 1))
        }
        "copper_ore" | "deepslate_copper_ore" => {
            stack("minecraft:raw_copper", weighted(tool, rng, 2, 5))
        }
        "gold_ore" | "deepslate_gold_ore" => {
            stack("minecraft:raw_gold", weighted(tool, rng, 1, 1))
        }
        "nether_gold_ore" => stack(
            "minecraft:gold_nugget",
            weighted(tool, rng, 2, 6),
        ),
        "lapis_ore" | "deepslate_lapis_ore" => {
            stack("minecraft:lapis_lazuli", weighted(tool, rng, 4, 9))
        }
        "redstone_ore" | "lit_redstone_ore" | "deepslate_redstone_ore"
        | "lit_deepslate_redstone_ore" => {
            stack("minecraft:redstone", discrete(tool, rng, 4, 5))
        }
        "diamond_ore" | "deepslate_diamond_ore" => {
            stack("minecraft:diamond", weighted(tool, rng, 1, 1))
        }
        "emerald_ore" | "deepslate_emerald_ore" => {
            stack("minecraft:emerald", weighted(tool, rng, 1, 1))
        }
        "nether_quartz_ore" | "quartz_ore" => {
            stack("minecraft:nether_quartz", weighted(tool, rng, 1, 1))
        }
        // `Gravel`: flint by chance, otherwise itself.
        "gravel" => {
            if bonus_chance_divisor(tool, rng, 10, 3) {
                stack("minecraft:flint", 1)
            } else {
                self_drop(block_id)
            }
        }
        // `Clay`: four clay balls; `Bookshelf`: three books.
        "clay" => stack("minecraft:clay_ball", 4),
        "bookshelf" => stack("minecraft:book", 3),
        // `Melon`: slices, capped like PM.
        "melon_block" | "melon" => {
            stack("minecraft:melon_slice", discrete(tool, rng, 3, 7).min(9))
        }
        // `SnowLayer`: `max(1, layers / 2)`; a full snow block gives four.
        "snow_layer" => stack("minecraft:snowball", 1),
        "snow" => stack("minecraft:snowball", 4),
        // `Web`: shears keep it, anything else gives string.
        "web" | "cobweb" => {
            if tool.tool_type & SHEARS != 0 {
                self_drop(block_id)
            } else {
                stack("minecraft:string", 1)
            }
        }
        // `Seagrass`: shears only.
        "seagrass" | "seagrass_double_bot" | "seagrass_double_top" => {
            if tool.tool_type & SHEARS != 0 {
                self_drop(block_id)
            } else {
                Vec::new()
            }
        }
        // `Glass` / `Ice`: nothing without silk touch.
        "glass" | "glass_pane" => Vec::new(),
        "ice" | "frosted_ice" | "packed_ice" | "blue_ice" => Vec::new(),
        _ if name.ends_with("_stained_glass") || name.ends_with("_stained_glass_pane") => {
            Vec::new()
        }
        _ if name.ends_with("_leaves") => leaves_drops(name, tool, rng),
        // `Block::getDropsForCompatibleTool()` default.
        _ => self_drop(block_id),
    }
}

/// `getDropsForIncompatibleTool()`: nothing by default.
fn incompatible_drops(name: &str, tool: &BreakTool, rng: &mut Rng) -> Vec<ItemStack> {
    match name {
        // `TallGrassTrait::getDropsForIncompatibleTool()`: seeds by chance.
        "short_grass" | "tall_grass" | "fern" | "large_fern" => {
            if bonus_chance_divisor(tool, rng, 8, 2) {
                stack("minecraft:wheat_seeds", 1)
            } else {
                Vec::new()
            }
        }
        // `DeadBush`: `mt_rand(0, 2)` sticks.
        "deadbush" | "dead_bush" => stack("minecraft:stick", rng.range(0, 2)),
        _ => Vec::new(),
    }
}

/// `Leaves::getDropsForCompatibleTool()`: shears keep the leaves, anything
/// else rolls the sapling / apple / stick chances.
fn leaves_drops(name: &str, tool: &BreakTool, rng: &mut Rng) -> Vec<ItemStack> {
    use crate::block_info::tool_type::SHEARS;

    if tool.tool_type & SHEARS != 0 {
        return item_for_block_name(name).into_iter().collect();
    }

    let mut out = Vec::new();
    if bonus_chance_divisor(tool, rng, 20, 4) {
        if let Some(sapling) = leaves_sapling(name) {
            out.extend(stack(sapling, 1));
        }
    }
    if matches!(name, "oak_leaves" | "dark_oak_leaves") && bonus_chance_divisor(tool, rng, 200, 20)
    {
        out.extend(stack("minecraft:apple", 1));
    }
    if bonus_chance_divisor(tool, rng, 50, 5) {
        out.extend(stack("minecraft:stick", rng.range(1, 2)));
    }
    out
}

/// The sapling an artificial-less leaves block rolls, `LeavesType` -> sapling.
fn leaves_sapling(name: &str) -> Option<&'static str> {
    Some(match name {
        "oak_leaves" => "minecraft:oak_sapling",
        "spruce_leaves" => "minecraft:spruce_sapling",
        "birch_leaves" => "minecraft:birch_sapling",
        "jungle_leaves" => "minecraft:jungle_sapling",
        "acacia_leaves" => "minecraft:acacia_sapling",
        "dark_oak_leaves" => "minecraft:dark_oak_sapling",
        "mangrove_leaves" => "minecraft:mangrove_propagule",
        "cherry_leaves" => "minecraft:cherry_sapling",
        "azalea_leaves" => "minecraft:azalea",
        "flowering_azalea_leaves" => "minecraft:flowering_azalea",
        _ => return None,
    })
}

/// `$this->asItem()`: the block's own item form.
fn self_drop(block_id: u32) -> Vec<ItemStack> {
    block_item(block_id).into_iter().collect()
}

/// One stack of `name`, or nothing when the item does not exist in this
/// protocol's registry or the rolled count is zero (`ItemStack` cannot hold a
/// zero-count drop).
fn stack(name: &str, count: i32) -> Vec<ItemStack> {
    if count <= 0 {
        return Vec::new();
    }
    let Some(network_id) = crate::inventory::item_network_id(name) else {
        return Vec::new();
    };
    vec![ItemStack::new(network_id, count.min(u16::MAX as i32) as u16)]
}

/// `FortuneDropHelper::weighted()`: fortune may multiply the maximum drop.
fn weighted(tool: &BreakTool, rng: &mut Rng, min: i32, max_base: i32) -> i32 {
    let fortune = tool.fortune as i32;
    let max = if fortune > 0 && rng.next_f32() > 2.0 / (fortune as f32 + 2.0) {
        max_base * (fortune + 1)
    } else {
        max_base
    };
    rng.range(min, max)
}

/// `FortuneDropHelper::discrete()`: the fortune level widens the range.
fn discrete(tool: &BreakTool, rng: &mut Rng, min: i32, max_base: i32) -> i32 {
    rng.range(min, max_base + tool.fortune as i32)
}

/// `FortuneDropHelper::bonusChanceDivisor()`: `mt_rand(1, divisor) === 1`,
/// where each fortune level shrinks the divisor.
fn bonus_chance_divisor(
    tool: &BreakTool,
    rng: &mut Rng,
    divisor_base: i32,
    divisor_subtract_per_level: i32,
) -> bool {
    let divisor = (divisor_base - tool.fortune as i32 * divisor_subtract_per_level).max(1);
    rng.range(1, divisor) == 1
}

/// Deterministic `mt_rand` stand-in (the world tick must stay reproducible).
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next_u32(&mut self) -> u32 {
        self.state = self
            .state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.state >> 33) as u32
    }

    /// `[0, 1)` like `mt_rand() / mt_getrandmax()`.
    fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// `mt_rand($min, $max)`, inclusive, tolerant of an inverted range.
    fn range(&mut self, min: i32, max: i32) -> i32 {
        if max <= min {
            return min;
        }
        let span = (max - min) as u32 + 1;
        min + (self.next_u32() % span) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network_id(name: &str) -> u32 {
        block_states::network_id(name).unwrap_or_else(|| panic!("{name} is a block"))
    }

    fn item_name(stack: &ItemStack) -> &'static str {
        crate::inventory::item_canonical_name(stack.network_id).expect("known item")
    }

    fn tool(name: &str) -> BreakTool {
        let id = crate::inventory::item_network_id(name).expect("known item");
        BreakTool::from_item(&ItemStack::new(id, 1))
    }

    #[test]
    fn a_bare_hand_harvests_wood_tier_blocks() {
        // PM `BlockBreakInfo::isToolCompatible()`: a `toolHarvestLevel` of 0 is
        // compatible with anything, so `Stone` still gives cobblestone.
        let out = drops(network_id("stone"), &BreakTool::HAND, 7);
        assert_eq!(item_name(&out[0]), "minecraft:cobblestone");

        // `IronOre` is stone tier: a bare hand gets `getDropsForIncompatibleTool()`.
        assert!(drops(network_id("iron_ore"), &BreakTool::HAND, 7).is_empty());
    }

    #[test]
    fn a_pickaxe_breaks_stone_into_cobblestone() {
        let out = drops(network_id("stone"), &tool("minecraft:wooden_pickaxe"), 7);
        assert_eq!(out.len(), 1);
        assert_eq!(item_name(&out[0]), "minecraft:cobblestone");
        assert_eq!(out[0].count, 1);
    }

    #[test]
    fn a_weak_pickaxe_cannot_harvest_a_diamond_ore() {
        // `DiamondOre` requires an iron pickaxe (`harvestLevel = 2`).
        let weak = tool("minecraft:stone_pickaxe");
        assert!(drops(network_id("diamond_ore"), &weak, 3).is_empty());

        let iron = tool("minecraft:iron_pickaxe");
        let out = drops(network_id("diamond_ore"), &iron, 3);
        assert_eq!(out.len(), 1);
        assert_eq!(item_name(&out[0]), "minecraft:diamond");
    }

    #[test]
    fn ores_drop_their_resource() {
        // Iron tier covers every ore in the table (diamond/emerald/gold/
        // redstone need iron, iron/lapis/copper need stone).
        let pickaxe = tool("minecraft:iron_pickaxe");
        for (block, expected) in [
            ("coal_ore", "minecraft:coal"),
            ("iron_ore", "minecraft:raw_iron"),
            ("gold_ore", "minecraft:raw_gold"),
            ("lapis_ore", "minecraft:lapis_lazuli"),
            ("redstone_ore", "minecraft:redstone"),
            ("emerald_ore", "minecraft:emerald"),
        ] {
            let out = drops(network_id(block), &pickaxe, 11);
            assert_eq!(out.len(), 1, "{block} drops once");
            assert_eq!(item_name(&out[0]), expected, "{block}");
        }
    }

    #[test]
    fn family_overrides_match_the_php_classes() {
        // `Grass` -> dirt, hand-harvestable (harvest level 0).
        let out = drops(network_id("grass_block"), &BreakTool::HAND, 1);
        assert_eq!(item_name(&out[0]), "minecraft:dirt");

        // `Clay` -> four clay balls, shovel family (level 0).
        let out = drops(network_id("clay"), &BreakTool::HAND, 1);
        assert_eq!(item_name(&out[0]), "minecraft:clay_ball");
        assert_eq!(out[0].count, 4);

        // `Bookshelf` -> three books.
        let out = drops(network_id("bookshelf"), &BreakTool::HAND, 1);
        assert_eq!(item_name(&out[0]), "minecraft:book");
        assert_eq!(out[0].count, 3);

        // `Gravel` -> itself or flint, never both.
        let out = drops(network_id("gravel"), &BreakTool::HAND, 1);
        assert_eq!(out.len(), 1);
        assert!(matches!(
            item_name(&out[0]),
            "minecraft:gravel" | "minecraft:flint"
        ));
    }

    #[test]
    fn silk_touch_keeps_the_block_itself() {
        let mut tool = tool("minecraft:diamond_pickaxe");
        tool.silk_touch = true;
        let out = drops(network_id("stone"), &tool, 5);
        assert_eq!(item_name(&out[0]), "minecraft:stone");

        // Glass only drops with silk touch.
        assert!(drops(network_id("glass"), &BreakTool::HAND, 5).is_empty());
        let out = drops(network_id("glass"), &tool, 5);
        assert_eq!(item_name(&out[0]), "minecraft:glass");
    }

    #[test]
    fn leaves_keep_themselves_with_shears_only() {
        let shears = tool("minecraft:shears");
        let out = drops(network_id("oak_leaves"), &shears, 2);
        assert_eq!(out.len(), 1);
        assert_eq!(item_name(&out[0]), "minecraft:oak_leaves");

        // Without shears the block leaves a sapling / stick / apple roll: the
        // only entries that can appear are those three families.
        for seed in 0..40 {
            for stack in drops(network_id("oak_leaves"), &BreakTool::HAND, seed) {
                assert!(
                    matches!(
                        item_name(&stack),
                        "minecraft:oak_sapling" | "minecraft:stick" | "minecraft:apple"
                    ),
                    "unexpected leaves drop {}",
                    item_name(&stack)
                );
            }
        }
    }

    #[test]
    fn unbreakable_blocks_never_drop() {
        assert!(drops(network_id("bedrock"), &BreakTool::HARVESTING, 1).is_empty());
        assert!(drops(AIR, &BreakTool::HARVESTING, 1).is_empty());
    }

    #[test]
    fn the_java_harvest_tool_gets_the_correct_tool_drops() {
        let stone = drops(network_id("stone"), &BreakTool::HARVESTING, 9);
        assert_eq!(item_name(&stone[0]), "minecraft:cobblestone");
        let diamond = drops(network_id("diamond_ore"), &BreakTool::HARVESTING, 9);
        assert_eq!(item_name(&diamond[0]), "minecraft:diamond");
    }
}
