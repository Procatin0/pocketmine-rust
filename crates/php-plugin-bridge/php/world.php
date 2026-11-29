<?php

declare(strict_types=1);

namespace pocketmine\world {

    use pocketmine\entity\Entity;
    use pocketmine\entity\EntityFactory;
    use pocketmine\math\Position;
    use pocketmine\math\Vector3;
    use pocketmine\runtime\Bridge;
    use pocketmine\world\biome\Biome;
    use pocketmine\world\biome\BiomeRegistry;
    use pocketmine\world\particle\Particle;
    use pocketmine\world\particle\ParticleBase;
    use pocketmine\world\sound\Sound;
    use pocketmine\world\sound\SoundBase;

    /**
     * Maps the canonical Bedrock network ids used by the Rust core to the
     * legacy numeric ids and names that PocketMine plugins use.
     *
     * FNV coverage (Fase A3):
     * - `legacyToNetwork` only contains hashes verified against
     *   `crates/bedrock-world/src/block_id.rs` (canonical BDS palette hashes,
     *   protocol 2225) plus the same values reused by
     *   `plugins/JavaBridge/.../ChunkBuilder.php`/`ModernChunk.php`
     *   (`sandstone`/`cobblestone`/`short_grass`).
     * - The Rust generator only emits the `block_id.rs` set (stone, dirt,
     *   grass_block, bedrock, sand, sandstone, gravel, water, ores, logs,
     *   leaves, foliage). For every other name (planks, glass, brick, wool,
     *   wool colours, stairs, slabs, ...) `networkIdOf()` falls back to the
     *   legacy id, exactly like the previous bridge: the block is recorded
     *   in `world.json` as an edit but the Bedrock client may render it
     *   incorrectly until a BDS palette dump provides the canonical hash.
     *   No FNV hashes are invented here on purpose.
     * - 110+ names are registered in `nameToId` with their Java-legacy
     *   numeric id so `idFromName()`/`nameOf()`/`getDrops()` work for
     *   plugins; collisiony wood variants (spruce/birch/jungle log) share
     *   legacy 17/18 as in PM's legacy layout (type by meta, not id).
     */
    final class BlockFactory
    {
        /** @var array<string, int> name => legacy id */
        private static array $nameToId = [
            'air' => 0,
            'stone' => 1,
            'grass_block' => 2,
            'grass' => 2,
            'dirt' => 3,
            'cobblestone' => 4,
            'oak_planks' => 5,
            'planks' => 5,
            'spruce_planks' => 5,
            'birch_planks' => 5,
            'sapling' => 6,
            'oak_sapling' => 6,
            'bedrock' => 7,
            'flowing_water' => 8,
            'water' => 9,
            'flowing_lava' => 10,
            'lava' => 11,
            'sand' => 12,
            'gravel' => 13,
            'gold_ore' => 14,
            'iron_ore' => 15,
            'coal_ore' => 16,
            'oak_log' => 17,
            'log' => 17,
            'spruce_log' => 17,
            'birch_log' => 17,
            'jungle_log' => 17,
            'oak_leaves' => 18,
            'leaves' => 18,
            'spruce_leaves' => 18,
            'birch_leaves' => 18,
            'jungle_leaves' => 18,
            'sponge' => 19,
            'glass' => 20,
            'lapis_ore' => 21,
            'lapis_block' => 22,
            'dispenser' => 23,
            'sandstone' => 24,
            'chiseled_sandstone' => 24,
            'smooth_sandstone' => 24,
            'noteblock' => 25,
            'bed' => 26,
            'sticky_piston' => 29,
            'piston' => 34,
            'piston_head' => 34,
            'white_wool' => 35,
            'wool' => 35,
            'orange_wool' => 35,
            'magenta_wool' => 35,
            'light_blue_wool' => 35,
            'yellow_wool' => 35,
            'lime_wool' => 35,
            'pink_wool' => 35,
            'dandelion' => 37,
            'poppy' => 38,
            'brown_mushroom' => 39,
            'red_mushroom' => 40,
            'gold_block' => 41,
            'iron_block' => 42,
            'double_slab' => 43,
            'stone_slab' => 44,
            'tall_grass' => 31,
            'short_grass' => 31,
            'dead_bush' => 32,
            'brick_block' => 45,
            'bricks' => 45,
            'tnt' => 46,
            'bookshelf' => 47,
            'mossy_cobblestone' => 48,
            'obsidian' => 49,
            'torch' => 50,
            'fire' => 51,
            'mob_spawner' => 52,
            'oak_stairs' => 53,
            'chest' => 54,
            'redstone_wire' => 55,
            'diamond_ore' => 56,
            'diamond_block' => 57,
            'crafting_table' => 58,
            'wheat' => 59,
            'farmland' => 60,
            'furnace' => 61,
            'standing_sign' => 63,
            'oak_door' => 64,
            'ladder' => 65,
            'rail' => 66,
            'cobblestone_stairs' => 67,
            'wall_sign' => 68,
            'lever' => 69,
            'pressure_plate' => 70,
            'iron_door' => 71,
            'stone_pressure_plate' => 72,
            'redstone_ore' => 73,
            'redstone_torch' => 76,
            'stone_button' => 77,
            'snow_layer' => 78,
            'snow_block' => 80,
            'cactus' => 81,
            'clay' => 82,
            'reeds' => 83,
            'jukebox' => 84,
            'fence' => 85,
            'pumpkin' => 86,
            'netherrack' => 87,
            'soul_sand' => 88,
            'glowstone' => 89,
            'portal' => 90,
            'lit_pumpkin' => 91,
            'cake' => 92,
            'unpowered_repeater' => 93,
            'powered_repeater' => 94,
            'white_stained_glass' => 95,
            'trapdoor' => 96,
            'stonebrick' => 98,
            'brown_mushroom_block' => 99,
            'red_mushroom_block' => 100,
            'iron_bars' => 101,
            'glass_pane' => 102,
            'melon_block' => 103,
            'pumpkin_stem' => 104,
            'melon_stem' => 105,
            'vine' => 106,
            'fence_gate' => 107,
            'brick_stairs' => 108,
            'stone_brick_stairs' => 109,
            'mycelium' => 110,
            'waterlily' => 111,
            'nether_brick' => 112,
            'nether_brick_fence' => 113,
            'nether_brick_stairs' => 114,
            'nether_wart' => 115,
            'enchanting_table' => 116,
            'brewing_stand' => 117,
            'lantern' => 118,
            'end_stone' => 121,
            'dragon_egg' => 122,
            'redstone_lamp' => 123,
            'oak_slab' => 126,
            'chest_double' => 54,
            'sandstone_stairs' => 128,
            'emerald_ore' => 129,
            'ender_chest' => 130,
            'tripwire_hook' => 131,
            'tripwire' => 132,
            'emerald_block' => 133,
            'spruce_stairs' => 134,
            'birch_stairs' => 135,
            'command_block' => 137,
            'beacon' => 138,
            'cobblestone_wall' => 139,
            'flower_pot' => 140,
            'carrots' => 141,
            'potatoes' => 142,
            'oak_fence' => 143,
            'skull' => 144,
            'anvil' => 145,
            'trapped_chest' => 146,
            'light_weighted_pressure_plate' => 147,
            'dark_oak_fence' => 163,
            'dark_oak_stairs' => 164,
            'dark_oak_slab' => 181,
            'white_carpet' => 171,
            'hay_block' => 170,
            'hardened_clay' => 159,
            'coal_block' => 173,
            'podzol' => 3,
            'coarse_dirt' => 3,
            'farmland_moisture' => 60,
            'grass_path' => 2,
            'terracotta' => 159,
            'smooth_stone' => 1,
            'granite' => 1,
            'polished_granite' => 1,
            'diorite' => 1,
            'polished_diorite' => 1,
            'andesite' => 1,
            'polished_andesite' => 1,
            'purpur_block' => 201,
            'purpur_pillar' => 202,
            'purpur_slab' => 203,
            'packed_ice' => 174,
            'ice' => 79,
            'end_bricks' => 215,
            'red_sandstone' => 179,
            'smooth_red_sandstone' => 180,
        ];

        /** @var array<int, string> legacy id => name */
        private static array $idToName = [];

        /** @var array<int, int> legacy id => canonical network id (FNV-1a state hash) */
        private static array $legacyToNetwork = [
            0 => 3690217760,   // air
            1 => 2150698529,   // stone
            2 => 3727763636,   // grass_block
            3 => 2186211206,   // dirt
            4 => 3466092811,   // cobblestone (best effort)
            7 => 4121722107,   // bedrock
            9 => 1211861802,   // water
            12 => 138639715,   // sand
            13 => 1529044762,  // gravel
            16 => 685383673,   // coal_ore
            15 => 2032622302,  // iron_ore
            14 => 2144082742,  // gold_ore
            56 => 1419890941,  // diamond_ore
            73 => 180213920,   // redstone_ore
            129 => 170572189,  // emerald_ore
            17 => 825916963,   // oak_log
            18 => 2110714365,  // oak_leaves
            24 => 2755040846,  // sandstone (best effort)
            21 => 2930261704,  // lapis_ore
            31 => 4175527249,  // tall_grass
            78 => 3699616834,  // snow_layer
            37 => 2383143704,  // dandelion
            38 => 3417975282,  // poppy
        ];

        /**
         * Variants sharing a legacy id (log by meta) with their own
         * verified network hash from `block_id.rs`.
         *
         * @var array<string, int> name => network id
         */
        private static array $nameToNetwork = [
            'spruce_log' => 507450469,      // SPRUCE_LOG
            'spruce_leaves' => 1404704691,  // SPRUCE_LEAVES
            'birch_log' => 1423805714,      // BIRCH_LOG
            'birch_leaves' => 1740500456,   // BIRCH_LEAVES
            'short_grass' => 2827903781,    // SHORT_GRASS (JavaBridge ChunkBuilder)
        ];

        /** @var array<int, int> network id => legacy id */
        private static array $networkToLegacy = [];

        public static function legacyIdOf(float|int $networkId): int
        {
            $key = self::unsigned((int)$networkId);
            self::buildNetworkIndex();
            return self::$networkToLegacy[$key] ?? self::signedToLegacy($key);
        }

        public static function networkIdOf(int $legacyId): int
        {
            return self::$legacyToNetwork[$legacyId] ?? $legacyId;
        }

        /** Network id por nombre exacto (variantes con hash propio). */
        public static function networkIdOfName(string $name): int
        {
            $key = strtolower(str_replace(['minecraft:', ' '], ['', '_'], $name));
            if (isset(self::$nameToNetwork[$key])) {
                return self::$nameToNetwork[$key];
            }
            return self::networkIdOf(self::idFromName($key));
        }

        private static function signedToLegacy(int $unsigned): int
        {
            // Unknown state: expose the state hash as a positive integer.
            return $unsigned > 0x7FFFFFFF ? $unsigned - 0x100000000 : $unsigned;
        }

        private static function unsigned(int $value): int
        {
            return $value < 0 ? $value + 0x100000000 : $value;
        }

        private static function buildNetworkIndex(): void
        {
            if (self::$networkToLegacy !== []) {
                return;
            }
            foreach (self::$legacyToNetwork as $legacy => $network) {
                self::$networkToLegacy[$network] = $legacy;
            }
            foreach (self::$nameToNetwork as $name => $network) {
                // spruce_log/birch/short_grass comparten legacy con oak,
                // pero el inverso debe reconocer su hash como legacy 17/18/31.
                self::$networkToLegacy[$network] = self::idFromName($name);
            }
            self::$networkToLegacy[3690217760] = 0;
        }

        public static function idFromName(string $name): int
        {
            $name = strtolower(str_replace(['minecraft:', ' '], ['', '_'], $name));
            return self::$nameToId[$name] ?? 0;
        }

        public static function nameOf(int $legacyId): string
        {
            if (self::$idToName === []) {
                foreach (self::$nameToId as $name => $id) {
                    if (!isset(self::$idToName[$id])) {
                        self::$idToName[$id] = $name;
                    }
                }
            }
            return self::$idToName[$legacyId] ?? ('unknown_' . $legacyId);
        }

        public static function networkNameOf(int $legacyId): string
        {
            return 'minecraft:' . self::nameOf($legacyId);
        }

        public static function friendlyNameOf(int $legacyId): string
        {
            return ucwords(str_replace('_', ' ', self::nameOf($legacyId)));
        }

        public static function get(string $name, Position $position): Block
        {
            // `fromName()` (not `fromCoords()` + `setTypeId()`) so the block is
            // built as the class its state belongs to: an `Air` instance never
            // ends up holding a stone state or vice versa.
            return Block::fromName($name, $position->getWorldName(), $position->getFloorX(), $position->getFloorY(), $position->getFloorZ());
        }

