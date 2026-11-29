//! Crafting system: port of PocketMine's `src/crafting/` (Axolotl) to Rust.
//!
//! Covers `CraftingManager` (shaped/shapeless/furnace/brewing/potion-type
//! recipes), `RecipeIngredient` (`Exact` / `MetaWildcard` / `TagWildcard`),
//! `ShapedRecipe` / `ShapelessRecipe`, `CraftingGrid` (2x2 player crafting and
//! 3x3 crafting-table) and the ItemStackRequest engine (Take/Place/Swap/
//! Drop/Destroy/CreativeCreate/CraftRecipe).
//!
//! Recipes are loaded from the Bedrock recipe JSON in `data/recipes/`
//! (`shaped_crafting.json`, `shaped_crafting_asymmetric.json`,
//! `shapeless_crafting.json`, `potion_type.json`,
//! `potion_container_change.json`) plus `data/item_tags.json` for tags.
//! Item names are resolved through the classic numeric-id registry
//! (`inventory::item_network_id`): entries for data-driven items the registry
//! does not know are skipped (counted in `skipped_unknown`).
//!
//! `meta: 32767` in the JSON is PocketMine's `MetaWildcard` marker. Block
//! states (`block_states` base64) are not decoded: result stacks keep
//! `meta: 0` and `block_runtime_id: 0`, which matches how this server already
//! models block items in `ItemStack`.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use bedrock_protocol::ItemStack;
use serde_json::Value;

use crate::inventory::{
    item_network_id, max_stack_size, PlayerInventory, WINDOW_ID_ANVIL, WINDOW_ID_ARMOR,
    WINDOW_ID_CRAFT_BIG, WINDOW_ID_CRAFT_SMALL, WINDOW_ID_CURSOR, WINDOW_ID_INVENTORY,
    WINDOW_ID_OFFHAND,
};

/// PocketMine `CraftingGrid::SIZE_SMALL` (player 2x2 crafting).
pub const SIZE_SMALL: usize = 2;
/// PocketMine `CraftingGrid::SIZE_BIG` (crafting table 3x3).
pub const SIZE_BIG: usize = 3;
/// `meta: 32767` marks a `MetaWildcard` ingredient in Bedrock recipe JSON.
pub const META_WILDCARD: u32 = 32767;

/// PocketMine `CraftingDataCache::RECIPE_ID_OFFSET`: the client rejects
/// recipes with network id 0, so every wire recipe id is `index + 1` and the
/// `ItemStackRequestExecutor::beginCrafting` lookup is
/// `recipeIndex = recipeId - RECIPE_ID_OFFSET`.
pub const RECIPE_ID_OFFSET: u32 = 1;
/// PocketMine `ItemStackRequestExecutor::beginCrafting`: repetitions must be
/// in `1..=256` (a `Byte` on the wire is hard-limited to 256).
pub const MAX_CRAFT_REPETITIONS: u32 = 256;

/// One crafting ingredient, port of `RecipeIngredient`:
/// `Exact` matches one id + meta, `MetaWildcard` one id with any meta and
/// `TagWildcard` any item in a tag (`data/item_tags.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipeIngredient {
    Exact { network_id: i16, meta: u32 },
    MetaWildcard { network_id: i16 },
    TagWildcard { tag: String },
}

impl RecipeIngredient {
    pub fn matches(&self, item: &ItemStack, tags: &HashMap<String, HashSet<i16>>) -> bool {
        if item.is_empty() {
            return false;
        }
        match self {
            Self::Exact { network_id, meta } => {
                item.network_id == *network_id && item.meta == *meta
            }
            Self::MetaWildcard { network_id } => item.network_id == *network_id,
            Self::TagWildcard { tag } => tags
                .get(tag)
                .map(|ids| ids.contains(&item.network_id))
                .unwrap_or(false),
        }
    }
}

/// Shaped recipe: grid rows as `A`/`B`.. letters or `None` for empty cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedRecipe {
    pub id: String,
    pub shape: Vec<Vec<Option<RecipeIngredient>>>,
    pub result: ItemStack,
    pub priority: i32,
}

/// Shapeless recipe: the multiset of ingredients, order irrelevant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapelessRecipe {
    pub id: String,
    pub ingredients: Vec<RecipeIngredient>,
    pub result: ItemStack,
    pub priority: i32,
}

/// Furnace (smelting) recipe, from `shapeless_crafting.json` with
/// `block: furnace|blast_furnace|smoker|campfire`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FurnaceRecipe {
    pub id: String,
    pub block: String,
    pub input: RecipeIngredient,
    pub output: ItemStack,
}

/// Brewing recipe (`PotionTypeRecipe`): `input` potion + `ingredient` -> `output`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrewingRecipe {
    pub input: RecipeIngredient,
    pub ingredient: RecipeIngredient,
    pub output: ItemStack,
}

/// One recipe resolved by wire network id (see
/// [`CraftingManager::recipe_by_network_id`]): the shared input list lets
/// the `CraftRecipe` engine consume ingredients without re-deciding the
/// recipe kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CraftingRecipeKind {
    Shaped(ShapedRecipe),
    Shapeless(ShapelessRecipe),
    Furnace(FurnaceRecipe),
}

impl CraftingRecipeKind {
    pub fn result(&self) -> ItemStack {
        match self {
            Self::Shaped(recipe) => recipe.result.clone(),
            Self::Shapeless(recipe) => recipe.result.clone(),
            Self::Furnace(recipe) => recipe.output.clone(),
        }
    }

    /// Every ingredient the recipe consumes once per repetition.
    pub fn ingredients(&self) -> Vec<RecipeIngredient> {
        match self {
            Self::Shaped(recipe) => recipe
                .shape
                .iter()
                .flatten()
                .filter_map(|cell| cell.clone())
                .collect(),
            Self::Shapeless(recipe) => recipe.ingredients.clone(),
            Self::Furnace(recipe) => vec![recipe.input.clone()],
        }
    }
}

/// Result of a craft attempt: the matched recipe's output plus the number of
/// input items consumed from every non-empty grid slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftOutcome {
    pub result: ItemStack,
    pub consume: u16,
}

/// Crafting grid of PocketMine: `SIZE_SMALL` (2x2) or `SIZE_BIG` (3x3),
/// row-major slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftingGrid {
    pub size: usize,
    pub slots: Vec<ItemStack>,
}

impl CraftingGrid {
    pub fn new(size: usize) -> Self {
        Self { size, slots: vec![ItemStack::empty(); size * size] }
    }

    pub fn small() -> Self {
        Self::new(SIZE_SMALL)
    }

    pub fn big() -> Self {
        Self::new(SIZE_BIG)
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(ItemStack::is_empty)
    }

    /// Bounding box of the non-empty slots (PocketMine trims empty borders so
    /// a recipe can be placed anywhere in the grid).
    fn crop_bounds(&self) -> Option<(usize, usize, usize, usize)> {
        let mut min_x = self.size;
        let mut min_y = self.size;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut any = false;
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.is_empty() {
                continue;
            }
            any = true;
            let x = index % self.size;
            let y = index / self.size;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        any.then_some((min_x, min_y, max_x, max_y))
    }

    pub fn matches_shaped(
        &self,
        recipe: &ShapedRecipe,
        tags: &HashMap<String, HashSet<i16>>,
    ) -> Option<CraftOutcome> {
        if recipe.shape.is_empty() || recipe.shape.iter().all(|row| row.iter().all(|c| c.is_none())) {
            return None;
        }
        let (min_x, min_y, max_x, max_y) = self.crop_bounds()?;
        let (width, height) = (max_x - min_x + 1, max_y - min_y + 1);
        let shape_h = recipe.shape.len();
        let shape_w = recipe.shape.first().map(|row| row.len()).unwrap_or(0);
        if width != shape_w || height != shape_h {
            return None;
        }
        // PocketMine `ShapedRecipe::matchesCraftingGrid` accepts both the
        // direct orientation and the horizontally mirrored one (an asymmetric
        // shape placed left-to-right or right-to-left is the same craft).
        if !self.match_shaped_cells(recipe, tags, min_x, min_y, false)
            && !self.match_shaped_cells(recipe, tags, min_x, min_y, true)
        {
            return None;
        }
        // Cropping guarantees no stray items outside the box; count consumed
        // from the 1-per-slot rule PocketMine crafting uses.
        let consume = self.slots.iter().filter(|s| !s.is_empty()).count() as u16;
        Some(CraftOutcome { result: recipe.result.clone(), consume })
    }

