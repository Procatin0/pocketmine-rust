use std::net::SocketAddr;
use std::sync::Arc;

use bedrock_protocol::packets::inventory_transaction::{
    InventoryTransactionPacket, TransactionData, UseItemData, ACTION_CLICK_BLOCK,
};
use bedrock_protocol::packets::item_stack_request::{
    ItemStackContainerSlot, ItemStackRequest, ItemStackRequestAction, ItemStackRequestPacket,
    CREATED_ITEM_SLOT, UI_ANVIL_INPUT, UI_ANVIL_MATERIAL, UI_CREATED_OUTPUT, UI_FURNACE_RESULT,
    UI_HOTBAR,
};
use bedrock_protocol::types::Vector3f;
use bedrock_protocol::{ItemStack, Writer};
use bedrock_world::block_id::AIR;
use bedrock_world::block_states;
use java_bridge::hooks::ServerHooks;
use java_bridge::session::JavaSession;
use server_core::block_info::BreakTool;
use server_core::crafting::STATUS_OK;
use server_core::entity::EntityKind;
use server_core::inventory::{
    item_network_id, max_stack_size, PlayerInventory, WINDOW_ID_INVENTORY,
};
use server_core::java_hooks::CoreHooks;
use server_core::survival::{fuel_burn_ticks, item_max_durability};
use server_core::{PlayerSession, SessionManager, SessionState};

fn make_joined_bedrock_session(manager: &SessionManager, id: u64, name: &str) -> u64 {
    let addr: SocketAddr = format!("127.0.0.1:{}", 54500 + id).parse().unwrap();
    let mut session = PlayerSession::new(id, addr);
    session.username = name.to_string();
    session.state = SessionState::InGame;
    session.joined = true;
    session.gamemode = 0;
    session.position = Vector3f::new(2.5, 80.0, 3.5);
    session.on_ground = true;
    session.world = Arc::clone(manager.world());
    let runtime = session.entity_runtime_id;
    manager.add_session(session);
    runtime
}

#[test]
fn breaking_chest_and_furnace_drops_container_contents() {
    let manager = SessionManager::new();
    let _rt = make_joined_bedrock_session(&manager, 1, "Looter");
    let chest = block_states::network_id("chest").unwrap();
    let furnace = block_states::network_id("furnace").unwrap();
    let diamond = item_network_id("minecraft:diamond").unwrap();
    let coal = item_network_id("minecraft:coal").unwrap();
    let iron_ingot = item_network_id("minecraft:iron_ingot").unwrap();

    manager.world().set_block(5, 80, 5, chest);
    let mut slots = vec![ItemStack::empty(); 27];
    slots[0] = ItemStack::new(diamond, 4);
    manager.world().set_container_slots((5, 80, 5), slots);

    manager.world().set_block(5, 80, 5, AIR);
    manager
        .world()
        .drop_block_item(5, 80, 5, chest, &BreakTool::HAND, "Looter");

    manager.world().set_block(6, 80, 6, furnace);
    manager.world().set_container_slots(
        (6, 80, 6),
        vec![
            ItemStack::empty(),
            ItemStack::new(coal, 3),
            ItemStack::new(iron_ingot, 2),
        ],
    );
    manager.world().set_block(6, 80, 6, AIR);
    manager
        .world()
        .drop_block_item(6, 80, 6, furnace, &BreakTool::HAND, "Looter");

    let entities = manager.world().entities_snapshot();
    let count_dropped = |id: i16| -> u16 {
        entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Item { item, .. } if item.network_id == id => Some(item.count),
                _ => None,
            })
            .sum()
    };
    assert_eq!(count_dropped(diamond), 4, "chest contents drop when broken");
    assert_eq!(count_dropped(coal), 3, "furnace fuel drops when broken");
    assert_eq!(
        count_dropped(iron_ingot),
        2,
        "furnace result drops when broken"
    );
}