        public static function fromString(string $name, Position $position): Block
        {
            return self::get($name, $position);
        }

        public static function getBlockIdMap(): array
        {
            return self::$nameToId;
        }

        public static function register(string $name, int $legacyId): void
        {
            $name = strtolower($name);
            self::$nameToId[$name] = $legacyId;
            self::$idToName[$legacyId] ??= $name;
        }
    }

    /**
     * Columna Bedrock decodificada (formato de red de Bedrock).
     *
     * El payload es el que devuelve `world.get_chunk` (hex decodificado):
     * `subchunks` subsecciones (versión 8/9, paletas en zigzag, palabras en
     * little-endian), 24 paletas de bioma y, opcionalmente, byte de borde.
     * Al estilo de `pocketmine\world\format\Chunk` de axolotl-pm: los ids
     * son los de red (hash FNV-1a de `bedrock-world/src/block_id.rs`),
     * contados como enteros sin signo (p. ej. `AIR = 3690217760`).
     */
    class Chunk
    {
        public const AIR = 3690217760;
        public const MIN_Y = -64;
        public const MAX_Y = 319;
        public const MIN_SUBCHUNK_INDEX = -4;
        public const MAX_SUBCHUNK_INDEX = 19;

        /** @var array<int, array{bits:int, words:array<int,int>, palette:array<int,int>}|null> */
        private array $sections = [];

        /** @var array<int, int> 24 biomas (una paleta por subsección). */
        private array $biomes = [];

        private int $subchunks = 24;

        public function __construct(private string $payload = '', int $subchunks = 24)
        {
            $this->subchunks = max(0, $subchunks);
            $this->parse();
        }

        /** Cantidad de palabras de 32 bits para `$bits` bits por bloque. */
        private static function wordsCount(int $bits): int
        {
            if ($bits === 0) {
                return 0;
            }
            $perWord = max(1, intdiv(32, $bits));
            return intdiv(4096 + $perWord - 1, $perWord);
        }

        private function readByte(int &$offset): ?int
        {
            if ($offset < 0 || $offset >= strlen($this->payload)) {
                return null;
            }
            return ord($this->payload[$offset++]);
        }

        /**
         * VarInt de 32 bits en zigzag (como `Writer::write_var_i32` de Rust):
         * LEB128 sin signo + zigzag. Devuelve el entero con signo.
         */
        private function readVarIntSigned(int &$offset): ?int
        {
            $result = 0;
            $shift = 0;
            $length = strlen($this->payload);
            for ($i = 0; $i < 5; $i++) {
                if ($offset >= $length) {
                    return null;
                }
                $byte = ord($this->payload[$offset++]);
                $result |= ($byte & 0x7F) << $shift;
                if (($byte & 0x80) === 0) {
                    return ($result >> 1) ^ -($result & 1);
                }
                $shift += 7;
            }
            return null;
        }

        /** Id de red sin signo a partir del entero con signo del payload. */
        private static function toUnsigned(int $signed): int
        {
            return $signed < 0 ? $signed + 0x100000000 : $signed;
        }

        private function parse(): void
        {
            $offset = 0;
            $length = strlen($this->payload);

            for ($index = 0; $index < $this->subchunks; $index++) {
                $version = $this->readByte($offset);
                $layers = $this->readByte($offset);
                if ($version === null || $layers === null) {
                    $this->sections[$index] = null;
                    continue;
                }
                if ($version !== 8 && $version !== 9) {
                    $this->sections[$index] = null;
                    continue;
                }
                if ($layers === 0) {
                    $this->sections[$index] = null;
                    continue;
                }

                // Solo se guarda la primera capa (la de estado); la segunda
                // (agua) no la usa el generador.
                $section = null;
                for ($layer = 0; $layer < $layers; $layer++) {
                    $header = $this->readByte($offset);
                    if ($header === null) {
                        break;
                    }
                    $bits = $header >> 1;
                    $wordsCount = self::wordsCount($bits);
                    $words = [];
                    $readOk = true;
                    for ($word = 0; $word < $wordsCount; $word++) {
                        if ($offset + 4 > $length) {
                            $readOk = false;
                            break;
                        }
                        $words[] = unpack('V', substr($this->payload, $offset, 4))[1];
                        $offset += 4;
                    }
                    if (!$readOk) {
                        break;
                    }

                    if ($bits === 0) {
                        $paletteSize = 1;
                    } else {
                        $paletteSize = $this->readVarIntSigned($offset);
                        if ($paletteSize === null || $paletteSize <= 0 || $paletteSize > 4096) {
                            break;
                        }
                    }

                    $palette = [];
                    $paletteOk = true;
                    for ($entry = 0; $entry < $paletteSize; $entry++) {
                        $signed = $this->readVarIntSigned($offset);
                        if ($signed === null) {
                            $paletteOk = false;
                            break;
                        }
                        $palette[] = self::toUnsigned($signed);
                    }
                    if (!$paletteOk) {
                        break;
                    }

                    if ($layer === 0) {
                        $section = ['bits' => $bits, 'words' => $words, 'palette' => $palette];
                    }
                }
                $this->sections[$index] = $section;
            }

            // 24 paletas de bioma (byte + varint cada una).
            for ($index = 0; $index < 24; $index++) {
                $header = $this->readByte($offset);
                if ($header === null) {
                    $this->biomes[$index] = 0;
                    continue;
                }
                $biome = $this->readVarIntSigned($offset);
                $this->biomes[$index] = $biome ?? 0;
            }
        }

        private function sectionIndexForY(int $y): ?int
        {
            $index = intdiv($y - self::MIN_Y, 16);
            if ($index < 0 || $index >= $this->subchunks || $index >= 24) {
                return null;
            }
            return $index;
        }

        /**
         * Id de estado de red en coordenadas del chunk: `x`/`z` locales
         * (0..15) e `y` absoluto (`-64..319`).
         */
        public function getBlockStateId(int $x, int $y, int $z): int
        {
            $index = $this->sectionIndexForY($y);
            if ($x < 0 || $x > 15 || $z < 0 || $z > 15 || $index === null) {
                return self::AIR;
            }
            $section = $this->sections[$index] ?? null;
            if ($section === null) {
                return self::AIR;
            }
            $bits = (int)$section['bits'];
            if ($bits === 0) {
                return (int)($section['palette'][0] ?? self::AIR);
            }
            $localY = $y - (self::MIN_Y + ($index << 4));
            $entry = ($x << 8) | ($z << 4) | $localY;
            $words = $section['words'];
            $perWord = max(1, intdiv(32, $bits));
            $word = $words[intdiv($entry, $perWord)] ?? 0;
            $slot = ($word >> (($entry % $perWord) * $bits)) & ((1 << $bits) - 1);
            return (int)($section['palette'][$slot] ?? self::AIR);
        }

        /** Mayor `y` con bloque no aire de la columna local (`x`, `z`). */
        public function getHighestBlockAt(int $x, int $z): int
        {
            if ($x < 0 || $x > 15 || $z < 0 || $z > 15) {
                return self::MIN_Y;
            }
            for ($index = $this->subchunks - 1; $index >= 0; $index--) {
                $section = $this->sections[$index] ?? null;
                if ($section === null) {
                    continue;
                }
                $baseY = self::MIN_Y + ($index << 4);
                // Sección de un solo aire: nada que buscar.
                if ((int)$section['bits'] === 0 && (int)($section['palette'][0] ?? self::AIR) === self::AIR) {
                    continue;
                }
                $palette = $section['palette'];
                $allAir = true;
                foreach ($palette as $id) {
                    if ((int)$id !== self::AIR && (int)$id !== 0) {
                        $allAir = false;
                        break;
                    }
                }
                if ($allAir) {
                    continue;
                }
                for ($localY = 15; $localY >= 0; $localY--) {
                    $y = $baseY + $localY;
                    $id = $this->getBlockStateId($x, $y, $z);
                    if ($id !== self::AIR && $id !== 0) {
                        return $y;
                    }
                }
            }
            return self::MIN_Y;
        }

        /**
         * Bioma de la subsección que contiene `y` (las paletas de bioma son
         * una por subsección; `x`/`z` no seleccionan dentro de la paleta).
         */
        public function getBiomeId(int $x, int $y, int $z): int
        {
            $index = intdiv($y - self::MIN_Y, 16);
            if ($index < 0) {
                $index = 0;
            } elseif ($index > 23) {
                $index = 23;
            }
            return (int)($this->biomes[$index] ?? 0);
        }

        /**
         * Payload de la sección con base `baseY` (p. ej. `-48`): `bits`,
         * `words` y `palette`, o `null` si la sección es aire / no existe.
         *
         * @return array{bits:int, words:array<int,int>, palette:array<int,int>}|null
         */
        public function getSectionPayload(int $baseY): ?array
        {
            $index = intdiv($baseY - self::MIN_Y, 16);
            if ($index < 0 || $index >= $this->subchunks) {
                return null;
            }
            $section = $this->sections[$index] ?? null;
            if ($section === null) {
                return null;
            }
            return [
                'bits' => (int)$section['bits'],
                'words' => array_values($section['words']),
                'palette' => array_values($section['palette']),
            ];
        }
    }

    /**
     * PM `Explosion`: la mecánica de explosión del core (la misma que usa la
     * TNT) expuesta a los plugins.
     *
     * `explodeA()` pide al host la lista de bloques (`world.explosion_blocks`)
     * y la guarda en `$affectedBlocks`; `explodeB()` encola el estallido
     * (`world.explode`), que en el tick dispara `EntityExplodeEvent` (solo si
     * hay entidad de origen) y aplica los bloques/daño supervivientes.
     */
    class Explosion
    {
        public const DEFAULT_FIRE_CHANCE = 1.0 / 3.0;

        public int $rays = 16;
        public World $world;

        /** @var array<string, Block> clave `x:y:z` */
        public array $affectedBlocks = [];
        public float $stepLen = 0.3;

        private float $fireChance;

        public function __construct(
            public Position $source,
            public float $radius,
            private Entity|Block|null $what = null,
            float $fireChance = 0.0
        ) {
            if ($radius <= 0) {
                throw new \InvalidArgumentException("Explosion radius must be greater than 0, got $radius");
            }
            if ($fireChance < 0.0 || $fireChance > 1.0) {
                throw new \InvalidArgumentException('Fire chance must be a number between 0 and 1.');
            }
            $world = $source->getWorld();
            if (!$world instanceof World) {
                throw new \InvalidArgumentException('Position does not have a valid world');
            }
            $this->world = $world;
            $this->fireChance = $fireChance;
        }

        /**
         * Calcula los bloques afectados. Devuelve `false` para radios
         * menores que 0.1 (PM no destruye nada en ese caso).
         */
        public function explodeA(): bool
        {
            if ($this->radius < 0.1) {
                return false;
            }
            $response = $this->hostCall('world.explosion_blocks', [
                'world' => $this->world->getName(),
                'x' => $this->source->getX(),
                'y' => $this->source->getY(),
                'z' => $this->source->getZ(),
                'radius' => $this->radius,
            ]);
            $this->affectedBlocks = [];
            foreach ((array)($response['blocks'] ?? []) as $entry) {
                $x = (int)($entry['x'] ?? 0);
                $y = (int)($entry['y'] ?? 0);
                $z = (int)($entry['z'] ?? 0);
                $this->affectedBlocks[$x . ':' . $y . ':' . $z] = Block::fromStateId(
                    (int)($entry['state_id'] ?? 0),
                    $this->world->getName(),
                    $x,
                    $y,
                    $z
                );
            }
            return true;
        }

        /**
         * Encola el estallido con la lista actual de `$affectedBlocks`.
         * Devuelve `true`: la cancelación por `EntityExplodeEvent` ocurre en
         * el tick siguiente y no puede reflejarse aquí.
         */
        public function explodeB(): bool
        {
            $blocks = [];
            foreach ($this->affectedBlocks as $block) {
                $blocks[] = [
                    'x' => $block->getX(),
                    'y' => $block->getY(),
                    'z' => $block->getZ(),
                    'state_id' => $block->getStateId(),
                ];
            }
            $params = [
                'world' => $this->world->getName(),
                'x' => $this->source->getX(),
                'y' => $this->source->getY(),
                'z' => $this->source->getZ(),
                'radius' => $this->radius,
                'blocks' => $blocks,
            ];
            if ($this->what instanceof Entity) {
                $params['entity_id'] = $this->what->getId();
            }
            $this->hostCall('world.explode', $params);
            return true;
        }

        /** PM `Explosion::explode()`: `explodeA()` y, si procede, `explodeB()`. */
        public function explode(): void
        {
            if ($this->explodeA()) {
                $this->explodeB();
            }
        }

