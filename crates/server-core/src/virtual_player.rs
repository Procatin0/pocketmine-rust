//! Server-side survival, XP, inventory, and container state for virtual (Java
//! bridge) players so Bedrock and Java share one authoritative game backend.

use bedrock_protocol::ItemStack;
use bedrock_protocol::types::Vector3f;
use bedrock_world::block_states::ContainerKind;
use java_bridge::{VirtualItem, VirtualTitle, VirtualVitals, VirtualWindowState, VirtualWindowSync};

use crate::anvil::AnvilInventory;
use crate::block_container::BlockContainer;
use crate::crafting::{CraftingTableInventory, PlayerCraftingInventory};
use crate::inventory::{
    HOTBAR_SIZE, INVENTORY_SIZE, PlayerInventory, WINDOW_ID_ARMOR, WINDOW_ID_INVENTORY,
    WINDOW_ID_OFFHAND, item_canonical_name, max_stack_size, resolve_item,
};
use crate::survival::{
    FurnaceState, HURT_INVULNERABILITY_TICKS, PlayerSurvivalState, apply_armor_damage_reduction,
    damage_worn_armor, total_xp_points,
};
use crate::world_state::WorldState;

/// Java window click drag phase (`mode == 5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    Left,
    Right,
}

/// Active container screen open for a virtual Java player.
#[derive(Debug, Clone)]
pub struct VirtualOpenContainer {
    pub window_id: u8,
    pub open_screen_pending: bool,
    pub kind: String,
    pub title: String,
    pub position: (i32, i32, i32),
    /// Backing storage slots (chest/barrel/shulker/hopper/dispenser/dropper/furnace/brewing).
    pub slots: Vec<ItemStack>,
    pub crafting_big: CraftingTableInventory,
    pub anvil: AnvilInventory,
    pub properties: Vec<(i16, i16)>,
    pub last_furnace_sync: Option<(i32, i32, i32)>,
}

impl VirtualOpenContainer {
    fn container_slot_count(&self) -> usize {
        match self.kind.as_str() {
            "crafting_table" => 10,
            "anvil" => 3,
            _ => self.slots.len(),
        }
    }

    pub fn wire_slots(&self) -> Vec<Option<VirtualItem>> {
        match self.kind.as_str() {
            "crafting_table" => {
                let mut out = Vec::with_capacity(10);
                out.push(bedrock_item_to_virtual(&self.crafting_big.inventory.result));
                for item in &self.crafting_big.inventory.grid.slots {
                    out.push(bedrock_item_to_virtual(item));
                }
                out
            }
            "anvil" => vec![
                bedrock_item_to_virtual(&self.anvil.left),
                bedrock_item_to_virtual(&self.anvil.right),
                bedrock_item_to_virtual(&self.anvil.result),
            ],
            _ => self.slots.iter().map(bedrock_item_to_virtual).collect(),
        }
    }

    fn is_furnace(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "furnace" | "blast_furnace" | "smoker" | "lit_furnace" | "lit_blast_furnace" | "lit_smoker"
        )
    }

    fn has_world_storage(&self) -> bool {
        !matches!(self.kind.as_str(), "crafting_table" | "anvil")
    }
}

/// Logical destination addressed by a Java window slot index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotTarget {
    Outside,
    SmallCraftResult,
    SmallCraftInput(usize),
    Armor(usize),
    InvSlot(usize),
    Offhand,
    BigCraftResult,
    BigCraftInput(usize),
    AnvilInput(usize),
    AnvilResult,
    Storage(usize),
}

/// Authoritative server-side state for one online Java player.
#[derive(Debug, Clone)]
pub struct VirtualPlayerState {
    pub name: String,
    pub runtime_id: u64,
    pub world_name: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub gamemode: i32,
    pub is_flying: bool,
    pub is_dead: bool,
    /// Name of the player credited with the last hit, used by the death
    /// message (`Living::getLastDamageCause()`).
    pub last_damage_by: Option<String>,
    pub health: f32,
    pub max_health: f32,
    pub food: f32,
    pub saturation: f32,
    pub air: i16,
    pub xp_level: i32,
    pub xp_progress: f32,
    pub spawn_point: Option<(f64, f64, f64)>,
    pub survival: PlayerSurvivalState,
    pub inventory: PlayerInventory,
    pub crafting_small: PlayerCraftingInventory,
    pub open_container: Option<VirtualOpenContainer>,
    pub window_seq: u8,
    pub state_id: i32,
    pub drag_mode: Option<DragMode>,
    pub drag_slots: Vec<i16>,
    pub dirty_player_inv: bool,
    pub dirty_container: bool,
    pub closed_window_id: Option<u8>,
    pub pending_pickups: Vec<(u64, i32)>,
    pub pending_titles: Vec<VirtualTitle>,
}

impl VirtualPlayerState {
    pub fn new(
        name: String,
        runtime_id: u64,
        world_name: String,
        x: f64,
        y: f64,
        z: f64,
        gamemode: i32,
        health: f32,
    ) -> Self {
        let max_health = 20.0;
        let hp = if health > 0.0 {
            health.min(max_health)
        } else {
            max_health
        };
        Self {
            name,
            runtime_id,
            world_name,
            x,
            y,
            z,
            yaw: 0.0,
            pitch: 0.0,
            gamemode,
            is_flying: false,
            is_dead: false,
            last_damage_by: None,
            health: hp,
            max_health,
            food: 20.0,
            saturation: 5.0,
            air: 300,
            xp_level: 0,
            xp_progress: 0.0,
            spawn_point: None,
            survival: PlayerSurvivalState::default(),
            inventory: PlayerInventory::new(),
            crafting_small: PlayerCraftingInventory::new(),
            open_container: None,
            window_seq: 1,
            state_id: 1,
            drag_mode: None,
            drag_slots: Vec::new(),
            dirty_player_inv: true,
            dirty_container: false,
            closed_window_id: None,
            pending_pickups: Vec::new(),
            pending_titles: Vec::new(),
        }
    }