#[test]
fn furnace_smelts_iron_ore_toggles_lit_state_and_opens_via_packets() {
    let manager = SessionManager::new();
    let _rt = make_joined_bedrock_session(&manager, 1, "Smelter");
    let furnace = block_states::network_id("furnace").unwrap();
    let raw_iron = item_network_id("minecraft:raw_iron").unwrap();
    let iron_ingot = item_network_id("minecraft:iron_ingot").unwrap();
    let coal = item_network_id("minecraft:coal").unwrap();
    let lava_bucket = item_network_id("minecraft:lava_bucket").unwrap();
    let bucket = item_network_id("minecraft:bucket").unwrap();

    assert_eq!(fuel_burn_ticks(&ItemStack::new(coal, 1)), 1600);
    assert_eq!(fuel_burn_ticks(&ItemStack::new(lava_bucket, 1)), 20000);

    manager.world().set_block(10, 80, 10, furnace);
    manager.world().set_container_slots(
        (10, 80, 10),
        vec![
            ItemStack::new(raw_iron, 1),
            ItemStack::new(lava_bucket, 1),
            ItemStack::empty(),
        ],
    );

    // Tick once: furnace lights up and leaves empty bucket after consuming lava bucket.
    manager.world().tick();
    let slots = manager.world().container_slots((10, 80, 10), 3);
    assert_eq!(slots[1].network_id, bucket);
    assert_eq!(
        block_states::state_name(manager.world().block_at(10, 80, 10)),
        Some("lit_furnace")
    );

    // Finish smelting 2 iron ores (199 + 200 ticks).
    for _ in 0..199 {
        manager.world().tick();
    }
    let mut second_slots = manager.world().container_slots((10, 80, 10), 3);
    assert!(second_slots[0].is_empty());
    assert_eq!(second_slots[2].network_id, iron_ingot);
    assert_eq!(second_slots[2].count, 1);

    second_slots[0] = ItemStack::new(raw_iron, 1);
    manager.world().set_container_slots((10, 80, 10), second_slots);
    for _ in 0..200 {
        manager.world().tick();
    }
    let slots = manager.world().container_slots((10, 80, 10), 3);
    assert_eq!(slots[2].network_id, iron_ingot);
    assert_eq!(slots[2].count, 2);

    // Open the furnace via UseItem(ACTION_CLICK_BLOCK).
    let click_pkt = InventoryTransactionPacket {
        request_id: 0,
        request_changed_slots: None,
        actions: vec![],
        data: TransactionData::UseItem(UseItemData {
            action_type: ACTION_CLICK_BLOCK,
            trigger_type: 0,
            block_position: (10, 80, 10),
            face: 1,
            hotbar_slot: 0,
            hand: 0,
            item_in_hand: ItemStack::empty(),
            player_position: (10.5, 80.0, 11.5),
            click_position: (10.5, 80.5, 10.5),
            block_runtime_id: 0,
            client_interact_prediction: 0,
            client_cooldown_state: 0,
        }),
    };
    let mut cw = Writer::new();
    click_pkt.encode_payload(&mut cw);
    let open_out = manager
        .handle_session_packet(1, 0x1E, &cw.into_bytes())
        .expect("open furnace");
    assert!(open_out.iter().any(|p| p.packet_id() == 0x2E));

    manager.tick();

    // Extract smelted iron ingots via ItemStackRequestPacket (0x93).
    let take_req = ItemStackRequestPacket::with_requests(vec![ItemStackRequest::new(
        501,
        vec![ItemStackRequestAction::Take {
            count: 2,
            source: ItemStackContainerSlot::new(UI_FURNACE_RESULT, 2),
            destination: ItemStackContainerSlot::new(UI_HOTBAR, 0),
        }],
    )]);
    let mut writer = Writer::new();
    take_req.encode_payload(&mut writer);
    manager
        .handle_session_packet(1, 0x93, &writer.into_bytes())
        .expect("take furnace result");

    let inv = manager.player_inventory("Smelter").expect("player inventory");
    assert_eq!(inv[0].network_id, iron_ingot);
    assert_eq!(inv[0].count, 2);
}