        /** @return Block[] */
        public function getAffectedBlocks(): array
        {
            return $this->affectedBlocks;
        }

        public function getSource(): Position
        {
            return $this->source;
        }

        public function getRadius(): float
        {
            return $this->radius;
        }

        public function getWhat(): Entity|Block|null
        {
            return $this->what;
        }

        public function setFireChance(float $fireChance): void
        {
            if ($fireChance < 0.0 || $fireChance > 1.0) {
                throw new \InvalidArgumentException('Fire chance must be a number between 0 and 1.');
            }
            $this->fireChance = $fireChance;
        }

        public function getFireChance(): float
        {
            return $this->fireChance;
        }

        /** Separado para que los tests PHP puedan inyectar respuestas. */
        protected function hostCall(string $method, array $params): mixed
        {
            return \pocketmine\runtime\Bridge::hostCall($method, $params);
        }
    }

    /**
     * PM `BlockTransaction`: lote de cambios de bloque con validadores.
     *
     * PM lo aplica sobre un `ChunkManager`; aquí el destino es `World` y cada
     * bloque se escribe con `World::setBlockAt()` (una host call por bloque,
     * igual que si el plugin las hiciera a mano). `apply()` valida todo antes
     * de escribir: si un validador falla no se toca ningún bloque.
     */
    class BlockTransaction
    {
        /** @var array<int, array<int, array<int, Block>>> */
        private array $blocks = [];

        /** @var \Closure[] */
        private array $validators = [];

        public function __construct(private World $world)
        {
        }

        public function addBlock(Vector3 $pos, Block $state): self
        {
            return $this->addBlockAt($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ(), $state);
        }

        public function addBlockAt(int $x, int $y, int $z, Block $state): self
        {
            $this->blocks[$x][$y][$z] = $state;
            return $this;
        }

        /** Bloque del lote o, si no está, el del mundo. */
        public function fetchBlock(Vector3 $pos): Block
        {
            return $this->fetchBlockAt($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
        }

        public function fetchBlockAt(int $x, int $y, int $z): Block
        {
            return $this->blocks[$x][$y][$z] ?? $this->world->getBlockAt($x, $y, $z);
        }

        /**
         * Aplica el lote si todos los validadores aceptan cada posición.
         * Devuelve `false` si no cambió ningún bloque o si un validador falló.
         */
        public function apply(): bool
        {
            foreach ($this->getBlocks() as [$x, $y, $z, $_]) {
                foreach ($this->validators as $validator) {
                    if (!$validator($this->world, $x, $y, $z)) {
                        return false;
                    }
                }
            }

            $changed = 0;
            foreach ($this->getBlocks() as [$x, $y, $z, $block]) {
                if ($this->world->getBlockAt($x, $y, $z)->getStateId() !== $block->getStateId()) {
                    $this->world->setBlockAt($x, $y, $z, $block);
                    $changed++;
                }
            }
            return $changed !== 0;
        }

        /** @return \Generator<int, array{int, int, int, Block}> */
        public function getBlocks(): \Generator
        {
            foreach ($this->blocks as $x => $yLine) {
                foreach ($yLine as $y => $zLine) {
                    foreach ($zLine as $z => $block) {
                        yield [$x, $y, $z, $block];
                    }
                }
            }
        }

        public function addValidator(\Closure $validator): void
        {
            $this->validators[] = $validator;
        }

        /** Validador de PM para un mundo cualquiera: comprueba que la posición exista. */
        public function dummyValidator(World $world, int $x, int $y, int $z): bool
        {
            return $y >= World::Y_MIN && $y < World::Y_MAX;
        }
    }

    /** PM `WorldException`: mutación sobre terreno no generado. */
    class WorldException extends \RuntimeException
    {
    }

    /** Lightweight world storage provider descriptor (`World::getProvider()`). */
    class WorldProvider
    {
        public function __construct(
            private string $name = 'pmregion',
            private string $path = ''
        ) {
        }

        public function getName(): string
        {
            return $this->name;
        }

        public function getPath(): string
        {
            return $this->path;
        }
    }

    /** PM5 `WorldCreationOptions` for `WorldManager::generateWorld()`. */
    final class WorldCreationOptions
    {
        private int $seed = 0;
        private string $generatorClass = '';
        private string $generatorOptions = '';
        private int $difficulty = World::DIFFICULTY_NORMAL;
        private ?Vector3 $spawnPosition = null;

        public static function create(): self
        {
            return new self();
        }

        public function getSeed(): int
        {
            return $this->seed;
        }

        public function setSeed(int $seed): self
        {
            $this->seed = $seed;
            return $this;
        }

        public function getGeneratorClass(): string
        {
            return $this->generatorClass;
        }

        public function setGeneratorClass(string $generatorClass): self
        {
            $this->generatorClass = $generatorClass;
            return $this;
        }

        public function getGeneratorOptions(): string
        {
            return $this->generatorOptions;
        }

        public function setGeneratorOptions(string $generatorOptions): self
        {
            $this->generatorOptions = $generatorOptions;
            return $this;
        }

        public function getDifficulty(): int
        {
            return $this->difficulty;
        }

        public function setDifficulty(int $difficulty): self
        {
            $this->difficulty = $difficulty;
            return $this;
        }

        public function getSpawnPosition(): ?Vector3
        {
            return $this->spawnPosition;
        }

        public function setSpawnPosition(Vector3 $spawnPosition): self
        {
            $this->spawnPosition = $spawnPosition;
            return $this;
        }
    }

    class World
    {
        /** @var array<string, \pocketmine\player\Player> */
        private array $players = [];

        /** @var array<string, Chunk> chunks ya materializados (`Chunk` de PHP) */
        private array $chunks = [];

        /** @var array<string, int> overrides de bioma cuando no hay host */
        private array $biomes = [];

        // PM5 `World::Y_MIN`/`Y_MAX` y constantes de tiempo.
        public const Y_MAX = 320;
        public const Y_MIN = -64;
        public const TIME_DAY = 1000;
        public const TIME_NOON = 6000;
        public const TIME_SUNSET = 12000;
        public const TIME_NIGHT = 13000;
        public const TIME_MIDNIGHT = 18000;
        public const TIME_SUNRISE = 23000;
        public const TIME_FULL = 24000;
        public const DIFFICULTY_PEACEFUL = 0;
        public const DIFFICULTY_EASY = 1;
        public const DIFFICULTY_NORMAL = 2;
        public const DIFFICULTY_HARD = 3;

        // PM5: constantes de empaquetado Morton usadas por blockHash()/getBlockXYZ().
        private const MORTON3D_BIT_SIZE = 21;
        private const BLOCKHASH_Y_BITS = 9;
        private const BLOCKHASH_Y_PADDING = 64; //size (in blocks) of padding after both boundaries of the Y axis
        private const BLOCKHASH_Y_OFFSET = self::BLOCKHASH_Y_PADDING - self::Y_MIN;
        private const BLOCKHASH_Y_MASK = (1 << self::BLOCKHASH_Y_BITS) - 1;
        private const BLOCKHASH_XZ_MASK = (1 << self::MORTON3D_BIT_SIZE) - 1;
        private const BLOCKHASH_XZ_EXTRA_BITS = (self::MORTON3D_BIT_SIZE - self::BLOCKHASH_Y_BITS) >> 1;
        private const BLOCKHASH_XZ_EXTRA_MASK = (1 << self::BLOCKHASH_XZ_EXTRA_BITS) - 1;
        private const BLOCKHASH_XZ_SIGN_SHIFT = 64 - self::MORTON3D_BIT_SIZE - self::BLOCKHASH_XZ_EXTRA_BITS;
        private const BLOCKHASH_X_SHIFT = self::BLOCKHASH_Y_BITS;
        private const BLOCKHASH_Z_SHIFT = self::BLOCKHASH_X_SHIFT + self::BLOCKHASH_XZ_EXTRA_BITS;

        private Position $spawn;
        private string $displayName;
        private bool $loaded = true;
        private int $difficulty = 2;
        private int $seed = 12345678;
        private int $tickCount = 0;
        private bool $timeRunning = true;
        private bool $doingTick = false;
        private float $tickRateTime = 0.0;
        private bool $autoSave = true;

        /**
         * PM5 inicializa este valor desde `chunk-ticking.tick-radius` (4 por
         * defecto, limitado por la view distance). El puente no tiene config
         * de servidor, así que conserva el valor por defecto de PM5.
         */
        private int $chunkTickRadius = 4;

        /** @var array<int, true> stateId => dummy (PM `World::$randomTickBlocks`) */
        private array $randomTickBlocks = [];

        /** @var array<int, int> blockHash => handle id (PM `World::$serverSoundHandleIdMap`) */
        private array $serverSoundHandleIdMap = [];

        private static int $nextSoundHandleId = 0;

        public function __construct(
            private string $name = 'world',
            ?Position $spawn = null,
            private int $time = 6000
        ) {
            $this->displayName = $name;
            $this->spawn = $spawn ?? new Position(0.0, 64.0, 0.0, $this->name);
        }

        public function getName(): string
        {
            return $this->name;
        }

        public function getFolderName(): string
        {
            return $this->name;
        }

        public function getDisplayName(): string
        {
            return $this->displayName;
        }

        public function setDisplayName(string $name): void
        {
            $this->displayName = $name;
        }

        public function isLoaded(): bool
        {
            return $this->loaded;
        }

        /** @internal */
        public function setLoaded(bool $loaded): void
        {
            $this->loaded = $loaded;
        }

        /** @internal Hydrates local mirrors from a `world.info`/`world.list` payload. */
        public function syncFromHostInfo(array $info): void
        {
            if (isset($info['display_name']) && is_string($info['display_name']) && $info['display_name'] !== '') {
                $this->displayName = $info['display_name'];
            }
            $spawn = $info['spawn'] ?? null;
            if (is_array($spawn)) {
                if (isset($spawn['x'], $spawn['y'], $spawn['z'])) {
                    $this->spawn = new Position((float)$spawn['x'], (float)$spawn['y'], (float)$spawn['z'], $this->name);
                } elseif (array_is_list($spawn) && count($spawn) >= 3) {
                    $this->spawn = new Position((float)$spawn[0], (float)$spawn[1], (float)$spawn[2], $this->name);
                }
            } elseif (isset($info['x'], $info['y'], $info['z'])) {
                $this->spawn = new Position((float)$info['x'], (float)$info['y'], (float)$info['z'], $this->name);
            }
            if (isset($info['time']) && is_numeric($info['time'])) {
                $this->time = (int)$info['time'];
            }
            if (isset($info['running']) || isset($info['time_running'])) {
                $this->timeRunning = (bool)($info['running'] ?? $info['time_running']);
            }
            if (isset($info['difficulty']) && is_numeric($info['difficulty'])) {
                $this->difficulty = max(0, min(3, (int)$info['difficulty']));
            }
            if (isset($info['seed']) && is_numeric($info['seed'])) {
                $this->seed = (int)$info['seed'];
            }
            if (isset($info['auto_save']) || isset($info['autosave'])) {
                $this->autoSave = (bool)($info['auto_save'] ?? $info['autosave']);
            }
            if (isset($info['loaded'])) {
                $this->loaded = (bool)$info['loaded'];
            }
        }

        public function getId(): int
        {
            return crc32($this->name);
        }

        /** PM `World::isSpawnChunk()`: columnas a ±1 de la columna del spawn. */
        public function isSpawnChunk(int $X, int $Z): bool
        {
            $spawn = $this->getSpawnLocation();
            $spawnX = $spawn->getFloorX() >> \pocketmine\world\format\Chunk::COORD_BIT_SIZE;
            $spawnZ = $spawn->getFloorZ() >> \pocketmine\world\format\Chunk::COORD_BIT_SIZE;
            return abs($X - $spawnX) <= 1 && abs($Z - $spawnZ) <= 1;
        }

        public function getServer(): \pocketmine\Server
        {
            return \pocketmine\Server::getInstance();
        }

        public function getLogger(): \pocketmine\Logger
        {
            return \pocketmine\Server::getInstance()->getLogger();
        }

        public function getSpawnLocation(): Position
        {
            return $this->spawn;
        }