    /// PocketMine `ShapedRecipe::matchInputMap`: a `None` recipe cell (space)
    /// must be empty in the (cropped) grid, otherwise the recipe ingredient
    /// must `accepts` the grid item. `reverse` mirrors columns, exactly like
    /// `$grid->getIngredient($reverse ? $width - $x - 1 : $x, $y)`.
    fn match_shaped_cells(
        &self,
        recipe: &ShapedRecipe,
        tags: &HashMap<String, HashSet<i16>>,
        min_x: usize,
        min_y: usize,
        reverse: bool,
    ) -> bool {
        let width = recipe.shape.first().map(|row| row.len()).unwrap_or(0);
        for (row, expected_row) in recipe.shape.iter().enumerate() {
            for (col, expected) in expected_row.iter().enumerate() {
                let grid_col = if reverse { width - col - 1 } else { col };
                let grid_item = &self.slots[(min_y + row) * self.size + (min_x + grid_col)];
                match expected {
                    None => {
                        if !grid_item.is_empty() {
                            return false;
                        }
                    }
                    Some(ingredient) => {
                        if !ingredient.matches(grid_item, tags) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    pub fn matches_shapeless(
        &self,
        recipe: &ShapelessRecipe,
        tags: &HashMap<String, HashSet<i16>>,
    ) -> Option<CraftOutcome> {
        let items: Vec<&ItemStack> =
            self.slots.iter().filter(|slot| !slot.is_empty()).collect();
        if items.is_empty() || items.len() != recipe.ingredients.len() {
            return None;
        }
        let mut remaining: Vec<bool> = vec![false; items.len()];
        for ingredient in &recipe.ingredients {
            let mut matched = None;
            for (index, candidate) in items.iter().enumerate() {
                if remaining[index] {
                    continue;
                }
                if ingredient.matches(candidate, tags) {
                    matched = Some(index);
                    break;
                }
            }
            match matched {
                Some(index) => remaining[index] = true,
                None => return None,
            }
        }
        Some(CraftOutcome {
            result: recipe.result.clone(),
            consume: items.len() as u16,
        })
    }
}

/// Registry of every craftable recipe, built once from `data/recipes/`.
#[derive(Debug, Clone, Default)]
pub struct CraftingManager {
    pub shaped: Vec<ShapedRecipe>,
    pub shapeless: Vec<ShapelessRecipe>,
    pub furnace: Vec<FurnaceRecipe>,
    pub brewing: Vec<BrewingRecipe>,
    pub potion_container: Vec<BrewingRecipe>,
    pub tags: HashMap<String, HashSet<i16>>,
    /// Recipes skipped because an item name is data-driven and has no
    /// numeric network id in this protocol.
    pub skipped_unknown: usize,
    /// Numeric network id -> canonical item string id, recorded for every
    /// ingredient/output name resolved from the recipe JSON in `build`.
    /// `CraftingDataPacket` descriptors are string based
    /// (`StringIdMetaItemDescriptor`), so the wire builder uses this map
    /// (mirrors Axolotl's `ItemTypeDictionary::fromIntId`).
    pub item_names: HashMap<i16, String>,
    /// All entries, including crafting-table ones, for `CraftingDataPacket`.
    pub total_entries: usize,
}

fn parse_ingredient(
    value: &Value,
    names: &mut HashMap<i16, String>,
) -> Option<RecipeIngredient> {
    if let Some(tag) = value.get("tag").and_then(Value::as_str) {
        return Some(RecipeIngredient::TagWildcard { tag: tag.to_string() });
    }
    let name = value.get("name").and_then(Value::as_str)?;
    let network_id = item_network_id(name)?;
    names.entry(network_id).or_insert_with(|| name.to_string());
    let meta = value.get("meta").and_then(Value::as_u64).unwrap_or(0) as u32;
    if meta == META_WILDCARD {
        Some(RecipeIngredient::MetaWildcard { network_id })
    } else {
        Some(RecipeIngredient::Exact { network_id, meta })
    }
}

/// Parses one recipe/creative JSON entry into an `ItemStack`. `block_states`
/// (base64 NBT) and `nbt` fields are ignored: the stack keeps `meta` as given
/// and `block_runtime_id: 0`, which for creative emission is exactly why the
/// `generated` 0x91 wire is disabled (see `creative_items`).
fn parse_item_stack(
    value: &Value,
    names: &mut HashMap<i16, String>,
) -> Option<ItemStack> {
    let name = value.as_str().or_else(|| value.get("name").and_then(Value::as_str))?;
    let network_id = item_network_id(name)?;
    names.entry(network_id).or_insert_with(|| name.to_string());
    let count = value
        .get("count")
        .and_then(Value::as_u64)
        .unwrap_or(1) as u16;
    let meta = value.get("meta").and_then(Value::as_u64).unwrap_or(0) as u32;
    Some(ItemStack { network_id, count, meta, ..ItemStack::empty() })
}

/// Wire recipe id for one loaded entry. The `#<index>` suffix is kept so
/// `CraftingManager::recipe_by_id` can map a client craft request onto one
/// concrete entry. (Axolotl uses random UUIDs as wire recipe ids instead;
/// its network-id offset of 1 is applied by the wire builder in
/// `session.rs`, matching `CraftingDataCache::RECIPE_ID_OFFSET`.)
fn recipe_id(name: &str, index: usize) -> String {
    format!("{name}#{index}")
}

impl CraftingManager {
    /// Builds the manager from the embedded Bedrock recipe JSON.
    pub fn build() -> Self {
        let mut manager = Self::default();

        // Item tags (`data/item_tags.json`): name (without `minecraft:` in the
        // JSON keys of this capture) -> network ids.
        let tags: Value = serde_json::from_str(include_str!("../../../data/item_tags.json"))
            .unwrap_or(Value::Array(Vec::new()));
        let mut raw_tags: HashMap<String, Vec<String>> = HashMap::new();
        if let Some(map) = tags.as_object() {
            for (key, values) in map {
                let tag = if let Some(stripped) = key.strip_prefix("minecraft:") {
                    format!("minecraft:{stripped}")
                } else {
                    key.clone()
                };
                let names: Vec<String> = values
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                raw_tags.insert(tag, names);
            }
        }
        for (tag, names) in &raw_tags {
            let ids: HashSet<i16> = names.iter().filter_map(|n| item_network_id(n)).collect();
            manager.tags.insert(tag.clone(), ids);
        }

        fn load_shaped(
            manager: &mut CraftingManager,
            source: &str,
            offset: usize,
        ) {
            let entries: Vec<Value> =
                serde_json::from_str(source).unwrap_or_default();
            for (index, entry) in entries.into_iter().enumerate() {
                let block = entry.get("block").and_then(Value::as_str).unwrap_or("");
                if block != "crafting_table" {
                    continue;
                }
                manager.total_entries += 1;
                let priority = entry.get("priority").and_then(Value::as_i64).unwrap_or(0) as i32;
                let result_value = entry.get("output").and_then(|v| v.as_array()).and_then(|a| a.first());
                let Some(result) = result_value
                    .and_then(|v| parse_item_stack(v, &mut manager.item_names))
                else {
                    manager.skipped_unknown += 1;
                    continue;
                };
                let inputs = entry.get("input").and_then(Value::as_object).cloned().unwrap_or_default();
                let shape_rows: Vec<&str> = entry
                    .get("shape")
                    .and_then(Value::as_array)
                    .map(|rows| rows.iter().filter_map(|v| v.as_str()).collect())
                    .unwrap_or_default();
                let mut shape: Vec<Vec<Option<RecipeIngredient>>> = Vec::new();
                let mut unknown = false;
                // Trim trailing empty borders exactly like the JSON does:
                // rows/cols that are all spaces are dropped.
                let width = shape_rows.iter().map(|row| row.chars().count()).max().unwrap_or(0);
                let grid: Vec<Vec<char>> = shape_rows
                    .iter()
                    .map(|row| {
                        let mut chars: Vec<char> = row.chars().collect();
                        chars.resize(width, ' ');
                        chars
                    })
                    .collect();
                let mut min_row = grid.len();
                let mut max_row = 0usize;
                let mut min_col = width;
                let mut max_col = 0usize;
                let mut any = false;
                for (row, line) in grid.iter().enumerate() {
                    for (col, ch) in line.iter().enumerate() {
                        if *ch != ' ' {
                            any = true;
                            min_row = min_row.min(row);
                            max_row = max_row.max(row);
                            min_col = min_col.min(col);
                            max_col = max_col.max(col);
                        }
                    }
                }
                if !any {
                    manager.skipped_unknown += 1;
                    continue;
                }
                for row in min_row..=max_row {
                    let mut out_row = Vec::new();
                    for col in min_col..=max_col {
                        let ch = grid[row][col];
                        if ch == ' ' {
                            out_row.push(None);
                        } else {
                            let key = ch.to_string();
                            let Some(parsed) = inputs
                                .get(&key)
                                .and_then(|v| parse_ingredient(v, &mut manager.item_names))
                            else {
                                unknown = true;
                                break;
                            };
                            out_row.push(Some(parsed));
                        }
                    }
                    if unknown {
                        break;
                    }
                    shape.push(out_row);
                }
                if unknown {
                    manager.skipped_unknown += 1;
                    continue;
                }
                let name = format!(
                    "minecraft:{}",
                    result_name(&entry)
                );
                manager.shaped.push(ShapedRecipe {
                    id: recipe_id(&name, offset + index),
                    shape,
                    result,
                    priority,
                });
            }
        }

        load_shaped(&mut manager, include_str!("../../../data/recipes/shaped_crafting.json"), 0);
        load_shaped(
            &mut manager,
            include_str!("../../../data/recipes/shaped_crafting_asymmetric.json"),
            100_000,
        );

        // Shapeless + furnace: `shapeless_crafting.json`.
        let entries: Vec<Value> = serde_json::from_str(
            include_str!("../../../data/recipes/shapeless_crafting.json"),
        )
        .unwrap_or_default();
        for (index, entry) in entries.into_iter().enumerate() {
            let block = entry.get("block").and_then(Value::as_str).unwrap_or("");
            match block {
                "crafting_table" => {
                    manager.total_entries += 1;
                    let result_value = entry
                        .get("output")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first());
                    let Some(result) = result_value
                        .and_then(|v| parse_item_stack(v, &mut manager.item_names))
                    else {
                        manager.skipped_unknown += 1;
                        continue;
                    };
                    let Some(inputs) = entry.get("input").and_then(Value::as_array) else {
                        manager.skipped_unknown += 1;
                        continue;
                    };
                    let mut ingredients = Vec::new();
                    let mut unknown = false;
                    for input in inputs {
                        match parse_ingredient(input, &mut manager.item_names) {
                            Some(parsed) => ingredients.push(parsed),
                            None => {
                                unknown = true;
                                break;
                            }
                        }
                    }
                    if unknown {
                        manager.skipped_unknown += 1;
                        continue;
                    }
                    let priority = entry.get("priority").and_then(Value::as_i64).unwrap_or(0) as i32;
                    manager.shapeless.push(ShapelessRecipe {
                        id: recipe_id(&result_name(&entry), index),
                        ingredients,
                        result,
                        priority,
                    });
                }
                "furnace" | "blast_furnace" | "smoker" | "campfire" | "soul_campfire" => {
                    manager.total_entries += 1;
                    let Some(input) = entry
                        .get("input")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|v| parse_ingredient(v, &mut manager.item_names))
                    else {
                        manager.skipped_unknown += 1;
                        continue;
                    };
                    let Some(output) = entry
                        .get("output")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|v| parse_item_stack(v, &mut manager.item_names))
                    else {
                        manager.skipped_unknown += 1;
                        continue;
                    };
                    manager.furnace.push(FurnaceRecipe {
                        id: recipe_id(
                            &format!("furnace_{}", result_name(&entry)),
                            index,
                        ),
                        block: block.to_string(),
                        input,
                        output,
                    });
                }
                _ => {}
            }
        }

        // Brewing (`potion_type.json`) and potion container changes.
        let brewing: Vec<Value> = serde_json::from_str(
            include_str!("../../../data/recipes/potion_type.json"),
        )
        .unwrap_or_default();
        for entry in brewing.into_iter() {
            manager.total_entries += 1;
            if let (Some(input), Some(ingredient), Some(output)) = (
                entry
                    .get("input")
                    .and_then(|v| parse_ingredient(v, &mut manager.item_names)),
                entry
                    .get("ingredient")
                    .and_then(|v| parse_ingredient(v, &mut manager.item_names)),
                entry
                    .get("output")
                    .and_then(|v| parse_item_stack(v, &mut manager.item_names)),
            ) {
                manager.brewing.push(BrewingRecipe { input, ingredient, output });
            } else {
                manager.skipped_unknown += 1;
            }
        }
        let container: Vec<Value> = serde_json::from_str(
            include_str!("../../../data/recipes/potion_container_change.json"),
        )
        .unwrap_or_default();
        for entry in container.into_iter() {
            // `input_item_name`/`output_item_name` are plain names without meta.
            // PocketMine `PotionContainerChangeRecipe` matches the input by
            // item *type* only (meta is carried into the output), so the
            // stored input is a `MetaWildcard`, not an `Exact` meta-0 match
            // that would reject every real potion (meta != 0).
            let stack_of = |key: &str| -> Option<ItemStack> {
                let name = entry.get(key).and_then(Value::as_str)?;
                let network_id = item_network_id(name)?;
                Some(ItemStack { network_id, count: 1, meta: 0, ..ItemStack::empty() })
            };
            let input_name = entry.get("input_item_name").and_then(Value::as_str).unwrap_or("");
            let input = item_network_id(input_name).map(|network_id| RecipeIngredient::MetaWildcard {
                network_id,
            });
            let ingredient_name = entry
                .get("ingredient")
                .and_then(|v| {
                    v.as_str()
                        .or_else(|| v.get("name").and_then(Value::as_str))
                })
                .unwrap_or("");
            let ingredient = crate::crafting::ingredient_from_name(ingredient_name);
            if let (Some(input), Some(ingredient), Some(output)) = (
                input,
                ingredient,
                stack_of("output_item_name"),
            ) {
                manager.potion_container.push(BrewingRecipe { input, ingredient, output });
            } else {
                manager.skipped_unknown += 1;
            }
        }

        // PocketMine sorts by priority descending, so a specific recipe wins
        // over a generic one (e.g. a named tool over a tag fallback). These
        // priorities are server-side only: on the wire Axolotl's
        // `CraftingDataCache::buildCraftingDataCache` always sends the
        // constant 50 for shaped/shapeless (incl. furnace) recipes, and the
        // wire builder in `session.rs` mirrors that.
        manager.shaped.sort_by_key(|r| std::cmp::Reverse(r.priority));
        manager.shapeless.sort_by_key(|r| std::cmp::Reverse(r.priority));
        manager
    }

    /// Finds a shaped recipe matching a grid of `size` (2 or 3).
    pub fn find_shaped(&self, grid: &CraftingGrid) -> Option<&ShapedRecipe> {
        self.shaped.iter().find(|recipe| grid.matches_shaped(recipe, &self.tags).is_some())
    }

    /// Finds a shapeless recipe matching a grid of `size` (2 or 3).
    pub fn find_shapeless(&self, grid: &CraftingGrid) -> Option<&ShapelessRecipe> {
        self.shapeless
            .iter()
            .find(|recipe| grid.matches_shapeless(recipe, &self.tags).is_some())
    }

    /// `CraftingManager::getShapedRecipes()`.
    pub fn shaped_recipes(&self) -> &[ShapedRecipe] {
        &self.shaped
    }

    /// `CraftingManager::getShapelessRecipes()`.
    pub fn shapeless_recipes(&self) -> &[ShapelessRecipe] {
        &self.shapeless
    }

    /// Furnace recipes, one per `FurnaceRecipeManager` entry.
    pub fn furnace_recipes(&self) -> &[FurnaceRecipe] {
        &self.furnace
    }

    /// Crafts from a grid: shaped wins over shapeless, like BDS.
    /// `CraftingManager::matchRecipe()` including the recipes plugins
    /// registered at runtime (`register_shaped_recipe` /
    /// `register_shapeless_recipe`). Plugin recipes are consulted newest
    /// first, so a later registration wins over both vanilla data and an
    /// earlier plugin recipe with the same shape, mirroring PocketMine's
    /// "plugin recipes are appended to the same bucket" behaviour.
    pub fn craft_from_grid_with_dynamic(&self, grid: &CraftingGrid) -> Option<CraftOutcome> {
        for kind in dynamic_recipes().iter().rev() {
            match kind {
                CraftingRecipeKind::Shaped(recipe) => {
                    if let Some(outcome) = grid.matches_shaped(recipe, &self.tags) {
                        return Some(outcome);
                    }
                }
                CraftingRecipeKind::Shapeless(recipe) => {
                    if let Some(outcome) = grid.matches_shapeless(recipe, &self.tags) {
                        return Some(outcome);
                    }
                }
                CraftingRecipeKind::Furnace(_) => {}
            }
        }
        self.craft_from_grid(grid)
    }

    pub fn craft_from_grid(&self, grid: &CraftingGrid) -> Option<CraftOutcome> {
        if let Some(recipe) = self.find_shaped(grid) {
            return grid.matches_shaped(recipe, &self.tags);
        }
        if let Some(recipe) = self.find_shapeless(grid) {
            return grid.matches_shapeless(recipe, &self.tags);
        }
        None
    }

    /// Finds a furnace recipe for one input item in the `furnace` block.
    /// PocketMine keeps one manager per `FurnaceType`, so a smoker-only
    /// input must not smelt in a plain furnace; `find_furnace_for` with the
    /// block name is the precise lookup. This helper prefers the plain
    /// `furnace` block and only falls back to any matching block so old
    /// callers that smelt in any furnace keep working.
    pub fn find_furnace(&self, item: &ItemStack) -> Option<&FurnaceRecipe> {
        self.find_furnace_for("furnace", item).or_else(|| {
            self.furnace.iter().find(|recipe| recipe.input.matches(item, &self.tags))
        })
    }

    /// Finds a furnace recipe for one input item, restricted to one block
    /// (`furnace` / `blast_furnace` / `smoker` / `campfire` /
    /// `soul_campfire`), like PocketMine's per-type
    /// `FurnaceRecipeManager::match`.
    pub fn find_furnace_for(&self, block: &str, item: &ItemStack) -> Option<&FurnaceRecipe> {
        self.furnace
            .iter()
            .filter(|recipe| recipe.block == block)
            .find(|recipe| recipe.input.matches(item, &self.tags))
    }

    /// Cook duration in ticks of one furnace block, from
    /// PocketMine `FurnaceType` metadata (FURNACE 200, BLAST_FURNACE 100,
    /// SMOKER 100, CAMPFIRE/SOUL_CAMPFIRE 600).
    pub fn furnace_cook_ticks(block: &str) -> u32 {
        match block {
            "furnace" => 200,
            "blast_furnace" | "smoker" => 100,
            "campfire" | "soul_campfire" => 600,
            _ => 200,
        }
    }

    /// Finds a brewing recipe for a potion + ingredient pair (potion-type
    /// recipes only; see [`CraftingManager::brewing_result`] for the
    /// container-change priority PocketMine uses).
    pub fn find_brewing(&self, input: &ItemStack, ingredient: &ItemStack) -> Option<&BrewingRecipe> {
        self.brewing.iter().find(|recipe| {
            recipe.input.matches(input, &self.tags)
                && recipe.ingredient.matches(ingredient, &self.tags)
        })
    }

    /// Brewing result for a potion + ingredient pair, in PocketMine
    /// `CraftingManager::matchBrewingRecipe` order: container-change
    /// recipes first, then potion-type recipes. A container-change recipe
    /// keeps the input potion's meta (`getResultFor` re-serializes the input
    /// type with its meta), so the output meta is the input meta.
    pub fn brewing_result(&self, input: &ItemStack, ingredient: &ItemStack) -> Option<ItemStack> {
        for recipe in &self.potion_container {
            if recipe.ingredient.matches(ingredient, &self.tags)
                && recipe.input.matches(input, &self.tags)
            {
                let mut output = recipe.output.clone();
                output.meta = input.meta;
                return Some(output);
            }
        }
        self.brewing.iter().find_map(|recipe| {
            if recipe.input.matches(input, &self.tags)
                && recipe.ingredient.matches(ingredient, &self.tags)
            {
                Some(recipe.output.clone())
            } else {
                None
            }
        })
    }

    /// Finds a recipe by its wire network id, the exact lookup
    /// PocketMine's `beginCrafting` performs (`recipeId - RECIPE_ID_OFFSET`
    /// into `getCraftingRecipeIndex`). This server serializes the recipe
    /// book as shaped, then shapeless, then furnace recipes (see
    /// `PlayerSession::generated_crafting_data_wire`), so ids are assigned
    /// in that order starting at 1. PocketMine instead registers shapeless
    /// recipes before shaped ones; its ids therefore differ from these, but
    /// relative `id - 1` indexing and the furnace `recipeNetId++` tail match.
    pub fn recipe_by_network_id(&self, network_id: u32) -> Option<CraftingRecipeKind> {
        let index = (network_id.checked_sub(RECIPE_ID_OFFSET)?) as usize;
        let shaped_len = self.shaped.len();
        if index < shaped_len {
            return Some(CraftingRecipeKind::Shaped(self.shaped[index].clone()));
        }
        let shapeless_index = index - shaped_len;
        if shapeless_index < self.shapeless.len() {
            return Some(CraftingRecipeKind::Shapeless(self.shapeless[shapeless_index].clone()));
        }
        let furnace_index = shapeless_index - self.shapeless.len();
        if furnace_index < self.furnace.len() {
            return Some(CraftingRecipeKind::Furnace(self.furnace[furnace_index].clone()));
        }
        None
    }

    /// Convenience: is this network id a known crafting recipe?
    pub fn has_network_id(&self, network_id: u32) -> bool {
        self.recipe_by_network_id(network_id).is_some()
    }

    /// Finds a recipe by id (used by `CraftRecipe` requests) or by its
    /// result name (the client sends the result identifier).
    pub fn recipe_by_id(&self, id: &str) -> Option<CraftOutcome> {
        let wanted = id.strip_prefix("minecraft:").unwrap_or(id).to_string();
        for recipe in &self.shaped {
            if recipe.id == id
                || recipe.id.strip_prefix(&format!("minecraft:{wanted}#")).is_some()
            {
                return Some(CraftOutcome {
                    result: recipe.result.clone(),
                    consume: count_ingredients(&recipe.shape),
                });
            }
        }
        for recipe in &self.shapeless {
            if recipe.id == id
                || recipe.id.strip_prefix(&format!("minecraft:{wanted}#")).is_some()
            {
                return Some(CraftOutcome {
                    result: recipe.result.clone(),
                    consume: 0, // supplied by the caller from the ingredient list
                });
            }
        }
        None
    }

    /// Total recipes loaded (skipped data-driven entries excluded).
    pub fn recipe_count(&self) -> usize {
        self.shaped.len() + self.shapeless.len() + self.furnace.len()
    }
}

fn count_ingredients(shape: &[Vec<Option<RecipeIngredient>>]) -> u16 {
    shape.iter().flatten().filter(|cell| cell.is_some()).count() as u16
}

/// Result recipe name used as the first part of the recipe id.
fn result_name(entry: &Value) -> String {
    let output = entry.get("output").and_then(|v| v.as_array()).and_then(|a| a.first());
    let name = output
        .and_then(|v| v.as_str().or_else(|| v.get("name").and_then(Value::as_str)))
        .unwrap_or("minecraft:unknown");
    name.strip_prefix("minecraft:").unwrap_or(name).to_string()
}

/// Parses a bare `minecraft:name` / `name` into an exact ingredient.
pub fn ingredient_from_name(name: &str) -> Option<RecipeIngredient> {
    let canonical = if name.starts_with("minecraft:") {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    };
    let network_id = item_network_id(&canonical)?;
    Some(RecipeIngredient::Exact { network_id, meta: 0 })
}

/// Shared manager, built lazily on first use.
/// Recipes registered by plugins at runtime (`CraftingManager::
/// registerShapedRecipe` / `registerShapelessRecipe`), in registration order.
///
/// PocketMine keeps them in the same buckets as the data-driven recipes; this
/// port keeps them apart so a plugin reload can clear them without rebuilding
/// the (expensive) vanilla manager. [`CraftingManager::
/// craft_from_grid_with_dynamic`] consults them first.
fn dynamic_store() -> &'static std::sync::RwLock<Vec<CraftingRecipeKind>> {
    static DYNAMIC: OnceLock<std::sync::RwLock<Vec<CraftingRecipeKind>>> = OnceLock::new();
    DYNAMIC.get_or_init(|| std::sync::RwLock::new(Vec::new()))
}

/// Copy of the runtime-registered recipes (newest last).
pub fn dynamic_recipes() -> Vec<CraftingRecipeKind> {
    dynamic_store()
        .read()
        .map(|recipes| recipes.clone())
        .unwrap_or_default()
}

/// Appends a runtime recipe and returns it.
pub fn register_dynamic_recipe(kind: CraftingRecipeKind) -> CraftingRecipeKind {
    if let Ok(mut recipes) = dynamic_store().write() {
        recipes.push(kind.clone());
    }
    kind
}

/// Drops every runtime recipe (`Server::getCraftingManager()` reset and
/// tests).
pub fn clear_dynamic_recipes() {
    if let Ok(mut recipes) = dynamic_store().write() {
        recipes.clear();
    }
}

pub fn manager() -> &'static CraftingManager {
    static MANAGER: std::sync::OnceLock<CraftingManager> = std::sync::OnceLock::new();
    MANAGER.get_or_init(CraftingManager::build)
}