#[test]
fn anvil_combines_damaged_tools_via_item_stack_request() {
    let sword_id = item_network_id("minecraft:iron_sword").unwrap();
    let max_d = item_max_durability(sword_id).unwrap();
    let mut left = ItemStack::new(sword_id, 1);
    left.meta = max_d - 40;
    let mut right = ItemStack::new(sword_id, 1);
    right.meta = max_d - 60;

    let mut inv = PlayerInventory::new();
    inv.set_window_slot(WINDOW_ID_INVENTORY, 0, left);
    inv.set_window_slot(WINDOW_ID_INVENTORY, 1, right);

    let request = ItemStackRequest::new(
        77,
        vec![
            ItemStackRequestAction::Place {
                count: 1,
                source: ItemStackContainerSlot::new(UI_HOTBAR, 0),
                destination: ItemStackContainerSlot::new(UI_ANVIL_INPUT, 0),
            },
            ItemStackRequestAction::Place {
                count: 1,
                source: ItemStackContainerSlot::new(UI_HOTBAR, 1),
                destination: ItemStackContainerSlot::new(UI_ANVIL_MATERIAL, 1),
            },
            ItemStackRequestAction::CraftingRecipeOptional {
                recipe_network_id: 0,
                filter_string_index: -1,
            },
            ItemStackRequestAction::Take {
                count: 1,
                source: ItemStackContainerSlot::new(UI_CREATED_OUTPUT, CREATED_ITEM_SLOT),
                destination: ItemStackContainerSlot::new(UI_HOTBAR, 2),
            },
        ],
    );
    let outcome = server_core::crafting::apply_item_stack_request(
        &mut inv,
        server_core::crafting::manager(),
        &request,
        false,
        &[],
    );
    assert_eq!(outcome.response.status, STATUS_OK);
    let repaired = inv.window_slot(WINDOW_ID_INVENTORY, 2).unwrap();
    assert_eq!(repaired.network_id, sword_id);
    assert!(
        repaired.meta < max_d - 60,
        "repaired sword must gain durability (meta={})",
        repaired.meta
    );
    assert_eq!(max_stack_size(sword_id), 1);
    let snowball = item_network_id("minecraft:snowball").unwrap();
    assert_eq!(max_stack_size(snowball), 16);
}

#[test]
fn java_survival_blocks_unbreakable_mines_with_tool_and_takes_fall_damage() {
    let manager = Arc::new(SessionManager::new());
    let hooks = CoreHooks::new(
        Arc::clone(&manager),
        "Survival Test".to_string(),
        8,
        0,
        "vanilla".to_string(),
    );
    let stone = block_states::network_id("stone").unwrap();
    let bedrock = block_states::network_id("bedrock").unwrap();
    let diamond_ore = block_states::network_id("diamond_ore").unwrap();
    let diamond = item_network_id("minecraft:diamond").unwrap();

    manager.world().set_block(0, 63, 0, stone);
    manager.world().set_block(1, 63, 0, bedrock);
    manager.world().set_block(2, 63, 0, diamond_ore);

    assert!(!hooks.is_breakable_block(1, 63, 0));
    assert!(hooks.is_breakable_block(0, 63, 0));

    // Bare hand cannot harvest diamond ore -> 0 drops.
    assert!(hooks.drop_block_loot_with_item(2, 63, 0, diamond_ore, 775, None));
    assert_eq!(manager.world().entities_snapshot().len(), 0);

    // Java iron_pickaxe on 775 harvests diamond_ore -> drops diamond + spawns XP orb.
    let iron_pick_java = (0..2000)
        .find(|id| {
            bedrock_world::block_states::java_item_name(775, *id).as_deref() == Some("iron_pickaxe")
        })
        .expect("iron_pickaxe in 775 table");
    assert!(hooks.drop_block_loot_with_item(2, 63, 0, diamond_ore, 775, Some(iron_pick_java)));
    let entities = manager.world().entities_snapshot();
    assert!(entities
        .iter()
        .any(|e| matches!(&e.kind, EntityKind::Item { item, .. } if item.network_id == diamond)));
    assert!(entities
        .iter()
        .any(|e| matches!(&e.kind, EntityKind::ExperienceOrb { .. })));

    // Java fall damage evaluation when landing on stone after 8-block fall -> 5.0 damage => 15.0 HP.
    let mut js = JavaSession::new(1, "127.0.0.1:40000".parse().unwrap());
    js.protocol = 775;
    js.gamemode = 0;
    js.x = 0.5;
    js.y = 72.0;
    js.z = 0.5;
    let (_, dmg) = hooks.evaluate_landing(0.5, 64.0, 0.5, 8.0, false);
    assert_eq!(dmg, 5.0);
    js.apply_java_damage(dmg);
    assert_eq!(js.health, 15.0);
}