        /**
         * PM `World::getSafeSpawn()`: baja desde la altura pedida hasta el
         * primer cubo completo y sube al primer hueco de dos bloques. Usa
         * `world.get_highest_block` como atajo cuando la columna está vacía
         * de bloques sólidos por encima del spawn.
         */
        public function getSafeSpawn(?Vector3 $spawn = null): Position
        {
            if (!$spawn instanceof Vector3 || $spawn->getY() <= self::Y_MIN) {
                $spawn = $this->getSpawnLocation();
            }

            $x = $spawn->getFloorX();
            $z = $spawn->getFloorZ();
            $y = (int) min(self::Y_MAX - 2, $spawn->getY());
            $wasAir = $this->getBlockAt($x, $y - 1, $z)->getTypeId() === 0;
            for (; $y > self::Y_MIN; --$y) {
                if ($this->getBlockAt($x, $y, $z)->isFullCube()) {
                    if ($wasAir) {
                        ++$y;
                    }
                    break;
                }
                $wasAir = true;
            }

            for (; $y >= self::Y_MIN && $y < self::Y_MAX; ++$y) {
                if (!$this->getBlockAt($x, $y + 1, $z)->isFullCube()) {
                    if (!$this->getBlockAt($x, $y, $z)->isFullCube()) {
                        return new Position(
                            $spawn->getX(),
                            $y === (int) $spawn->getY() ? $spawn->getY() : (float) $y,
                            $spawn->getZ(),
                            $this->name
                        );
                    }
                } else {
                    ++$y;
                }
            }

            return new Position($spawn->getX(), (float) $y, $spawn->getZ(), $this->name);
        }

        /** PM `World::isInWorld()`: Y válido y coordenadas dentro del rango Bedrock. */
        public function isInWorld(int $x, int $y, int $z): bool
        {
            return $x >= -0x80000000 && $x <= 0x7fffffff
                && $z >= -0x80000000 && $z <= 0x7fffffff
                && $y < self::Y_MAX && $y >= self::Y_MIN;
        }

        public function getMinY(): int
        {
            return self::Y_MIN;
        }

        public function getMaxY(): int
        {
            return self::Y_MAX;
        }

        public function getTimeOfDay(): int
        {
            $time = $this->getTime() % self::TIME_FULL;
            return $time < 0 ? $time + self::TIME_FULL : $time;
        }

        /** PM `World::isDaytime()`: antes de `TIME_SUNSET`. */
        public function isDaytime(): bool
        {
            return $this->getTimeOfDay() < self::TIME_SUNSET;
        }

        public function isNighttime(): bool
        {
            return !$this->isDaytime();
        }

        /** PM `World::computeSunAnglePercentage()`. */
        public function computeSunAnglePercentage(): float
        {
            $timeProgress = $this->getTimeOfDay() / self::TIME_FULL;
            $sunProgress = $timeProgress + ($timeProgress < 0.25 ? 0.75 : -0.25);
            $diff = (((1 - ((cos($sunProgress * M_PI) + 1) / 2)) - $sunProgress) / 3);
            return $sunProgress + $diff;
        }

        public function getSunAnglePercentage(): float
        {
            return $this->computeSunAnglePercentage();
        }

        public function getSunAngleRadians(): float
        {
            return $this->getSunAnglePercentage() * 2 * M_PI;
        }

        public function getSunAngleDegrees(): float
        {
            return $this->getSunAnglePercentage() * 360.0;
        }

        /** PM `World::computeSkyLightReduction()` (sin lluvia/tormenta). */
        public function computeSkyLightReduction(): int
        {
            $percentage = max(0, min(1, -(cos($this->getSunAngleRadians()) * 2 - 0.5)));
            return (int) ($percentage * 11);
        }

        public function getSkyLightReduction(): int
        {
            return $this->computeSkyLightReduction();
        }

        /**
         * PM `World::getFullLightAt()`: máximo entre luz de bloque y luz de
         * cielo menos la reducción solar.
         *
         * Sin motor de luz (§4.17): la luz de bloque es 0 (no hay
         * `LightUpdate`) y la de cielo es 15 si la columna está expuesta
         * (`getHighestBlockAt()` por debajo de `y`), 0 si no.
         */
        public function getFullLightAt(int $x, int $y, int $z): int
        {
            return max(
                $this->getBlockLightAt($x, $y, $z),
                $this->getRealBlockSkyLightAt($x, $y, $z) - $this->getSkyLightReduction()
            );
        }

        public function getFullLight(Vector3 $pos): int
        {
            return $this->getFullLightAt($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
        }

        public function getBlockLightAt(int $x, int $y, int $z): int
        {
            return 0;
        }

        public function getPotentialBlockSkyLightAt(int $x, int $y, int $z): int
        {
            return 15;
        }

        public function getRealBlockSkyLightAt(int $x, int $y, int $z): int
        {
            if (!$this->isInWorld($x, $y, $z)) {
                return 0;
            }
            return $y > $this->getHighestBlockAt($x, $z) ? 15 : 0;
        }

        public function getPotentialLightAt(int $x, int $y, int $z): int
        {
            return max($this->getBlockLightAt($x, $y, $z), $this->getPotentialBlockSkyLightAt($x, $y, $z));
        }

        public function getPotentialLight(Vector3 $pos): int
        {
            return $this->getPotentialLightAt($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
        }

        /** PM `World::getBiomeId()`: host (`world.get_biome`) o espejo local. */
        public function getBiomeId(int $x, int $y, int $z): int
        {
            $key = $x . ':' . $z;
            if (class_exists(Bridge::class) && Bridge::isActive()) {
                $result = Bridge::hostCall('world.get_biome', [
                    'world' => $this->name,
                    'x' => $x,
                    'y' => $y,
                    'z' => $z,
                ]);
                if (is_array($result) && isset($result['biome'])) {
                    return (int) $result['biome'];
                }
                if (is_int($result)) {
                    return $result;
                }
            }
            return $this->biomes[$key] ?? 1; // PLAINS
        }

        public function getBiome(int $x, int $y, int $z): Biome
        {
            return BiomeRegistry::getInstance()->getBiome($this->getBiomeId($x, $y, $z));
        }

        /**
         * PM `World::setBiomeId()`: PM lanza `WorldException` en terreno no
         * generado; aquí la generación es bajo demanda, así que siempre se
         * aplica (override por columna, ver §4.17).
         */
        public function setBiomeId(int $x, int $y, int $z, int $biomeId): void
        {
            if ($biomeId < 0 || $biomeId > 255) {
                throw new \InvalidArgumentException('Biome id must be in the range 0..255');
            }
            $this->biomes[$x . ':' . $z] = $biomeId;
            if (class_exists(Bridge::class) && Bridge::isActive()) {
                Bridge::hostCall('world.set_biome', [
                    'world' => $this->name,
                    'x' => $x,
                    'y' => $y,
                    'z' => $z,
                    'biome' => $biomeId,
                ]);
            }
        }

        /**
         * PM `World::setSpawnLocation()`: mueve el spawn nativo (`world.set_spawn`)
         * y encola `SpawnChangeEvent` (lo despacha el tick, como PM). Las
         * coordenadas del motor son de bloque, así que el espejo local usa el
         * valor que devuelve el host.
         */
        public function setSpawnLocation(Vector3 $position): void
        {
            $this->spawn = new Position($position->getX(), $position->getY(), $position->getZ(), $this->name);
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.set_spawn', [
                    'world' => $this->name,
                    'x' => $position->getX(),
                    'y' => $position->getY(),
                    'z' => $position->getZ(),
                ]);
                if (is_array($result) && isset($result['x'], $result['y'], $result['z'])) {
                    $this->spawn = new Position(
                        (float)$result['x'],
                        (float)$result['y'],
                        (float)$result['z'],
                        $this->name
                    );
                }
            }
        }

        /** @return array<string, \pocketmine\player\Player> */
        public function getPlayers(): array
        {
            return $this->players;
        }

        public function getPlayerCount(): int
        {
            return count($this->players);
        }

        /**
         * PM `World::getEntities()`: living entities in the world, players
         * included. Players come from the world registry; everything else is
         * hydrated from `entity.list` (the native entity snapshot).
         *
         * @return array<int, \pocketmine\entity\Entity>
         */
        public function getEntities(): array
        {
            $entities = [];
            foreach ($this->players as $player) {
                $entities[$player->getId()] = $player;
            }
            if (class_exists(Bridge::class) && Bridge::isActive()) {
                $snapshot = Bridge::hostCall('entity.list', ['world' => $this->name]);
                foreach (is_array($snapshot['entities'] ?? null) ? $snapshot['entities'] : [] as $data) {
                    if (!is_array($data) || !isset($data['type'])) {
                        continue;
                    }
                    $entity = EntityFactory::getInstance()->create(
                        (string)$data['type'],
                        new Location(
                            (float)($data['x'] ?? 0.0),
                            (float)($data['y'] ?? 0.0),
                            (float)($data['z'] ?? 0.0),
                            (float)($data['yaw'] ?? 0.0),
                            (float)($data['pitch'] ?? 0.0),
                            $this->name
                        ),
                        is_string($data['name_tag'] ?? null) ? $data['name_tag'] : null
                    );
                    if ($entity === null) {
                        continue;
                    }
                    $entity->applyNativeSnapshot($data);
                    $entities[$entity->getId()] = $entity;
                }
            }
            return $entities;
        }

        /** PM `World::getEntity(int $entityId): ?Entity`. */
        public function getEntity(int $entityId): ?\pocketmine\entity\Entity
        {
            return $this->getEntities()[$entityId] ?? null;
        }

        /**
         * PM `World::getNearbyEntities(AxisAlignedBB $bb, ?Entity $entity = null)`.
         *
         * Itera las entidades del mundo (las de `entity.list` más los
         * jugadores) y devuelve las que intersecan la caja, excluyendo la
         * entidad indicada, igual que PM.
         *
         * @return array<int, \pocketmine\entity\Entity>
         */
        public function getNearbyEntities(\pocketmine\math\AxisAlignedBB $bb, ?\pocketmine\entity\Entity $entity = null): array
        {
            $nearby = [];
            foreach ($this->getEntities() as $candidate) {
                if ($entity !== null && $candidate->getId() === $entity->getId()) {
                    continue;
                }
                if ($candidate->getBoundingBox()->intersectsWith($bb)) {
                    $nearby[$candidate->getId()] = $candidate;
                }
            }
            return $nearby;
        }

        /**
         * PM `World::addEntity(Entity $entity)`: en el puente «añadir» es
         * `entity.spawn` (`spawnToAll()`), porque el mundo nativo es la única
         * lista de entidades.
         */
        public function addEntity(\pocketmine\entity\Entity $entity): void
        {
            if ($entity->getPosition()->getWorldName() !== $this->name) {
                throw new \InvalidArgumentException('Invalid Entity world');
            }
            $entity->spawnToAll();
        }

        /** PM `World::removeEntity(Entity $entity)`: cierra la entidad. */
        public function removeEntity(\pocketmine\entity\Entity $entity): void
        {
            if ($entity->getPosition()->getWorldName() !== $this->name) {
                throw new \InvalidArgumentException('Invalid Entity world');
            }
            $entity->close();
        }

        public function addPlayer(\pocketmine\player\Player $player): void
        {
            $this->players[strtolower($player->getName())] = $player;
        }

        public function removePlayer(\pocketmine\player\Player $player): void
        {
            unset($this->players[strtolower($player->getName())]);
        }

        public function getBlock(mixed $position, bool $cached = true, bool $addToCache = true): Block
        {
            if ($position instanceof Vector3) {
                return Block::fromCoords($this->name, $position->getFloorX(), $position->getFloorY(), $position->getFloorZ());
            }
            if (is_array($position)) {
                return Block::fromCoords($this->name, (int)($position['x'] ?? 0), (int)($position['y'] ?? 0), (int)($position['z'] ?? 0));
            }
            return Block::fromCoords($this->name, 0, 0, 0);
        }

        public function getBlockAt(int $x, int $y, int $z, bool $cached = true, bool $addToCache = true): Block
        {
            return Block::fromCoords($this->name, $x, $y, $z);
        }

        public function setBlock(mixed $position, Block $block, bool $direct = false): bool
        {
            $x = $position instanceof Vector3 ? $position->getFloorX() : (int)($position['x'] ?? 0);
            $y = $position instanceof Vector3 ? $position->getFloorY() : (int)($position['y'] ?? 0);
            $z = $position instanceof Vector3 ? $position->getFloorZ() : (int)($position['z'] ?? 0);
            return Block::fromCoords($this->name, $x, $y, $z)->setStateId($block->getStateId());
        }

        public function setBlockAt(int $x, int $y, int $z, Block $block, bool $direct = false): bool
        {
            return Block::fromCoords($this->name, $x, $y, $z)->setStateId($block->getStateId());
        }

        /** @param \pocketmine\math\AxisAlignedBB $bb */
        private function aabbPayload(\pocketmine\math\AxisAlignedBB $bb): array
        {
            $payload = [
                'min_x' => $bb->minX,
                'min_y' => $bb->minY,
                'min_z' => $bb->minZ,
                'max_x' => $bb->maxX,
                'max_y' => $bb->maxY,
                'max_z' => $bb->maxZ,
            ];
            if ($this->name !== 'world') {
                $payload['world'] = $this->name;
            }
            return $payload;
        }

