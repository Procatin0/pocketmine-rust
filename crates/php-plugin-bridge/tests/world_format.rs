//! PHP behaviour test for `pocketmine\world\format`.
//!
//! `World::getChunk()` now returns `format\Chunk` (PM5 namespace); the fixture
//! checks coordinates, the local write layer, `SubChunk` ranges/emptiness,
//! `HeightArray` indexing and `ChunkException`. `POCKETMINE_PHP` selects the
//! interpreter; without one the test reports a skip.

use std::path::{Path, PathBuf};
use std::process::Command;

use php_plugin_bridge::runtime::bootstrap::write_runtime;

fn php_binary() -> String {
    std::env::var("POCKETMINE_PHP").unwrap_or_else(|_| "php".to_string())
}

fn prepare_php_and_runtime(tag: &str) -> Option<(String, PathBuf)> {
    let php = php_binary();
    match Command::new(&php).arg("-v").output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            eprintln!(
                "skipping PHP fixture '{tag}': `{php} -v` failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            return None;
        }
        Err(error) => {
            eprintln!("skipping PHP fixture '{tag}': no PHP interpreter ({error})");
            return None;
        }
    }

    let runtime_dir = std::env::temp_dir().join(format!(
        "pocketmine-rust-php-tests-{}-{}",
        std::process::id(),
        tag.replace('.', "-")
    ));
    write_runtime(&runtime_dir).expect("write PHP runtime");
    Some((php, runtime_dir))
}

fn run_php_script(php: &str, script: &Path, runtime_dir: &Path) -> (bool, String) {
    let output = Command::new(php)
        .arg(script)
        .arg(runtime_dir)
        .output()
        .expect("run PHP fixture");

    let mut report = String::from_utf8_lossy(&output.stdout).into_owned();
    report.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.success(), report)
}

fn run_fixture(name: &str) -> Option<(bool, String)> {
    let (php, runtime_dir) = prepare_php_and_runtime(name)?;
    let fixture = fixture_path(name);
    Some(run_php_script(&php, &fixture, &runtime_dir))
}

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[test]
fn world_format_matches_pm5_shape() {
    let Some((success, report)) = run_fixture("world_format.php") else {
        return;
    };
    assert!(success, "PHP fixture failed:\n{report}");
    assert!(report.contains("ALL OK"), "unexpected fixture output:\n{report}");
}