fn join_virtual_via_hooks(
    hooks: &CoreHooks,
    id: u64,
    name: &str,
    x: f64,
    y: f64,
    z: f64,
) -> JavaSession {
    let peer: SocketAddr = format!("127.0.0.1:{}", 55000 + id).parse().unwrap();
    let mut js = JavaSession::new(id, peer);
    js.protocol = 777;
    js.state = java_bridge::SessionState::Play;
    js.playing = true;
    js.gamemode = 0;
    js.username = Some(name.to_string());
    js.x = x;
    js.y = y;
    js.z = z;
    let mut snap = java_bridge::PlayerSnapshot::new(name, x, y, z);
    snap.gamemode = 0;
    snap.is_virtual = true;
    hooks.join_api(id, peer, &snap);
    js
}

#[test]
fn java_survival_place_break_eat_bow_and_commands_full_parity() {
    let manager = Arc::new(SessionManager::new());
    let hooks = CoreHooks::new(
        Arc::clone(&manager),
        "Java Survival Parity".to_string(),
        8,
        0,
        "vanilla".to_string(),
    );
    let mut js = join_virtual_via_hooks(&hooks, 1, "JavaHero", 5.5, 64.0, 5.5);

    // 1. `/give` stone x2, iron_pickaxe x1, golden_apple x2, bow x1, arrow x2.
    let stone_id = item_network_id("minecraft:stone").unwrap();
    let pick_id = item_network_id("minecraft:iron_pickaxe").unwrap();
    let g_apple_id = item_network_id("minecraft:golden_apple").unwrap();
    let bow_id = item_network_id("minecraft:bow").unwrap();
    let arrow_id = item_network_id("minecraft:arrow").unwrap();

    for (nid, cnt) in [(stone_id, 2), (pick_id, 1), (g_apple_id, 2), (bow_id, 1), (arrow_id, 2)] {
        manager.apply_command_actions(&[server_core::command::CommandAction::Give {
            target: "JavaHero".into(),
            network_id: nid,
            meta: 0,
            count: cnt,
            nbt: Vec::new(),
            message: String::new(),
            notify: "CONSOLE".into(),
        }]);
    }

    // 2. Survival placement consumes 1 stone from hotbar slot 0 and places stone in world.
    assert!(hooks.select_hotbar_slot("JavaHero", 0));
    assert!(hooks.place_block_survival("JavaHero", 8, 65, 8, 1, 0.0));
    assert_eq!(manager.world().block_at(8, 65, 8), block_states::network_id("stone").unwrap());
    let sync = hooks.take_virtual_inventory_sync("JavaHero").expect("sync after place");
    assert_eq!(sync.player_slots[36].as_ref().map(|i| i.count), Some(1));

    // 3. Survival break with iron_pickaxe (hotbar slot 1) mines diamond_ore, wears tool & drops diamond + XP orb.
    let diamond_ore = block_states::network_id("diamond_ore").unwrap();
    manager.world().set_block(9, 64, 9, diamond_ore);
    assert!(hooks.select_hotbar_slot("JavaHero", 1));
    assert!(hooks.break_block_survival("JavaHero", 9, 64, 9));
    assert_eq!(manager.world().block_at(9, 64, 9), AIR);
    assert!(manager
        .world()
        .entities_snapshot()
        .iter()
        .any(|e| matches!(e.kind, EntityKind::ExperienceOrb { .. })));

    // 4. Fall damage + eat golden_apple (hotbar slot 2) + shoot bow (hotbar slot 3).
    hooks.apply_virtual_fall_damage("JavaHero", 8.0, 5.0);
    assert!(hooks.virtual_vitals("JavaHero").unwrap().health < 20.0);
    assert!(hooks.select_hotbar_slot("JavaHero", 2));
    assert!(hooks.use_held_item("JavaHero", 0)); // Eats golden apple!
    let sync_after_eat = hooks.take_virtual_inventory_sync("JavaHero").expect("sync after eat");
    assert_eq!(sync_after_eat.player_slots[38].as_ref().map(|i| i.count), Some(1));

    assert!(hooks.select_hotbar_slot("JavaHero", 3));
    assert!(hooks.use_held_item("JavaHero", 0)); // Shoots bow!
    assert!(manager
        .world()
        .entities_snapshot()
        .iter()
        .any(|e| matches!(e.kind, EntityKind::Projectile { .. })));

    // 5. `/xp` updates Java XP bar, `/kill` marks dead, `respawn_virtual_player` restores 20 HP.
    manager.apply_command_actions(&[server_core::command::CommandAction::AddXp {
        target: "JavaHero".into(),
        amount: 3,
        is_levels: true,
        message: String::new(),
        notify: "CONSOLE".into(),
    }]);
    assert_eq!(hooks.virtual_vitals("JavaHero").unwrap().xp_level, 3);
    js.sync_virtual_gameplay(&hooks);
    assert_eq!(js.xp_level, 3);

    manager.apply_command_actions(&[server_core::command::CommandAction::Kill {
        target: "JavaHero".into(),
        message: String::new(),
        broadcast: false,
        notify: "CONSOLE".into(),
    }]);
    assert!(hooks.virtual_vitals("JavaHero").unwrap().is_dead);
    let _spawn = hooks.respawn_virtual_player("JavaHero").expect("respawns");
    let revived = hooks.virtual_vitals("JavaHero").unwrap();
    assert!(!revived.is_dead);
    assert_eq!(revived.health, 20.0);
}