        /**
         * PM `World::getBlockCollisionBoxes()`: cajas de colisión de los
         * bloques sólidos que intersectan `$bb`. El core modela cada bloque
         * sólido como un cubo completo (PM usa la forma real de cada bloque).
         *
         * @return \pocketmine\math\AxisAlignedBB[]
         */
        public function getBlockCollisionBoxes(\pocketmine\math\AxisAlignedBB $bb): array
        {
            $boxes = [];
            $result = \pocketmine\runtime\Bridge::hostCall(
                'world.collision_boxes',
                $this->aabbPayload($bb)
            );
            foreach ((array)($result['boxes'] ?? []) as $box) {
                $boxes[] = new \pocketmine\math\AxisAlignedBB(
                    (float)($box['min_x'] ?? 0.0),
                    (float)($box['min_y'] ?? 0.0),
                    (float)($box['min_z'] ?? 0.0),
                    (float)($box['max_x'] ?? 0.0),
                    (float)($box['max_y'] ?? 0.0),
                    (float)($box['max_z'] ?? 0.0)
                );
            }
            return $boxes;
        }

        /**
         * PM `World::getCollisionBlocks()`: bloques con colisión dentro de
         * `$bb`. `$targetFirst` (orden de PM) se ignora: el core devuelve las
         * coordenadas ordenadas.
         *
         * @return Block[]
         */
        public function getCollisionBlocks(\pocketmine\math\AxisAlignedBB $bb, bool $targetFirst = false): array
        {
            $blocks = [];
            $result = \pocketmine\runtime\Bridge::hostCall(
                'world.collision_blocks',
                $this->aabbPayload($bb)
            );
            foreach ((array)($result['blocks'] ?? []) as $entry) {
                $blocks[] = Block::fromStateId(
                    (int)($entry['state_id'] ?? 0),
                    $this->name,
                    (int)($entry['x'] ?? 0),
                    (int)($entry['y'] ?? 0),
                    (int)($entry['z'] ?? 0)
                );
            }
            return $blocks;
        }

        /**
         * PM `World::getCollisionBoxes()`: cajas de bloques y, opcionalmente,
         * de las entidades que intersectan `$bb`.
         *
         * @return \pocketmine\math\AxisAlignedBB[]
         */
        public function getCollisionBoxes(
            \pocketmine\entity\Entity $entity,
            \pocketmine\math\AxisAlignedBB $bb,
            bool $entities = true
        ): array {
            $collides = $this->getBlockCollisionBoxes($bb);
            if ($entities) {
                foreach ($this->getCollidingEntities($bb->expandedCopy(0.25, 0.25, 0.25), $entity) as $other) {
                    $collides[] = $other->getBoundingBox();
                }
            }
            return $collides;
        }

        /** PM `World::scheduleDelayedBlockUpdate()`: reprograma el bloque actual. */
        public function scheduleDelayedBlockUpdate(Vector3 $pos, int $delay): void
        {
            \pocketmine\runtime\Bridge::hostCall('world.schedule_block_update', [
                'world' => $this->name,
                'x' => $pos->getFloorX(),
                'y' => $pos->getFloorY(),
                'z' => $pos->getFloorZ(),
                'delay' => $delay,
            ]);
        }

        /** PM `World::notifyNeighbourBlockUpdate()`: cascada de vecinos sin editar el bloque. */
        public function notifyNeighbourBlockUpdate(Vector3 $pos): void
        {
            \pocketmine\runtime\Bridge::hostCall('world.notify_neighbour', [
                'world' => $this->name,
                'x' => $pos->getFloorX(),
                'y' => $pos->getFloorY(),
                'z' => $pos->getFloorZ(),
            ]);
        }

        /**
         * PM `World::getEntityAt()`: no hay entidades persistentes por bloque.
         *
         * Stub: siempre `null` (jugadores viven en el registry, no en el mundo).
         */
        public function getEntityAt(int $x, int $y, int $z): ?object
        {
            return null;
        }

        /**
         * PM `World::dropItem(Location $source, Item $item, ?Vector3 $motion = null, int $delay = 10)`:
         * crea el `ItemEntity` y lo mete en el mundo nativo.
         */
        public function dropItem(mixed $position, mixed $item, mixed $motion = null, int $delay = 10): ?object
        {
            if (!$position instanceof Location || !$item instanceof \pocketmine\item\Item) {
                return null;
            }
            $entity = new \pocketmine\entity\object\ItemEntity($position, $item, $delay);
            if ($motion instanceof Vector3) {
                $entity->setMotion($motion);
            }
            $entity->spawnToAll();
            return $entity;
        }

        /** PM `World::dropItemNaturally()`: `dropItem()` con un empujón aleatorio. */
        public function dropItemNaturally(mixed $position, mixed $item, mixed $motion = null, int $delay = 10): ?object
        {
            if (!$position instanceof Location) {
                return null;
            }
            $pushed = new Location(
                $position->x + (mt_rand() / mt_getrandmax()) * 0.2 - 0.1,
                $position->y,
                $position->z + (mt_rand() / mt_getrandmax()) * 0.2 - 0.1,
                0.0,
                0.0,
                $position->getWorldName()
            );
            return $this->dropItem($pushed, $item, $motion, $delay);
        }

        /** PM `World::dropExperience(Location $pos, int $amount)`. */
        public function dropExperience(mixed $position, int $amount): ?object
        {
            if (!$position instanceof Location || $amount <= 0) {
                return null;
            }
            $orb = new \pocketmine\entity\object\ExperienceOrb($position, $amount);
            $orb->spawnToAll();
            return $orb;
        }

        /**
         * PM `World::addParticle()`: `world.add_particle` → `LevelEventPacket`
         * (eventId, posición exacta, eventData) en el tick.
         *
         * `$players` se ignora: el host emite a los viewers del chunk (misma
         * regla que `broadcastPacketToViewers()`), documentado en §4.17.
         */
        public function addParticle(Vector3 $pos, Particle $particle, ?array $players = null): void
        {
            if (!$particle instanceof ParticleBase || !class_exists(Bridge::class) || !Bridge::isActive()) {
                return;
            }
            $eventId = $particle->getPacketEvent();
            if ($eventId === 0) {
                return; // FloatingTextParticle: sin `SpawnParticleEffectPacket`.
            }
            Bridge::hostCall('world.add_particle', [
                'world' => $this->name,
                'event_id' => $eventId,
                'event_data' => $particle->encodeData(),
                'x' => $pos->getX(),
                'y' => $pos->getY(),
                'z' => $pos->getZ(),
                'players' => self::playerNames($players),
            ]);
        }

        /**
         * PM `World::addSound()`: los sonidos del puente se resuelven a
         * `LevelSoundEventPacket` (nombre) o `LevelEventPacket` (id).
         *
         * `$players` se ignora por la misma razón que en `addParticle()`.
         */
        public function addSound(Vector3 $pos, Sound $sound, ?array $players = null): void
        {
            if (!$sound instanceof SoundBase || !class_exists(Bridge::class) || !Bridge::isActive()) {
                return;
            }
            $args = [
                'world' => $this->name,
                'x' => $pos->getX(),
                'y' => $pos->getY(),
                'z' => $pos->getZ(),
                'extra_data' => $sound->getExtraData(),
                'players' => self::playerNames($players),
            ];
            if ($sound->getSoundName() !== null) {
                $args['sound'] = $sound->getSoundName();
            } elseif ($sound->getEventId() !== null) {
                $args['event_id'] = $sound->getEventId();
            } else {
                return;
            }
            Bridge::hostCall('world.add_sound', $args);
        }