    pub fn vitals(&self) -> VirtualVitals {
        VirtualVitals {
            health: self.health,
            max_health: self.max_health,
            food: self.food.round().clamp(0.0, 20.0) as i32,
            saturation: self.saturation,
            xp_level: self.xp_level,
            xp_progress: self.xp_progress.clamp(0.0, 1.0),
            xp_total: total_xp_points(self.xp_level, self.xp_progress),
            is_dead: self.is_dead,
            gamemode: self.gamemode,
            hurt_ticks: self.survival.hurt_ticks,
            air: self.air,
        }
    }

    pub fn bump_player_inv(&mut self) {
        self.state_id = self.state_id.wrapping_add(1).max(1);
        self.dirty_player_inv = true;
    }

    pub fn bump_container(&mut self) {
        self.state_id = self.state_id.wrapping_add(1).max(1);
        self.dirty_container = true;
        self.dirty_player_inv = true;
    }

    pub fn sync_vitals_into_context(&self, ctx: &mut php_plugin_bridge::PlayerContext) {
        ctx.gamemode = self.gamemode.max(0) as u32;
        ctx.health = self.health;
        ctx.max_health = self.max_health;
        ctx.food = self.food;
        ctx.saturation = self.saturation;
        ctx.xp = total_xp_points(self.xp_level, self.xp_progress) as f32;
        ctx.xp_level = self.xp_level;
        ctx.air = self.air;
        ctx.is_flying = self.is_flying;
        ctx.spawn_point = self.spawn_point.map(|(x, y, z)| [x, y, z]);
    }

    pub fn apply_damage(&mut self, raw_damage: f32, cause: i32) -> f32 {
        if raw_damage <= 0.0 || self.is_dead || self.gamemode == 1 || self.gamemode == 3 {
            return 0.0;
        }
        let ignores_invulnerability = matches!(
            cause,
            php_plugin_bridge::events::CAUSE_VOID | php_plugin_bridge::events::CAUSE_SUICIDE
        );
        let reduced = apply_armor_damage_reduction(raw_damage, self.inventory.armor_slots(), cause);
        if reduced <= 0.0 {
            return 0.0;
        }
        // Bedrock/vanilla: durante la inmunidad solo se aplica el exceso sobre
        // el último golpe; si no lo supera, el golpe se cancela y no desgasta
        // armadura (ver `PlayerSurvivalState::absorb_hurt`).
        let applied = if ignores_invulnerability {
            self.survival.last_hurt_damage = reduced;
            self.survival.hurt_ticks = HURT_INVULNERABILITY_TICKS;
            reduced
        } else {
            match self.survival.absorb_hurt(reduced) {
                Some(applied) => applied,
                None => return 0.0,
            }
        };
        if damage_worn_armor(self.inventory.armor_slots_mut(), raw_damage, cause) {
            self.bump_player_inv();
        }
        self.health = (self.health - applied).clamp(0.0, self.max_health);
        if self.health <= 0.0 {
            self.is_dead = true;
        }
        applied
    }

    pub fn kill(&mut self) {
        self.health = 0.0;
        self.is_dead = true;
        self.survival.fire_ticks = 0;
        self.survival.hurt_ticks = HURT_INVULNERABILITY_TICKS;
    }

    pub fn respawn(&mut self, world_spawn: (f64, f64, f64)) -> (f64, f64, f64) {
        let target = self.spawn_point.unwrap_or(world_spawn);
        self.is_dead = false;
        self.health = self.max_health;
        self.food = 20.0;
        self.saturation = 5.0;
        self.air = 300;
        self.survival = PlayerSurvivalState::default();
        self.x = target.0;
        self.y = target.1;
        self.z = target.2;
        self.bump_player_inv();
        target
    }

    pub fn player_window_slots(&self) -> Vec<Option<VirtualItem>> {
        let mut out = Vec::with_capacity(46);
        out.push(bedrock_item_to_virtual(&self.crafting_small.inventory.result));
        for item in &self.crafting_small.inventory.grid.slots {
            out.push(bedrock_item_to_virtual(item));
        }
        for i in 0..4 {
            let item = self.inventory.armor_slots().get(i);
            out.push(item.and_then(bedrock_item_to_virtual));
        }
        for i in 9..INVENTORY_SIZE {
            out.push(
                self.inventory
                    .window_slot(WINDOW_ID_INVENTORY, i as u32)
                    .and_then(bedrock_item_to_virtual),
            );
        }
        for i in 0..HOTBAR_SIZE {
            out.push(
                self.inventory
                    .window_slot(WINDOW_ID_INVENTORY, i as u32)
                    .and_then(bedrock_item_to_virtual),
            );
        }
        out.push(bedrock_item_to_virtual(&self.inventory.offhand()));
        out
    }

    pub fn take_sync(&mut self) -> Option<VirtualWindowSync> {
        let open_changed = self
            .open_container
            .as_ref()
            .is_some_and(|c| c.open_screen_pending)
            || self.dirty_container;
        if !self.dirty_player_inv && !open_changed && self.closed_window_id.is_none() {
            return None;
        }
        let open = if let Some(ref mut container) = self.open_container {
            if container.open_screen_pending || self.dirty_container {
                let state = VirtualWindowState {
                    window_id: container.window_id,
                    open_screen: container.open_screen_pending,
                    kind: container.kind.clone(),
                    title: container.title.clone(),
                    slots: container.wire_slots(),
                    properties: container.properties.clone(),
                };
                container.open_screen_pending = false;
                self.dirty_container = false;
                Some(state)
            } else {
                None
            }
        } else {
            self.dirty_container = false;
            None
        };
        let sync = VirtualWindowSync {
            state_id: self.state_id,
            held_slot: self.inventory.selected_hotbar_slot(),
            player_inv_dirty: self.dirty_player_inv,
            player_slots: self.player_window_slots(),
            carried: bedrock_item_to_virtual(&self.inventory.cursor_item()),
            open,
            closed_window_id: self.closed_window_id.take(),
        };
        self.dirty_player_inv = false;
        Some(sync)
    }

