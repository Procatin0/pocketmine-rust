//! End-to-end integration test for the binary IPC wire protocol
//! (`[PM][kind][codec][len][igbinary]`), covering plugin lifecycle, events,
//! synchronous `Bridge::hostCall` roundtrips, commands, and `tick_sync`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use php_plugin_bridge::host::PluginHost;
use php_plugin_bridge::{
    AffectedBlock, BlockBreakEvent, CommandSender, EntityExplodeEvent, MoveLocation,
    PlayerChatEvent, PlayerContext, PlayerJoinEvent, PlayerMoveEvent, PluginAction, PluginManager,
};
use serde_json::{json, Value};

fn php_binary() -> String {
    std::env::var("POCKETMINE_PHP").unwrap_or_else(|_| "php".to_string())
}

fn php_available() -> Option<bool> {
    let php = php_binary();
    let out = Command::new(&php)
        .args([
            "-r",
            "echo function_exists('igbinary_serialize') && function_exists('igbinary_unserialize') ? 'IGBIN' : 'JSON';",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    Some(stdout.contains("IGBIN"))
}

struct MockHost {
    calls: AtomicUsize,
    world_get_block_calls: AtomicUsize,
}

impl MockHost {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            world_get_block_calls: AtomicUsize::new(0),
        }
    }
}

impl PluginHost for MockHost {
    fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match method {
            "world.get_block" => {
                self.world_get_block_calls.fetch_add(1, Ordering::SeqCst);
                let _x = params.get("x").and_then(Value::as_i64).unwrap_or(0);
                Ok(json!({ "id": 1 }))
            }
            "block.state" => Ok(json!({
                "name": "minecraft:stone",
                "type_id": 1,
                "states": {}
            })),
            "block.break_info" => Ok(json!({
                "hardness": 1.5,
                "blast_resistance": 6.0,
                "tool_type": 1,
                "tool_harvest_level": 1,
                "breaks_instantly": false,
                "solid": true,
                "transparent": false,
                "flammable": false
            })),
            "block.network_id" => Ok(json!({ "id": 1 })),
            _ => Ok(json!({})),
        }
    }
}

fn temp_plugins_dir() -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "pmrust-wire-e2e-{}-{}",
        std::process::id(),
        unique
    ))
}

