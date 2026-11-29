//! Break info per block, port of PocketMine `BlockBreakInfo`.
//!
//! PM `BlockBreakInfo::getBreakTime` computes
//! `hardness * (isToolCompatible ? 1.5 : 5.0)`. These `seconds` are the bare
//! hand values: the dig handler still uses them for every tool, while the drop
//! tables ([`crate::block_drops`]) do resolve the held [`BreakTool`].
//!
//! Only the blocks the generator emits have real values; hashed ids outside
//! that set fall back to stone, a limitation shared with the dig handler.
//!
//! [`BreakTool`] is the `Item` side of the same contract
//! (`BlockBreakInfo::isToolCompatible($item)`), which [`crate::block_drops`]
//! uses to decide between `getDropsForCompatibleTool()` and
//! `getDropsForIncompatibleTool()`.

use bedrock_protocol::ItemStack;

/// `BlockToolType` (`pocketmine\block\utils\BlockToolType`): the tool families
/// a block can require, combined as bit flags.
pub mod tool_type {
    pub const NONE: u16 = 0;
    pub const SWORD: u16 = 1 << 0;
    pub const SHOVEL: u16 = 1 << 1;
    pub const PICKAXE: u16 = 1 << 2;
    pub const AXE: u16 = 1 << 3;
    pub const SHEARS: u16 = 1 << 4;
    pub const HOE: u16 = 1 << 5;
}

/// The item in the breaker's hand as `BlockBreakInfo::isToolCompatible()` sees
/// it: `Item::getBlockToolType()`, `Item::getBlockToolHarvestLevel()` and the
/// SILK_TOUCH / FORTUNE levels of its enchantments.
///
/// This port's `ItemStack` carries no enchantment model, so
/// [`BreakTool::from_item`] resolves `silk_touch: false` and `fortune: 0`.
/// Both fields are honoured by [`crate::block_drops`], so enchanted tools work
/// as soon as the inventory can report them (and for plugin-driven breaks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BreakTool {
    /// `Item::getBlockToolType()` bit mask.
    pub tool_type: u16,
    /// `Item::getBlockToolHarvestLevel()`.
    pub harvest_level: i32,
    /// `Item::hasEnchantment(VanillaEnchantments::SILK_TOUCH())`.
    pub silk_touch: bool,
    /// `Item::getEnchantmentLevel(VanillaEnchantments::FORTUNE())`.
    pub fortune: u8,
}

impl BreakTool {
    /// A bare hand: `Block::getDrops()` with no item. Blocks whose
    /// `toolHarvestLevel` is `0` still drop (PM `isToolCompatible` returns true
    /// for them); tool-required blocks (stone family, ores) do not.
    pub const HAND: Self = Self {
        tool_type: tool_type::NONE,
        harvest_level: 0,
        silk_touch: false,
        fortune: 0,
    };

    /// A tool that harvests every family at the highest tier, without
    /// enchantments. The Java bridge does not model the survival inventory, so
    /// its breaks resolve as "correct tool" instead of dropping nothing from
    /// stone and ores.
    pub const HARVESTING: Self = Self {
        tool_type: tool_type::SWORD
            | tool_type::SHOVEL
            | tool_type::PICKAXE
            | tool_type::AXE
            | tool_type::SHEARS
            | tool_type::HOE,
        harvest_level: 4,
        silk_touch: false,
        fortune: 0,
    };

    /// `Item::getBlockToolType()` + `Item::getBlockToolHarvestLevel()` for the
    /// tools this server can hand out (Bedrock item names from
    /// `data/item_ids.txt`). Anything else is a bare hand.
    pub fn from_item(item: &ItemStack) -> Self {
        let Some(name) = crate::inventory::item_canonical_name(item.network_id) else {
            return Self::HAND;
        };
        let bare = name.strip_prefix("minecraft:").unwrap_or(name);
        let (tool_type, harvest_level) = match bare {
            "wooden_pickaxe" | "golden_pickaxe" => (tool_type::PICKAXE, 0),
            "stone_pickaxe" => (tool_type::PICKAXE, 1),
            "iron_pickaxe" => (tool_type::PICKAXE, 2),
            "diamond_pickaxe" => (tool_type::PICKAXE, 3),
            "netherite_pickaxe" => (tool_type::PICKAXE, 4),
            "wooden_axe" | "golden_axe" => (tool_type::AXE, 0),
            "stone_axe" => (tool_type::AXE, 1),
            "iron_axe" => (tool_type::AXE, 2),
            "diamond_axe" => (tool_type::AXE, 3),
            "netherite_axe" => (tool_type::AXE, 4),
            "wooden_shovel" | "golden_shovel" => (tool_type::SHOVEL, 0),
            "stone_shovel" => (tool_type::SHOVEL, 1),
            "iron_shovel" => (tool_type::SHOVEL, 2),
            "diamond_shovel" => (tool_type::SHOVEL, 3),
            "netherite_shovel" => (tool_type::SHOVEL, 4),
            "wooden_hoe" | "golden_hoe" => (tool_type::HOE, 0),
            "stone_hoe" => (tool_type::HOE, 1),
            "iron_hoe" => (tool_type::HOE, 2),
            "diamond_hoe" => (tool_type::HOE, 3),
            "netherite_hoe" => (tool_type::HOE, 4),
            "shears" => (tool_type::SHEARS, 0),
            other if other.ends_with("_sword") => (tool_type::SWORD, 0),
            _ => return Self::HAND,
        };
        Self {
            tool_type,
            harvest_level,
            silk_touch: false,
            fortune: 0,
        }
    }
}

/// The `BlockBreakInfo` fields the plugin API exposes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreakInfo {
    /// Seconds to break with an empty hand.
    pub seconds: f32,
    /// `BlockBreakInfo::getHardness()`.
    pub hardness: f32,
    /// `isToolCompatible()` with an empty hand (`toolHarvestLevel === 0`).
    pub bare_hand_compatible: bool,
    /// `breaksInstantly()`: hardness `0` (tall grass, flowers, snow layer).
    pub instant: bool,
}

/// `None` when `isBreakable()` is false (air, bedrock, water).
pub fn break_info(block_id: u32) -> Option<BreakInfo> {
    let hardness = crate::survival::block_hardness(block_id)?;
    let name = bedrock_world::block_states::state_name(block_id)?;
    let bare_hand_compatible = crate::block_drops::is_speed_compatible(name, &BreakTool::HAND);
    let seconds = if hardness <= 0.0 {
        0.0
    } else if bare_hand_compatible {
        hardness * 1.5
    } else {
        hardness * 5.0
    };
    Some(BreakInfo {
        seconds,
        hardness,
        bare_hand_compatible,
        instant: hardness <= 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stone_hand_and_unbreakable_blocks() {
        let stone = break_info(bedrock_world::block_id::STONE).expect("stone breaks");
        assert_eq!(stone.hardness, 1.5);
        assert!(!stone.bare_hand_compatible);
        assert_eq!(stone.seconds, 7.5);
        assert!(!stone.instant);

        let dirt = break_info(bedrock_world::block_id::DIRT).expect("dirt breaks");
        assert_eq!(dirt.seconds, 0.75);

        let grass = break_info(bedrock_world::block_id::SHORT_GRASS).expect("grass breaks");
        assert!(grass.instant);

        assert!(break_info(bedrock_world::block_id::AIR).is_none());
        assert!(break_info(bedrock_world::block_id::BEDROCK).is_none());
    }
}