    /// Sets Java player inventory window `0` slot `java_slot` (`0..=45`), used by Creative menu.
    pub fn set_creative_slot(&mut self, java_slot: i16, item: Option<VirtualItem>) -> bool {
        let stack = item
            .as_ref()
            .and_then(virtual_item_to_bedrock)
            .unwrap_or_else(ItemStack::empty);
        let target = self.resolve_slot(0, java_slot);
        match target {
            SlotTarget::Outside | SlotTarget::SmallCraftResult | SlotTarget::BigCraftResult | SlotTarget::AnvilResult => {
                false
            }
            _ => {
                self.write_slot_basic(&target, stack);
                self.bump_player_inv();
                true
            }
        }
    }

    /// Opens a chest, barrel, hopper, dispenser, dropper, shulker box, furnace, crafting table, or anvil.
    pub fn open_container_block(
        &mut self,
        kind: ContainerKind,
        position: (i32, i32, i32),
        world: &WorldState,
    ) -> bool {
        if self.open_container.is_some() {
            self.close_open_container(world);
        }
        let kind_name = kind.name().to_string();
        let (title, slots, crafting_big, anvil, properties) = match kind {
            ContainerKind::CraftingTable => (
                "Crafting".to_string(),
                Vec::new(),
                CraftingTableInventory::new(),
                AnvilInventory::new(),
                Vec::new(),
            ),
            ContainerKind::Anvil => (
                "Repair & Name".to_string(),
                Vec::new(),
                CraftingTableInventory::new(),
                AnvilInventory::new(),
                Vec::new(),
            ),
            _ => {
                let Some(slot_count) = BlockContainer::slot_count(kind) else {
                    return false;
                };
                let slots = world.container_slots(position, slot_count);
                let props = if matches!(
                    kind,
                    ContainerKind::Furnace | ContainerKind::BlastFurnace | ContainerKind::Smoker
                ) {
                    world
                        .furnace_state(position)
                        .map(furnace_properties_for)
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                (
                    container_title(kind),
                    slots,
                    CraftingTableInventory::new(),
                    AnvilInventory::new(),
                    props,
                )
            }
        };
        let win_id = self.window_seq;
        self.window_seq = if self.window_seq >= 100 { 1 } else { self.window_seq + 1 };
        self.open_container = Some(VirtualOpenContainer {
            window_id: win_id,
            open_screen_pending: true,
            kind: kind_name,
            title,
            position,
            slots,
            crafting_big,
            anvil,
            properties,
            last_furnace_sync: None,
        });
        self.bump_container();
        true
    }

    pub fn close_open_container(&mut self, world: &WorldState) {
        self.drag_mode = None;
        self.drag_slots.clear();
        if let Some(mut container) = self.open_container.take() {
            self.closed_window_id = Some(container.window_id);
            if container.has_world_storage() {
                world.set_container_slots(container.position, container.slots);
            } else {
                let drops = match container.kind.as_str() {
                    "crafting_table" => container.crafting_big.close_drops(),
                    "anvil" => container.anvil.close_drops(),
                    _ => Vec::new(),
                };
                self.return_or_drop_items(drops, world);
            }
        }
        let cursor = self.inventory.cursor_item();
        if !cursor.is_empty() {
            self.inventory.set_cursor(ItemStack::empty());
            self.return_or_drop_items(vec![cursor], world);
        }
        let craft_drops = self.crafting_small.inventory.close_drops();
        if !craft_drops.is_empty() {
            self.return_or_drop_items(craft_drops, world);
        }
        self.bump_player_inv();
    }

    fn return_or_drop_items(&mut self, items: Vec<ItemStack>, world: &WorldState) {
        for item in items {
            if item.is_empty() {
                continue;
            }
            let leftover = self.inventory.add_item(&item);
            if leftover > 0 {
                let mut dropped = item;
                dropped.count = leftover;
                self.spawn_dropped_item(dropped, world);
            }
        }
    }

    fn spawn_dropped_item(&self, item: ItemStack, world: &WorldState) {
        if item.is_empty() {
            return;
        }
        let yaw = (self.yaw as f32).to_radians();
        let pitch = (self.pitch as f32).to_radians();
        let speed = 0.35f32;
        let motion = Vector3f::new(
            -yaw.sin() * pitch.cos() * speed,
            -pitch.sin() * speed + 0.1,
            yaw.cos() * pitch.cos() * speed,
        );
        let origin = Vector3f::new(self.x as f32, (self.y + 1.32) as f32, self.z as f32);
        world.spawn_item_with_delay(origin, item, Some(motion), &self.name, 40);
    }

    /// Refreshes furnace fuel/smelt progress bars & slots when an open furnace is viewed.
    pub fn tick_open_furnace(&mut self, world: &WorldState) {
        let Some(ref mut container) = self.open_container else {
            return;
        };
        if !container.is_furnace() {
            return;
        }
        if let Some(state) = world.furnace_state(container.position) {
            let cook = state.cook_time.max(1);
            let scaled_prog = (state.smelt_progress * 200) / cook;
            let triple = (scaled_prog, state.remaining_fuel, state.total_fuel);
            if container.last_furnace_sync != Some(triple) {
                container.last_furnace_sync = Some(triple);
                container.properties = furnace_properties_for(state);
                self.dirty_container = true;
            }
        }
        let live_slots = world.container_slots(container.position, container.slots.len());
        if live_slots != container.slots {
            container.slots = live_slots;
            self.dirty_container = true;
            self.state_id = self.state_id.wrapping_add(1).max(1);
        }
    }

    /// Executes an authoritative Java `window_click` (normal, shift-move, number swap, clone, drop, drag).
    pub fn apply_window_click(
        &mut self,
        window_id: u8,
        slot: i16,
        button: i8,
        mode: i32,
        world: &WorldState,
    ) -> bool {
        let open_id = self.open_container.as_ref().map(|c| c.window_id).unwrap_or(0);
        if window_id != 0 && window_id != open_id {
            self.bump_player_inv();
            return false;
        }
        if mode == 5 {
            return self.handle_drag_click(window_id, slot, button, world);
        }
        let target = self.resolve_slot(window_id, slot);
        match mode {
            0 => self.handle_normal_click(target, button, world),
            1 => self.handle_shift_click(target, world),
            2 => self.handle_number_swap(target, button, world),
            3 => self.handle_creative_clone(target),
            4 => self.handle_drop_click(target, button, world),
            6 => self.handle_double_click(window_id, target, world),
            _ => {
                self.bump_player_inv();
                false
            }
        }
    }

    fn handle_normal_click(&mut self, target: SlotTarget, button: i8, world: &WorldState) -> bool {
        if target == SlotTarget::Outside {
            let cursor = self.inventory.cursor_item();
            if cursor.is_empty() {
                return false;
            }
            if button == 0 {
                self.inventory.set_cursor(ItemStack::empty());
                self.spawn_dropped_item(cursor, world);
            } else if button == 1 {
                let mut drop_one = cursor.clone();
                drop_one.count = 1;
                let mut rest = cursor;
                rest.count = rest.count.saturating_sub(1);
                if rest.count == 0 {
                    rest = ItemStack::empty();
                }
                self.inventory.set_cursor(rest);
                self.spawn_dropped_item(drop_one, world);
            }
            self.bump_player_inv();
            return true;
        }

        if matches!(
            target,
            SlotTarget::SmallCraftResult | SlotTarget::BigCraftResult | SlotTarget::AnvilResult
        ) {
            return self.take_crafted_or_repaired_to_cursor(target);
        }

        let furnace_out = self.is_furnace_output(&target);
        let mut slot_item = self.read_slot(&target);
        let mut cursor = self.inventory.cursor_item();
        let right = button == 1;

        if furnace_out {
            if !cursor.is_empty() || slot_item.is_empty() {
                self.bump_container();
                return false;
            }
            self.inventory.set_cursor(slot_item);
            self.write_slot_with_world(&target, ItemStack::empty(), world);
            self.bump_container();
            return true;
        }

        if cursor.is_empty() {
            if slot_item.is_empty() {
                return false;
            }
            if right {
                let take = (slot_item.count + 1) / 2;
                let mut picked = slot_item.clone();
                picked.count = take;
                slot_item.count -= take;
                if slot_item.count == 0 {
                    slot_item = ItemStack::empty();
                }
                self.inventory.set_cursor(picked);
                self.write_slot_with_world(&target, slot_item, world);
            } else {
                self.inventory.set_cursor(slot_item);
                self.write_slot_with_world(&target, ItemStack::empty(), world);
            }
        } else if slot_item.is_empty() {
            if right {
                let mut single = cursor.clone();
                single.count = 1;
                cursor.count -= 1;
                if cursor.count == 0 {
                    cursor = ItemStack::empty();
                }
                self.inventory.set_cursor(cursor);
                self.write_slot_with_world(&target, single, world);
            } else {
                self.inventory.set_cursor(ItemStack::empty());
                self.write_slot_with_world(&target, cursor, world);
            }
        } else if items_stackable(&cursor, &slot_item) {
            let max_stack = max_stack_size(slot_item.network_id);
            let space = max_stack.saturating_sub(slot_item.count);
            if space > 0 {
                let move_count = if right { 1.min(space) } else { cursor.count.min(space) };
                slot_item.count += move_count;
                cursor.count -= move_count;
                if cursor.count == 0 {
                    cursor = ItemStack::empty();
                }
                self.inventory.set_cursor(cursor);
                self.write_slot_with_world(&target, slot_item, world);
            }
        } else {
            self.inventory.set_cursor(slot_item);
            self.write_slot_with_world(&target, cursor, world);
        }
        self.bump_container();
        true
    }

    fn take_crafted_or_repaired_to_cursor(&mut self, target: SlotTarget) -> bool {
        let (preview, anvil_cost) = match target {
            SlotTarget::SmallCraftResult => (self.crafting_small.inventory.result.clone(), 0),
            SlotTarget::BigCraftResult => (
                self.open_container
                    .as_ref()
                    .map(|c| c.crafting_big.inventory.result.clone())
                    .unwrap_or_else(ItemStack::empty),
                0,
            ),
            SlotTarget::AnvilResult => self
                .open_container
                .as_ref()
                .map(|c| (c.anvil.result.clone(), c.anvil.cost))
                .unwrap_or((ItemStack::empty(), 0)),
            _ => return false,
        };
        if preview.is_empty() {
            return false;
        }
        if matches!(target, SlotTarget::AnvilResult) && self.gamemode != 1 && self.xp_level < anvil_cost {
            return false;
        }
        let cursor = self.inventory.cursor_item();
        let max_stack = max_stack_size(preview.network_id);
        let fits_cursor = cursor.is_empty()
            || (items_stackable(&cursor, &preview) && cursor.count + preview.count <= max_stack);
        if !fits_cursor {
            return false;
        }

        let taken = match target {
            SlotTarget::SmallCraftResult => self.crafting_small.take_result(),
            SlotTarget::BigCraftResult => self
                .open_container
                .as_mut()
                .and_then(|c| c.crafting_big.take_result()),
            SlotTarget::AnvilResult => self
                .open_container
                .as_mut()
                .and_then(|c| c.anvil.take_result())
                .map(|(item, cost)| {
                    if self.gamemode != 1 {
                        self.xp_level = (self.xp_level - cost).max(0);
                    }
                    item
                }),
            _ => None,
        };
        let Some(result) = taken else {
            return false;
        };
        let mut next_cursor = cursor;
        if next_cursor.is_empty() {
            next_cursor = result;
        } else {
            next_cursor.count += result.count;
        }
        self.inventory.set_cursor(next_cursor);
        self.bump_container();
        true
    }

    fn handle_shift_click(&mut self, target: SlotTarget, world: &WorldState) -> bool {
        if matches!(
            target,
            SlotTarget::SmallCraftResult | SlotTarget::BigCraftResult | SlotTarget::AnvilResult
        ) {
            let mut moved_any = false;
            for _ in 0..64 {
                let preview = self.read_slot(&target);
                if preview.is_empty() {
                    break;
                }
                if matches!(target, SlotTarget::AnvilResult) {
                    let cost = self.open_container.as_ref().map(|c| c.anvil.cost).unwrap_or(0);
                    if self.gamemode != 1 && self.xp_level < cost {
                        break;
                    }
                }
                if !self.can_fit_all(&preview) {
                    break;
                }
                let taken = match target {
                    SlotTarget::SmallCraftResult => self.crafting_small.take_result(),
                    SlotTarget::BigCraftResult => self
                        .open_container
                        .as_mut()
                        .and_then(|c| c.crafting_big.take_result()),
                    SlotTarget::AnvilResult => self
                        .open_container
                        .as_mut()
                        .and_then(|c| c.anvil.take_result())
                        .map(|(item, cost)| {
                            if self.gamemode != 1 {
                                self.xp_level = (self.xp_level - cost).max(0);
                            }
                            item
                        }),
                    _ => None,
                };
                let Some(item) = taken else {
                    break;
                };
                self.inventory.add_item(&item);
                moved_any = true;
                if matches!(target, SlotTarget::AnvilResult) {
                    break;
                }
            }
            if moved_any {
                self.bump_container();
            }
            return moved_any;
        }

        let mut stack = self.read_slot(&target);
        if stack.is_empty() {
            return false;
        }
        match target {
            SlotTarget::Storage(_)
            | SlotTarget::SmallCraftInput(_)
            | SlotTarget::BigCraftInput(_)
            | SlotTarget::AnvilInput(_)
            | SlotTarget::Armor(_)
            | SlotTarget::Offhand => {
                let leftover = self.inventory.add_item(&stack);
                if leftover == stack.count {
                    return false;
                }
                stack.count = leftover;
                self.write_slot_with_world(
                    &target,
                    if leftover == 0 { ItemStack::empty() } else { stack },
                    world,
                );
                self.bump_container();
                true
            }
            SlotTarget::InvSlot(idx) => {
                if self.open_container.is_some() {
                    let leftover = self.move_into_open_container(stack.clone(), world);
                    if leftover != stack.count {
                        stack.count = leftover;
                        self.inventory.set_window_slot(
                            WINDOW_ID_INVENTORY,
                            idx as u32,
                            if leftover == 0 { ItemStack::empty() } else { stack },
                        );
                        self.bump_container();
                        return true;
                    }
                    return false;
                }
                // Within player inventory: hotbar (0..9) <-> main storage (9..36).
                let range = if idx < HOTBAR_SIZE {
                    HOTBAR_SIZE..INVENTORY_SIZE
                } else {
                    0..HOTBAR_SIZE
                };
                let leftover = self.move_into_inv_range(stack.clone(), range);
                if leftover == stack.count {
                    return false;
                }
                stack.count = leftover;
                self.inventory.set_window_slot(
                    WINDOW_ID_INVENTORY,
                    idx as u32,
                    if leftover == 0 { ItemStack::empty() } else { stack },
                );
                self.bump_player_inv();
                true
            }
            SlotTarget::Outside
            | SlotTarget::SmallCraftResult
            | SlotTarget::BigCraftResult
            | SlotTarget::AnvilResult => false,
        }
    }

    fn handle_number_swap(&mut self, target: SlotTarget, button: i8, world: &WorldState) -> bool {
        if matches!(
            target,
            SlotTarget::Outside
                | SlotTarget::SmallCraftResult
                | SlotTarget::BigCraftResult
                | SlotTarget::AnvilResult
        ) || self.is_furnace_output(&target)
        {
            return false;
        }
        let swap_target = if button == 40 {
            SlotTarget::Offhand
        } else if (0..HOTBAR_SIZE as i8).contains(&button) {
            SlotTarget::InvSlot(button as usize)
        } else {
            return false;
        };
        if swap_target == target {
            return false;
        }
        let a = self.read_slot(&target);
        let b = self.read_slot(&swap_target);
        self.write_slot_with_world(&target, b, world);
        self.write_slot_with_world(&swap_target, a, world);
        self.bump_container();
        true
    }

    fn handle_creative_clone(&mut self, target: SlotTarget) -> bool {
        if self.gamemode != 1 {
            return false;
        }
        let mut item = self.read_slot(&target);
        if item.is_empty() {
            return false;
        }
        item.count = max_stack_size(item.network_id);
        self.inventory.set_cursor(item);
        self.bump_player_inv();
        true
    }

    fn handle_drop_click(&mut self, target: SlotTarget, button: i8, world: &WorldState) -> bool {
        if matches!(
            target,
            SlotTarget::Outside
                | SlotTarget::SmallCraftResult
                | SlotTarget::BigCraftResult
                | SlotTarget::AnvilResult
        ) {
            return false;
        }
        let mut current = self.read_slot(&target);
        if current.is_empty() {
            return false;
        }
        let drop_all = button == 1;
        let dropped = if drop_all || current.count <= 1 {
            self.write_slot_with_world(&target, ItemStack::empty(), world);
            current
        } else {
            let mut one = current.clone();
            one.count = 1;
            current.count -= 1;
            self.write_slot_with_world(&target, current, world);
            one
        };
        self.spawn_dropped_item(dropped, world);
        self.bump_container();
        true
    }

    fn handle_double_click(&mut self, window_id: u8, target: SlotTarget, world: &WorldState) -> bool {
        if target == SlotTarget::Outside {
            return false;
        }
        let mut cursor = self.inventory.cursor_item();
        if cursor.is_empty() {
            return false;
        }
        let max_stack = max_stack_size(cursor.network_id);
        let total_slots = self.window_slot_count(window_id);
        for s in 0..total_slots {
            if cursor.count >= max_stack {
                break;
            }
            let cand_target = self.resolve_slot(window_id, s as i16);
            if matches!(
                cand_target,
                SlotTarget::SmallCraftResult | SlotTarget::BigCraftResult | SlotTarget::AnvilResult
            ) {
                continue;
            }
            let mut item = self.read_slot(&cand_target);
            if item.is_empty() || !items_stackable(&cursor, &item) {
                continue;
            }
            let take = (max_stack - cursor.count).min(item.count);
            cursor.count += take;
            item.count -= take;
            self.write_slot_with_world(
                &cand_target,
                if item.count == 0 { ItemStack::empty() } else { item },
                world,
            );
        }
        self.inventory.set_cursor(cursor);
        self.bump_container();
        true
    }

    fn handle_drag_click(&mut self, window_id: u8, slot: i16, button: i8, world: &WorldState) -> bool {
        match button {
            0 | 4 => {
                self.drag_mode = Some(if button == 0 { DragMode::Left } else { DragMode::Right });
                self.drag_slots.clear();
                true
            }
            1 | 5 => {
                if self.drag_mode.is_some() && slot >= 0 && !self.drag_slots.contains(&slot) {
                    self.drag_slots.push(slot);
                }
                true
            }
            2 | 6 => {
                let mode = self.drag_mode.take();
                let slots = std::mem::take(&mut self.drag_slots);
                let Some(mode) = mode else {
                    return false;
                };
                let mut cursor = self.inventory.cursor_item();
                if cursor.is_empty() || slots.is_empty() {
                    self.bump_container();
                    return false;
                }
                let per_slot = match mode {
                    DragMode::Left => (cursor.count / slots.len() as u16).max(1),
                    DragMode::Right => 1,
                };
                let max_stack = max_stack_size(cursor.network_id);
                for raw_slot in slots {
                    if cursor.is_empty() {
                        break;
                    }
                    let target = self.resolve_slot(window_id, raw_slot);
                    if matches!(
                        target,
                        SlotTarget::Outside
                            | SlotTarget::SmallCraftResult
                            | SlotTarget::BigCraftResult
                            | SlotTarget::AnvilResult
                    ) || self.is_furnace_output(&target)
                    {
                        continue;
                    }
                    let mut cur = self.read_slot(&target);
                    let give = per_slot.min(cursor.count);
                    if cur.is_empty() {
                        let mut placed = cursor.clone();
                        placed.count = give;
                        cursor.count -= give;
                        self.write_slot_with_world(&target, placed, world);
                    } else if items_stackable(&cur, &cursor) {
                        let room = max_stack.saturating_sub(cur.count).min(give);
                        cur.count += room;
                        cursor.count -= room;
                        self.write_slot_with_world(&target, cur, world);
                    }
                    if cursor.count == 0 {
                        cursor = ItemStack::empty();
                    }
                }
                self.inventory.set_cursor(cursor);
                self.bump_container();
                true
            }
            _ => false,
        }
    }

    fn is_furnace_output(&self, target: &SlotTarget) -> bool {
        matches!(target, SlotTarget::Storage(2))
            && self.open_container.as_ref().is_some_and(|c| c.is_furnace())
    }

    fn window_slot_count(&self, window_id: u8) -> usize {
        if window_id == 0 {
            return 46;
        }
        self.open_container
            .as_ref()
            .map(|c| c.container_slot_count() + 36)
            .unwrap_or(46)
    }

    fn resolve_slot(&self, window_id: u8, slot: i16) -> SlotTarget {
        if slot == -999 || slot < 0 {
            return SlotTarget::Outside;
        }
        let s = slot as usize;
        if window_id == 0 {
            return match s {
                0 => SlotTarget::SmallCraftResult,
                1..=4 => SlotTarget::SmallCraftInput(s - 1),
                5..=8 => SlotTarget::Armor(s - 5),
                9..=35 => SlotTarget::InvSlot(s),
                36..=44 => SlotTarget::InvSlot(s - 36),
                45 => SlotTarget::Offhand,
                _ => SlotTarget::Outside,
            };
        }
        let Some(ref container) = self.open_container else {
            return SlotTarget::Outside;
        };
        let n = container.container_slot_count();
        if s < n {
            return match container.kind.as_str() {
                "crafting_table" => {
                    if s == 0 {
                        SlotTarget::BigCraftResult
                    } else {
                        SlotTarget::BigCraftInput(s - 1)
                    }
                }
                "anvil" => match s {
                    0 | 1 => SlotTarget::AnvilInput(s),
                    2 => SlotTarget::AnvilResult,
                    _ => SlotTarget::Outside,
                },
                _ => SlotTarget::Storage(s),
            };
        }
        let p = s - n;
        if p < 27 {
            SlotTarget::InvSlot(9 + p)
        } else if p < 36 {
            SlotTarget::InvSlot(p - 27)
        } else {
            SlotTarget::Outside
        }
    }

    fn read_slot(&self, target: &SlotTarget) -> ItemStack {
        match *target {
            SlotTarget::Outside => ItemStack::empty(),
            SlotTarget::SmallCraftResult => self.crafting_small.inventory.result.clone(),
            SlotTarget::SmallCraftInput(i) => self
                .crafting_small
                .inventory
                .grid
                .slots
                .get(i)
                .cloned()
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::Armor(i) => self
                .inventory
                .armor_slots()
                .get(i)
                .cloned()
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::InvSlot(i) => self
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, i as u32)
                .cloned()
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::Offhand => self.inventory.offhand(),
            SlotTarget::BigCraftResult => self
                .open_container
                .as_ref()
                .map(|c| c.crafting_big.inventory.result.clone())
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::BigCraftInput(i) => self
                .open_container
                .as_ref()
                .and_then(|c| c.crafting_big.inventory.grid.slots.get(i))
                .cloned()
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::AnvilInput(0) => self
                .open_container
                .as_ref()
                .map(|c| c.anvil.left.clone())
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::AnvilInput(_) => self
                .open_container
                .as_ref()
                .map(|c| c.anvil.right.clone())
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::AnvilResult => self
                .open_container
                .as_ref()
                .map(|c| c.anvil.result.clone())
                .unwrap_or_else(ItemStack::empty),
            SlotTarget::Storage(i) => self
                .open_container
                .as_ref()
                .and_then(|c| c.slots.get(i))
                .cloned()
                .unwrap_or_else(ItemStack::empty),
        }
    }