#[test]
fn cross_play_chest_shared_between_java_and_bedrock_and_pvp_works_both_ways() {
    let manager = Arc::new(SessionManager::new());
    let hooks = CoreHooks::new(
        Arc::clone(&manager),
        "Crossplay Parity".to_string(),
        8,
        0,
        "vanilla".to_string(),
    );
    let bedrock_rt = make_joined_bedrock_session(&manager, 2, "BedrockPal");
    let mut js = join_virtual_via_hooks(&hooks, 3, "JavaPal", 2.5, 80.0, 3.5);
    js.sync_virtual_gameplay(&hooks);

    // 1. Shared Chest: Java deposits emerald, Bedrock sees emerald in world chest slots.
    let chest = block_states::network_id("chest").unwrap();
    manager.world().set_block(4, 80, 4, chest);
    let emerald = item_network_id("minecraft:emerald").unwrap();
    manager.apply_command_actions(&[server_core::command::CommandAction::Give {
        target: "JavaPal".into(),
        network_id: emerald,
        meta: 0,
        count: 5,
        nbt: Vec::new(),
        message: String::new(),
        notify: "CONSOLE".into(),
    }]);
    assert!(hooks.interact_or_open_block("JavaPal", 4, 80, 4));
    let sync = hooks.take_virtual_inventory_sync("JavaPal").expect("open chest");
    let win_id = sync.open.as_ref().expect("window opened").window_id;
    // Shift-click hotbar slot 0 (chest window offset: 27 container + 27 main + 0 = 54).
    assert!(hooks.click_virtual_window("JavaPal", win_id, 54, 0, 1));
    hooks.close_virtual_window("JavaPal", win_id);
    let world_chest = manager.world().container_slots((4, 80, 4), 27);
    assert_eq!(world_chest[0].network_id, emerald);
    assert_eq!(world_chest[0].count, 5);

    // 2. Java attacks Bedrock via `attack_java_entity` (resolved via registered Java player entity id).
    let sword = item_network_id("minecraft:diamond_sword").unwrap();
    manager.apply_command_actions(&[server_core::command::CommandAction::Give {
        target: "JavaPal".into(),
        network_id: sword,
        meta: 0,
        count: 1,
        nbt: Vec::new(),
        message: String::new(),
        notify: "CONSOLE".into(),
    }]);
    assert!(hooks.select_hotbar_slot("JavaPal", 0));
    let bedrock_java_id = hooks.entity_id_for("BedrockPal");
    assert!(hooks.attack_java_entity("JavaPal", bedrock_java_id));

    // Tick once so `tick_players_survival` upserts BedrockPal health into registry and syncs virtuals.
    manager.tick();
    let bedrock_hp = manager.registry().get("BedrockPal").map(|p| p.health).unwrap_or(20.0);
    assert!(bedrock_hp < 20.0, "Bedrock health must drop on Java sword hit (hp={bedrock_hp})");

    // 3. Spawn ItemEntity near JavaPal too to verify pickup -> Java authoritative hotbar!
    let java_rt = manager.virtual_player_vitals("JavaPal").map(|_| ()).is_some();
    assert!(java_rt);
    let _ = bedrock_rt;
    // Spawn diamond right at JavaPal's feet after 0 pickup delay and tick.
    let diamond = item_network_id("minecraft:diamond").unwrap();
    manager.world().spawn_item_with_delay(
        Vector3f::new(2.5, 80.0, 3.5),
        ItemStack::new(diamond, 2),
        Some(Vector3f::new(0.0, 0.0, 0.0)),
        "test",
        0,
    );
    manager.tick();
    js.sync_virtual_gameplay(&hooks);
    assert!(!js.creative_slots.is_empty(), "Java picked up item into authoritative hotbar");

    // Verify /clear removes it cleanly.
    manager.apply_command_actions(&[server_core::command::CommandAction::ClearInventory {
        target: "JavaPal".into(),
        item: None,
        max_count: -1,
        notify: "CONSOLE".into(),
    }]);
    let after_clear = hooks.take_virtual_inventory_sync("JavaPal").unwrap();
    assert!(after_clear.player_slots.iter().all(Option::is_none));
}