        /**
         * PM `World::getNextSoundHandleId()`: asigna un id incremental al
         * bloque que contiene `$pos` y lo registra en el mapa local.
         *
         * DEGRADACION: el core no implementa sonidos en bucle, así que este
         * mapa solo sirve para que los plugins que gestionan handles por
         * posición obtengan ids coherentes; no se envía ningún paquete.
         *
         * @internal Este método pertenece a NetworkSession en PM5.
         */
        public function getNextSoundHandleId(Vector3 $pos): int
        {
            $key = self::blockHash($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
            $selectedId = self::$nextSoundHandleId++;
            $this->serverSoundHandleIdMap[$key] = $selectedId;
            return $selectedId;
        }

        /**
         * PM `World::getSoundHandleId()`: handle asignado a la posición, o
         * `null` si no hay ninguno. Mismo límite que `getNextSoundHandleId()`.
         *
         * @internal
         */
        public function getSoundHandleId(Vector3 $pos): ?int
        {
            $key = self::blockHash($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
            return $this->serverSoundHandleIdMap[$key] ?? null;
        }

        /**
         * PM `World::removeSoundHandleId()`: olvida el handle de la posición.
         *
         * @internal
         */
        public function removeSoundHandleId(Vector3 $pos): void
        {
            $key = self::blockHash($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
            unset($this->serverSoundHandleIdMap[$key]);
        }

        /**
         * PM `World::doTick()` / tick del mundo: avanza el contador local y
         * mantiene el tiempo vía host (`world.tick` si existe, si no no-op).
         * No rompe `getTime`/`setTime` (ya implementados vía host).
         */
        public function doTick(int $currentTick): void
        {
            $this->tickCount = $currentTick;
            $this->doingTick = true;
            try {
                if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                    $start = microtime(true);
                    \pocketmine\runtime\Bridge::hostCall('world.tick', ['world' => $this->name, 'current_tick' => $currentTick]);
                    $this->tickRateTime = (microtime(true) - $start) * 1000.0;
                }
            } finally {
                $this->doingTick = false;
            }
        }

        /** Alias PM `World::tick()` (mismo contador que `doTick`). */
        public function tick(int $currentTick = 0): void
        {
            $this->doTick($currentTick);
        }

        public function getTick(): int
        {
            return $this->tickCount;
        }

        /**
         * PM `World::doChunkGarbageCollection()`: stub.
         *
         * El core genera chunks bajo demanda desde el generador + ediciones;
         * no hay caché de chunks descargables que recoger. No-op documentado.
         */
        public function doChunkGarbageCollection(): void
        {
        }

        public function getHighestBlockAt(mixed $x, ?int $z = null): int
        {
            $bx = $x instanceof Vector3 ? $x->getFloorX() : (int)$x;
            $bz = $x instanceof Vector3 ? $x->getFloorZ() : (int)($z ?? 0);
            if (!class_exists(\pocketmine\runtime\Bridge::class) || !\pocketmine\runtime\Bridge::isActive()) {
                return 0;
            }
            $result = Bridge::hostCall('world.get_highest_block', [
                'world' => $this->name,
                'x' => $bx,
                'z' => $bz,
            ]);
            return is_array($result) && isset($result['y']) ? (int)$result['y'] : 0;
        }

        /**
         * Columna Bedrock del chunk (`world.get_chunk` en hex). Tras la
         * Fase A3 esta clase había perdido `getChunk`/`Chunk`, y el puente
         * Java nunca enviaba chunks (cliente en "cargando terreno").
         */
        public function getChunk(int $chunkX, int $chunkZ): ?\pocketmine\world\format\Chunk
        {
            if (!class_exists(\pocketmine\runtime\Bridge::class) || !\pocketmine\runtime\Bridge::isActive()) {
                return null;
            }
            $result = \pocketmine\runtime\Bridge::hostCall('world.get_chunk', [
                'world' => $this->name,
                'chunk_x' => $chunkX,
                'chunk_z' => $chunkZ,
            ]);
            if (!is_array($result)) {
                return null;
            }
            $hex = $result['data'] ?? $result['payload'] ?? null;
            if (!is_string($hex) || $hex === '') {
                return null;
            }
            $payload = hex2bin($hex);
            if ($payload === false) {
                // Tolerancia: si el host devuelve binario directo, usarlo tal cual.
                $payload = $hex;
            }
            $subchunks = (int)($result['subchunks'] ?? 24);
            if ($subchunks <= 0) {
                $subchunks = 24;
            }
            $populated = array_key_exists('populated', $result) ? (bool)$result['populated'] : true;
            $chunk = new \pocketmine\world\format\Chunk(
                $payload,
                $subchunks,
                $chunkX,
                $chunkZ,
                $this->name,
                $chunkX,
                $chunkZ,
                $populated
            );
            $this->chunks[$chunkX . ':' . $chunkZ] = $chunk;
            return $chunk;
        }

        /** PM `World::isChunkLoaded()`: el puente cachea lo que ya pidió. */
        public function isChunkLoaded(int $x, int $z): bool
        {
            return isset($this->chunks[$x . ':' . $z]);
        }

        /** PM `World::chunkHash()`: hash Morton 2D de coordenadas de columna. */
        public static function chunkHash(int $x, int $z): int
        {
            return morton2d_encode($x, $z);
        }

        /**
         * PM `World::blockHash()`: empaqueta una posición absoluta de bloque
         * con el layout Morton de PM5 (21 bits por eje, Y reducida a 9 bits).
         *
         * Lanza `\InvalidArgumentException` si `$y` sale del rango
         * [-128, 383], igual que PM5.
         *
         * @phpstan-return BlockPosHash
         */
        public static function blockHash(int $x, int $y, int $z): int
        {
            $shiftedY = $y + self::BLOCKHASH_Y_OFFSET;
            if (($shiftedY & (~0 << self::BLOCKHASH_Y_BITS)) !== 0) {
                throw new \InvalidArgumentException("Y coordinate $y is out of range!");
            }
            //morton3d gives us 21 bits on each axis, but the Y axis only requires 9
            //so we use the extra space on Y (12 bits) and add 6 extra bits from X and Z instead.
            //if we ever need more space for Y (e.g. due to expansion), take bits from X/Z to compensate.
            return morton3d_encode(
                $x & self::BLOCKHASH_XZ_MASK,
                ($shiftedY /* & self::BLOCKHASH_Y_MASK */) |
                    ((($x >> self::MORTON3D_BIT_SIZE) & self::BLOCKHASH_XZ_EXTRA_MASK) << self::BLOCKHASH_X_SHIFT) |
                    ((($z >> self::MORTON3D_BIT_SIZE) & self::BLOCKHASH_XZ_EXTRA_MASK) << self::BLOCKHASH_Z_SHIFT),
                $z & self::BLOCKHASH_XZ_MASK
            );
        }

        /**
         * PM `World::chunkBlockHash()`: índice relativo a la base del chunk.
         *
         * @phpstan-return ChunkBlockPosHash
         */
        public static function chunkBlockHash(int $x, int $y, int $z): int
        {
            return morton3d_encode($x, $y, $z);
        }

        /**
         * PM `World::getBlockXYZ()`: deshace `blockHash()` en sus coordenadas
         * absolutas. Los parámetros se pasan por referencia, como en PM5.
         *
         * @phpstan-param BlockPosHash $hash
         * @phpstan-param-out int      $x
         * @phpstan-param-out int      $y
         * @phpstan-param-out int      $z
         */
        public static function getBlockXYZ(int $hash, ?int &$x, ?int &$y, ?int &$z): void
        {
            [$baseX, $baseY, $baseZ] = morton3d_decode($hash);

            $extraX = ((($baseY >> self::BLOCKHASH_X_SHIFT) & self::BLOCKHASH_XZ_EXTRA_MASK) << self::MORTON3D_BIT_SIZE);
            $extraZ = ((($baseY >> self::BLOCKHASH_Z_SHIFT) & self::BLOCKHASH_XZ_EXTRA_MASK) << self::MORTON3D_BIT_SIZE);

            $x = (($baseX & self::BLOCKHASH_XZ_MASK) | $extraX) << self::BLOCKHASH_XZ_SIGN_SHIFT >> self::BLOCKHASH_XZ_SIGN_SHIFT;
            $y = ($baseY & self::BLOCKHASH_Y_MASK) - self::BLOCKHASH_Y_OFFSET;
            $z = (($baseZ & self::BLOCKHASH_XZ_MASK) | $extraZ) << self::BLOCKHASH_XZ_SIGN_SHIFT >> self::BLOCKHASH_XZ_SIGN_SHIFT;
        }

        /**
         * PM `World::getXZ()`: deshace `chunkHash()` en X/Z. Por referencia,
         * como en PM5.
         *
         * @phpstan-param ChunkPosHash $hash
         * @phpstan-param-out int      $x
         * @phpstan-param-out int      $z
         */
        public static function getXZ(int $hash, ?int &$x, ?int &$z): void
        {
            [$x, $z] = morton2d_decode($hash);
        }

        /** PM `World::getDifficultyFromString()`: `-1` si el texto no es válido. */
        public static function getDifficultyFromString(string $str): int
        {
            switch (strtolower(trim($str))) {
                case "0":
                case "peaceful":
                case "p":
                    return self::DIFFICULTY_PEACEFUL;

                case "1":
                case "easy":
                case "e":
                    return self::DIFFICULTY_EASY;

                case "2":
                case "normal":
                case "n":
                    return self::DIFFICULTY_NORMAL;

                case "3":
                case "hard":
                case "h":
                    return self::DIFFICULTY_HARD;
            }

            return -1;
        }

        /**
         * PM `World::getChunkTickRadius()`: radio de chunks tickeados por
         * jugador ("simulation distance").
         *
         * DEGRADACION: el core tiene un tick fijo y no recalcula el radio por
         * jugador, así que este valor solo es informativo para plugins.
         */
        public function getChunkTickRadius(): int
        {
            return $this->chunkTickRadius;
        }

        /**
         * PM `World::setChunkTickRadius()`: guarda el radio.
         *
         * DEGRADACION: el tick del core es fijo, así que no recalcula la
         * simulación por jugador; el valor solo queda accesible vía
         * `getChunkTickRadius()`.
         */
        public function setChunkTickRadius(int $radius): void
        {
            $this->chunkTickRadius = $radius;
        }

        /**
         * PM `World::getRandomTickedBlocks()`: mapa stateId => dummy de los
         * bloques marcados para random tick.
         *
         * DEGRADACION: PM5 lo inicializa desde
         * `chunk-ticking.disable-block-ticking`; el puente no tiene config de
         * servidor ni registro de estados, así que arranca vacío y solo
         * refleja las altas/bajas de plugins. El random tick real lo decide el
         * core por tipo de bloque y este array no lo altera.
         *
         * @return array<int, true>
         */
        public function getRandomTickedBlocks(): array
        {
            return $this->randomTickBlocks;
        }

        /**
         * PM `World::addRandomTickedBlock()`: registra el stateId.
         *
         * DEGRADACION: registro local sin efecto en el random tick del core
         * (ver `getRandomTickedBlocks()`).
         */
        public function addRandomTickedBlock(Block $block): void
        {
            if ($block instanceof \pocketmine\block\UnknownBlock) {
                throw new \InvalidArgumentException("Cannot do random-tick on unknown block");
            }
            $this->randomTickBlocks[$block->getStateId()] = true;
        }

        /**
         * PM `World::removeRandomTickedBlock()`: desregistra el stateId.
         *
         * DEGRADACION: registro local sin efecto en el random tick del core
         * (ver `getRandomTickedBlocks()`).
         */
        public function removeRandomTickedBlock(Block $block): void
        {
            unset($this->randomTickBlocks[$block->getStateId()]);
        }

        /**
         * PM `World::getAdjacentChunks()`: las 8 columnas vecinas (misma clave
         * `chunkHash($xx, $zz)` que PM) o `null` si no se pudieron cargar.
         *
         * @return array<int, ?\pocketmine\world\format\Chunk>
         */
        public function getAdjacentChunks(int $x, int $z): array
        {
            $result = [];
            for ($xx = -1; $xx <= 1; ++$xx) {
                for ($zz = -1; $zz <= 1; ++$zz) {
                    if ($xx === 0 && $zz === 0) {
                        continue;
                    }
                    $result[self::chunkHash($xx, $zz)] = $this->loadChunk($x + $xx, $z + $zz);
                }
            }
            return $result;
        }

        /** PM `World::isChunkGenerated()`: consulta el estado cálido en el host sin forzar generación. */
        public function isChunkGenerated(int $x, int $z): bool
        {
            if (isset($this->chunks[$x . ':' . $z])) {
                return true;
            }
            if (!class_exists(\pocketmine\runtime\Bridge::class) || !\pocketmine\runtime\Bridge::isActive()) {
                return false;
            }
            $result = \pocketmine\runtime\Bridge::hostCall('world.is_chunk_generated', [
                'world' => $this->name,
                'chunk_x' => $x,
                'chunk_z' => $z,
            ]);
            return is_array($result) && (bool)($result['generated'] ?? false);
        }

        public function isChunkPopulated(int $x, int $z): bool
        {
            return $this->isChunkGenerated($x, $z);
        }

        public function isChunkInUse(int $x, int $z): bool
        {
            return $this->getChunkPlayers($x, $z) !== [];
        }

        /** PM `World::loadChunk()`: materializa la columna y la registra. */
        public function loadChunk(int $x, int $z): ?\pocketmine\world\format\Chunk
        {
            return $this->getChunk($x, $z);
        }

        /** PM `World::unloadChunk()`: descarta la copia de PHP y notifica al host. */
        public function unloadChunk(int $x, int $z, bool $safe = true, bool $trySave = true): bool
        {
            if ($safe && $this->isChunkInUse($x, $z)) {
                return false;
            }
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.unload_chunk', [
                    'world' => $this->name,
                    'x' => $x,
                    'z' => $z,
                    'safe' => $safe,
                    'try_save' => $trySave,
                ]);
                if ($result === false || (is_array($result) && isset($result['ok']) && !$result['ok'])) {
                    return false;
                }
            }
            unset($this->chunks[$x . ':' . $z]);
            return true;
        }

        /** @return array<string, Chunk> */
        public function getLoadedChunks(): array
        {
            return $this->chunks;
        }

        public function getOrLoadChunkAtPosition(Vector3 $pos): ?\pocketmine\world\format\Chunk
        {
            return $this->getChunk($pos->getFloorX() >> 4, $pos->getFloorZ() >> 4);
        }

        /** @return array<int, \pocketmine\entity\Entity> */
        public function getChunkEntities(int $chunkX, int $chunkZ): array
        {
            $entities = [];
            foreach ($this->getEntities() as $entity) {
                $pos = $entity->getPosition();
                if (($pos->getFloorX() >> 4) === $chunkX && ($pos->getFloorZ() >> 4) === $chunkZ) {
                    $entities[$entity->getId()] = $entity;
                }
            }
            return $entities;
        }

        public function isInLoadedTerrain(Vector3 $pos): bool
        {
            return $this->isChunkLoaded($pos->getFloorX() >> 4, $pos->getFloorZ() >> 4);
        }

        /** @return array<string, \pocketmine\player\Player> */
        public function getChunkPlayers(int $chunkX, int $chunkZ): array
        {
            $players = [];
            foreach ($this->players as $player) {
                $pos = $player->getPosition();
                if (($pos->getFloorX() >> 4) === $chunkX && ($pos->getFloorZ() >> 4) === $chunkZ) {
                    $players[strtolower($player->getName())] = $player;
                }
            }
            return $players;
        }

        /**
         * PM `World::getViewersForPosition()`: aquí el radio de vista es fijo
         * (64 bloques, el de PM por defecto) porque el puente no expone el
         * `view-distance` por jugador al PHP.
         *
         * @return array<string, \pocketmine\player\Player>
         */
        public function getViewersForPosition(Vector3 $pos): array
        {
            $viewers = [];
            foreach ($this->players as $player) {
                if ($player->getPosition()->distanceSquared($pos) <= 64 * 64) {
                    $viewers[strtolower($player->getName())] = $player;
                }
            }
            return $viewers;
        }

        /** @return array<int, \pocketmine\entity\Entity> */
        public function getCollidingEntities(\pocketmine\math\AxisAlignedBB $bb, ?\pocketmine\entity\Entity $entity = null): array
        {
            $colliding = [];
            foreach ($this->getEntities() as $candidate) {
                if ($entity !== null && $candidate->getId() === $entity->getId()) {
                    continue;
                }
                if (!$candidate->isAlive()) {
                    continue;
                }
                if ($candidate->getBoundingBox()->intersectsWith($bb)) {
                    $colliding[$candidate->getId()] = $candidate;
                }
            }
            return $colliding;
        }

        /** PM `World::getNearestEntity()`. */
        public function getNearestEntity(Vector3 $pos, float $maxDistance, string $entityType = \pocketmine\entity\Entity::class, bool $includeDead = false): ?\pocketmine\entity\Entity
        {
            $nearest = null;
            $nearestDistance = $maxDistance * $maxDistance;
            foreach ($this->getEntities() as $candidate) {
                if (!$candidate instanceof $entityType) {
                    continue;
                }
                if (!$includeDead && !$candidate->isAlive()) {
                    continue;
                }
                $distance = $candidate->getPosition()->distanceSquared($pos);
                if ($distance <= $nearestDistance) {
                    $nearestDistance = $distance;
                    $nearest = $candidate;
                }
            }
            return $nearest;
        }