    fn write_slot_basic(&mut self, target: &SlotTarget, item: ItemStack) {
        match *target {
            SlotTarget::Outside
            | SlotTarget::SmallCraftResult
            | SlotTarget::BigCraftResult
            | SlotTarget::AnvilResult => {}
            SlotTarget::SmallCraftInput(i) => {
                self.crafting_small.inventory.set_input(i, item);
                self.crafting_small.update_result();
            }
            SlotTarget::Armor(i) => {
                self.inventory.set_window_slot(WINDOW_ID_ARMOR, i as u32, item);
            }
            SlotTarget::InvSlot(i) => {
                self.inventory
                    .set_window_slot(WINDOW_ID_INVENTORY, i as u32, item);
            }
            SlotTarget::Offhand => {
                self.inventory.set_window_slot(WINDOW_ID_OFFHAND, 0, item);
            }
            SlotTarget::BigCraftInput(i) => {
                if let Some(ref mut container) = self.open_container {
                    container.crafting_big.inventory.set_input(i, item);
                    container.crafting_big.update_result();
                }
            }
            SlotTarget::AnvilInput(i) => {
                if let Some(ref mut container) = self.open_container {
                    if i == 0 {
                        container.anvil.left = item;
                    } else {
                        container.anvil.right = item;
                    }
                    container.anvil.update_result();
                    container.properties = if container.anvil.cost > 0 {
                        vec![(0, container.anvil.cost.min(i16::MAX as i32) as i16)]
                    } else {
                        vec![(0, 0)]
                    };
                }
            }
            SlotTarget::Storage(i) => {
                if let Some(ref mut container) = self.open_container {
                    if let Some(slot) = container.slots.get_mut(i) {
                        *slot = item;
                    }
                }
            }
        }
    }