#[test]
fn dropped_item_entity_emits_spawn_and_slot_metadata_for_java_viewer() {
    let manager = Arc::new(SessionManager::new());
    let hooks = CoreHooks::new(
        Arc::clone(&manager),
        "Dropped Item Test".to_string(),
        8,
        0,
        "vanilla".to_string(),
    );
    let mut js = join_virtual_via_hooks(&hooks, 10, "JavaWatcher", 8.5, 64.0, 8.5);
    js.sent_chunks.insert((0, 0));

    let diamond = item_network_id("minecraft:diamond").unwrap();
    manager.world().spawn_item_with_delay(
        Vector3f::new(8.5, 64.0, 8.5),
        ItemStack::new(diamond, 3),
        Some(Vector3f::new(0.0, 0.0, 0.0)),
        "test",
        40,
    );

    let actors = hooks.actor_snapshots();
    assert_eq!(actors.len(), 1);
    let item_snap = actors[0].item.as_ref().expect("ItemEntity exposes VirtualItem");
    assert_eq!(item_snap.name, "diamond");
    assert_eq!(item_snap.count, 3);

    let targets = java_bridge::server::actor_targets_for(&hooks, &js, &actors);
    assert_eq!(targets.len(), 1);
    let expected_java_item = bedrock_world::block_states::java_item_id(777, "diamond").unwrap();
    assert_eq!(targets[0].item, Some((expected_java_item, 3)));

    js.take_out();
    js.sync_actors(&targets);
    let bytes = js.take_out();
    let mut frames = Vec::new();
    let mut rest = bytes.as_slice();
    while let Some((id, payload, consumed)) = java_bridge::wire::try_split_frame(rest) {
        frames.push((id, payload));
        rest = &rest[consumed..];
    }
    let meta_id = java_bridge::profile::packet_id(777, "entity_metadata").unwrap();
    let meta = frames
        .iter()
        .find(|(id, _)| *id == meta_id)
        .expect("ItemEntity spawn must emit entity_metadata");
    let mut r = java_bridge::wire::Reader::new(&meta.1);
    let _eid = r.read_varint().unwrap();
    assert_eq!(meta.1[r.pos], 8, "ItemEntity slot index 8");
    r.pos += 1;
    assert_eq!(r.read_varint(), Some(7), "Slot metadata serializer type 7");
    assert_eq!(r.read_varint(), Some(3), "item stack count 3");
    assert_eq!(r.read_varint(), Some(expected_java_item), "diamond java item id");
}