#[test]
fn binary_wire_protocol_roundtrips_events_hostcalls_commands_and_ticks() {
    let Some(has_igbinary) = php_available() else {
        eprintln!("skipping binary_wire_e2e: no PHP interpreter available");
        return;
    };

    let root = temp_plugins_dir();
    let plugin_dir = root.join("WireTestPlugin");
    let src_dir = plugin_dir.join("src").join("WireTest");
    fs::create_dir_all(&src_dir).expect("create test plugin dirs");

    fs::write(
        plugin_dir.join("plugin.yml"),
        r#"name: WireTestPlugin
version: 1.0.0
main: WireTest\Main
api: [5.0.0]
commands:
  wirecmd:
    description: Test binary command
    usage: /wirecmd <args>
    permission: wiretest.cmd
permissions:
  wiretest.cmd:
    default: true
"#,
    )
    .expect("write plugin.yml");

    fs::write(
        src_dir.join("Main.php"),
        r#"<?php

declare(strict_types=1);

namespace WireTest;

use pocketmine\command\Command;
use pocketmine\command\CommandSender;
use pocketmine\event\Listener;
use pocketmine\event\block\BlockBreakEvent;
use pocketmine\event\entity\EntityExplodeEvent;
use pocketmine\event\player\PlayerChatEvent;
use pocketmine\event\player\PlayerMoveEvent;
use pocketmine\plugin\PluginBase;
use pocketmine\world\Location;

class Main extends PluginBase implements Listener
{
    public function onEnable(): void
    {
        $this->getServer()->getPluginManager()->registerEvents($this, $this);
        $this->getCommand('wirecmd')?->setExecutor($this);
    }

    public function onMove(PlayerMoveEvent $event): void
    {
        $to = $event->getTo();
        $event->setTo(new Location(
            $to->x + 10.0,
            $to->y,
            $to->z - 5.0,
            180.0,
            -25.0,
            $to->getWorldName()
        ));
        $event->getPlayer()->sendMessage('moved');
    }

    public function onBreak(BlockBreakEvent $event): void
    {
        $block = \pocketmine\runtime\Bridge::hostCall('world.get_block', [
            'world' => 'world',
            'x' => 1,
            'y' => 64,
            'z' => 2,
        ]);
        if (is_array($block) && ($block['id'] ?? 0) === 1) {
            $event->cancel();
        }
        $event->getPlayer()->sendMessage('break-checked');
    }

    public function onChat(PlayerChatEvent $event): void
    {
        $edited = 'clean:' . $event->getMessage();
        $event->setMessage($edited);
        $event->setFormat('<MOD> ' . $edited);
    }

    public function onExplode(EntityExplodeEvent $event): void
    {
        $blocks = $event->getBlockList();
        if (count($blocks) === 2) {
            $event->setBlockList([$blocks[0]]);
            $event->setYield(50.0);
        }
    }

    public function onCommand(CommandSender $sender, Command $command, string $label, array $args): bool
    {
        if (strtolower($command->getName()) === 'wirecmd') {
            $sender->sendMessage('cmd:' . implode(',', $args));
            return true;
        }
        return false;
    }
}
"#,
    )
    .expect("write Main.php");

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let host = Arc::new(MockHost::new());
    let manager = PluginManager::new();
    manager.set_host(host.clone());

    rt.block_on(async {
        let load_res = manager
            .load_plugins_with_result(&root)
            .await
            .expect("load plugins");
        assert_eq!(load_res.loaded, 1, "failures: {:?}", load_res.failures);
        assert_eq!(load_res.errors, 0);

        let enabled = manager.enable_plugins().await.expect("enable plugins");
        assert!(enabled, "enable failures: {:?}", manager.enable_failures());
    });

    assert_eq!(
        manager.php_worker().is_binary_wire(),
        has_igbinary,
        "wire mode mismatch vs igbinary availability"
    );

    let player = PlayerContext::new("Steve", "127.0.0.1:19132".parse().unwrap());

    // 1. PlayerJoinEvent registers Steve in PHP Server::$players.
    let mut join = PlayerJoinEvent::new(player.clone(), "Steve joined");
    let join_actions = manager.dispatch_event_sync(&mut join).expect("join event");
    assert!(join_actions.is_empty());

    // 2. PlayerMoveEvent rewrites `to` location & emits SendMessage action.
    let mut move_ev = PlayerMoveEvent::new(
        player.clone(),
        MoveLocation::new(0.5, 64.0, 0.5, 0.0, 0.0, "world"),
        MoveLocation::new(1.5, 64.0, -2.5, 90.0, 10.0, "world"),
    );
    let move_actions = manager.dispatch_event_sync(&mut move_ev).expect("move event");
    assert!((move_ev.to.x - 11.5).abs() < 1e-6, "to.x={}", move_ev.to.x);
    assert!((move_ev.to.z - (-7.5)).abs() < 1e-6, "to.z={}", move_ev.to.z);
    assert!((move_ev.to.yaw - 180.0).abs() < 1e-6);
    assert!((move_ev.to.pitch - (-25.0)).abs() < 1e-6);
    assert!(move_actions.contains(&PluginAction::SendMessage {
        target_player: "Steve".to_string(),
        message: "moved".to_string(),
    }));

    // 3. BlockBreakEvent invokes synchronous hostCall('world.get_block') and cancels.
    let mut break_ev = BlockBreakEvent::new(player.clone(), "world", 1, 64, 2, 1);
    let break_actions = manager
        .dispatch_event_sync(&mut break_ev)
        .expect("break event");
    assert!(break_ev.cancelled, "BlockBreakEvent should be cancelled");
    assert!(host.world_get_block_calls.load(Ordering::SeqCst) >= 1);
    assert!(break_actions.contains(&PluginAction::SendMessage {
        target_player: "Steve".to_string(),
        message: "break-checked".to_string(),
    }));

    // 4. PlayerChatEvent mutates message & format.
    let mut chat_ev = PlayerChatEvent::new(player.clone(), "hello");
    manager.dispatch_event_sync(&mut chat_ev).expect("chat event");
    assert_eq!(chat_ev.message, "clean:hello");
    assert_eq!(chat_ev.format, "<MOD> clean:hello");

    // 5. EntityExplodeEvent filters blocks & modifies yield.
    let mut explode_ev = EntityExplodeEvent::new(
        json!({"unique_id": 77, "type": "minecraft:tnt", "x": 1.0, "y": 64.0, "z": 1.0}),
        "world",
        1.0,
        64.0,
        1.0,
        100.0,
        vec![
            AffectedBlock { x: 1, y: 64, z: 1, block_id: 1 },
            AffectedBlock { x: 2, y: 64, z: 1, block_id: 4 },
        ],
    );
    manager
        .dispatch_event_sync(&mut explode_ev)
        .expect("explode event");
    assert_eq!(explode_ev.blocks.len(), 1);
    assert_eq!(explode_ev.blocks[0].block_id, 1);
    assert!((explode_ev.yield_pct - 50.0).abs() < 1e-6);

    // 6. Execute PHP command over binary wire.
    let cmd_outcome = manager
        .execute_command_sync(&CommandSender::Player(player), "/wirecmd alpha beta")
        .expect("execute_command")
        .expect("command handled");
    assert!(cmd_outcome.handled);
    assert!(cmd_outcome.actions.contains(&PluginAction::SendMessage {
        target_player: "Steve".to_string(),
        message: "cmd:alpha,beta".to_string(),
    }));

    // 7. Tick sync & listener discovery.
    let tick_actions = manager.tick_sync(1).expect("tick_sync");
    assert!(tick_actions.is_empty());
    assert!(manager.has_listeners("PlayerMoveEvent"));
    assert!(manager.has_listeners("BlockBreakEvent"));

    rt.block_on(async {
        let _ = manager.disable_plugins().await;
    });
    manager.php_worker().shutdown_sync();
    let _ = fs::remove_dir_all(&root);
}