/// Crafting inventory for one grid size: `size*size` input slots plus a result
/// slot, port of PocketMine `CraftingInventory` (crafting table = 3x3).
#[derive(Debug, Clone)]
pub struct CraftingInventory {
    pub grid: CraftingGrid,
    pub result: ItemStack,
}

impl CraftingInventory {
    pub fn new(size: usize) -> Self {
        Self { grid: CraftingGrid::new(size), result: ItemStack::empty() }
    }

    pub fn small() -> Self {
        Self::new(SIZE_SMALL)
    }

    pub fn big() -> Self {
        Self::new(SIZE_BIG)
    }

    pub fn set_input(&mut self, slot: usize, item: ItemStack) -> bool {
        let Some(target) = self.grid.slots.get_mut(slot) else {
            return false;
        };
        *target = item;
        true
    }

    /// Recomputes the result slot from the current inputs.
    pub fn update_result(&mut self) {
        self.result = manager()
            .craft_from_grid(&self.grid)
            .map(|outcome| outcome.result)
            .unwrap_or_else(ItemStack::empty);
    }

    /// Takes one result stack (shift-click parity): consumes one item from
    /// every non-empty input slot and returns the crafted output.
    pub fn take_result(&mut self) -> Option<ItemStack> {
        self.update_result();
        if self.result.is_empty() {
            return None;
        }
        let result = self.result.clone();
        for slot in self.grid.slots.iter_mut() {
            if slot.is_empty() {
                continue;
            }
            slot.count -= 1;
            if slot.count == 0 {
                *slot = ItemStack::empty();
            }
        }
        self.update_result();
        Some(result)
    }