    fn write_slot_with_world(&mut self, target: &SlotTarget, item: ItemStack, world: &WorldState) {
        self.write_slot_basic(target, item);
        if matches!(target, SlotTarget::Storage(_)) {
            if let Some(ref container) = self.open_container {
                if container.has_world_storage() {
                    world.set_container_slots(container.position, container.slots.clone());
                }
            }
        }
    }

    fn can_fit_all(&self, item: &ItemStack) -> bool {
        let mut needed = item.count;
        let max_stack = max_stack_size(item.network_id);
        for slot in self.inventory.slots() {
            if slot.is_empty() {
                return true;
            }
            if items_stackable(slot, item) && slot.count < max_stack {
                needed = needed.saturating_sub(max_stack - slot.count);
                if needed == 0 {
                    return true;
                }
            }
        }
        false
    }

    fn move_into_inv_range(
        &mut self,
        mut item: ItemStack,
        range: std::ops::Range<usize>,
    ) -> u16 {
        let max_stack = max_stack_size(item.network_id);
        for idx in range.clone() {
            if item.count == 0 {
                return 0;
            }
            if let Some(existing) = self
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, idx as u32)
                .cloned()
            {
                if !existing.is_empty() && items_stackable(&existing, &item) && existing.count < max_stack {
                    let take = (max_stack - existing.count).min(item.count);
                    let mut updated = existing;
                    updated.count += take;
                    item.count -= take;
                    self.inventory
                        .set_window_slot(WINDOW_ID_INVENTORY, idx as u32, updated);
                }
            }
        }
        for idx in range {
            if item.count == 0 {
                return 0;
            }
            if self
                .inventory
                .window_slot(WINDOW_ID_INVENTORY, idx as u32)
                .is_some_and(ItemStack::is_empty)
            {
                let put = item.count.min(max_stack);
                let mut placed = item.clone();
                placed.count = put;
                item.count -= put;
                self.inventory
                    .set_window_slot(WINDOW_ID_INVENTORY, idx as u32, placed);
            }
        }
        item.count
    }

    fn move_into_open_container(&mut self, mut item: ItemStack, world: &WorldState) -> u16 {
        let Some((kind_name, len, is_furnace)) = self
            .open_container
            .as_ref()
            .map(|c| (c.kind.clone(), c.container_slot_count(), c.is_furnace()))
        else {
            return item.count;
        };
        let max_stack = max_stack_size(item.network_id);
        let target_slots: Vec<usize> = match kind_name.as_str() {
            "crafting_table" => (1..len).collect(),
            "anvil" => vec![0, 1],
            _ if is_furnace => vec![0, 1],
            _ => (0..len).collect(),
        };
        for &s in &target_slots {
            if item.count == 0 {
                break;
            }
            let target = match kind_name.as_str() {
                "crafting_table" => SlotTarget::BigCraftInput(s - 1),
                "anvil" => SlotTarget::AnvilInput(s),
                _ => SlotTarget::Storage(s),
            };
            let existing = self.read_slot(&target);
            if !existing.is_empty() && items_stackable(&existing, &item) && existing.count < max_stack {
                let take = (max_stack - existing.count).min(item.count);
                let mut updated = existing;
                updated.count += take;
                item.count -= take;
                self.write_slot_with_world(&target, updated, world);
            }
        }
        for &s in &target_slots {
            if item.count == 0 {
                break;
            }
            let target = match kind_name.as_str() {
                "crafting_table" => SlotTarget::BigCraftInput(s - 1),
                "anvil" => SlotTarget::AnvilInput(s),
                _ => SlotTarget::Storage(s),
            };
            if self.read_slot(&target).is_empty() {
                let put = item.count.min(max_stack);
                let mut placed = item.clone();
                placed.count = put;
                item.count -= put;
                self.write_slot_with_world(&target, placed, world);
            }
        }
        item.count
    }
}