        /**
         * PM `World::getTileAt()`: consulta `world.get_tile` cuando el host
         * está activo y construye el `Tile` vía `TileFactory` si existe.
         */
        public function getTileAt(int $x, int $y, int $z): ?object
        {
            if (!class_exists(Bridge::class) || !Bridge::isActive()) {
                return null;
            }
            $result = Bridge::hostCall('world.get_tile', [
                'world' => $this->name,
                'x' => $x,
                'y' => $y,
                'z' => $z,
            ]);
            if (!is_array($result) || ($result['found'] ?? true) === false) {
                return null;
            }
            if (
                !class_exists(\pocketmine\block\tile\TileFactory::class)
                || !class_exists(\pocketmine\nbt\tag\CompoundTag::class)
            ) {
                return null;
            }
            $nbt = self::decodeTileNbt($result, $x, $y, $z);
            if ($nbt === null) {
                return null;
            }
            try {
                return \pocketmine\block\tile\TileFactory::getInstance()->createFromData($this, $nbt);
            } catch (\Throwable) {
                return null;
            }
        }

        public function getTile(Vector3 $pos): ?object
        {
            return $this->getTileAt($pos->getFloorX(), $pos->getFloorY(), $pos->getFloorZ());
        }

        /** @return array<int, object> */
        public function getTiles(): array
        {
            return [];
        }

        private static function decodeTileNbt(array $result, int $x, int $y, int $z): ?\pocketmine\nbt\tag\CompoundTag
        {
            $rawNbt = $result['nbt_base64'] ?? $result['nbt_hex'] ?? $result['nbt'] ?? null;
            if (is_string($rawNbt) && $rawNbt !== '') {
                $bin = null;
                if (isset($result['nbt_base64'])) {
                    $decoded = base64_decode($rawNbt, true);
                    $bin = $decoded !== false ? $decoded : null;
                } elseif (isset($result['nbt_hex'])) {
                    $decoded = @hex2bin($rawNbt);
                    $bin = $decoded !== false ? $decoded : null;
                } else {
                    $decoded = @hex2bin($rawNbt);
                    $bin = $decoded !== false ? $decoded : (base64_decode($rawNbt, true) ?: $rawNbt);
                }
                if (is_string($bin) && $bin !== '') {
                    foreach ([
                        \pocketmine\nbt\LittleEndianNbtSerializer::class,
                        \pocketmine\nbt\BigEndianNbtSerializer::class,
                    ] as $serializerClass) {
                        if (!class_exists($serializerClass)) {
                            continue;
                        }
                        try {
                            $tag = (new $serializerClass())->read($bin)->getTag();
                            if ($tag instanceof \pocketmine\nbt\tag\CompoundTag) {
                                return $tag;
                            }
                        } catch (\Throwable) {
                            // Try next endianness.
                        }
                    }
                }
            }

            $tileData = is_array($result['tile'] ?? null) ? $result['tile'] : $result;
            $id = $tileData['id'] ?? $tileData['type'] ?? null;
            if (!is_string($id) || $id === '') {
                return null;
            }
            $nbt = self::arrayToCompoundTag($tileData);
            $nbt->setString(\pocketmine\block\tile\Tile::TAG_ID, $id);
            if (!$nbt->hasTag(\pocketmine\block\tile\Tile::TAG_X)) {
                $nbt->setInt(\pocketmine\block\tile\Tile::TAG_X, $x);
            }
            if (!$nbt->hasTag(\pocketmine\block\tile\Tile::TAG_Y)) {
                $nbt->setInt(\pocketmine\block\tile\Tile::TAG_Y, $y);
            }
            if (!$nbt->hasTag(\pocketmine\block\tile\Tile::TAG_Z)) {
                $nbt->setInt(\pocketmine\block\tile\Tile::TAG_Z, $z);
            }
            return $nbt;
        }

        private static function arrayToCompoundTag(array $data): \pocketmine\nbt\tag\CompoundTag
        {
            $compound = \pocketmine\nbt\tag\CompoundTag::create();
            foreach ($data as $key => $value) {
                $tag = self::valueToNbtTag($value);
                if ($tag !== null) {
                    $compound->setTag((string)$key, $tag);
                }
            }
            return $compound;
        }

        private static function valueToNbtTag(mixed $value): ?\pocketmine\nbt\tag\Tag
        {
            if (is_bool($value)) {
                return new \pocketmine\nbt\tag\ByteTag($value ? 1 : 0);
            }
            if (is_int($value)) {
                return new \pocketmine\nbt\tag\IntTag($value);
            }
            if (is_float($value)) {
                return new \pocketmine\nbt\tag\DoubleTag($value);
            }
            if (is_string($value)) {
                return new \pocketmine\nbt\tag\StringTag($value);
            }
            if (is_array($value)) {
                if ($value === [] || !array_is_list($value)) {
                    return self::arrayToCompoundTag($value);
                }
                $items = [];
                $firstType = null;
                foreach ($value as $item) {
                    $tag = self::valueToNbtTag($item);
                    if ($tag === null) {
                        continue;
                    }
                    if ($firstType === null) {
                        $firstType = $tag->getType();
                    } elseif ($tag->getType() !== $firstType) {
                        return null;
                    }
                    $items[] = $tag;
                }
                return new \pocketmine\nbt\tag\ListTag($items, $firstType ?? \pocketmine\nbt\NBT::TAG_End);
            }
            return null;
        }

        public function getProvider(): WorldProvider
        {
            $name = 'pmregion';
            $path = '';
            if (class_exists(\pocketmine\Server::class, false)) {
                try {
                    $path = \pocketmine\Server::getInstance()->getWorldPath() . $this->name . DIRECTORY_SEPARATOR;
                } catch (\Throwable) {
                    $path = 'worlds' . DIRECTORY_SEPARATOR . $this->name . DIRECTORY_SEPARATOR;
                }
            } else {
                $path = 'worlds' . DIRECTORY_SEPARATOR . $this->name . DIRECTORY_SEPARATOR;
            }
            if (class_exists(Bridge::class) && Bridge::isActive()) {
                $result = Bridge::hostCall('world.get_provider', ['world' => $this->name]);
                if (is_array($result)) {
                    $rawName = $result['name'] ?? $result['provider'] ?? null;
                    if (is_string($rawName) && $rawName !== '') {
                        $name = $rawName;
                    }
                    if (isset($result['path']) && is_string($result['path']) && $result['path'] !== '') {
                        $path = $result['path'];
                    }
                } elseif (is_string($result) && $result !== '') {
                    $name = $result;
                }
            }
            return new WorldProvider($name, $path);
        }

        public function getProviderName(): string
        {
            return $this->getProvider()->getName();
        }

        /** PM `World::getAutoSave()` (espejo del host). */
        public function getAutoSave(): bool
        {
            if (class_exists(Bridge::class) && Bridge::isActive()) {
                foreach (['world.get_auto_save', 'world.get_autosave'] as $method) {
                    $result = Bridge::hostCall($method, ['world' => $this->name]);
                    if (is_array($result) && (isset($result['auto_save']) || isset($result['autosave']))) {
                        return (bool)($result['auto_save'] ?? $result['autosave']);
                    }
                    if (is_bool($result)) {
                        return $result;
                    }
                    if ($result !== null && !is_array($result)) {
                        break;
                    }
                }
            }
            return $this->autoSave;
        }

        public function setAutoSave(bool $value): void
        {
            $this->autoSave = $value;
            if (class_exists(Bridge::class) && Bridge::isActive()) {
                $params = ['world' => $this->name, 'auto_save' => $value, 'autosave' => $value];
                if (Bridge::hostCall('world.set_auto_save', $params) === null) {
                    Bridge::hostCall('world.set_autosave', $params);
                }
            }
        }

        /** PM `World::getTickRateTime()` (ms del último tick, 0 si aún no midió). */
        public function getTickRateTime(): float
        {
            return $this->tickRateTime;
        }

        public function isDoingTick(): bool
        {
            return $this->doingTick;
        }

        /**
         * `World::addSound()`/`addParticle()` aceptan `Player[]|null`; el host
         * recibe nombres en minúsculas para `WorldSoundEvent::getRecipients()`.
         *
         * @param array<int, mixed>|null $players
         * @return string[]
         */
        private static function playerNames(?array $players): array
        {
            $names = [];
            foreach ($players ?? [] as $player) {
                if ($player instanceof \pocketmine\player\Player) {
                    $names[] = strtolower($player->getName());
                }
            }
            return $names;
        }

        /**
         * Punto de aparición del jugador (`player_position()` del generador:
         * centro del bloque y altura de los ojos), como `[x, y, z]`.
         */
        public function getPlayerSpawnLocation(): ?array
        {
            if (!class_exists(\pocketmine\runtime\Bridge::class) || !\pocketmine\runtime\Bridge::isActive()) {
                return null;
            }
            $result = \pocketmine\runtime\Bridge::hostCall('world.get_spawn', ['world' => $this->name]);
            if (!is_array($result)) {
                return null;
            }
            if (isset($result['player']) && is_array($result['player']) && count($result['player']) === 3) {
                $player = array_values($result['player']);
                return [(float)$player[0], (float)$player[1], (float)$player[2]];
            }
            if (isset($result['x'], $result['y'], $result['z'])) {
                return [
                    (float)$result['x'] + 0.5,
                    (float)$result['y'] + 1.62,
                    (float)$result['z'] + 0.5,
                ];
            }
            return null;
        }