    /// Returns every input item, for closing the container.
    pub fn close_drops(&mut self) -> Vec<ItemStack> {
        let drops: Vec<ItemStack> = self
            .grid
            .slots
            .iter()
            .filter(|slot| !slot.is_empty())
            .cloned()
            .collect();
        for slot in self.grid.slots.iter_mut() {
            *slot = ItemStack::empty();
        }
        self.result = ItemStack::empty();
        drops
    }
}

/// The 2x2 crafting grid every player carries (`PlayerCraftingInventory`).
#[derive(Debug, Clone)]
pub struct PlayerCraftingInventory {
    pub inventory: CraftingInventory,
}

impl Default for PlayerCraftingInventory {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerCraftingInventory {
    pub fn new() -> Self {
        Self { inventory: CraftingInventory::small() }
    }

    pub fn update_result(&mut self) {
        self.inventory.update_result();
    }

    pub fn take_result(&mut self) -> Option<ItemStack> {
        self.inventory.take_result()
    }
}

/// The 3x3 crafting-table inventory (`CraftingTable` block inventory).
#[derive(Debug, Clone)]
pub struct CraftingTableInventory {
    pub inventory: CraftingInventory,
}

impl Default for CraftingTableInventory {
    fn default() -> Self {
        Self::new()
    }
}

impl CraftingTableInventory {
    pub fn new() -> Self {
        Self { inventory: CraftingInventory::big() }
    }

    pub fn update_result(&mut self) {
        self.inventory.update_result();
    }

    pub fn take_result(&mut self) -> Option<ItemStack> {
        self.inventory.take_result()
    }