pub fn items_stackable(a: &ItemStack, b: &ItemStack) -> bool {
    !a.is_empty() && a.network_id == b.network_id && a.meta == b.meta && a.nbt == b.nbt
}

pub fn bedrock_item_to_virtual(item: &ItemStack) -> Option<VirtualItem> {
    if item.is_empty() || item.network_id <= 0 || item.count == 0 {
        return None;
    }
    let raw = item_canonical_name(item.network_id)?;
    let bare = raw.strip_prefix("minecraft:").unwrap_or(raw).to_string();
    Some(VirtualItem {
        name: bare,
        count: i32::from(item.count),
        meta: item.meta as i32,
    })
}

pub fn virtual_item_to_bedrock(item: &VirtualItem) -> Option<ItemStack> {
    if item.count <= 0 {
        return None;
    }
    let bare = item.name.strip_prefix("minecraft:").unwrap_or(&item.name);
    let resolved = resolve_item(bare).or_else(|| {
        let alias = match bare {
            "oak_door" => "wooden_door",
            "short_grass" => "tallgrass",
            "bricks" => "brick_block",
            "nether_bricks" => "netherbrick",
            "cobweb" => "web",
            "sugar_cane" => "reeds",
            "cod" => "fish",
            "cooked_cod" => "cooked_fish",
            "melon_slice" => "melon",
            "ink_sac" => "dye",
            "crafting_table" => "workbench",
            _ => return None,
        };
        resolve_item(alias)
    })?;
    let mut stack = ItemStack::new(resolved.0, item.count.clamp(1, 255) as u16);
    if item.meta > 0 {
        stack.meta = item.meta as u32;
    } else if resolved.1 > 0 {
        stack.meta = resolved.1;
    }
    Some(stack)
}