        public function getTime(): int
        {
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.get_time', ['world' => $this->name]);
                if (is_array($result) && isset($result['time'])) {
                    $this->time = (int)$result['time'];
                }
                if (is_array($result) && isset($result['running'])) {
                    $this->timeRunning = (bool)$result['running'];
                }
            }
            return $this->time;
        }

        /**
         * PM `World::isTimeRunning()` (`/time start`/`stop`): whether
         * the clock advances each tick. The Java bridge sends it as
         * `tickDayTime`/`rate` in `update_time` so `/time stop`
         * freezes the sun on Java clients too.
         */
        public function isTimeRunning(): bool
        {
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.get_time_running', ['world' => $this->name]);
                if (is_array($result) && isset($result['running'])) {
                    $this->timeRunning = (bool)$result['running'];
                }
            }
            return $this->timeRunning;
        }

        public function setTime(int $time): void
        {
            $this->time = $time % 24000;
            if ($this->time < 0) {
                $this->time += 24000;
            }
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                \pocketmine\runtime\Bridge::hostCall('world.set_time', ['world' => $this->name, 'time' => $this->time]);
            }
        }

        public function startTime(): void
        {
            $this->timeRunning = true;
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                \pocketmine\runtime\Bridge::hostCall('world.set_time_running', ['world' => $this->name, 'running' => true]);
            }
        }

        public function stopTime(): void
        {
            $this->timeRunning = false;
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                \pocketmine\runtime\Bridge::hostCall('world.set_time_running', ['world' => $this->name, 'running' => false]);
            }
        }

        public function getDifficulty(): int
        {
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.get_difficulty', ['world' => $this->name]);
                if (is_array($result) && isset($result['difficulty'])) {
                    return (int)$result['difficulty'];
                }
                if (is_int($result)) {
                    return $result;
                }
            }
            // Fallback to the local mirror when the host has no such method yet.
            return $this->difficulty;
        }

        public function setDifficulty(int $difficulty): void
        {
            $clamped = $difficulty < 0 ? 0 : ($difficulty > 3 ? 3 : $difficulty);
            $this->difficulty = $clamped;
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                \pocketmine\runtime\Bridge::hostCall('world.set_difficulty', ['world' => $this->name, 'difficulty' => $clamped]);
            }
        }

        public function getSeed(): int
        {
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.get_seed', ['world' => $this->name]);
                if (is_array($result) && isset($result['seed'])) {
                    return (int)$result['seed'];
                }
                if (is_int($result)) {
                    return $result;
                }
            }
            // Fallback to the local mirror (defaults to the generator seed).
            return $this->seed;
        }

        /**
         * PM `World::save()`: persists the world snapshot. Routes through
         * `world.save` when the host implements it, otherwise reports the
         * local write as done.
         */
        public function save(bool $force = false): bool
        {
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.save', [
                    'world' => $this->name,
                    'force' => $force,
                ]);
                if (is_array($result) && isset($result['ok'])) {
                    return (bool)$result['ok'];
                }
                if (is_bool($result)) {
                    return $result;
                }
                // Host does not implement world.save yet: fall through to local.
            }
            return true;
        }

        public function __toString(): string
        {
            return 'World(name=' . $this->name . ',players=' . count($this->players) . ')';
        }
    }

    class WorldManager
    {
        /** @var array<string, World> */
        private array $worlds = [];

        /** @var array<string, bool> */
        private array $generatedWorlds = [];

        private string $defaultWorldName = 'world';
        private bool $hostListUnsupported = false;
        private bool $autoSave = true;
        /** PM `WorldManager::TICKS_PER_AUTOSAVE` (300s * 20 tps). */
        private int $autoSaveInterval = 6000;
        private int $autoSaveTicker = 0;

        public function __construct()
        {
            $this->getOrCreate($this->defaultWorldName);
        }

        private function syncWithHost(): void
        {
            if (
                $this->hostListUnsupported
                || !class_exists(\pocketmine\runtime\Bridge::class)
                || !\pocketmine\runtime\Bridge::isActive()
            ) {
                return;
            }
            $result = \pocketmine\runtime\Bridge::hostCall('world.list', []);
            if ($result === null) {
                $this->hostListUnsupported = true;
                return;
            }
            if (!is_array($result)) {
                return;
            }
            $list = is_array($result['worlds'] ?? null)
                ? $result['worlds']
                : (array_is_list($result) ? $result : null);
            if (!is_array($list)) {
                return;
            }
            $default = $result['default'] ?? $result['default_world'] ?? null;
            if (is_string($default) && $default !== '') {
                $this->defaultWorldName = $default;
            }

            $synced = [];
            foreach ($list as $entry) {
                $folder = is_array($entry)
                    ? (string)($entry['folder'] ?? $entry['name'] ?? '')
                    : (string)$entry;
                if ($folder === '') {
                    continue;
                }
                $key = strtolower($folder);
                $this->generatedWorlds[$key] = true;
                $info = is_array($entry) ? $entry : [];
                if (isset($this->worlds[$key])) {
                    $world = $this->worlds[$key];
                    $world->setLoaded(true);
                    if ($info !== []) {
                        $world->syncFromHostInfo($info);
                    }
                } else {
                    $world = $this->hydrateWorld($folder, $info);
                }
                $synced[$key] = $world;
            }

            foreach ($this->worlds as $key => $existing) {
                if (!isset($synced[$key])) {
                    $existing->setLoaded(false);
                }
            }
            $this->worlds = $synced;
        }

        private function hydrateWorld(string $name, array $info = []): World
        {
            if (
                (!isset($info['spawn']) && !isset($info['x']) && !isset($info['seed']))
                && class_exists(\pocketmine\runtime\Bridge::class)
                && \pocketmine\runtime\Bridge::isActive()
            ) {
                $remote = \pocketmine\runtime\Bridge::hostCall('world.info', ['world' => $name]);
                if (is_array($remote)) {
                    $info = array_merge($info, $remote);
                } else {
                    $spawnResult = \pocketmine\runtime\Bridge::hostCall('world.get_spawn', ['world' => $name]);
                    if (is_array($spawnResult)) {
                        $info = array_merge($info, $spawnResult);
                    }
                }
            }
            $world = new World($name);
            if ($info !== []) {
                $world->syncFromHostInfo($info);
            }
            return $world;
        }

        private function getOrCreate(string $name, array $info = []): World
        {
            $key = strtolower($name);
            $this->generatedWorlds[$key] = true;
            if (!isset($this->worlds[$key])) {
                $this->worlds[$key] = $this->hydrateWorld($name, $info);
            } elseif ($info !== []) {
                $this->worlds[$key]->syncFromHostInfo($info);
            }
            $this->worlds[$key]->setLoaded(true);
            return $this->worlds[$key];
        }

        public function getDefaultWorld(): World
        {
            $this->syncWithHost();
            return $this->worlds[strtolower($this->defaultWorldName)] ?? $this->getOrCreate($this->defaultWorldName);
        }

        public function getDefaultWorldName(): string
        {
            $this->syncWithHost();
            return $this->defaultWorldName;
        }

        /**
         * PM `WorldManager::getWorld(int $worldId)`: busca por
         * `World::getId()` (crc32 del nombre). Sin autocreación: `null`
         * si no existe. El string como parámetro crea TypeError en PM
         * upstream; aquí se acepta `int` para mantener paridad.
         */
        public function getWorld(int $worldId): ?World
        {
            $this->syncWithHost();
            foreach ($this->worlds as $world) {
                if ($world->getId() === $worldId) {
                    return $world;
                }
            }
            return null;
        }

        public function getWorldByName(string $name): ?World
        {
            $this->syncWithHost();
            return $this->worlds[strtolower($name)] ?? null;
        }

        /** @return array<string, World> */
        public function getWorlds(): array
        {
            $this->syncWithHost();
            return $this->worlds;
        }

        public function isWorldLoaded(string $name): bool
        {
            $this->syncWithHost();
            return isset($this->worlds[strtolower($name)]);
        }

        /** PM `WorldManager::isWorldGenerated()`. */
        public function isWorldGenerated(string $name): bool
        {
            if ($this->isWorldLoaded($name)) {
                return true;
            }
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.is_generated', ['world' => $name]);
                if (is_bool($result)) {
                    return $result;
                }
                if (is_array($result) && (isset($result['generated']) || isset($result['exists']))) {
                    return (bool)($result['generated'] ?? $result['exists']);
                }
            }
            return isset($this->generatedWorlds[strtolower($name)]);
        }

        public function isWorldGenerating(string $name): bool
        {
            return false;
        }

        /**
         * PM `WorldManager::findEntity(int $entityId)`: stub.
         *
         * El core no tiene entidades persistentes propias (solo jugadores
         * en el registry); siempre `null` (documentado).
         */
        public function findEntity(int $entityId): ?object
        {
            return null;
        }

        /**
         * PM `WorldManager::tick(int $currentTick)`: tickea cada mundo
         * cargado y, cada `autoSaveInterval` ticks, dispara
         * `world.do_auto_save` vía host si está activo.
         */
        public function tick(int $currentTick = 0): void
        {
            $this->syncWithHost();
            foreach ($this->worlds as $world) {
                $world->doTick($currentTick);
            }
            if ($this->autoSave && ++$this->autoSaveTicker >= $this->autoSaveInterval) {
                $this->autoSaveTicker = 0;
                if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                    \pocketmine\runtime\Bridge::hostCall('world.do_auto_save', ['world' => $this->defaultWorldName]);
                }
            }
        }

        private static function optionsToArray(mixed $options): array
        {
            if ($options instanceof WorldCreationOptions) {
                $out = [
                    'seed' => $options->getSeed(),
                    'difficulty' => $options->getDifficulty(),
                ];
                if ($options->getGeneratorClass() !== '') {
                    $out['generator'] = $options->getGeneratorClass();
                }
                if ($options->getGeneratorOptions() !== '') {
                    $out['generator_options'] = $options->getGeneratorOptions();
                }
                $spawn = $options->getSpawnPosition();
                if ($spawn !== null) {
                    $out['spawn'] = [$spawn->x, $spawn->y, $spawn->z];
                }
                return $out;
            }
            return is_array($options) ? $options : [];
        }

        /**
         * PM `WorldManager::generateWorld(string $name, WorldCreationOptions $options, bool $backgroundGeneration = true): bool`.
         *
         * $options acepta `WorldCreationOptions|array|null` por compatibilidad
         * con plugins que pasan un array de opciones.
         */
        public function generateWorld(string $name, mixed $options = null, bool $backgroundGeneration = true): bool
        {
            if (trim($name) === '' || $this->isWorldGenerated($name)) {
                return false;
            }
            $optionPayload = self::optionsToArray($options);
            $info = $optionPayload;
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.generate', ['world' => $name] + $optionPayload);
                if ($result === false || (is_array($result) && isset($result['ok']) && !$result['ok'])) {
                    return false;
                }
                if (is_array($result)) {
                    $info = array_merge($info, $result);
                }
            }
            $this->getOrCreate($name, $info);
            return true;
        }

        public function getAutoSave(): bool
        {
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                foreach (['world.get_auto_save', 'world.get_autosave'] as $method) {
                    $result = \pocketmine\runtime\Bridge::hostCall($method, ['world' => $this->defaultWorldName]);
                    if (is_array($result) && (isset($result['auto_save']) || isset($result['autosave']))) {
                        return (bool)($result['auto_save'] ?? $result['autosave']);
                    }
                    if (is_bool($result)) {
                        return $result;
                    }
                    if ($result !== null && !is_array($result)) {
                        break;
                    }
                }
            }
            return $this->autoSave;
        }

        public function setAutoSave(bool $autoSave): void
        {
            $this->autoSave = $autoSave;
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $params = ['world' => $this->defaultWorldName, 'auto_save' => $autoSave, 'autosave' => $autoSave];
                if (\pocketmine\runtime\Bridge::hostCall('world.set_auto_save', $params) === null) {
                    \pocketmine\runtime\Bridge::hostCall('world.set_autosave', $params);
                }
            }
        }

        /** PM `WorldManager::getAutoSaveInterval()`. */
        public function getAutoSaveInterval(): int
        {
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                foreach (['world.get_auto_save_interval', 'world.get_autosave_interval'] as $method) {
                    $result = \pocketmine\runtime\Bridge::hostCall($method, ['world' => $this->defaultWorldName]);
                    if (is_array($result) && isset($result['interval'])) {
                        return (int)$result['interval'];
                    }
                    if (is_int($result)) {
                        return $result;
                    }
                    if ($result !== null && !is_array($result)) {
                        break;
                    }
                }
            }
            return $this->autoSaveInterval;
        }

        /** PM `WorldManager::setAutoSaveInterval()` (lanza si <= 0). */
        public function setAutoSaveInterval(int $autoSaveTicks): void
        {
            if ($autoSaveTicks <= 0) {
                throw new \InvalidArgumentException('Autosave ticks must be positive');
            }
            $this->autoSaveInterval = $autoSaveTicks;
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $params = ['world' => $this->defaultWorldName, 'interval' => $autoSaveTicks];
                if (\pocketmine\runtime\Bridge::hostCall('world.set_auto_save_interval', $params) === null) {
                    \pocketmine\runtime\Bridge::hostCall('world.set_autosave_interval', $params);
                }
            }
        }

        /**
         * PM `WorldManager::loadWorld` overloads: accepts a `World` (legacy
         * bridge path) or a world name string (PM5 primary path).
         */
        public function loadWorld(World|string $world, bool $autoUpgrade = true): bool
        {
            if ($world instanceof World) {
                $key = strtolower($world->getFolderName());
                $this->worlds[$key] = $world;
                $this->generatedWorlds[$key] = true;
                $world->setLoaded(true);
                return true;
            }
            if (trim($world) === '') {
                throw new \InvalidArgumentException('Invalid empty world name');
            }
            if ($this->isWorldLoaded($world)) {
                return true;
            }
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.load', [
                    'world' => $world,
                    'auto_upgrade' => $autoUpgrade,
                ]);
                if ($result === false) {
                    return false;
                }
                if (is_array($result)) {
                    if (($result['ok'] ?? true) === false || ($result['loaded'] ?? true) === false) {
                        return false;
                    }
                    $this->getOrCreate($world, $result);
                    return true;
                }
                if ($result === true) {
                    $this->getOrCreate($world);
                    return true;
                }
            }
            $this->getOrCreate($world);
            return true;
        }

        public function unloadWorld(World $world, bool $forceUnload = false): bool
        {
            $this->syncWithHost();
            $folder = $world->getFolderName();
            $key = strtolower($folder);
            if (strtolower($this->defaultWorldName) === $key && !$forceUnload) {
                throw new \InvalidArgumentException('The default world cannot be unloaded while running, please switch worlds.');
            }
            if (!isset($this->worlds[$key])) {
                return false;
            }
            if (class_exists(\pocketmine\runtime\Bridge::class) && \pocketmine\runtime\Bridge::isActive()) {
                $result = \pocketmine\runtime\Bridge::hostCall('world.unload', [
                    'world' => $folder,
                    'force' => $forceUnload,
                ]);
                if ($result === false || (is_array($result) && isset($result['ok']) && !$result['ok'])) {
                    return false;
                }
            }
            unset($this->worlds[$key]);
            $world->setLoaded(false);
            return true;
        }

        public function setDefaultWorld(?World $world): bool
        {
            if ($world === null) {
                return false;
            }
            $folder = $world->getFolderName();
            $key = strtolower($folder);
            $this->worlds[$key] = $world;
            $this->generatedWorlds[$key] = true;
            $world->setLoaded(true);
            $this->defaultWorldName = $folder;
            return true;
        }
    }
}

namespace pocketmine\math {

    /**
     * Legacy alias. PocketMine-MP 5 moved Position into `pocketmine\world`,
     * but older code and this bridge still refer to `pocketmine\math\Position`.
     */
    if (!class_exists(Position::class, false)) {
        class_alias(\pocketmine\world\Position::class, 'pocketmine\\math\\Position');
    }
}