    pub fn close_drops(&mut self) -> Vec<ItemStack> {
        self.inventory.close_drops()
    }
}

/// Creator-selected items for `CreativeContentPacket` (0x91), from
/// `data/creative/*.json`. This list feeds the disabled `generated` wire
/// only (`PlayerSession::creative_content_wire` sends the BDS capture
/// unless `PM_CORE_CREATIVE_MODE=generated`): the capture stays default
/// because this function cannot be faithful — 787 of the 1875 captured
/// items use negative (data-driven) ids absent from `item_ids.txt` and are
/// dropped here (only ~53% of the 2233 JSON entries resolve), `block_states`
/// (base64 NBT) are ignored so block stacks go out with runtime hash 0
/// instead of the BDS FNV-1a hash (`Invalid enum value` on real clients),
/// and `ItemStackExtraData` extras (NBT, 176 captured entries) are never
/// emitted. The `count = 1` set here matches the capture; widening it to
/// `max_stack_size` (64) previously diverged from every captured entry.
pub fn creative_items() -> Vec<ItemStack> {
    const FILES: &[&str] = &[
        include_str!("../../../data/creative/items.json"),
        include_str!("../../../data/creative/construction.json"),
        include_str!("../../../data/creative/equipment.json"),
        include_str!("../../../data/creative/nature.json"),
    ];
    let mut items = Vec::new();
    let mut seen: HashSet<(i16, u32)> = HashSet::new();
    // `parse_item_stack` records canonical names as a side effect; the
    // creative list does not need them, so this map is thrown away.
    let mut names: HashMap<i16, String> = HashMap::new();
    for source in FILES {
        let groups: Vec<Value> = serde_json::from_str(source).unwrap_or_default();
        for group in groups {
            let Some(list) = group.get("items").and_then(Value::as_array) else {
                continue;
            };
            for entry in list {
                // Entries are either "minecraft:name" or {"name": .., "meta": ..}.
                let entry_value = if let Some(name) = entry.as_str() {
                    serde_json::json!({ "name": name })
                } else {
                    entry.clone()
                };
                if let Some(mut stack) = parse_item_stack(&entry_value, &mut names) {
                    if !seen.insert((stack.network_id, stack.meta)) {
                        continue;
                    }
                    stack.count = 1;
                    items.push(stack);
                }
            }
        }
    }
    items
}

/// Creative groups for `CreativeContentPacket` (0x91): the same JSON files
/// grouped by `group_name`. Disabled together with `creative_items` (see its
/// doc): a null `group_icon` stays `ItemStack::empty()` (the null icon of
/// the 36 anonymous groups in the capture) instead of falling back to
/// `minecraft:stick`, group ids also have no source here (BDS: 123 groups,
/// not the 134 this JSON contains), and the category id of every group is
/// not modelled by `CreativeGroup`.
pub fn creative_groups() -> Vec<bedrock_protocol::packets::creative_content::CreativeGroup> {
    use bedrock_protocol::packets::creative_content::CreativeGroup;
    const FILES: &[&str] = &[
        include_str!("../../../data/creative/items.json"),
        include_str!("../../../data/creative/construction.json"),
        include_str!("../../../data/creative/equipment.json"),
        include_str!("../../../data/creative/nature.json"),
    ];
    let mut groups = Vec::new();
    for source in FILES {
        let parsed: Vec<Value> = serde_json::from_str(source).unwrap_or_default();
        for group in parsed {
            let name = group.get("group_name").and_then(Value::as_str).unwrap_or("").to_string();
            let icon_name = group.get("group_icon").and_then(Value::as_str);
            let icon = icon_name
                .and_then(crate::crafting::ingredient_from_name)
                .and_then(|ingredient| match ingredient {
                    RecipeIngredient::Exact { network_id, meta } => Some(ItemStack {
                        network_id,
                        count: 1,
                        meta,
                        ..ItemStack::empty()
                    }),
                    _ => None,
                })
                .unwrap_or_else(ItemStack::empty);
            groups.push(CreativeGroup { name, icon });
        }
    }
    groups
}

// ---------------------------------------------------------------------------
// ItemStackRequest engine (0x93 -> 0x94)
// ---------------------------------------------------------------------------

pub use bedrock_protocol::packets::item_stack_request::{
    ItemStackContainerSlot, ItemStackRequest, ItemStackRequestAction, ItemStackRequestPacket,
    ACTION_CREATIVE_CREATE, ACTION_DESTROY, ACTION_DROP, ACTION_PLACE, ACTION_SWAP, ACTION_TAKE,
    CREATED_ITEM_SLOT, UI_ANVIL_INPUT, UI_ANVIL_MATERIAL, UI_ANVIL_RESULT, UI_ARMOR,
    UI_ARMOR_ALT, UI_BARREL, UI_BLAST_FURNACE_INGREDIENT, UI_BREWING_STAND_FUEL,
    UI_BREWING_STAND_INPUT, UI_BREWING_STAND_RESULT, UI_COMBINED_HOTBAR_AND_INVENTORY,
    UI_CRAFTING_INPUT, UI_CRAFT_2X2_SLOT, UI_CRAFT_3X3_SLOT, UI_CREATED_OUTPUT, UI_CURSOR,
    UI_FURNACE_FUEL, UI_FURNACE_INGREDIENT, UI_FURNACE_RESULT, UI_HOTBAR, UI_HOTBAR_ALT,
    UI_INVENTORY, UI_INVENTORY_ALT, UI_LEVEL_ENTITY, UI_OFFHAND, UI_OFFHAND_ALT, UI_SHULKER_BOX,
    UI_SMOKER_INGREDIENT,
};
pub use bedrock_protocol::packets::item_stack_response::{
    ItemStackResponseContainer, ItemStackResponseEntry, ItemStackResponsePacket,
    ItemStackResponseSlot, STATUS_ERROR, STATUS_OK,
};

/// Maps a `ContainerUIIds` container id plus its UI slot to the window the
/// server models, as `(window id, slot)`.
///
/// The client addresses `ItemStackRequest` slots with container *UI* ids
/// (`UI_INVENTORY`, `UI_HOTBAR`, `UI_CRAFTING_INPUT`, ...), which are not
/// window ids: treating them as windows (the previous behaviour) made every
/// hotbar move fail. Offhand has a single slot (the client sends a bogus slot
/// id, see PocketMine's `ItemStackContainerIdTranslator`) and the crafting
/// grid uses the `UIInventorySlotOffset` slots 28..=31 (2x2) and 32..=40
/// (3x3).
pub fn ui_container_window(
    container: u8,
    slot: u8,
    block_container: Option<u32>,
) -> Option<(u32, u32)> {
    match container {
        UI_COMBINED_HOTBAR_AND_INVENTORY
        | UI_HOTBAR
        | UI_INVENTORY
        | UI_INVENTORY_ALT
        | UI_HOTBAR_ALT => {
            Some((WINDOW_ID_INVENTORY, slot as u32))
        }
        UI_ARMOR | UI_ARMOR_ALT => Some((WINDOW_ID_ARMOR, slot as u32)),
        UI_OFFHAND | UI_OFFHAND_ALT => Some((WINDOW_ID_OFFHAND, 0)),
        UI_CURSOR => Some((WINDOW_ID_CURSOR, 0)),
        UI_ANVIL_INPUT => Some((WINDOW_ID_ANVIL, if slot == 1 { 1 } else { 0 })),
        UI_ANVIL_MATERIAL => Some((WINDOW_ID_ANVIL, 1)),
        UI_CRAFTING_INPUT if (UI_CRAFT_2X2_SLOT..UI_CRAFT_2X2_SLOT + 4).contains(&slot) => {
            Some((WINDOW_ID_CRAFT_SMALL, (slot - UI_CRAFT_2X2_SLOT) as u32))
        }
        UI_CRAFTING_INPUT if (UI_CRAFT_3X3_SLOT..UI_CRAFT_3X3_SLOT + 9).contains(&slot) => {
            Some((WINDOW_ID_CRAFT_BIG, (slot - UI_CRAFT_3X3_SLOT) as u32))
        }
        // Slots of the open block container. The client addresses them either
        // with the window id it received in `ContainerOpenPacket` or with the
        // `ContainerUIIds` id that window type carries (`LEVEL_ENTITY` for
        // chests/dispensers/droppers/hoppers, `BARREL`, `SHULKER_BOX`, and the
        // furnace/brewing slot ids). PocketMine's
        // `ItemStackContainerIdTranslator` maps all of them to the current
        // window with the slot unchanged, because the client sends absolute
        // slot indices for block containers.
        _ if block_container.is_some_and(|window| {
            u32::from(container) == window || is_block_container_ui(container)
        }) =>
        {
            Some((block_container?, slot as u32))
        }
        _ => None,
    }
}

/// `ContainerUIIds` values used by the slots of a block container window.
fn is_block_container_ui(container: u8) -> bool {
    matches!(
        container,
        UI_LEVEL_ENTITY
            | UI_BREWING_STAND_INPUT
            | UI_BREWING_STAND_RESULT
            | UI_BREWING_STAND_FUEL
            | UI_FURNACE_FUEL
            | UI_FURNACE_INGREDIENT
            | UI_FURNACE_RESULT
            | UI_SHULKER_BOX
            | UI_BLAST_FURNACE_INGREDIENT
            | UI_SMOKER_INGREDIENT
            | UI_BARREL
    )
}

/// Reads one slot of a modelled container (crafting grid slots included).
pub fn container_slot(
    inventory: &PlayerInventory,
    slot: &ItemStackContainerSlot,
) -> Option<ItemStack> {
    let (window, index) =
        ui_container_window(slot.container, slot.slot, inventory.block_container_window())?;
    match window {
        WINDOW_ID_CURSOR => Some(inventory.cursor_item()),
        WINDOW_ID_CRAFT_SMALL => inventory.craft_slot(true, index as usize),
        WINDOW_ID_CRAFT_BIG => inventory.craft_slot(false, index as usize),
        _ => inventory.window_slot(window, index).cloned(),
    }
}

fn set_container_slot(
    inventory: &mut PlayerInventory,
    slot: &ItemStackContainerSlot,
    item: ItemStack,
) -> bool {
    let Some((window, index)) =
        ui_container_window(slot.container, slot.slot, inventory.block_container_window())
    else {
        return false;
    };
    match window {
        WINDOW_ID_CURSOR => inventory.set_cursor(item),
        WINDOW_ID_CRAFT_SMALL => inventory.set_craft_slot(true, index as usize, item),
        WINDOW_ID_CRAFT_BIG => inventory.set_craft_slot(false, index as usize, item),
        _ => inventory.set_window_slot(window, index, item),
    }
}

/// Outcome of one `ItemStackRequest`: the response entry to send, the items
/// the server dropped into the world (Q key) and the slots that changed, as
/// `(client slot, new contents)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStackRequestOutcome {
    pub response: ItemStackResponseEntry,
    pub dropped: Vec<ItemStack>,
    pub changed: Vec<(ItemStackContainerSlot, ItemStack)>,
}

impl Default for ItemStackRequestOutcome {
    fn default() -> Self {
        Self {
            response: ItemStackResponseEntry::error(0),
            dropped: Vec::new(),
            changed: Vec::new(),
        }
    }
}

/// The "created item" output of a request: what a `CraftingRecipe` (crafted
/// result) or `CreativeCreate` (creative catalog entry) action staged, which
/// the client then moves out with a `Take` from `UI_CREATED_OUTPUT`.
#[derive(Debug, Clone, Default)]
struct CreatedItem {
    stack: Option<ItemStack>,
    from_creative: bool,
}

/// Applies one `ItemStackRequest` to a player inventory, port of PocketMine's
/// `ItemStackRequestExecutor`. Take/Place transfer `count` items from the
/// source to the destination slot the client names, Swap exchanges two slots,
/// Drop/Destroy/CraftingConsumeInput remove items, CraftingRecipe and
/// CreativeCreate stage the crafted/creative item in the created-item output.
/// Any failure rolls the whole request back and answers with an error status
/// (the client then drops its prediction).
///
/// `creative` is the creative catalog in `CreativeContentPacket` order: the
/// `creative_item_id` of a `CreativeCreate` action is its 1-based index.
pub fn apply_item_stack_request(
    inventory: &mut PlayerInventory,
    mgr: &CraftingManager,
    request: &ItemStackRequest,
    is_creative: bool,
    creative: &[ItemStack],
) -> ItemStackRequestOutcome {
    let snapshot = inventory.clone();
    let mut outcome = ItemStackRequestOutcome {
        response: ItemStackResponseEntry::ok(request.request_id),
        ..Default::default()
    };
    let mut created = CreatedItem::default();

    for action in &request.actions {
        if !apply_one_action(inventory, mgr, action, is_creative, creative, &mut created, &mut outcome) {
            *inventory = snapshot;
            outcome.response = ItemStackResponseEntry::error(request.request_id);
            outcome.changed.clear();
            outcome.dropped.clear();
            return outcome;
        }
    }
    outcome
}

fn apply_one_action(
    inventory: &mut PlayerInventory,
    mgr: &CraftingManager,
    action: &ItemStackRequestAction,
    is_creative: bool,
    creative: &[ItemStack],
    created: &mut CreatedItem,
    outcome: &mut ItemStackRequestOutcome,
) -> bool {
    match action {
        ItemStackRequestAction::Take { count, source, destination }
        | ItemStackRequestAction::Place { count, source, destination } => {
            transfer(inventory, *count, source, destination, created, outcome)
        }
        ItemStackRequestAction::Swap { slot1, slot2 } => {
                        let Some(first) = container_slot(inventory, slot1) else { return false };
            let Some(second) = container_slot(inventory, slot2) else { return false };
            if !set_container_slot(inventory, slot1, second) {
                return false;
            }
            if !set_container_slot(inventory, slot2, first) {
                return false;
            }
            notify(outcome, *slot1, inventory);
            notify(outcome, *slot2, inventory);
            true
        }
        ItemStackRequestAction::Drop { count, source, .. } => {
            let Some(item) = remove_from_slot(inventory, source, *count) else { return false };
            notify(outcome, *source, inventory);
            outcome.dropped.push(item);
            true
        }
        ItemStackRequestAction::Destroy { count, source }
        | ItemStackRequestAction::CraftingConsumeInput { count, source } => {
            if remove_from_slot(inventory, source, *count).is_none() {
                return false;
            }
            notify(outcome, *source, inventory);
            true
        }
        ItemStackRequestAction::CraftingRecipe { recipe_network_id, repetitions }
        | ItemStackRequestAction::CraftingRecipeAuto { recipe_network_id, repetitions, .. } => {
            // The recipe-book variant carries the ingredient list as well; the
            // recipe id alone is enough for the server-side model.
            begin_crafting(mgr, *recipe_network_id, *repetitions, created)
        }
        ItemStackRequestAction::CreativeCreate { creative_item_id, repetitions } => {
            if !is_creative {
                // Creative-create is only trusted from creative players.
                return false;
            }
            let Some(item) = creative
                .get(creative_item_id.saturating_sub(1) as usize)
                .filter(|item| !item.is_empty())
            else {
                return false;
            };
            let mut stack = item.clone();
            stack.count = (*repetitions as u16).clamp(1, max_stack_size(stack.network_id));
            created.stack = Some(stack);
            created.from_creative = true;
            true
        }
        ItemStackRequestAction::CraftingRecipeOptional {
            recipe_network_id,
            filter_string_index: _,
        } => {
            if *recipe_network_id > 0
                && begin_crafting(mgr, *recipe_network_id, 1, created)
            {
                return true;
            }
            if let Some(anvil) = inventory.window(WINDOW_ID_ANVIL) {
                if anvil.len() >= 2 {
                    if let Some(repair) = crate::anvil::anvil_combine(&anvil[0], &anvil[1]) {
                        created.stack = Some(repair.result);
                        created.from_creative = false;
                        return true;
                    }
                }
            }
            true
        }
        // Accepted no-ops: this server models no beacon, loom, or grindstone
        // state, and rejecting them would abort inventory moves that happen to
        // travel in the same request.
        ItemStackRequestAction::CraftingCreateSpecificResult { .. }
        | ItemStackRequestAction::LabTableCombine
        | ItemStackRequestAction::BeaconPayment { .. }
        | ItemStackRequestAction::MineBlock { .. }
        | ItemStackRequestAction::CraftingGrindstone { .. }
        | ItemStackRequestAction::CraftingLoom { .. }
        | ItemStackRequestAction::CraftingReserved { .. }
        | ItemStackRequestAction::CraftingNonImplemented
        | ItemStackRequestAction::CraftingResultsDeprecated { .. } => true,
    }
}