#[test]
fn world_persistence_and_multiworld_host_calls() {
    let Some((php, runtime_dir)) = prepare_php_and_runtime("world-persistence-host") else {
        return;
    };

    let script = runtime_dir.join("test_multiworld_host.php");
    std::fs::write(
        &script,
        r#"<?php

declare(strict_types=1);

namespace pocketmine\runtime {
    class Bridge
    {
        /** @var array<int, array{0:string, 1:array}> */
        public static array $calls = [];
        public static bool $autoSave = true;
        public static int $autoSaveInterval = 6000;
        public static array $loadedWorlds = ['world', 'nether'];
        public static array $generatedWorlds = ['world', 'nether', 'end'];

        public static function isActive(): bool
        {
            return true;
        }

        public static function hostCall(string $method, array $params = []): mixed
        {
            self::$calls[] = [$method, $params];
            return match ($method) {
                'server.info' => ['world_path' => '/srv/worlds'],
                'world.get_provider' => [
                    'name' => 'pmregion',
                    'path' => '/srv/worlds/' . ($params['world'] ?? 'world') . '/',
                ],
                'world.save' => ['ok' => true],
                'world.unload_chunk' => ['ok' => true],
                'world.get_tile' => [
                    'found' => true,
                    'tile' => [
                        'id' => 'Chest',
                        'x' => (int)($params['x'] ?? 0),
                        'y' => (int)($params['y'] ?? 64),
                        'z' => (int)($params['z'] ?? 0),
                        'CustomName' => 'Loot',
                    ],
                ],
                'world.list' => [
                    'default' => 'world',
                    'worlds' => self::$loadedWorlds,
                ],
                'world.info' => [
                    'name' => $params['world'] ?? 'world',
                    'spawn' => ['x' => 12.0, 'y' => 70.0, 'z' => -4.0],
                    'time' => 1200,
                    'difficulty' => 3,
                    'seed' => ($params['world'] ?? '') === 'nether' ? 999 : 111,
                ],
                'world.is_generated' => [
                    'generated' => in_array((string)($params['world'] ?? ''), self::$generatedWorlds, true),
                ],
                'world.load' => (static function () use ($params): array {
                    $w = (string)($params['world'] ?? '');
                    if (!in_array($w, self::$generatedWorlds, true)) {
                        return ['ok' => false];
                    }
                    if (!in_array($w, self::$loadedWorlds, true)) {
                        self::$loadedWorlds[] = $w;
                    }
                    return ['ok' => true, 'name' => $w, 'seed' => 777];
                })(),
                'world.unload' => (static function () use ($params): array {
                    $w = (string)($params['world'] ?? '');
                    self::$loadedWorlds = array_values(array_filter(
                        self::$loadedWorlds,
                        static fn(string $entry): bool => $entry !== $w
                    ));
                    return ['ok' => true];
                })(),
                'world.generate' => (static function () use ($params): array {
                    $w = (string)($params['world'] ?? '');
                    if (!in_array($w, self::$generatedWorlds, true)) {
                        self::$generatedWorlds[] = $w;
                    }
                    if (!in_array($w, self::$loadedWorlds, true)) {
                        self::$loadedWorlds[] = $w;
                    }
                    return ['ok' => true, 'name' => $w, 'seed' => (int)($params['seed'] ?? 123)];
                })(),
                'world.get_autosave' => ['autosave' => self::$autoSave],
                'world.set_autosave' => (static function () use ($params): array {
                    self::$autoSave = (bool)($params['autosave'] ?? $params['auto_save'] ?? true);
                    return ['ok' => true];
                })(),
                'world.get_autosave_interval' => ['interval' => self::$autoSaveInterval],
                'world.set_autosave_interval' => (static function () use ($params): array {
                    self::$autoSaveInterval = (int)($params['interval'] ?? 6000);
                    return ['ok' => true];
                })(),
                'world.get_chunk' => [
                    'subchunks' => 24,
                    'data' => str_repeat('0800', 24) . str_repeat('0000', 24),
                    'populated' => true,
                ],
                default => null,
            };
        }
    }
}

namespace {
    $dir = $argv[1] ?? '';
    foreach (require $dir . '/runtime_files.php' as $file) {
        if ($file === 'ipc.php') {
            continue;
        }
        require $dir . '/' . $file;
    }

    use pocketmine\block\tile\Chest;
    use pocketmine\math\Vector3;
    use pocketmine\runtime\Bridge;
    use pocketmine\Server;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\WorldCreationOptions;

    $failures = 0;
    $check = function (string $what, mixed $expected, mixed $actual) use (&$failures): void {
        if ($expected !== $actual) {
            $failures++;
            fwrite(
                STDERR,
                'FAIL ' . $what . ': expected ' . var_export($expected, true)
                . ', got ' . var_export($actual, true) . "\n"
            );
        }
    };

    $server = Server::getInstance();
    $check('world path live', '/srv/worlds' . DIRECTORY_SEPARATOR, $server->getWorldPath());

    $wm = $server->getWorldManager();
    $check('worlds synced count', 2, count($wm->getWorlds()));
    $nether = $wm->getWorldByName('nether');
    $check('nether synced', 'nether', $nether?->getFolderName());
    $check('nether seed from world.info', 999, $nether?->getSeed());
    $check('missing world null', null, $wm->getWorldByName('missing'));
    $check('end is generated on host', true, $wm->isWorldGenerated('end'));
    $check('missing not generated on host', false, $wm->isWorldGenerated('missing'));

    $check('load end', true, $wm->loadWorld('end'));
    $check('end loaded', true, $wm->isWorldLoaded('end'));
    $end = $wm->getWorldByName('end');
    $check('unload end', true, $wm->unloadWorld($end));
    $check('end unloaded', false, $wm->isWorldLoaded('end'));

    $check('generate sky', true, $wm->generateWorld('sky', WorldCreationOptions::create()->setSeed(555)));
    $check('sky loaded', true, $wm->isWorldLoaded('sky'));

    Bridge::$calls = [];
    $wm->setAutoSave(false);
    $check('wm getAutoSave false', false, $wm->getAutoSave());
    $wm->setAutoSaveInterval(1200);
    $check('wm getAutoSaveInterval 1200', 1200, $wm->getAutoSaveInterval());

    $check('nether provider name', 'pmregion', $nether->getProviderName());
    $check('nether provider path', '/srv/worlds/nether/', $nether->getProvider()->getPath());

    $check('nether save force', true, $nether->save(true));
    $saveCalls = array_values(array_filter(Bridge::$calls, static fn(array $c): bool => $c[0] === 'world.save'));
    $check('save payload', ['world' => 'nether', 'force' => true], $saveCalls[0][1] ?? null);

    $tile = $nether->getTile(new Vector3(1, 64, 2));
    $check('tile is Chest', true, $tile instanceof Chest);
    $check('tile custom name', 'Loot', $tile?->getName());

    $chunk = $nether->getChunk(3, -2);
    $check('chunk loaded', true, $chunk instanceof Chunk);
    $check('chunk cached', true, $nether->isChunkLoaded(3, -2));

    Bridge::$calls = [];
    $chunk->setBlockStateId(1, 64, 2, 42);
    $chunk->setBiomeId(1, 64, 4, 2);
    $chunk->setPopulated(false);

    $setBlock = array_values(array_filter(Bridge::$calls, static fn(array $c): bool => $c[0] === 'chunk.set_block'));
    $check('chunk.set_block world', 'nether', $setBlock[0][1]['world'] ?? null);
    $check('chunk.set_block coords', [3, -2, 1, 64, 2, 42], [
        $setBlock[0][1]['chunk_x'] ?? null,
        $setBlock[0][1]['chunk_z'] ?? null,
        $setBlock[0][1]['x'] ?? null,
        $setBlock[0][1]['y'] ?? null,
        $setBlock[0][1]['z'] ?? null,
        $setBlock[0][1]['block_id'] ?? null,
    ]);

    $setBiome = array_values(array_filter(Bridge::$calls, static fn(array $c): bool => $c[0] === 'world.set_biome'));
    $check('world.set_biome converted coords', ['nether', 49, 64, -28, 2], [
        $setBiome[0][1]['world'] ?? null,
        $setBiome[0][1]['x'] ?? null,
        $setBiome[0][1]['y'] ?? null,
        $setBiome[0][1]['z'] ?? null,
        $setBiome[0][1]['biome'] ?? null,
    ]);

    $setPopulated = array_values(array_filter(Bridge::$calls, static fn(array $c): bool => $c[0] === 'chunk.set_populated'));
    $check('chunk.set_populated payload', [
        'world' => 'nether',
        'chunk_x' => 3,
        'chunk_z' => -2,
        'populated' => false,
    ], $setPopulated[0][1] ?? null);

    $check('unloadChunk true', true, $nether->unloadChunk(3, -2, false, true));
    $check('chunk cache cleared', false, $nether->isChunkLoaded(3, -2));
    $unloadCalls = array_values(array_filter(Bridge::$calls, static fn(array $c): bool => $c[0] === 'world.unload_chunk'));
    $check('world.unload_chunk payload', [
        'world' => 'nether',
        'x' => 3,
        'z' => -2,
        'safe' => false,
        'try_save' => true,
    ], $unloadCalls[0][1] ?? null);

    if ($failures > 0) {
        fwrite(STDERR, "FAILURES: $failures\n");
        exit(1);
    }
    echo "ALL OK\n";
}
"#,
    )
    .expect("write mock bridge script");

    let (success, report) = run_php_script(&php, &script, &runtime_dir);
    assert!(success, "PHP live-bridge test failed:\n{report}");
    assert!(report.contains("ALL OK"), "unexpected output:\n{report}");
}