pub fn furnace_properties_for(state: FurnaceState) -> Vec<(i16, i16)> {
    let cook = state.cook_time.max(1);
    let scaled_prog = (state.smelt_progress * 200) / cook;
    vec![
        (0, state.remaining_fuel.clamp(0, i16::MAX as i32) as i16),
        (1, state.total_fuel.clamp(0, i16::MAX as i32) as i16),
        (2, scaled_prog.clamp(0, i16::MAX as i32) as i16),
        (3, 200),
    ]
}

fn container_title(kind: ContainerKind) -> String {
    match kind {
        ContainerKind::Chest => "Chest",
        ContainerKind::Barrel => "Barrel",
        ContainerKind::ShulkerBox => "Shulker Box",
        ContainerKind::EnderChest => "Ender Chest",
        ContainerKind::Dispenser => "Dispenser",
        ContainerKind::Dropper => "Dropper",
        ContainerKind::Hopper => "Hopper",
        ContainerKind::Furnace => "Furnace",
        ContainerKind::BlastFurnace => "Blast Furnace",
        ContainerKind::Smoker => "Smoker",
        ContainerKind::BrewingStand => "Brewing Stand",
        _ => "Container",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use bedrock_world::FlatGenerator;
    use crate::inventory::item_network_id;
    use crate::world_state::WorldState;

    #[test]
    fn java_window_click_moves_equips_and_crafts_planks() {
        let world = WorldState::new("test", Arc::new(FlatGenerator::new()));
        let mut vp = VirtualPlayerState::new("JavaCrafter".into(), 10, "test".into(), 0.0, 5.0, 0.0, 0, 20.0);
        let log_id = item_network_id("minecraft:oak_log")
            .or_else(|| item_network_id("minecraft:log"))
            .unwrap();
        vp.inventory.set_window_slot(WINDOW_ID_INVENTORY, 0, ItemStack::new(log_id, 2));

        // Pick up oak log stack from hotbar slot 0 (java slot 36) and place 1 into craft slot 1.
        assert!(vp.apply_window_click(0, 36, 0, 0, &world));
        assert_eq!(vp.inventory.cursor_item().count, 2);
        assert!(vp.apply_window_click(0, 1, 1, 0, &world));
        assert_eq!(vp.inventory.cursor_item().count, 1);

        // Result slot 0 now produces oak planks (count 4); shift-click crafts into inventory!
        let crafted = vp.crafting_small.inventory.result.clone();
        assert!(!crafted.is_empty());
        assert_eq!(crafted.count, 4);
        assert!(vp.apply_window_click(0, 0, 0, 1, &world));
        assert!(vp.inventory.count_item(crafted.network_id, None) >= 4);
    }

    #[test]
    fn chest_persists_items_across_close() {
        let world = WorldState::new("test", Arc::new(FlatGenerator::new()));
        let mut vp = VirtualPlayerState::new("JavaChest".into(), 11, "test".into(), 0.0, 5.0, 0.0, 0, 20.0);
        let stone = ItemStack::new(item_network_id("minecraft:stone").unwrap(), 16);
        vp.inventory.set_window_slot(WINDOW_ID_INVENTORY, 0, stone.clone());

        assert!(vp.open_container_block(ContainerKind::Chest, (1, 5, 1), &world));
        let win_id = vp.open_container.as_ref().unwrap().window_id;
        // Shift-click hotbar slot 0 (chest window: 27 + 27 + 0 = 54) moves 16 stone into chest slot 0.
        assert!(vp.apply_window_click(win_id, 54, 0, 1, &world));
        vp.close_open_container(&world);

        let stored = world.container_slots((1, 5, 1), 27);
        assert_eq!(stored[0].count, 16);
        assert_eq!(stored[0].network_id, stone.network_id);
    }
}