/// Is this the "created item" output (`UIInventorySlotOffset::CREATED_ITEM_OUTPUT`)?
fn is_created_output(slot: &ItemStackContainerSlot) -> bool {
    slot.container == UI_CREATED_OUTPUT && slot.slot == CREATED_ITEM_SLOT
}

/// `transferItems`: moves `count` items from the source to the destination.
fn transfer(
    inventory: &mut PlayerInventory,
    count: u8,
    source: &ItemStackContainerSlot,
    destination: &ItemStackContainerSlot,
    created: &mut CreatedItem,
    outcome: &mut ItemStackRequestOutcome,
) -> bool {
    if count == 0 {
        return false;
    }
    let item = if is_created_output(source) {
        let Some(stack) = created.stack.clone() else { return false };
        // Non-creative created items are finite (one craft); the creative
        // catalog is an unlimited source, like PocketMine's
        // `createdItemFromCreativeInventory`.
        if !created.from_creative && count as u16 > stack.count {
            return false;
        }
        if !created.from_creative {
            let remaining = stack.count - count as u16;
            created.stack = if remaining == 0 {
                None
            } else {
                Some(ItemStack { count: remaining, ..stack.clone() })
            };
        }
        ItemStack { count: count as u16, ..stack }
    } else {
        match remove_from_slot(inventory, source, count) {
            Some(item) => item,
            None => return false,
        }
    };
    if !add_to_slot(inventory, destination, &item, count) {
        return false;
    }
    notify(outcome, *source, inventory);
    notify(outcome, *destination, inventory);
    true
}

/// `removeItemFromSlot`: takes `count` items out of a modelled slot.
fn remove_from_slot(
    inventory: &mut PlayerInventory,
    slot: &ItemStackContainerSlot,
    count: u8,
) -> Option<ItemStack> {
    if count == 0 {
        return None;
    }
    let item = container_slot(inventory, slot)?;
    if item.is_empty() || count as u16 > item.count {
        return None;
    }
    let mut remaining = item.clone();
    remaining.count -= count as u16;
    if !set_container_slot(
        inventory,
        slot,
        if remaining.count == 0 { ItemStack::empty() } else { remaining },
    ) {
        return None;
    }
    Some(ItemStack { count: count as u16, ..item })
}

/// `addItemToSlot`: only into an empty slot, or one holding the same item.
fn add_to_slot(
    inventory: &mut PlayerInventory,
    slot: &ItemStackContainerSlot,
    item: &ItemStack,
    count: u8,
) -> bool {
    if count == 0 {
        return false;
    }
    let Some(mut target) = container_slot(inventory, slot) else { return false };
    if target.is_empty() {
        target = ItemStack { count: count as u16, ..item.clone() };
    } else if target.network_id == item.network_id
        && target.meta == item.meta
        && target.nbt == item.nbt
    {
        target.count += count as u16;
        if target.count > max_stack_size(target.network_id) {
            return false;
        }
    } else {
        return false;
    }
    set_container_slot(inventory, slot, target)
}

fn notify(
    outcome: &mut ItemStackRequestOutcome,
    slot: ItemStackContainerSlot,
    inventory: &PlayerInventory,
) {
    // Report the *actual* final contents, and skip slots the server does not
    // model (the created-item output is staged in the request itself).
    let Some(item) = container_slot(inventory, &slot) else {
        return;
    };
    outcome.changed.push((slot, item));
}

/// `beginCrafting`: resolves the recipe by its network id and stages the
/// result in the created-item output. The client then drains the grid with
/// `CraftingConsumeInput` actions and takes the result with a `Take` from
/// `UI_CREATED_OUTPUT`.
fn begin_crafting(
    mgr: &CraftingManager,
    recipe_network_id: u32,
    repetitions: u8,
    created: &mut CreatedItem,
) -> bool {
    // PocketMine `beginCrafting`: repetitions outside 1..=256 are rejected.
    if repetitions == 0 || repetitions as u32 > MAX_CRAFT_REPETITIONS {
        return false;
    }
    let Some(recipe) = mgr.recipe_by_network_id(recipe_network_id) else {
        return false;
    };
    let mut result = recipe.result();
    result.count = result.count.saturating_mul(repetitions as u16);
    if result.is_empty() || result.count == 0 {
        return false;
    }
    created.stack = Some(result);
    created.from_creative = false;
    true
}

/// Decoded form of the `CreativeContentPacket` sent at spawn
/// (`StaticPackets::CREATIVE_CONTENT`): entry id, item, group index.
const CREATIVE_CONTENT_JSON: &str =
    include_str!("../../../data/bds-capture/creative_content/1.json");

/// Creative catalog in `CreativeContentPacket` order.
///
/// `creative_item_id` in a `CreativeCreate` action is the entry id of the
/// catalog the client received, so the list must mirror the exact packet sent
/// at spawn (`data/bds-capture/creative_content/1.json` is its decoded form,
/// entry ids 1..=1875), not `data/creative/`: that generated catalog has other
/// ids/ordering and its block runtimes are not the BDS hashes.
pub fn creative_catalog() -> &'static [ItemStack] {
    static CATALOG: OnceLock<Vec<ItemStack>> = OnceLock::new();
    CATALOG.get_or_init(|| parse_creative_catalog(CREATIVE_CONTENT_JSON))
}

/// Parses the decoded creative content capture into `creative_item_id - 1`
/// order. The `extra` payload (NBT/flags) is not modelled by `ItemStack`, so
/// those components are dropped; id, count, meta and block runtime are kept.
fn parse_creative_catalog(source: &str) -> Vec<ItemStack> {
    let Ok(value) = serde_json::from_str::<Value>(source) else {
        return Vec::new();
    };
    let Some(items) = value.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut catalog = vec![ItemStack::empty(); items.len()];
    for entry in items {
        let Some(index) = entry.get("entry_id").and_then(Value::as_u64) else {
            continue;
        };
        let Some(item) = entry.get("item") else { continue };
        let Some(slot) = catalog.get_mut(index.saturating_sub(1) as usize) else {
            continue;
        };
        let network_id = item.get("network_id").and_then(Value::as_i64).unwrap_or(0) as i16;
        if network_id == 0 {
            continue;
        }
        *slot = ItemStack {
            network_id,
            count: item.get("count").and_then(Value::as_u64).unwrap_or(1) as u16,
            meta: item.get("metadata").and_then(Value::as_u64).unwrap_or(0) as u32,
            stack_id: 0,
            block_runtime_id: item
                .get("block_runtime_id")
                .and_then(Value::as_i64)
                .unwrap_or(0) as u32,
            nbt: Vec::new(),
        };
    }
    catalog
}

#[cfg_attr(not(test), allow(dead_code))]
fn consume_ingredient(
    inventory: &mut PlayerInventory,
    ingredient: &RecipeIngredient,
    tags: &HashMap<String, HashSet<i16>>,
    times: u32,
) -> bool {
    if times == 0 {
        return true;
    }
    // PocketMine's `CraftingTransaction` checks the *total* balance across
    // the inventory, not one stack: the caller may own e.g. 1+1 in two
    // slots and need 2. Require the total first, then consume across stacks.
    let available: u32 = inventory
        .slots()
        .iter()
        .filter(|slot| ingredient.matches(slot, tags))
        .map(|slot| slot.count as u32)
        .sum();
    if available < times {
        return false;
    }
    let mut remaining = times;
    for index in 0..inventory.slots().len() {
        if remaining == 0 {
            break;
        }
        let Some(slot) = inventory.window_slot(WINDOW_ID_INVENTORY, index as u32).cloned() else {
            continue;
        };
        if !ingredient.matches(&slot, tags) || slot.is_empty() {
            continue;
        }
        let taken = (slot.count as u32).min(remaining) as u16;
        let mut updated = slot;
        updated.count -= taken;
        remaining -= taken as u32;
        inventory.set_window_slot(
            WINDOW_ID_INVENTORY,
            index as u32,
            if updated.count == 0 { ItemStack::empty() } else { updated },
        );
    }
    remaining == 0
}