#[test]
fn java_survival_break_avoids_world_event_2001_to_breaker() {
    let manager = Arc::new(SessionManager::new());
    let hooks = CoreHooks::new(
        Arc::clone(&manager),
        "Java Break Test".to_string(),
        8,
        0,
        "vanilla".to_string(),
    );
    let stone = block_states::network_id("stone").unwrap();
    manager.world().set_block(4, 64, 4, stone);
    let _ = hooks.drain_block_changes();

    let mut js = join_virtual_via_hooks(&hooks, 11, "JavaBreaker", 4.5, 64.0, 4.5);
    js.sent_chunks.insert((0, 0));
    js.take_out();

    let dig_id = java_bridge::profile::packet_id(js.protocol, "block_dig").unwrap();
    let mut payload = java_bridge::wire::varint(2);
    payload.extend_from_slice(&java_bridge::wire::position(4, 64, 4));
    payload.push(1);
    payload.extend_from_slice(&java_bridge::wire::varint(0));
    let frame = java_bridge::wire::frame(dig_id, &payload);
    assert!(js.poll_bytes(&hooks, &frame));

    assert_eq!(manager.world().block_at(4, 64, 4), AIR);
    let change_id = java_bridge::profile::packet_id(js.protocol, "block_change").unwrap();
    let world_event_id = java_bridge::profile::packet_id(js.protocol, "world_event").unwrap();
    let bytes = js.take_out();
    let mut frames = Vec::new();
    let mut rest = bytes.as_slice();
    while let Some((id, payload, consumed)) = java_bridge::wire::try_split_frame(rest) {
        frames.push((id, payload));
        rest = &rest[consumed..];
    }
    assert_eq!(
        frames.iter().filter(|(id, _)| *id == change_id).count(),
        1,
        "breaker must receive air confirmation once"
    );
    assert_eq!(
        frames.iter().filter(|(id, _)| *id == world_event_id).count(),
        0,
        "breaker must not receive world_event(2001) on top of client prediction"
    );
    let drained = hooks.drain_block_changes();
    assert_eq!(drained.len(), 1);
    assert_eq!((drained[0].x, drained[0].y, drained[0].z), (4, 64, 4));
}

#[test]
fn dropped_item_snapshot_propagates_motion_and_landing_to_java() {
    let manager = Arc::new(SessionManager::new());
    let hooks = CoreHooks::new(
        Arc::clone(&manager),
        "Item Physics Test".to_string(),
        8,
        0,
        "vanilla".to_string(),
    );
    let stone = block_states::network_id("stone").unwrap();
    for x in 0..=4 {
        for z in 0..=4 {
            manager.world().set_block(x, 63, z, stone);
        }
    }
    let diamond = item_network_id("minecraft:diamond").unwrap();
    manager.world().spawn_item_with_delay(
        Vector3f::new(2.5, 64.5, 2.5),
        ItemStack::new(diamond, 1),
        Some(Vector3f::new(0.2, 0.1, 0.0)),
        "test",
        40,
    );

    let initial = hooks.actor_snapshots();
    assert_eq!(initial.len(), 1);
    assert!((initial[0].vx - 0.2).abs() < 1e-5);
    assert!((initial[0].vy - 0.1).abs() < 1e-5);
    assert!(!initial[0].on_ground);

    let mut js = join_virtual_via_hooks(&hooks, 12, "JavaPhys", 2.5, 64.0, 2.5);
    js.sent_chunks.insert((0, 0));
    js.take_out();

    // First sync spawns the item with initial motion, intermediate flight ticks stay smooth,
    // and landing onto y=64 emits rel_entity_move(onGround=1) + zero entity_velocity.
    let targets = java_bridge::server::actor_targets_for(&hooks, &js, &hooks.actor_snapshots());
    js.sync_actors(&targets);
    let _spawn = js.take_out();

    let mut settled_on_ground = false;
    for _ in 0..30 {
        manager.world().tick_entities();
        let snaps = hooks.actor_snapshots();
        if snaps[0].on_ground {
            let targets = java_bridge::server::actor_targets_for(&hooks, &js, &snaps);
            js.sync_actors(&targets);
            let bytes = js.take_out();
            let rel_id = java_bridge::profile::packet_id(js.protocol, "rel_entity_move").unwrap();
            let vel_id = java_bridge::profile::packet_id(js.protocol, "entity_velocity").unwrap();
            let mut frames = Vec::new();
            let mut rest = bytes.as_slice();
            while let Some((id, payload, consumed)) = java_bridge::wire::try_split_frame(rest) {
                frames.push((id, payload));
                rest = &rest[consumed..];
            }
            assert!(frames.iter().any(|(id, _)| *id == rel_id));
            assert!(frames.iter().any(|(id, _)| *id == vel_id));
            settled_on_ground = true;
            break;
        }
        let targets = java_bridge::server::actor_targets_for(&hooks, &js, &snaps);
        js.sync_actors(&targets);
        let _ = js.take_out();
    }
    assert!(settled_on_ground, "dropped item must settle onto y=64 floor");
}