/// Human-readable list of recipes for diagnostics.
pub fn recipe_summary(mgr: &CraftingManager) -> String {
    format!(
        "shaped={}, shapeless={}, furnace={}, brewing={}, skipped_unknown={}",
        mgr.shaped.len(),
        mgr.shapeless.len(),
        mgr.furnace.len(),
        mgr.brewing.len(),
        mgr.skipped_unknown,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(network_id: i16, count: u16) -> ItemStack {
        ItemStack::new(network_id, count)
    }

    fn slot(container: u8, slot: u8) -> ItemStackContainerSlot {
        ItemStackContainerSlot::new(container, slot)
    }

    #[test]
    fn manager_loads_bedrock_recipes() {
        let mgr = manager();
        assert!(mgr.recipe_count() > 800, "got {}", mgr.recipe_count());
        assert!(mgr.shaped.len() > 200);
        assert!(mgr.shapeless.len() > 100);
        assert!(!mgr.furnace.is_empty());
        assert!(!mgr.tags.is_empty());
        // stone_crafting_materials must resolve (brewing_stand tag recipe).
        assert!(mgr.tags.get("minecraft:stone_crafting_materials").is_some());
    }

    /// Scratch diagnostic: when `PM_CORE_DUMP_WIRE` is set, writes the
    /// full `CraftingDataPacket` wire bytes to that path so the actual
    /// wire can be byte-compared against the BDS capture offline.
    #[test]
    fn dump_wire_when_env_set() {
        let Ok(path) = std::env::var("PM_CORE_DUMP_WIRE") else {
            return;
        };
        let wire = crate::PlayerSession::generated_crafting_data_wire();
        std::fs::write(&path, &wire).unwrap();
        eprintln!(
            "dumped crafting_data_wire: {} bytes -> {}",
            wire.len(),
            path
        );
    }

    #[test]
    fn crafting_data_wire_decodes() {
        let wire = crate::PlayerSession::generated_crafting_data_wire();
        let mut reader = bedrock_protocol::binary::Reader::new(&wire);
        assert_eq!(reader.read_var_u32().unwrap(), 0x34);
        let packet =
            bedrock_protocol::packets::crafting_data::CraftingDataPacket::decode_payload(
                &mut reader,
            )
            .unwrap();
        assert_eq!(reader.remaining(), 0);
        let mgr = manager();
        assert_eq!(
            packet.recipes.len(),
            mgr.shaped.len() + mgr.shapeless.len() + mgr.furnace.len()
        );
        assert_eq!(packet.potion_types.len(), mgr.brewing.len());
        assert_eq!(packet.potion_containers.len(), mgr.potion_container.len());
        eprintln!(
            "recipes={} potions={} containers={} wire_len={}",
            packet.recipes.len(),
            packet.potion_types.len(),
            packet.potion_containers.len(),
            wire.len()
        );
        assert!(!packet.potion_containers.is_empty());
    }

    #[test]
    fn crafts_oak_planks_in_2x2() {
        let mgr = manager();
        let mut grid = CraftingGrid::small();
        let oak_log = item_network_id("minecraft:oak_log").expect("oak_log has an id");
        grid.slots[0] = stack(oak_log, 1);
        let outcome = mgr.craft_from_grid(&grid).expect("log -> planks");
        let planks = item_network_id("minecraft:oak_planks").unwrap();
        assert_eq!(outcome.result.network_id, planks);
        assert_eq!(outcome.result.count, 4);
    }

    #[test]
    fn crafts_crafting_table_in_3x3() {
        let mgr = manager();
        let mut grid = CraftingGrid::big();
        let planks = item_network_id("minecraft:oak_planks").unwrap();
        // Bottom-left 2x2 block of planks -> crafting table.
        grid.slots[6] = stack(planks, 1);
        grid.slots[7] = stack(planks, 1);
        grid.slots[3] = stack(planks, 1);
        grid.slots[4] = stack(planks, 1);
        let outcome = mgr.craft_from_grid(&grid).expect("2x2 planks -> table");
        assert_eq!(
            outcome.result.network_id,
            item_network_id("minecraft:crafting_table").unwrap()
        );
    }

    #[test]
    fn shapeless_redye_matches_any_layout() {
        let mgr = manager();
        let mut grid = CraftingGrid::small();
        let mut bed = stack(item_network_id("minecraft:bed").unwrap(), 1);
        bed.meta = 1;
        grid.slots[1] = bed;
        grid.slots[2] = stack(item_network_id("minecraft:black_dye").unwrap(), 1);
        let outcome = mgr.craft_from_grid(&grid).expect("bed + dye -> redyed bed (shapeless)");
        assert_eq!(outcome.result.network_id, item_network_id("minecraft:bed").unwrap());
        assert_eq!(outcome.result.meta, 15);
    }

    #[test]
    fn shaped_bread_in_a_row() {
        let mgr = manager();
        let mut grid = CraftingGrid::big();
        let wheat = item_network_id("minecraft:wheat").unwrap();
        grid.slots[3] = stack(wheat, 1);
        grid.slots[4] = stack(wheat, 1);
        grid.slots[5] = stack(wheat, 1);
        let outcome = mgr.craft_from_grid(&grid).expect("AAA wheat -> bread (shaped)");
        assert_eq!(outcome.result.network_id, item_network_id("minecraft:bread").unwrap());
    }

    #[test]
    fn furnace_smelt() {
        let mgr = manager();
        let cobble = item_network_id("minecraft:cobblestone").unwrap();
        let recipe = mgr.find_furnace(&stack(cobble, 1)).expect("cobble smelts to stone");
        assert_eq!(recipe.output.network_id, item_network_id("minecraft:stone").unwrap());
    }

    #[test]
    fn take_place_swap_move_items_with_cursor() {
        let mut inventory = PlayerInventory::new();
        inventory.set_window_slot(WINDOW_ID_INVENTORY, 0, stack(1, 64));
        let request = ItemStackRequest::new(
            1,
            vec![ItemStackRequestAction::Take {
                count: 32,
                source: slot(UI_INVENTORY, 0),
                destination: slot(UI_HOTBAR, 5),
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, manager(), &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_OK);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 0).unwrap().count, 32);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 5).unwrap().count, 32);
        assert!(inventory.cursor_item().is_empty());

        let request = ItemStackRequest::new(
            2,
            vec![ItemStackRequestAction::Swap {
                slot1: slot(UI_INVENTORY, 0),
                slot2: slot(UI_INVENTORY, 5),
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, manager(), &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_OK);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 0).unwrap().count, 32);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 5).unwrap().count, 32);
    }

    #[test]
    fn drop_removes_items_and_reports_them() {
        let mut inventory = PlayerInventory::new();
        inventory.set_window_slot(WINDOW_ID_INVENTORY, 2, stack(1, 64));
        let request = ItemStackRequest::new(
            3,
            vec![ItemStackRequestAction::Drop {
                count: 10,
                source: slot(UI_HOTBAR, 2),
                randomly: false,
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, manager(), &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_OK);
        assert_eq!(outcome.dropped, vec![stack(1, 10)]);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 2).unwrap().count, 54);
    }

    #[test]
    fn creative_create_adds_items_for_creative_players() {
        let mut inventory = PlayerInventory::new();
        // The creative catalog the client received: entry 1 = the item.
        let catalog = vec![stack(1, 64)];
        let request = ItemStackRequest::new(
            4,
            vec![
                ItemStackRequestAction::CreativeCreate {
                    creative_item_id: 1,
                    repetitions: 64,
                },
                ItemStackRequestAction::Take {
                    count: 64,
                    source: slot(UI_CREATED_OUTPUT, CREATED_ITEM_SLOT),
                    destination: slot(UI_HOTBAR, 0),
                },
            ],
        );
        let outcome = apply_item_stack_request(&mut inventory, manager(), &request, true, &catalog);
        assert_eq!(outcome.response.status, STATUS_OK);
        assert_eq!(inventory.total_items(), 64);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 0).unwrap().count, 64);
    }

    #[test]
    fn inventory_helpers_for_drop_and_hotbar() {
        let mut inventory = PlayerInventory::new();
        inventory.set_window_slot(WINDOW_ID_INVENTORY, 3, stack(1, 16));
        // Q drop parity: remove 4 from slot 3.
        assert_eq!(inventory.drop_from_slot(WINDOW_ID_INVENTORY, 3, 4), Some(stack(1, 4)));
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 3).unwrap().count, 12);
        // Hotbar move parity: swap slots 3 and 7.
        inventory.swap_inventory_slots(3, 7);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 7).unwrap().count, 12);
        assert!(inventory.window_slot(WINDOW_ID_INVENTORY, 3).unwrap().is_empty());
    }

    #[test]
    fn crafting_inventory_take_result_consumes_inputs() {
        let planks = item_network_id("minecraft:oak_planks").unwrap();
        let mut table = CraftingTableInventory::new();
        table.inventory.set_input(6, stack(planks, 2));
        table.inventory.set_input(7, stack(planks, 2));
        table.inventory.set_input(3, stack(planks, 2));
        table.inventory.set_input(4, stack(planks, 2));
        table.update_result();
        let result = table.take_result().expect("2x2 planks in 3x3 grid crafts");
        assert_eq!(result.network_id, item_network_id("minecraft:crafting_table").unwrap());
    }

    #[test]
    fn creative_catalog_is_populated() {
        let items = creative_items();
        assert!(items.len() > 100, "got {}", items.len());
        assert!(!creative_groups().is_empty());
    }

    // --- Regression tests for the Axolotl reference parity fixes ----------

    /// PocketMine `ShapedRecipe::matchesCraftingGrid` tries the direct and
    /// the mirrored orientation. The old engine only tried the direct one,
    /// so an asymmetric shape placed mirrored never crafted.
    #[test]
    fn shaped_mirror_accepts_left_right_flip() {
        let mgr = manager();
        // Find a shaped recipe whose shape is not horizontally symmetric so
        // the mirror check is really exercised.
        let recipe = mgr
            .shaped
            .iter()
            .find(|r| {
                let width = r.shape[0].len();
                r.shape.iter().any(|row| {
                    row.iter().enumerate().any(|(col, cell)| {
                        let mirror = &row[width - col - 1];
                        cell.is_some() != mirror.is_some()
                    })
                })
            })
            .expect("there is an asymmetric shaped recipe");
        // Build the cropped grid from the *mirrored* shape: the direct
        // orientation must fail (shape differs) but the mirror must match.
        let mut grid = CraftingGrid::new(3);
        for (row, shape_row) in recipe.shape.iter().enumerate() {
            for (col, cell) in shape_row.iter().enumerate() {
                let Some(ingredient) = cell else { continue };
                let mirrored_col = shape_row.len() - col - 1;
                grid.slots[row * 3 + mirrored_col] = stack_for_ingredient(ingredient);
            }
        }
        assert!(grid.matches_shaped(recipe, &mgr.tags).is_some());
    }

    fn stack_for_ingredient(ingredient: &RecipeIngredient) -> ItemStack {
        match ingredient {
            RecipeIngredient::Exact { network_id, meta } => {
                let mut s = ItemStack::new(*network_id, 1);
                s.meta = *meta;
                s
            }
            RecipeIngredient::MetaWildcard { network_id } => ItemStack::new(*network_id, 1),
            RecipeIngredient::TagWildcard { tag } => {
                let id = manager()
                    .tags
                    .get(tag)
                    .and_then(|ids| ids.iter().next().copied())
                    .expect("tag used in a recipe resolves to an item");
                ItemStack::new(id, 1)
            }
        }
    }

    /// PocketMine has one furnace manager per `FurnaceType`. `find_furnace`
    /// must prefer the plain `furnace` block and must not let e.g. a smoker
    /// recipe smelt in a furnace. `find_furnace_for` is block-exact.
    #[test]
    fn furnace_lookup_is_per_block() {
        let mgr = manager();
        let cobble = item_network_id("minecraft:cobblestone").unwrap();
        let furnace = mgr.find_furnace_for("furnace", &stack(cobble, 1));
        assert!(furnace.is_some(), "cobble smelts in a furnace");
        assert_eq!(furnace.unwrap().output.network_id, item_network_id("minecraft:stone").unwrap());
        // Whatever the first recipe for the input is, `find_furnace` must
        // return a furnace-block recipe for it.
        let any = mgr.find_furnace(&stack(cobble, 1)).expect("cobble smelts");
        assert_eq!(any.block, "furnace");
        // Cook durations follow PocketMine `FurnaceType` metadata.
        assert_eq!(CraftingManager::furnace_cook_ticks("furnace"), 200);
        assert_eq!(CraftingManager::furnace_cook_ticks("blast_furnace"), 100);
        assert_eq!(CraftingManager::furnace_cook_ticks("smoker"), 100);
        assert_eq!(CraftingManager::furnace_cook_ticks("campfire"), 600);
        assert_eq!(CraftingManager::furnace_cook_ticks("soul_campfire"), 600);
    }

    /// PocketMine checks container-change recipes *before* potion-type
    /// recipes and preserves the input meta. Potion (meta 4) + dragon's
    /// breath is not a container change in the data (splash potion is), but
    /// potion (meta 4) + gunpowder must travel Potion -> Splash Potion
    /// with meta 4 kept.
    #[test]
    fn brewing_container_change_keeps_meta_and_wins() {
        let mgr = manager();
        let potion_id = item_network_id("minecraft:potion").unwrap();
        let mut potion = ItemStack::new(potion_id, 1);
        potion.meta = 4;
        let gunpowder = item_network_id("minecraft:gunpowder").unwrap();
        let out = mgr
            .brewing_result(&potion, &ItemStack::new(gunpowder, 1))
            .expect("potion + gunpowder is a container change");
        assert_eq!(out.network_id, item_network_id("minecraft:splash_potion").unwrap());
        assert_eq!(out.meta, 4, "container changes keep the input meta");
        // A known potion-type recipe still works and keeps its own meta.
        let nether_wart = item_network_id("minecraft:nether_wart").unwrap();
        if let Some(type_out) = mgr.brewing_result(&potion, &ItemStack::new(nether_wart, 1)) {
            assert_eq!(type_out.network_id, potion_id);
            assert_ne!(type_out.meta, potion.meta);
        }
    }

    /// `CraftingManager::recipe_by_network_id` implements
    /// `recipeId - RECIPE_ID_OFFSET` against the shaped/shapeless/furnace
    /// serialization order.
    #[test]
    fn network_id_lookup_roundtrips_the_book() {
        let mgr = manager();
        let total = mgr.recipe_count() as u32;
        assert!(mgr.has_network_id(1));
        assert!(mgr.has_network_id(total));
        assert!(!mgr.has_network_id(0), "the client rejects recipe id 0");
        assert!(!mgr.has_network_id(total + 1));
        let first = mgr.recipe_by_network_id(1).expect("id 1 is the first shaped recipe");
        assert_eq!(first.result(), mgr.shaped[0].result);
        let kind = mgr.recipe_by_network_id(1 + mgr.shaped.len() as u32).unwrap();
        assert_eq!(kind.result(), mgr.shapeless[0].result);
        let kind = mgr
            .recipe_by_network_id((1 + mgr.shaped.len() as u32) + mgr.shapeless.len() as u32)
            .unwrap();
        assert_eq!(kind.result(), mgr.furnace[0].output);
        assert_eq!(kind.ingredients().len(), 1);
    }

    /// PocketMine `beginCrafting` rejects repetitions below 1 and recipe ids
    /// outside the crafting book.
    #[test]
    fn craft_recipe_rejects_zero_repetitions_and_unknown_recipes() {
        let mgr = manager();
        let mut inventory = PlayerInventory::new();
        let request = ItemStackRequest::new(
            90,
            vec![ItemStackRequestAction::CraftingRecipe {
                recipe_network_id: 1,
                repetitions: 0,
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, mgr, &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_ERROR);
        let unknown = mgr.recipe_count() as u32 + 100;
        let request = ItemStackRequest::new(
            91,
            vec![ItemStackRequestAction::CraftingRecipe {
                recipe_network_id: unknown,
                repetitions: 1,
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, mgr, &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_ERROR);
    }

    /// `CreativeCreate` resolves items by the creative item network id the
    /// client saw in `CreativeContentPacket`, so the catalog must be parsed
    /// from the exact wire sent at spawn.
    #[test]
    fn creative_catalog_parses_the_sent_wire() {
        let catalog = creative_catalog();
        assert!(catalog.len() > 100, "catalog entries: {}", catalog.len());
        assert!(
            catalog.iter().filter(|item| !item.is_empty()).count() > 100,
            "the catalog must hold real stacks"
        );
    }

    /// Spawn eggs are ordinary entries of the catalog the client receives
    /// (the BDS capture), so they can be dragged out like any other item and
    /// `CreativeCreate` resolves their `creative_item_id` back to the egg.
    #[test]
    fn spawn_eggs_are_in_the_creative_catalog() {
        let catalog = creative_catalog();
        for name in ["zombie", "chicken", "creeper", "cow"] {
            let egg = item_network_id(&format!("minecraft:{name}_spawn_egg"))
                .unwrap_or_else(|| panic!("{name}_spawn_egg is in the item registry"));
            assert!(
                catalog.iter().any(|item| item.network_id == egg),
                "{name}_spawn_egg is missing from the creative catalog"
            );
        }
    }

    /// A crafted result is staged in the created-item output and only appears
    /// in the inventory when the client takes it from `UI_CREATED_OUTPUT`.
    #[test]
    fn crafting_recipe_stages_the_result_for_the_created_output_slot() {
        let mgr = manager();
        let mut inventory = PlayerInventory::new();
        let request = ItemStackRequest::new(
            95,
            vec![
                ItemStackRequestAction::CraftingRecipe {
                    recipe_network_id: 1,
                    repetitions: 1,
                },
                ItemStackRequestAction::Take {
                    count: 1,
                    source: slot(UI_CREATED_OUTPUT, CREATED_ITEM_SLOT),
                    destination: slot(UI_HOTBAR, 0),
                },
            ],
        );
        let outcome = apply_item_stack_request(&mut inventory, mgr, &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_OK);
        let expected = mgr.recipe_by_network_id(1).unwrap().result();
        let placed = inventory.window_slot(WINDOW_ID_INVENTORY, 0).unwrap();
        assert_eq!(placed.network_id, expected.network_id);
        assert_eq!(placed.count, expected.count.min(1));
    }

    /// PocketMine's `CraftingTransaction` balances across the whole
    /// inventory: 1+1 in two slots must satisfy a 2x consumption. The old
    /// single-stack check failed that case.
    #[test]
    fn consume_ingredient_spans_multiple_stacks() {
        let planks = item_network_id("minecraft:oak_planks").unwrap();
        let mut inventory = PlayerInventory::new();
        inventory.set_window_slot(WINDOW_ID_INVENTORY, 0, stack(planks, 1));
        inventory.set_window_slot(WINDOW_ID_INVENTORY, 1, stack(planks, 1));
        let ingredient = RecipeIngredient::Exact { network_id: planks, meta: 0 };
        assert!(consume_ingredient(&mut inventory, &ingredient, &manager().tags, 2));
        assert!(inventory.slots().iter().all(ItemStack::is_empty));
        // Insufficient total must fail without touching anything.
        let mut inventory = PlayerInventory::new();
        inventory.set_window_slot(WINDOW_ID_INVENTORY, 0, stack(planks, 1));
        assert!(!consume_ingredient(&mut inventory, &ingredient, &manager().tags, 2));
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 0).unwrap().count, 1);
    }

    /// PocketMine `removeItemFromSlot` rejects count 0 / too-large counts,
    /// and `addItemToSlot` rejects placing more than the cursor holds; the
    /// old code silently clamped to a no-op (count 0 succeeded).
    #[test]
    fn take_place_reject_impossible_counts() {
        let mut inventory = PlayerInventory::new();
        inventory.set_window_slot(WINDOW_ID_INVENTORY, 0, stack(1, 5));
        let request = ItemStackRequest::new(
            92,
            vec![ItemStackRequestAction::Take {
                count: 0,
                source: slot(UI_INVENTORY, 0),
                destination: slot(UI_HOTBAR, 1),
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, manager(), &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_ERROR);
        assert_eq!(inventory.window_slot(WINDOW_ID_INVENTORY, 0).unwrap().count, 5);
        let request = ItemStackRequest::new(
            93,
            vec![ItemStackRequestAction::Take {
                count: 6,
                source: slot(UI_INVENTORY, 0),
                destination: slot(UI_HOTBAR, 1),
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, manager(), &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_ERROR);
    }

    /// A Drop must reach the crafting grid too: the client names it with the
    /// `UI_CRAFTING_INPUT` container and the `UIInventorySlotOffset` slots
    /// (28..=31 for the 2x2 grid). A partial drop must also report the
    /// remainder, not an empty stack.
    #[test]
    fn drop_reports_remainder_and_works_in_the_crafting_grid() {
        let mut inventory = PlayerInventory::new();
        inventory.set_craft_slot(true, 0, stack(1, 64));
        let request = ItemStackRequest::new(
            94,
            vec![ItemStackRequestAction::Drop {
                count: 10,
                source: slot(UI_CRAFTING_INPUT, UI_CRAFT_2X2_SLOT),
                randomly: false,
            }],
        );
        let outcome = apply_item_stack_request(&mut inventory, manager(), &request, false, &[]);
        assert_eq!(outcome.response.status, STATUS_OK);
        assert_eq!(outcome.dropped, vec![stack(1, 10)]);
        assert_eq!(inventory.craft_slot(true, 0).unwrap().count, 54);
        assert_eq!(outcome.changed.len(), 1);
        assert_eq!(outcome.changed[0].1.count, 54);
    }
}
