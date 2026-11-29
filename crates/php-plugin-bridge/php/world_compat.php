<?php
declare(strict_types=1);

/**
 * Compatibilidad del modulo "world" de PocketMine-MP 5 para el puente de plugins.
 *
 * Este archivo concentra las clases de mundo que el puente todavia no tenia:
 * gestion de chunks, providers de formato (region/leveldb), metadatos de mundo
 * (level.dat/leveldb), generadores, pobladores, arboles, luz y utilidades de
 * exploracion de subchunks.
 *
 * Reglas de portado:
 *  - Se conservan FQCN, namespace, tipo (clase/interfaz/trait/abstracto/final),
 *    constantes, propiedades tipadas y firmas publicas de PM5.
 *  - La logica es PHP puro real: validaciones, tablas de constantes, geometria,
 *    serializacion NBT/binaria, reparto de sectores, ruido Simplex, etc.
 *  - Donde el estado vive en Rust (mundo/chunks reales) o falta una dependencia
 *    del runtime del puente, el metodo degrada de forma honesta y explicita.
 *    Cada degradacion va marcada con "DEGRADACION:" en el comentario del metodo.
 *
 * Adaptaciones obligatorias detectadas contra el runtime del puente:
 *  - Chunk/SubChunk del puente no exponen EDGE_LENGTH, getBiomeArray(),
 *    getBlockLightArray(), setHeightMap(), etc. Se usan literales (16, 4) y se
 *    reconstruyen capas/biomas a partir de setBlockStateId()/getBiomeId().
 *  - Utils::javaStringHash, Filesystem, Path, WorldDataVersions, SingletonTrait,
 *    AssumptionFailedError no existen: se sustituyen por equivalentes locales.
 *  - RuntimeBlockStateRegistry no publica los mapas de filtro/emision de luz, y
 *    SubChunk no almacena luz: LightUpdate mantiene LightArray propios por
 *    subchunk dentro de la operacion (no persisten en el mundo del puente).
 */

namespace pocketmine\world {

    use pocketmine\block\Block;
    use pocketmine\block\RuntimeBlockStateRegistry;
    use pocketmine\block\VanillaBlocks;
    use pocketmine\math\Vector3;
    use pocketmine\timings\TimingsHandler;
    use pocketmine\utils\Limits;
    use pocketmine\utils\NotCloneable;
    use pocketmine\utils\NotSerializable;
    use pocketmine\world\format\Chunk;

    /**
     * PM \pocketmine\world\ChunkListener: receptor de eventos de chunk/mundo.
     */
    interface ChunkListener
    {
        public function onChunkChanged(int $chunkX, int $chunkZ, Chunk $chunk): void;

        public function onChunkLoaded(int $chunkX, int $chunkZ, Chunk $chunk): void;

        public function onChunkUnloaded(int $chunkX, int $chunkZ, Chunk $chunk): void;

        public function onChunkPopulated(int $chunkX, int $chunkZ, Chunk $chunk): void;

        public function onBlockChanged(Vector3 $block): void;
    }

    /**
     * PM \pocketmine\world\ChunkListenerNoOpTrait: implementacion vacia para
     * listeners que solo necesitan uno o dos callbacks.
     */
    trait ChunkListenerNoOpTrait
    {
        public function onChunkChanged(int $chunkX, int $chunkZ, Chunk $chunk): void
        {
        }

        public function onChunkLoaded(int $chunkX, int $chunkZ, Chunk $chunk): void
        {
        }

        public function onChunkUnloaded(int $chunkX, int $chunkZ, Chunk $chunk): void
        {
        }

        public function onChunkPopulated(int $chunkX, int $chunkZ, Chunk $chunk): void
        {
        }

        public function onBlockChanged(Vector3 $block): void
        {
        }
    }

    /**
     * PM \pocketmine\world\ChunkLoader: marcador de objetos que cargan chunks.
     */
    interface ChunkLoader
    {
    }

    /**
     * PM \pocketmine\world\ChunkLockId: identidad opaca de un bloqueo de chunk.
     * El runtime ya aporta NotCloneable/NotSerializable, asi que el valor no se
     * puede duplicar ni persistir por accidente.
     */
    final class ChunkLockId
    {
        use NotCloneable;
        use NotSerializable;
    }

    /**
     * PM \pocketmine\world\ChunkManager: vista de bloques/chunks que consumen
     * generadores, pobladores y utilidades sin depender de World.
     */
    interface ChunkManager
    {
        public function getBlockAt(int $x, int $y, int $z): Block;

        public function setBlockAt(int $x, int $y, int $z, Block $block): void;

        public function getChunk(int $chunkX, int $chunkZ): ?Chunk;

        public function setChunk(int $chunkX, int $chunkZ, Chunk $chunk): void;

        public function getMinY(): int;

        public function getMaxY(): int;

        public function isInWorld(int $x, int $y, int $z): bool;
    }

    /**
     * PM \pocketmine\world\ChunkTicker: marcador de tareas de tick por chunk.
     */
    final class ChunkTicker
    {
    }

    /**
     * PM \pocketmine\world\SimpleChunkManager: ChunkManager en memoria que usan
     * PopulationUtils y los tests. Es completamente funcional en PHP.
     */
    class SimpleChunkManager implements ChunkManager
    {
        /** @var array<int, Chunk> */
        protected array $chunks = [];

        public function __construct(
            private int $minY,
            private int $maxY
        ) {
        }

        public function getBlockAt(int $x, int $y, int $z): Block
        {
            if (
                $this->isInWorld($x, $y, $z) &&
                ($chunk = $this->getChunk($x >> Chunk::COORD_BIT_SIZE, $z >> Chunk::COORD_BIT_SIZE)) !== null
            ) {
                // DEGRADACION: fromStateId() puede devolver null si el estado no
                // esta registrado; PM5 asumia que siempre existe.
                return RuntimeBlockStateRegistry::getInstance()->fromStateId(
                    $chunk->getBlockStateId($x & Chunk::COORD_MASK, $y, $z & Chunk::COORD_MASK)
                ) ?? VanillaBlocks::AIR();
            }

            return VanillaBlocks::AIR();
        }

        public function setBlockAt(int $x, int $y, int $z, Block $block): void
        {
            if (($chunk = $this->getChunk($x >> Chunk::COORD_BIT_SIZE, $z >> Chunk::COORD_BIT_SIZE)) !== null) {
                $chunk->setBlockStateId($x & Chunk::COORD_MASK, $y, $z & Chunk::COORD_MASK, $block->getStateId());
            } else {
                throw new \InvalidArgumentException("Cannot set block at coordinates x=$x,y=$y,z=$z, terrain is not loaded or out of bounds");
            }
        }

        public function getChunk(int $chunkX, int $chunkZ): ?Chunk
        {
            return $this->chunks[World::chunkHash($chunkX, $chunkZ)] ?? null;
        }

        public function setChunk(int $chunkX, int $chunkZ, Chunk $chunk): void
        {
            $this->chunks[World::chunkHash($chunkX, $chunkZ)] = $chunk;
        }

        public function cleanChunks(): void
        {
            $this->chunks = [];
        }

        public function getMinY(): int
        {
            return $this->minY;
        }

        public function getMaxY(): int
        {
            return $this->maxY;
        }

        public function isInWorld(int $x, int $y, int $z): bool
        {
            return (
                $x <= Limits::INT32_MAX && $x >= Limits::INT32_MIN &&
                $y < $this->maxY && $y >= $this->minY &&
                $z <= Limits::INT32_MAX && $z >= Limits::INT32_MIN
            );
        }
    }

    /**
     * PM \pocketmine\world\WorldTimings: juego de temporizadores del mundo.
     * Se instancia con el World del puente (getFolderName() existe).
     */
    final class WorldTimings
    {
        public TimingsHandler $setBlock;
        public TimingsHandler $directSetBlock;
        public TimingsHandler $setBiome;
        public TimingsHandler $populateChunk;
        public TimingsHandler $getChunk;
        public TimingsHandler $unloadChunk;
        public TimingsHandler $saveChunk;
        public TimingsHandler $saveChunks;
        public TimingsHandler $unloadChunks;
        public TimingsHandler $doChunkGarbageCollection;
        public TimingsHandler $doChunkSaving;
        public TimingsHandler $loadChunk;
        public TimingsHandler $loadChunks;
        public TimingsHandler $chunkRequestCallback;

        public function __construct(World $world)
        {
            $prefix = "World: " . $world->getFolderName() . " - ";
            $this->setBlock = new TimingsHandler($prefix . "setBlock");
            $this->directSetBlock = new TimingsHandler($prefix . "directSetBlock");
            $this->setBiome = new TimingsHandler($prefix . "setBiome");
            $this->populateChunk = new TimingsHandler($prefix . "populateChunk");
            $this->getChunk = new TimingsHandler($prefix . "getChunk");
            $this->unloadChunk = new TimingsHandler($prefix . "unloadChunk");
            $this->saveChunk = new TimingsHandler($prefix . "saveChunk");
            $this->saveChunks = new TimingsHandler($prefix . "saveChunks");
            $this->unloadChunks = new TimingsHandler($prefix . "unloadChunks");
            $this->doChunkGarbageCollection = new TimingsHandler($prefix . "doChunkGarbageCollection");
            $this->doChunkSaving = new TimingsHandler($prefix . "doChunkSaving");
            $this->loadChunk = new TimingsHandler($prefix . "loadChunk");
            $this->loadChunks = new TimingsHandler($prefix . "loadChunks");
            $this->chunkRequestCallback = new TimingsHandler($prefix . "chunkRequestCallback");
        }
    }
}

namespace pocketmine\world\biome\model {

    /**
     * PM \pocketmine\world\biome\model\BiomeDefinitionEntryData: parametros
     * climaticos y de color de una entrada de definicion de bioma.
     */
    final class BiomeDefinitionEntryData
    {
        public function __construct(
            public readonly float $temperature,
            public readonly float $downfall,
            public readonly int $fogColor,
            public readonly int $skyColor
        ) {
        }
    }

    /**
     * PM \pocketmine\world\biome\model\ColorData: color RGBA de bioma.
     */
    final class ColorData
    {
        public function __construct(
            public readonly int $r,
            public readonly int $g,
            public readonly int $b,
            public readonly int $a = 0xff
        ) {
        }
    }
}

namespace pocketmine\world\format\io {

    use pocketmine\data\bedrock\BiomeIds;
    use pocketmine\data\bedrock\block\convert\BlockStateDeserializer;
    use pocketmine\data\bedrock\block\convert\BlockStateSerializer;
    use pocketmine\math\Vector3;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\utils\Filesystem;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\PalettedBlockArray;
    use pocketmine\world\format\SubChunk;
    use pocketmine\world\format\io\exception\CorruptedWorldException;
    use pocketmine\world\format\io\exception\UnsupportedWorldFormatException;
    use pocketmine\world\generator\GeneratorManager;
    use pocketmine\world\generator\normal\Normal;
    use pocketmine\world\World;
    use pocketmine\world\WorldCreationOptions;
    use pocketmine\world\WorldException;

    /**
     * PM \pocketmine\world\format\io\WorldData: metadatos persistentes del mundo.
     */
    interface WorldData
    {
        public function save(): void;

        public function getName(): string;

        public function setName(string $value): void;

        public function getGenerator(): string;

        public function getGeneratorOptions(): string;

        public function getSeed(): int;

        public function getTime(): int;

        public function setTime(int $value): void;

        public function getSpawn(): Vector3;

        public function setSpawn(Vector3 $pos): void;

        public function getDifficulty(): int;

        public function setDifficulty(int $difficulty): void;

        public function getRainTime(): int;

        public function setRainTime(int $ticks): void;

        public function getRainLevel(): float;

        public function setRainLevel(float $level): void;

        public function getLightningTime(): int;

        public function setLightningTime(int $ticks): void;

        public function getLightningLevel(): float;

        public function setLightningLevel(float $level): void;
    }

    /**
     * PM \pocketmine\world\format\io\WorldProvider: acceso de lectura a un
     * formato de mundo en disco.
     */
    interface WorldProvider
    {
        public function getWorldMinY(): int;

        public function getWorldMaxY(): int;

        public function getPath(): string;

        public function loadChunk(int $chunkX, int $chunkZ): ?LoadedChunkData;

        public function doGarbageCollection(): void;

        public function getWorldData(): WorldData;

        public function close(): void;

        /**
         * @return \Generator<int, array{int, int}, mixed, void>
         */
        public function getAllChunks(bool $skipCorrupted = false, ?\Logger $logger = null): \Generator;

        public function calculateChunkCount(): int;
    }

    /**
     * PM \pocketmine\world\format\io\WritableWorldProvider: anade escritura de
     * chunks al provider.
     */
    interface WritableWorldProvider extends WorldProvider
    {
        public function saveChunk(int $chunkX, int $chunkZ, ChunkData $chunkData, int $dirtyFlags): void;
    }

    /**
     * PM \pocketmine\world\format\io\ChunkData: contenido de un chunk leido de
     * disco (subchunks, flag de poblado y NBT de entidades/tiles).
     */
    final class ChunkData
    {
        /**
         * @param SubChunk[] $subChunks
         * @param CompoundTag[] $entityNBT
         * @param CompoundTag[] $tileNBT
         */
        public function __construct(
            private array $subChunks,
            private bool $populated,
            private array $entityNBT,
            private array $tileNBT
        ) {
        }

        /** @return SubChunk[] */
        public function getSubChunks(): array
        {
            return $this->subChunks;
        }

        public function isPopulated(): bool
        {
            return $this->populated;
        }

        /** @return CompoundTag[] */
        public function getEntityNBT(): array
        {
            return $this->entityNBT;
        }

        /** @return CompoundTag[] */
        public function getTileNBT(): array
        {
            return $this->tileNBT;
        }
    }

    /**
     * PM \pocketmine\world\format\io\LoadedChunkData: chunk leido mas metadatos
     * de conversion (si fue actualizado y que fixers hay que aplicar).
     */
    final class LoadedChunkData
    {
        public const FIXER_FLAG_NONE = 0;
        public const FIXER_FLAG_ALL = ~0;

        public function __construct(
            private ChunkData $data,
            private bool $upgraded,
            private int $fixerFlags
        ) {
        }

        public function getData(): ChunkData
        {
            return $this->data;
        }

        public function isUpgraded(): bool
        {
            return $this->upgraded;
        }

        public function getFixerFlags(): int
        {
            return $this->fixerFlags;
        }
    }

    /**
     * PM \pocketmine\world\format\io\ChunkUtils: utilidades de biomas 2D->3D.
     */
    final class ChunkUtils
    {
        private function __construct()
        {
        }

        /**
         * Convierte los 256 biomas 2D de una columna (XZY) en un paletted array
         * 3D de 16x16x16 repitiendo el bioma de cada columna en todo el Y.
         */
        public static function extrapolate3DBiomes(string $biomeIds): PalettedBlockArray
        {
            if (strlen($biomeIds) !== 256) {
                throw new \InvalidArgumentException("Biome array is expected to be exactly 256 bytes");
            }

            $biomes3d = new PalettedBlockArray(BiomeIds::OCEAN);
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $id = ord($biomeIds[($x << 4) | $z]);
                    for ($y = 0; $y < 16; ++$y) {
                        $biomes3d->set($x, $y, $z, $id);
                    }
                }
            }

            return $biomes3d;
        }

        /**
         * Reconvierte colores de bioma (int ARGB de MCPE) al array de 256 bytes
         * de ids usado por el formato McRegion. Se usa el canal verde, igual que
         * el formato original.
         *
         * @param int[] $biomeColors
         */
        public static function convertBiomeColors(array $biomeColors): string
        {
            $biomeIds = "";
            foreach ($biomeColors as $color) {
                $biomeIds .= chr(($color >> 8) & 0xff);
            }

            return $biomeIds;
        }
    }
}

namespace pocketmine\world\format\io {

    use pmmp\encoding\BE;
    use pmmp\encoding\Byte;
    use pmmp\encoding\ByteBufferReader;
    use pmmp\encoding\ByteBufferWriter;

    /**
     * PM \pocketmine\world\format\io\FastChunkSerializer: serializacion binaria
     * compacta de terreno para mover chunks entre hilos (PopulationTask).
     *
     * Formato (identico a PM5):
     *   flags:u8, subchunkCount:u8,
     *   por subchunk: y:i8, emptyBlockId:u32, layerCount:u8,
     *                 [bits:u8, palette:(1<<bits) xu32, words:bytes] * layerCount,
     *                 biomeArray en el mismo formato paletted.
     *
     * DEGRADACION: el SubChunk del puente solo expone una capa logica y no
     * guarda un PalettedBlockArray de biomas. Al serializar se reconstruyen las
     * capas leyendo bloque a bloque (16^3 por subchunk) y al deserializar se
     * escriben con setBlockStateId()/setBiomeId(); el resultado es equivalente,
     * pero se pierden capas extra (agua/cubiertas) si el mundo del puente las
     * tuviera.
     */
    final class FastChunkSerializer
    {
        private const FLAG_POPULATED = 1 << 1;

        private function __construct()
        {
        }

        public static function serializeTerrain(Chunk $chunk): string
        {
            $stream = new ByteBufferWriter();
            Byte::writeUnsigned($stream, $chunk->isPopulated() ? self::FLAG_POPULATED : 0);

            $subChunks = $chunk->getSubChunks();
            Byte::writeUnsigned($stream, count($subChunks));

            foreach ($subChunks as $y => $subChunk) {
                Byte::writeSigned($stream, $y);
                BE::writeUnsignedInt($stream, $subChunk->getEmptyBlockId());

                $layers = $subChunk->getBlockLayers();
                if (count($layers) === 0) {
                    // DEGRADACION: reconstruimos la unica capa desde el chunk.
                    $layers = [self::buildBlockLayer($subChunk)];
                }
                Byte::writeUnsigned($stream, count($layers));
                foreach ($layers as $blocks) {
                    self::serializePalettedArray($stream, $blocks);
                }

                self::serializePalettedArray($stream, self::buildBiomeLayer($chunk, $y));
            }

            return $stream->getData();
        }

        public static function deserializeTerrain(string $data): Chunk
        {
            $stream = new ByteBufferReader($data);
            $flags = Byte::readUnsigned($stream);
            $chunk = new Chunk("", 24, 0, 0, null, null, null, ($flags & self::FLAG_POPULATED) !== 0);

            $subChunkCount = Byte::readUnsigned($stream);
            for ($i = 0; $i < $subChunkCount; ++$i) {
                $y = Byte::readSigned($stream);
                BE::readUnsignedInt($stream); //emptyBlockId: el chunk del puente lo deduce de sus datos
                $layerCount = Byte::readUnsigned($stream);

                $firstLayer = null;
                for ($layer = 0; $layer < $layerCount; ++$layer) {
                    $blocks = self::deserializePalettedArray($stream);
                    $firstLayer ??= $blocks;
                }
                if ($firstLayer === null) {
                    continue;
                }

                $baseY = $y << 4;
                for ($yy = 0; $yy < 16; ++$yy) {
                    $absoluteY = $baseY + $yy;
                    if ($absoluteY < World::Y_MIN || $absoluteY >= World::Y_MAX) {
                        continue;
                    }
                    for ($x = 0; $x < 16; ++$x) {
                        for ($z = 0; $z < 16; ++$z) {
                            $chunk->setBlockStateId($x, $absoluteY, $z, $firstLayer->get($x, $yy, $z));
                        }
                    }
                }

                $biomes = self::deserializePalettedArray($stream);
                for ($yy = 0; $yy < 16; ++$yy) {
                    $absoluteY = $baseY + $yy;
                    if ($absoluteY < World::Y_MIN || $absoluteY >= World::Y_MAX) {
                        continue;
                    }
                    for ($x = 0; $x < 16; ++$x) {
                        for ($z = 0; $z < 16; ++$z) {
                            $chunk->setBiomeId($x, $absoluteY, $z, $biomes->get($x, $yy, $z));
                        }
                    }
                }
            }

            return $chunk;
        }

        private static function buildBlockLayer(SubChunk $subChunk): PalettedBlockArray
        {
            $layer = new PalettedBlockArray($subChunk->getEmptyBlockId());
            for ($y = 0; $y < 16; ++$y) {
                for ($x = 0; $x < 16; ++$x) {
                    for ($z = 0; $z < 16; ++$z) {
                        $layer->set($x, $y, $z, $subChunk->getBlockStateId($x, $y, $z));
                    }
                }
            }

            return $layer;
        }

        private static function buildBiomeLayer(Chunk $chunk, int $subChunkY): PalettedBlockArray
        {
            $baseY = $subChunkY << 4;
            $layer = new PalettedBlockArray(BiomeIds::OCEAN);
            $uniform = null;
            for ($y = 0; $y < 16; ++$y) {
                $absoluteY = $baseY + $y;
                for ($x = 0; $x < 16; ++$x) {
                    for ($z = 0; $z < 16; ++$z) {
                        $id = $chunk->getBiomeId($x, max(World::Y_MIN, min(World::Y_MAX - 1, $absoluteY)), $z);
                        if ($uniform === null) {
                            $uniform = $id;
                        } elseif ($uniform !== $id) {
                            $uniform = false;
                        }
                        $layer->set($x, $y, $z, $id);
                    }
                }
            }

            return $layer;
        }

        private static function serializePalettedArray(ByteBufferWriter $stream, PalettedBlockArray $array): void
        {
            Byte::writeUnsigned($stream, $array->getBitsPerBlock());
            foreach ($array->getPalette() as $entry) {
                BE::writeUnsignedInt($stream, $entry);
            }
            $stream->writeByteArray($array->getWordArray());
        }

        private static function deserializePalettedArray(ByteBufferReader $stream): PalettedBlockArray
        {
            $bitsPerBlock = Byte::readUnsigned($stream);
            $palette = [];
            for ($i = 0, $count = 1 << $bitsPerBlock; $i < $count; ++$i) {
                $palette[] = BE::readUnsignedInt($stream);
            }
            $wordArray = $stream->readByteArray(PalettedBlockArray::getExpectedWordArraySize($bitsPerBlock));

            return PalettedBlockArray::fromData($bitsPerBlock, $wordArray, $palette);
        }
    }

    /**
     * PM \pocketmine\world\format\io\WorldProviderManagerEntry: entrada
     * polimorfica de un formato de mundo en el registro de providers.
     */
    abstract class WorldProviderManagerEntry
    {
        /**
         * @param \Closure(string, \Logger): WorldProvider $fromPathFunc
         * @param \Closure(string, string, WorldCreationOptions): void $generateFunc
         * @param \Closure(string): bool $isValidFunc
         */
        public function __construct(
            private \Closure $fromPathFunc,
            private \Closure $generateFunc,
            private \Closure $isValidFunc
        ) {
        }

        public function fromPath(string $path, \Logger $logger): WorldProvider
        {
            return ($this->fromPathFunc)($path, $logger);
        }

        public function generate(string $path, string $name, WorldCreationOptions $options): void
        {
            ($this->generateFunc)($path, $name, $options);
        }

        public function isValid(string $path): bool
        {
            return ($this->isValidFunc)($path);
        }
    }

    /**
     * PM \pocketmine\world\format\io\ReadOnlyWorldProviderManagerEntry: entrada
     * para formatos que solo se pueden leer (anvil/mcregion/pmanvil).
     */
    final class ReadOnlyWorldProviderManagerEntry extends WorldProviderManagerEntry
    {
        /**
         * @param \Closure(string, \Logger): WorldProvider $fromPathFunc
         * @param \Closure(string): bool $isValidFunc
         */
        public function __construct(\Closure $fromPathFunc, \Closure $isValidFunc)
        {
            parent::__construct($fromPathFunc, function (string $path, string $name, WorldCreationOptions $options): void {
                throw new \BadMethodCallException("Read-only world provider cannot be generated");
            }, $isValidFunc);
        }

        public function generate(string $path, string $name, WorldCreationOptions $options): void
        {
            throw new \BadMethodCallException("Read-only world provider cannot be generated");
        }
    }

    /**
     * PM \pocketmine\world\format\io\WritableWorldProviderManagerEntry: entrada
     * para formatos de escritura (leveldb).
     */
    final class WritableWorldProviderManagerEntry extends WorldProviderManagerEntry
    {
        /**
         * @param \Closure(string): bool $isValidFunc
         * @param \Closure(string, string, WorldCreationOptions): void $generateFunc
         * @param \Closure(string, \Logger): WorldProvider $fromPathFunc
         */
        public function __construct(\Closure $isValidFunc, \Closure $generateFunc, \Closure $fromPathFunc)
        {
            parent::__construct($fromPathFunc, $generateFunc, $isValidFunc);
        }
    }

    /**
     * PM \pocketmine\world\format\io\WorldProviderManager: registro de formatos
     * de mundo disponibles, con LevelDB como formato de escritura por defecto.
     *
     * DEGRADACION: PM usa SingletonTrait (no existe en el puente); se mantiene
     * la misma API getInstance()/setInstance() con una instancia estatica local.
     */
    final class WorldProviderManager
    {
        private static ?WorldProviderManager $instance = null;

        /** @var array<string, WorldProviderManagerEntry> */
        private array $providers = [];

        private string $default = "";

        public function __construct()
        {
            self::addProvider("leveldb", new WritableWorldProviderManagerEntry(
                static fn (string $path): bool => \pocketmine\world\format\io\leveldb\LevelDB::isValid($path),
                static fn (string $path, string $name, WorldCreationOptions $options): mixed => \pocketmine\world\format\io\leveldb\LevelDB::generate($path, $name, $options),
                static fn (string $path, \Logger $logger): WorldProvider => new \pocketmine\world\format\io\leveldb\LevelDB($path, $logger)
            ));
            self::addProvider("anvil", new ReadOnlyWorldProviderManagerEntry(
                static fn (string $path, \Logger $logger): WorldProvider => new \pocketmine\world\format\io\region\Anvil($path, $logger),
                static fn (string $path): bool => \pocketmine\world\format\io\region\Anvil::isValid($path)
            ));
            self::addProvider("mcregion", new ReadOnlyWorldProviderManagerEntry(
                static fn (string $path, \Logger $logger): WorldProvider => new \pocketmine\world\format\io\region\McRegion($path, $logger),
                static fn (string $path): bool => \pocketmine\world\format\io\region\McRegion::isValid($path)
            ));
            self::addProvider("pmanvil", new ReadOnlyWorldProviderManagerEntry(
                static fn (string $path, \Logger $logger): WorldProvider => new \pocketmine\world\format\io\region\PMAnvil($path, $logger),
                static fn (string $path): bool => \pocketmine\world\format\io\region\PMAnvil::isValid($path)
            ));

            $this->setDefault("leveldb");
        }

        public static function getInstance(): self
        {
            return self::$instance ??= new self();
        }

        public static function setInstance(?self $instance): void
        {
            self::$instance = $instance;
        }

        public function getDefault(): string
        {
            return $this->default;
        }

        public function setDefault(string $default): void
        {
            if (!isset($this->providers[$default])) {
                throw new \InvalidArgumentException("Trying to set an unknown world provider as default");
            }
            $this->default = $default;
        }

        public function addProvider(string $name, WorldProviderManagerEntry $entry): void
        {
            if (isset($this->providers[$name])) {
                throw new \InvalidArgumentException("World provider \"$name\" is already registered");
            }
            $this->providers[$name] = $entry;
        }

        /**
         * @return array<string, WorldProviderManagerEntry>
         */
        public function getMatchingProviders(string $name): array
        {
            $result = [];
            foreach ($this->providers as $providerName => $entry) {
                if ($providerName === $name || str_starts_with($providerName, $name)) {
                    $result[$providerName] = $entry;
                }
            }

            return $result;
        }

        /**
         * @return string[]
         */
        public function getAvailableProviders(): array
        {
            return array_keys($this->providers);
        }

        public function getProviderByName(string $name): ?WorldProviderManagerEntry
        {
            return $this->providers[$name] ?? null;
        }
    }

    /**
     * PM \pocketmine\world\format\io\BaseWorldProvider: base de los providers en
     * disco. Valida la ruta y prepara los handlers globales de estados.
     */
    abstract class BaseWorldProvider implements WorldProvider
    {
        protected WorldData $worldData;

        protected BlockStateDeserializer $blockStateDeserializer;

        protected BlockStateSerializer $blockStateSerializer;

        /**
         * DEGRADACION: PM5 tipa esto como BlockDataUpgrader y pide
         * GlobalBlockStateHandlers::getUpgrader(); ese upgrader no existe en el
         * runtime del puente. Se deja en null y translatePalette() documenta el
         * comportamiento de respaldo.
         */
        protected mixed $blockDataUpgrader = null;

        public function __construct(
            protected string $path,
            protected \Logger $logger
        ) {
            if (!file_exists($path)) {
                throw new WorldException("World does not exist");
            }

            $this->blockStateDeserializer = GlobalBlockStateHandlers::getDeserializer();
            $this->blockStateSerializer = GlobalBlockStateHandlers::getSerializer();

            // PM5 asigna $worldData desde loadLevelData() en el constructor.
            // RegionWorldProvider ya lo implementa; LevelDB hereda el stub que
            // lanza, porque el puente todavía no lee LevelDB.
            $this->worldData = $this->loadLevelData();
        }

        /**
         * DEGRADACION: PM5 la declara abstract, pero el LevelDB del puente no la
         * implementa; si se declara abstracta, cargar LevelDB es fatal. Los
         * providers de plugin pueden sobrescribirla con la firma PM5.
         */
        protected function loadLevelData(): WorldData
        {
            throw new \LogicException('loadLevelData() no implementado para este provider');
        }

        /**
         * Traduce una paleta legacy (id<<4|meta) a ids de estado modernos.
         *
         * DEGRADACION: el puente no incluye las tablas de mapeo de bloques
         * legacy (`pocketmine\data\bedrock\LegacyBlockIdToStringIdMap`) ni el
         * `BlockDataUpgrader`, asi que no hay forma de saber a que bloque
         * moderno corresponde cada id/meta. En vez de devolver terreno vacio
         * (perdida de datos silenciosa) se lanza una excepcion explicita: los
         * formatos region (Anvil/McRegion/PMAnvil) quedan completos a nivel de
         * API pero no pueden importar terreno real.
         */
        protected function translatePalette(PalettedBlockArray $blockArray, \Logger $logger): PalettedBlockArray
        {
            throw new UnsupportedWorldFormatException(
                "Legacy block palettes (id<<4|meta) cannot be translated: the bridge does not ship a BlockDataUpgrader nor LegacyBlockIdToStringIdMap"
            );
        }

        protected function palettizeLegacySubChunkXZY(string $idArray, string $metaArray, \Logger $logger): PalettedBlockArray
        {
            return $this->translatePalette(SubChunkConverter::convertSubChunkXZY($idArray, $metaArray), $logger);
        }

        protected function palettizeLegacySubChunkYZX(string $idArray, string $metaArray, \Logger $logger): PalettedBlockArray
        {
            return $this->translatePalette(SubChunkConverter::convertSubChunkYZX($idArray, $metaArray), $logger);
        }

        protected function palettizeLegacySubChunkFromColumn(string $idArray, string $metaArray, int $yOffset, \Logger $logger): PalettedBlockArray
        {
            return $this->translatePalette(SubChunkConverter::convertSubChunkFromLegacyColumn($idArray, $metaArray, $yOffset), $logger);
        }

        public function getPath(): string
        {
            return $this->path;
        }

        public function getWorldData(): WorldData
        {
            return $this->worldData;
        }
    }

    /**
     * PM \pocketmine\world\format\io\FormatConverter: convierte un mundo de un
     * provider a otro (p. ej. McRegion -> LevelDB) con copia de seguridad.
     *
     * DEGRADACION: no existen Symfony Path ni Filesystem; se usan helpers
     * locales para unir rutas y para copiar/borrar arboles de directorios.
     */
    class FormatConverter
    {
        private string $backupPath;

        private \Logger $logger;

        private string $logPrefix;

        public function __construct(
            private WorldProvider $oldProvider,
            private WritableWorldProviderManagerEntry $newProvider,
            string $backupPath,
            \Logger $logger,
            private int $chunksPerProgressUpdate = 256
        ) {
            $this->logger = $logger;
            $this->logPrefix = "World Converter: " . $this->oldProvider->getWorldData()->getName() . " - ";
            if (!file_exists($backupPath)) {
                @mkdir($backupPath, 0777, true);
            }
            $nextSuffix = "";
            do {
                $this->backupPath = self::joinPath($backupPath, basename($this->oldProvider->getPath()) . $nextSuffix);
                $nextSuffix = "_" . crc32(random_bytes(4));
            } while (file_exists($this->backupPath));
        }

        private static function joinPath(string $base, string $name): string
        {
            return rtrim($base, "/\\") . DIRECTORY_SEPARATOR . $name;
        }

        private static function recursiveCopy(string $source, string $destination): void
        {
            @mkdir($destination, 0777, true);
            $iterator = new \RecursiveIteratorIterator(
                new \RecursiveDirectoryIterator($source, \FilesystemIterator::SKIP_DOTS),
                \RecursiveIteratorIterator::SELF_FIRST
            );
            foreach ($iterator as $item) {
                $target = $destination . DIRECTORY_SEPARATOR . $iterator->getSubPathname();
                if ($item->isDir()) {
                    @mkdir($target, 0777, true);
                } else {
                    @copy($item->getPathname(), $target);
                }
            }
        }

        private static function recursiveUnlink(string $path): void
        {
            if (!file_exists($path)) {
                return;
            }
            if (is_file($path) || is_link($path)) {
                @unlink($path);
                return;
            }
            $iterator = new \RecursiveIteratorIterator(
                new \RecursiveDirectoryIterator($path, \FilesystemIterator::SKIP_DOTS),
                \RecursiveIteratorIterator::CHILD_FIRST
            );
            foreach ($iterator as $item) {
                if ($item->isDir()) {
                    @rmdir($item->getPathname());
                } else {
                    @unlink($item->getPathname());
                }
            }
            @rmdir($path);
        }

        public function getBackupPath(): string
        {
            return $this->backupPath;
        }

        public function execute(): void
        {
            $new = $this->generateNew();
            $this->populateLevelData($new->getWorldData());
            $this->convertTerrain($new);
            $path = $this->oldProvider->getPath();
            $this->oldProvider->close();
            $new->close();
            $this->logger->info($this->logPrefix . "Backing up pre-conversion world to " . $this->backupPath);
            if (!@rename($path, $this->backupPath)) {
                $this->logger->warning($this->logPrefix . "Moving old world files for backup failed, attempting copy instead. This might take a long time.");
                self::recursiveCopy($path, $this->backupPath);
                self::recursiveUnlink($path);
            }
            if (!@rename($new->getPath(), $path)) {
                $this->logger->debug($this->logPrefix . "Relocation of new world files to location failed, attempting copy and delete instead");
                self::recursiveCopy($new->getPath(), $path);
                self::recursiveUnlink($new->getPath());
            }
            $this->logger->info($this->logPrefix . "Conversion completed");
        }

        private function generateNew(): WritableWorldProvider
        {
            $this->logger->info($this->logPrefix . "Generating new world");
            $data = $this->oldProvider->getWorldData();
            $convertedOutput = rtrim($this->oldProvider->getPath(), "/" . DIRECTORY_SEPARATOR) . "_converted" . DIRECTORY_SEPARATOR;
            if (file_exists($convertedOutput)) {
                $this->logger->info($this->logPrefix . "Found previous conversion attempt, deleting...");
                self::recursiveUnlink($convertedOutput);
            }
            $this->newProvider->generate($convertedOutput, $data->getName(), WorldCreationOptions::create()
                ->setGeneratorClass(GeneratorManager::getInstance()->getGenerator($data->getGenerator())?->getGeneratorClass() ?? Normal::class)
                ->setGeneratorOptions($data->getGeneratorOptions())
                ->setSeed($data->getSeed())
                ->setSpawnPosition($data->getSpawn())
                ->setDifficulty($data->getDifficulty())
            );

            return $this->newProvider->fromPath($convertedOutput, $this->logger);
        }

        private function populateLevelData(WorldData $data): void
        {
            $this->logger->info($this->logPrefix . "Converting world manifest");
            $oldData = $this->oldProvider->getWorldData();
            $data->setDifficulty($oldData->getDifficulty());
            $data->setLightningLevel($oldData->getLightningLevel());
            $data->setLightningTime($oldData->getLightningTime());
            $data->setRainLevel($oldData->getRainLevel());
            $data->setRainTime($oldData->getRainTime());
            $data->setSpawn($oldData->getSpawn());
            $data->setTime($oldData->getTime());
            $data->save();
            $this->logger->info($this->logPrefix . "Finished converting manifest");
        }

        private function convertTerrain(WritableWorldProvider $new): void
        {
            $this->logger->info($this->logPrefix . "Calculating chunk count");
            $count = $this->oldProvider->calculateChunkCount();
            $this->logger->info($this->logPrefix . "Discovered $count chunks");
            $counter = 0;
            $start = microtime(true);
            $thisRound = $start;
            foreach ($this->oldProvider->getAllChunks(true, $this->logger) as $chunkPos => $chunkData) {
                [$chunkX, $chunkZ] = $chunkPos;
                $new->saveChunk($chunkX, $chunkZ, $chunkData->getData(), ~0);
                ++$counter;
                if ($counter % $this->chunksPerProgressUpdate === 0) {
                    $now = microtime(true);
                    $this->logger->info($this->logPrefix . sprintf(
                        "%d/%d chunks (%.1f%%) - %.1f chunks/s",
                        $counter,
                        $count,
                        $count > 0 ? $counter / $count * 100 : 100,
                        $this->chunksPerProgressUpdate / max(0.001, $now - $thisRound)
                    ));
                    $thisRound = $now;
                }
            }
            $this->logger->info($this->logPrefix . sprintf(
                "Converted %d chunks in %.1fs",
                $counter,
                microtime(true) - $start
            ));
        }
    }
}

namespace pocketmine\world\format\io\exception {

    use pocketmine\world\format\ChunkException;
    use pocketmine\world\WorldException;

    /**
     * PM \pocketmine\world\format\io\exception\CorruptedWorldException.
     */
    class CorruptedWorldException extends WorldException
    {
    }

    /**
     * PM \pocketmine\world\format\io\exception\CorruptedChunkException.
     */
    class CorruptedChunkException extends ChunkException
    {
    }

    /**
     * PM \pocketmine\world\format\io\exception\UnsupportedWorldFormatException.
     */
    class UnsupportedWorldFormatException extends WorldException
    {
    }
}

namespace pocketmine\world\format\io\data {

    use pocketmine\math\Vector3;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\tag\IntTag;
    use pocketmine\world\format\io\WorldData;
    use pocketmine\world\format\io\exception\CorruptedWorldException;

    /**
     * PM \pocketmine\world\format\io\data\BaseNbtWorldData: metadatos de mundo
     * guardados en un level.dat NBT.
     */
    abstract class BaseNbtWorldData implements WorldData
    {
        protected const TAG_LEVEL_NAME = "LevelName";
        protected const TAG_GENERATOR_NAME = "generatorName";
        protected const TAG_GENERATOR_OPTIONS = "generatorOptions";
        protected const TAG_RANDOM_SEED = "RandomSeed";
        protected const TAG_TIME = "Time";
        protected const TAG_SPAWN_X = "SpawnX";
        protected const TAG_SPAWN_Y = "SpawnY";
        protected const TAG_SPAWN_Z = "SpawnZ";

        protected CompoundTag $compoundTag;

        public function __construct(
            protected string $dataPath
        ) {
            if (!file_exists($this->dataPath)) {
                throw new CorruptedWorldException("World data not found at $dataPath");
            }
            try {
                $this->compoundTag = $this->load();
            } catch (CorruptedWorldException $e) {
                throw new CorruptedWorldException("Corrupted world data: " . $e->getMessage(), 0, $e);
            }
            $this->fix();
        }

        abstract protected function load(): CompoundTag;

        abstract protected function fix(): void;

        protected static function hackyFixForGeneratorClasspathInLevelDat(string $className): ?string
        {
            return match ($className) {
                "pocketmine\\level\\generator\\normal\\Normal" => "normal",
                "pocketmine\\level\\generator\\Flat" => "flat",
                default => null
            };
        }

        public function getCompoundTag(): CompoundTag
        {
            return $this->compoundTag;
        }

        public function getName(): string
        {
            return $this->compoundTag->getString(self::TAG_LEVEL_NAME);
        }

        public function setName(string $value): void
        {
            $this->compoundTag->setString(self::TAG_LEVEL_NAME, $value);
        }

        public function getGenerator(): string
        {
            return $this->compoundTag->getString(self::TAG_GENERATOR_NAME, "DEFAULT");
        }

        public function getGeneratorOptions(): string
        {
            return $this->compoundTag->getString(self::TAG_GENERATOR_OPTIONS, "");
        }

        public function getSeed(): int
        {
            return $this->compoundTag->getLong(self::TAG_RANDOM_SEED);
        }

        public function getTime(): int
        {
            if (($timeTag = $this->compoundTag->getTag(self::TAG_TIME)) instanceof IntTag) {
                return $timeTag->getValue();
            }

            return $this->compoundTag->getLong(self::TAG_TIME, 0);
        }

        public function setTime(int $value): void
        {
            $this->compoundTag->setLong(self::TAG_TIME, $value);
        }

        public function getSpawn(): Vector3
        {
            return new Vector3(
                $this->compoundTag->getInt(self::TAG_SPAWN_X),
                $this->compoundTag->getInt(self::TAG_SPAWN_Y),
                $this->compoundTag->getInt(self::TAG_SPAWN_Z)
            );
        }

        public function setSpawn(Vector3 $pos): void
        {
            $this->compoundTag->setInt(self::TAG_SPAWN_X, $pos->getFloorX());
            $this->compoundTag->setInt(self::TAG_SPAWN_Y, $pos->getFloorY());
            $this->compoundTag->setInt(self::TAG_SPAWN_Z, $pos->getFloorZ());
        }
    }
}

namespace pocketmine\world\format\io\data {

    use pocketmine\data\bedrock\block\convert\BlockStateDeserializer;
    use pocketmine\nbt\LittleEndianNbtSerializer;
    use pocketmine\nbt\NbtDataException;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\tag\IntTag;
    use pocketmine\nbt\tag\ListTag;
    use pocketmine\nbt\tag\StringTag;
    use pocketmine\nbt\TreeRoot;
    use pocketmine\utils\Binary;
    use pocketmine\utils\Limits;
    use pocketmine\VersionInfo;
    use pocketmine\world\format\io\exception\CorruptedWorldException;
    use pocketmine\world\format\io\exception\UnsupportedWorldFormatException;
    use pocketmine\world\generator\Flat;
    use pocketmine\world\generator\GeneratorManager;
    use pocketmine\world\World;
    use pocketmine\world\WorldCreationOptions;

    /**
     * PM \pocketmine\world\format\io\data\BedrockWorldData: level.dat de MCPE.
     *
     * DEGRADACION: PM5 toma las versiones de pocketmine\data\bedrock\WorldDataVersions
     * (clase ausente en el puente). Se fijan valores equivalentes a 1.21.120 y se
     * documentan aqui; si el runtime incorpora WorldDataVersions, basta cambiar
     * estas tres constantes.
     */
    class BedrockWorldData extends BaseNbtWorldData
    {
        public const CURRENT_STORAGE_VERSION = 10;
        public const CURRENT_STORAGE_NETWORK_VERSION = 748;
        public const CURRENT_CLIENT_VERSION_TARGET = [1, 21, 120, 0];

        public const GENERATOR_LIMITED = 0;
        public const GENERATOR_INFINITE = 1;
        public const GENERATOR_FLAT = 2;

        private const TAG_DAY_CYCLE_STOP_TIME = "DayCycleStopTime";
        private const TAG_DIFFICULTY = "Difficulty";
        private const TAG_FORCE_GAME_TYPE = "ForceGameType";
        private const TAG_GAME_TYPE = "GameType";
        private const TAG_GENERATOR = "Generator";
        private const TAG_LAST_PLAYED = "LastPlayed";
        private const TAG_NETWORK_VERSION = "NetworkVersion";
        private const TAG_STORAGE_VERSION = "StorageVersion";
        private const TAG_IS_EDU = "eduLevel";
        private const TAG_FALL_DAMAGE_ENABLED = "falldamage";
        private const TAG_FIRE_DAMAGE_ENABLED = "firedamage";
        private const TAG_ACHIEVEMENTS_DISABLED = "hasBeenLoadedInCreative";
        private const TAG_IMMUTABLE_WORLD = "immutableWorld";
        private const TAG_LIGHTNING_LEVEL = "lightningLevel";
        private const TAG_LIGHTNING_TIME = "lightningTime";
        private const TAG_PVP_ENABLED = "pvp";
        private const TAG_RAIN_LEVEL = "rainLevel";
        private const TAG_RAIN_TIME = "rainTime";
        private const TAG_SPAWN_MOBS = "spawnMobs";
        private const TAG_TEXTURE_PACKS_REQUIRED = "texturePacksRequired";
        private const TAG_LAST_OPENED_WITH_VERSION = "lastOpenedWithVersion";
        private const TAG_COMMANDS_ENABLED = "commandsEnabled";

        public static function generate(string $path, string $name, WorldCreationOptions $options): void
        {
            $generatorType = $options->getGeneratorClass() === Flat::class ? self::GENERATOR_FLAT : self::GENERATOR_INFINITE;

            $worldData = CompoundTag::create()
                ->setInt(self::TAG_DAY_CYCLE_STOP_TIME, -1)
                ->setInt(self::TAG_DIFFICULTY, $options->getDifficulty())
                ->setByte(self::TAG_FORCE_GAME_TYPE, 0)
                ->setInt(self::TAG_GAME_TYPE, 0)
                ->setInt(self::TAG_GENERATOR, $generatorType)
                ->setLong(self::TAG_LAST_PLAYED, time())
                ->setString(self::TAG_LEVEL_NAME, $name)
                ->setInt(self::TAG_NETWORK_VERSION, self::CURRENT_STORAGE_NETWORK_VERSION)
                ->setLong(self::TAG_RANDOM_SEED, $options->getSeed())
                ->setInt(self::TAG_SPAWN_X, $options->getSpawnPosition()->getFloorX())
                ->setInt(self::TAG_SPAWN_Y, $options->getSpawnPosition()->getFloorY())
                ->setInt(self::TAG_SPAWN_Z, $options->getSpawnPosition()->getFloorZ())
                ->setInt(self::TAG_STORAGE_VERSION, self::CURRENT_STORAGE_VERSION)
                ->setLong(self::TAG_TIME, 0)
                ->setByte(self::TAG_IS_EDU, 0)
                ->setByte(self::TAG_FALL_DAMAGE_ENABLED, 1)
                ->setByte(self::TAG_FIRE_DAMAGE_ENABLED, 1)
                ->setByte(self::TAG_ACHIEVEMENTS_DISABLED, 1)
                ->setByte(self::TAG_IMMUTABLE_WORLD, 0)
                ->setFloat(self::TAG_LIGHTNING_LEVEL, 0.0)
                ->setInt(self::TAG_LIGHTNING_TIME, 0)
                ->setByte(self::TAG_PVP_ENABLED, 1)
                ->setFloat(self::TAG_RAIN_LEVEL, 0.0)
                ->setInt(self::TAG_RAIN_TIME, 0)
                ->setByte(self::TAG_SPAWN_MOBS, 1)
                ->setByte(self::TAG_TEXTURE_PACKS_REQUIRED, 0)
                ->setByte(self::TAG_COMMANDS_ENABLED, 1)
                ->setTag(
                    self::TAG_LAST_OPENED_WITH_VERSION,
                    new ListTag(array_map(fn (int $v): IntTag => new IntTag($v), self::CURRENT_CLIENT_VERSION_TARGET))
                )
                ->setString(self::TAG_GENERATOR_NAME, GeneratorManager::getInstance()->getGeneratorName($options->getGeneratorClass()))
                ->setString(self::TAG_GENERATOR_OPTIONS, $options->getGeneratorOptions());

            $nbt = new LittleEndianNbtSerializer();
            $buffer = $nbt->write(new TreeRoot($worldData));
            self::writeLevelDat(rtrim($path, "/\\") . DIRECTORY_SEPARATOR . "level.dat", $buffer);
        }

        private static function writeLevelDat(string $file, string $nbtBuffer): void
        {
            $contents = Binary::writeLInt(self::CURRENT_STORAGE_VERSION) . Binary::writeLInt(strlen($nbtBuffer)) . $nbtBuffer;

            // DEGRADACION: Filesystem::safeFilePutContents() no existe en el puente;
            // se hace el mismo write-then-rename para no dejar level.dat a medias.
            $tmp = $file . ".tmp" . bin2hex(random_bytes(4));
            if (file_put_contents($tmp, $contents) !== strlen($contents) || !@rename($tmp, $file)) {
                @unlink($tmp);
                throw new \RuntimeException("Could not write world data to $file");
            }
        }

        protected function load(): CompoundTag
        {
            $rawLevelData = @file_get_contents($this->dataPath);
            if ($rawLevelData === false) {
                throw new CorruptedWorldException("Could not read world data from " . $this->dataPath);
            }
            if (strlen($rawLevelData) <= 8) {
                throw new CorruptedWorldException("Truncated level.dat");
            }

            $nbt = new LittleEndianNbtSerializer();
            try {
                $tag = $nbt->read(substr($rawLevelData, 8))->getTag();
            } catch (NbtDataException $e) {
                throw new CorruptedWorldException($e->getMessage(), 0, $e);
            }
            if (!($tag instanceof CompoundTag)) {
                throw new CorruptedWorldException("level.dat root is not a compound tag");
            }
            $worldData = $tag;

            $version = $worldData->getInt(self::TAG_STORAGE_VERSION, Limits::INT32_MAX);
            if ($version === Limits::INT32_MAX) {
                throw new CorruptedWorldException(sprintf("Missing '%s' tag in level.dat", self::TAG_STORAGE_VERSION));
            }
            if ($version > self::CURRENT_STORAGE_VERSION) {
                throw new UnsupportedWorldFormatException("LevelDB world format version $version is currently unsupported");
            }

            $protocolVersion = $worldData->getInt(self::TAG_NETWORK_VERSION, Limits::INT32_MAX);
            if ($protocolVersion === Limits::INT32_MAX) {
                throw new CorruptedWorldException(sprintf("Missing '%s' tag in level.dat", self::TAG_NETWORK_VERSION));
            }
            if ($protocolVersion > self::CURRENT_STORAGE_NETWORK_VERSION) {
                throw new UnsupportedWorldFormatException("LevelDB world protocol version $protocolVersion is currently unsupported");
            }

            return $worldData;
        }

        protected function fix(): void
        {
            $generatorNameTag = $this->compoundTag->getTag(self::TAG_GENERATOR_NAME);
            if (!($generatorNameTag instanceof StringTag)) {
                if (($mcpeGeneratorTypeTag = $this->compoundTag->getTag(self::TAG_GENERATOR)) instanceof IntTag) {
                    switch ($mcpeGeneratorTypeTag->getValue()) {
                        case self::GENERATOR_FLAT:
                            $this->compoundTag->setString(self::TAG_GENERATOR_NAME, "flat");
                            $this->compoundTag->setString(self::TAG_GENERATOR_OPTIONS, "2;7,3,3,2;1");
                            break;
                        case self::GENERATOR_INFINITE:
                            $this->compoundTag->setString(self::TAG_GENERATOR_NAME, "default");
                            $this->compoundTag->setString(self::TAG_GENERATOR_OPTIONS, "");
                            break;
                        case self::GENERATOR_LIMITED:
                            throw new UnsupportedWorldFormatException("Limited worlds are not currently supported");
                        default:
                            throw new UnsupportedWorldFormatException("Unknown LevelDB generator type");
                    }
                } else {
                    $this->compoundTag->setString(self::TAG_GENERATOR_NAME, "default");
                }
            } elseif (($generatorName = self::hackyFixForGeneratorClasspathInLevelDat($generatorNameTag->getValue())) !== null) {
                $this->compoundTag->setString(self::TAG_GENERATOR_NAME, $generatorName);
            }

            if (!($this->compoundTag->getTag(self::TAG_GENERATOR_OPTIONS) instanceof StringTag)) {
                $this->compoundTag->setString(self::TAG_GENERATOR_OPTIONS, "");
            }
        }

        public function save(): void
        {
            $this->compoundTag->setInt(self::TAG_NETWORK_VERSION, self::CURRENT_STORAGE_NETWORK_VERSION);
            $this->compoundTag->setInt(self::TAG_STORAGE_VERSION, self::CURRENT_STORAGE_VERSION);
            $this->compoundTag->setTag(
                self::TAG_LAST_OPENED_WITH_VERSION,
                new ListTag(array_map(fn (int $v): IntTag => new IntTag($v), self::CURRENT_CLIENT_VERSION_TARGET))
            );
            $this->compoundTag->setLong(VersionInfo::TAG_WORLD_DATA_VERSION, VersionInfo::WORLD_DATA_VERSION);

            $nbt = new LittleEndianNbtSerializer();
            $buffer = $nbt->write(new TreeRoot($this->compoundTag));
            self::writeLevelDat($this->dataPath, $buffer);
        }

        public function getDifficulty(): int
        {
            return $this->compoundTag->getInt(self::TAG_DIFFICULTY, World::DIFFICULTY_NORMAL);
        }

        public function setDifficulty(int $difficulty): void
        {
            //En PE Difficulty es int (en PC es byte).
            $this->compoundTag->setInt(self::TAG_DIFFICULTY, $difficulty);
        }

        public function getRainTime(): int
        {
            return $this->compoundTag->getInt(self::TAG_RAIN_TIME, 0);
        }

        public function setRainTime(int $ticks): void
        {
            $this->compoundTag->setInt(self::TAG_RAIN_TIME, $ticks);
        }

        public function getRainLevel(): float
        {
            return $this->compoundTag->getFloat(self::TAG_RAIN_LEVEL, 0.0);
        }

        public function setRainLevel(float $level): void
        {
            $this->compoundTag->setFloat(self::TAG_RAIN_LEVEL, $level);
        }

        public function getLightningTime(): int
        {
            return $this->compoundTag->getInt(self::TAG_LIGHTNING_TIME, 0);
        }

        public function setLightningTime(int $ticks): void
        {
            $this->compoundTag->setInt(self::TAG_LIGHTNING_TIME, $ticks);
        }

        public function getLightningLevel(): float
        {
            return $this->compoundTag->getFloat(self::TAG_LIGHTNING_LEVEL, 0.0);
        }

        public function setLightningLevel(float $level): void
        {
            $this->compoundTag->setFloat(self::TAG_LIGHTNING_LEVEL, $level);
        }
    }
}

namespace pocketmine\world\format\io\data {

    use pocketmine\nbt\BigEndianNbtSerializer;
    use pocketmine\nbt\NbtDataException;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\tag\StringTag;
    use pocketmine\nbt\TreeRoot;
    use pocketmine\VersionInfo;
    use pocketmine\world\format\io\exception\CorruptedWorldException;
    use pocketmine\world\generator\GeneratorManager;
    use pocketmine\world\World;
    use pocketmine\world\WorldCreationOptions;

    /**
     * PM \pocketmine\world\format\io\data\JavaWorldData: level.dat de Java
     * Edition (NBT big-endian comprimido en gzip).
     */
    class JavaWorldData extends BaseNbtWorldData
    {
        private const TAG_DAY_TIME = "DayTime";
        private const TAG_DIFFICULTY = "Difficulty";
        private const TAG_FORMAT_VERSION = "version";
        private const TAG_GAME_RULES = "GameRules";
        private const TAG_GAME_TYPE = "GameType";
        private const TAG_GENERATOR_VERSION = "generatorVersion";
        private const TAG_HARDCORE = "hardcore";
        private const TAG_INITIALIZED = "initialized";
        private const TAG_LAST_PLAYED = "LastPlayed";
        private const TAG_RAINING = "raining";
        private const TAG_RAIN_TIME = "rainTime";
        private const TAG_ROOT_DATA = "Data";
        private const TAG_SIZE_ON_DISK = "SizeOnDisk";
        private const TAG_THUNDERING = "thundering";
        private const TAG_THUNDER_TIME = "thunderTime";

        public static function generate(string $path, string $name, WorldCreationOptions $options, int $version = 19133): void
        {
            $worldData = CompoundTag::create()
                ->setByte(self::TAG_HARDCORE, 0)
                ->setByte(self::TAG_DIFFICULTY, $options->getDifficulty())
                ->setByte(self::TAG_INITIALIZED, 1)
                ->setInt(self::TAG_GAME_TYPE, 0)
                ->setInt(self::TAG_GENERATOR_VERSION, 1)
                ->setInt(self::TAG_SPAWN_X, $options->getSpawnPosition()->getFloorX())
                ->setInt(self::TAG_SPAWN_Y, $options->getSpawnPosition()->getFloorY())
                ->setInt(self::TAG_SPAWN_Z, $options->getSpawnPosition()->getFloorZ())
                ->setInt(self::TAG_FORMAT_VERSION, $version)
                ->setInt(self::TAG_DAY_TIME, 0)
                ->setLong(self::TAG_LAST_PLAYED, (int) (microtime(true) * 1000))
                ->setLong(self::TAG_RANDOM_SEED, $options->getSeed())
                ->setLong(self::TAG_SIZE_ON_DISK, 0)
                ->setLong(self::TAG_TIME, 0)
                ->setString(self::TAG_GENERATOR_NAME, GeneratorManager::getInstance()->getGeneratorName($options->getGeneratorClass()))
                ->setString(self::TAG_GENERATOR_OPTIONS, $options->getGeneratorOptions())
                ->setString(self::TAG_LEVEL_NAME, $name)
                ->setTag(self::TAG_GAME_RULES, new CompoundTag());

            $nbt = new BigEndianNbtSerializer();
            $buffer = zlib_encode(
                $nbt->write(new TreeRoot(CompoundTag::create()->setTag(self::TAG_ROOT_DATA, $worldData))),
                ZLIB_ENCODING_GZIP
            );
            if ($buffer === false) {
                throw new \RuntimeException("Could not compress level.dat contents");
            }
            self::writeFile(rtrim($path, "/\\") . DIRECTORY_SEPARATOR . "level.dat", $buffer);
        }

        private static function writeFile(string $file, string $contents): void
        {
            // DEGRADACION: Filesystem::safeFilePutContents() no existe en el puente.
            $tmp = $file . ".tmp" . bin2hex(random_bytes(4));
            if (file_put_contents($tmp, $contents) !== strlen($contents) || !@rename($tmp, $file)) {
                @unlink($tmp);
                throw new \RuntimeException("Could not write world data to $file");
            }
        }

        protected function load(): CompoundTag
        {
            $rawLevelData = @file_get_contents($this->dataPath);
            if ($rawLevelData === false) {
                throw new CorruptedWorldException("Could not read world data from " . $this->dataPath);
            }
            $decompressed = @zlib_decode($rawLevelData);
            if ($decompressed === false) {
                throw new CorruptedWorldException("Failed to decompress level.dat contents");
            }

            $nbt = new BigEndianNbtSerializer();
            try {
                $tag = $nbt->read($decompressed)->getTag();
            } catch (NbtDataException $e) {
                throw new CorruptedWorldException($e->getMessage(), 0, $e);
            }
            if (!($tag instanceof CompoundTag)) {
                throw new CorruptedWorldException("level.dat root is not a compound tag");
            }
            $dataTag = $tag->getTag(self::TAG_ROOT_DATA);
            if (!($dataTag instanceof CompoundTag)) {
                throw new CorruptedWorldException("Missing '" . self::TAG_ROOT_DATA . "' key or wrong type");
            }

            return $dataTag;
        }

        protected function fix(): void
        {
            $generatorNameTag = $this->compoundTag->getTag(self::TAG_GENERATOR_NAME);
            if (!($generatorNameTag instanceof StringTag)) {
                $this->compoundTag->setString(self::TAG_GENERATOR_NAME, "default");
            } elseif (($generatorName = self::hackyFixForGeneratorClasspathInLevelDat($generatorNameTag->getValue())) !== null) {
                $this->compoundTag->setString(self::TAG_GENERATOR_NAME, $generatorName);
            }

            if (!($this->compoundTag->getTag(self::TAG_GENERATOR_OPTIONS) instanceof StringTag)) {
                $this->compoundTag->setString(self::TAG_GENERATOR_OPTIONS, "");
            }
        }

        public function save(): void
        {
            $this->compoundTag->setLong(VersionInfo::TAG_WORLD_DATA_VERSION, VersionInfo::WORLD_DATA_VERSION);
            $nbt = new BigEndianNbtSerializer();
            $buffer = zlib_encode(
                $nbt->write(new TreeRoot(CompoundTag::create()->setTag(self::TAG_ROOT_DATA, $this->compoundTag))),
                ZLIB_ENCODING_GZIP
            );
            if ($buffer === false) {
                throw new \RuntimeException("Could not compress level.dat contents");
            }
            self::writeFile($this->dataPath, $buffer);
        }

        public function getDifficulty(): int
        {
            return $this->compoundTag->getByte(self::TAG_DIFFICULTY, World::DIFFICULTY_NORMAL);
        }

        public function setDifficulty(int $difficulty): void
        {
            $this->compoundTag->setByte(self::TAG_DIFFICULTY, $difficulty);
        }

        public function getRainTime(): int
        {
            return $this->compoundTag->getInt(self::TAG_RAIN_TIME, 0);
        }

        public function setRainTime(int $ticks): void
        {
            $this->compoundTag->setInt(self::TAG_RAIN_TIME, $ticks);
        }

        public function getRainLevel(): float
        {
            return (float) $this->compoundTag->getByte(self::TAG_RAINING, 0);
        }

        public function setRainLevel(float $level): void
        {
            $this->compoundTag->setByte(self::TAG_RAINING, (int) ceil($level));
        }

        public function getLightningTime(): int
        {
            return $this->compoundTag->getInt(self::TAG_THUNDER_TIME, 0);
        }

        public function setLightningTime(int $ticks): void
        {
            $this->compoundTag->setInt(self::TAG_THUNDER_TIME, $ticks);
        }

        public function getLightningLevel(): float
        {
            return (float) $this->compoundTag->getByte(self::TAG_THUNDERING, 0);
        }

        public function setLightningLevel(float $level): void
        {
            $this->compoundTag->setByte(self::TAG_THUNDERING, (int) ceil($level));
        }
    }
}

namespace pocketmine\world\format\io\leveldb {

    use pocketmine\VersionInfo;

    /**
     * PM \pocketmine\world\format\io\leveldb\ChunkVersion: version del formato
     * de chunk LevelDB (byte de cabecera de las claves de chunk).
     */
    final class ChunkVersion
    {
        public const v0_9_0 = 0;
        public const v0_9_2 = 1;
        public const v0_9_5 = 2;
        public const v1_0_0 = 3;
        public const v1_1_0 = 4;
        public const v1_1_0_converted_from_console = 5;
        public const v1_2_0_2_beta = 6;
        public const v1_2_0 = 7;
        public const v1_2_13 = 8;
        public const v1_8_0 = 9;
        public const v1_9_0 = 10;
        public const v1_11_0_1_beta = 11;
        public const v1_11_0_3_beta = 12;
        public const v1_11_0_4_beta = 13;
        public const v1_11_1 = 14;
        public const v1_12_0_4_beta = 15;
        public const v1_12_0_unused1 = 16;
        public const v1_12_0_unused2 = 17;
        public const v1_16_0_51_beta = 18;
        public const v1_16_0 = 19;
        public const v1_16_100_52_beta = 20;
        public const v1_16_100_57_beta = 21;
        public const v1_16_210 = 22;
        public const v1_16_220_50_beta_experimental_caves_cliffs = 23;
        public const v1_16_220_50_unused = 24;
        public const v1_16_230_50_beta_experimental_caves_cliffs = 25;
        public const v1_16_230_50_unused = 26;
        public const v1_17_30_23_beta_experimental_caves_cliffs = 27;
        public const v1_17_30_23_unused = 28;
        public const v1_17_30_25_beta_experimental_caves_cliffs = 29;
        public const v1_17_30_25_unused = 30;
        public const v1_17_40_20_beta_experimental_caves_cliffs = 31;
        public const v1_17_40_unused = 32;
        public const v1_18_0_20_beta = 33;
        public const v1_18_0_20_unused = 34;
        public const v1_18_0_22_beta = 35;
        public const v1_18_0_22_unused = 36;
        public const v1_18_0_24_beta = 37;
        public const v1_18_0_24_unused = 38;
        public const v1_18_0_25_beta = 39;
        public const v1_18_30 = 40;
        public const v1_21_40 = 41;
        public const v1_21_120 = 42;
    }

    /**
     * PM \pocketmine\world\format\io\leveldb\SubChunkVersion: version de
     * serializacion de subchunks.
     */
    final class SubChunkVersion
    {
        public const CLASSIC = 0;
        public const PALETTED_SINGLE = 1;
        public const CLASSIC_BUG_2 = 2;
        public const CLASSIC_BUG_3 = 3;
        public const CLASSIC_BUG_4 = 4;
        public const CLASSIC_BUG_5 = 5;
        public const CLASSIC_BUG_6 = 6;
        public const CLASSIC_BUG_7 = 7;
        public const PALETTED_MULTI = 8;
        public const PALETTED_MULTI_WITH_OFFSET = 9;
    }

    /**
     * PM \pocketmine\world\format\io\leveldb\ChunkDataKey: claves dentro del
     * registro de un chunk.
     */
    final class ChunkDataKey
    {
        public const HEIGHTMAP_AND_3D_BIOMES = "\x2b";
        public const NEW_VERSION = "\x2c";
        public const HEIGHTMAP_AND_2D_BIOMES = "\x2d";
        public const HEIGHTMAP_AND_2D_BIOME_COLORS = "\x2e";
        public const SUBCHUNK = "\x2f";
        public const LEGACY_TERRAIN = "\x30";
        public const BLOCK_ENTITIES = "\x31";
        public const ENTITIES = "\x32";
        public const PENDING_SCHEDULED_TICKS = "\x33";
        public const LEGACY_BLOCK_EXTRA_DATA = "\x34";
        public const BIOME_STATES = "\x35";
        public const FINALIZATION = "\x36";
        public const CONVERTER_TAG = "\x37";
        public const BORDER_BLOCKS = "\x38";
        public const HARDCODED_SPAWNERS = "\x39";
        public const PENDING_RANDOM_TICKS = "\x3a";
        public const XXHASH_CHECKSUMS = "\x3b";
        public const GENERATION_SEED = "\x3c";
        public const GENERATED_BEFORE_CNC_BLENDING = "\x3d";
        public const OLD_VERSION = "\x76";
        public const PM_DATA_VERSION = VersionInfo::TAG_WORLD_DATA_VERSION;
    }
}

namespace pocketmine\world\format\io\leveldb {

    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\io\BaseWorldProvider;
    use pocketmine\world\format\io\ChunkData;
    use pocketmine\world\format\io\data\BedrockWorldData;
    use pocketmine\world\format\io\exception\CorruptedChunkException;
    use pocketmine\world\format\io\exception\UnsupportedWorldFormatException;
    use pocketmine\world\format\io\FastChunkSerializer;
    use pocketmine\world\format\io\LoadedChunkData;
    use pocketmine\world\format\io\WritableWorldProvider;
    use pocketmine\world\WorldCreationOptions;

    /**
     * PM \pocketmine\world\format\io\leveldb\LevelDB: provider del formato de
     * mundo de Bedrock (level.dat + base LevelDB).
     *
     * El provider abre la base real, lee/escribe level.dat y guarda terreno con
     * FastChunkSerializer. Para que el round-trip sea posible sin el complejo
     * esquema de claves de MCPE (Data3D/BiomeData/...) los chunks se guardan
     * bajo la clave propia "pmc:" + chunkX/z, de forma aislada al resto de
     * entradas de la base.
     *
     * DEGRADACION: no se descodifica terreno LevelDB nativo de MCPE ni se
     * persisten entidades/tiles/biomas (SubChunk del puente no expone biomas).
     * Los mundos reales del servidor los gestiona Rust; este provider sirve
     * para crear/leer mundos del propio puente y para pruebas de formato.
     */
    class LevelDB extends BaseWorldProvider implements WritableWorldProvider
    {
        protected const FINALISATION_NEEDS_INSTATICKING = 0;
        protected const FINALISATION_NEEDS_POPULATION = 1;
        protected const FINALISATION_DONE = 2;

        protected const ENTRY_FLAT_WORLD_LAYERS = "game_flatworldlayers";

        /** PM5 toma estos valores de WorldDataVersions::CHUNK / ::SUBCHUNK. */
        public const CURRENT_LEVEL_CHUNK_VERSION = ChunkVersion::v1_21_120;
        public const CURRENT_LEVEL_SUBCHUNK_VERSION = SubChunkVersion::PALETTED_MULTI_WITH_OFFSET;

        /** Prefijo de clave propio del puente (ver nota de clase). */
        private const CHUNK_KEY_PREFIX = "pmc:";

        /** Valor de LEVELDB_ZLIB_RAW_COMPRESSION si la extension no lo define. */
        private const DEFAULT_COMPRESSION = 0x4;

        private \LevelDB $db;

        public function __construct(string $path, \Logger $logger)
        {
            parent::__construct($path, $logger);

            if (!extension_loaded("leveldb")) {
                throw new UnsupportedWorldFormatException("The leveldb extension is required to read LevelDB worlds");
            }

            $this->worldData = new BedrockWorldData($this->path . DIRECTORY_SEPARATOR . "level.dat");

            $dbPath = $this->path . DIRECTORY_SEPARATOR . "db";
            if (!is_dir($dbPath) && !@mkdir($dbPath, 0777, true) && !is_dir($dbPath)) {
                throw new UnsupportedWorldFormatException("Could not create LevelDB directory at $dbPath");
            }

            $compression = defined("LEVELDB_ZLIB_RAW_COMPRESSION") ? constant("LEVELDB_ZLIB_RAW_COMPRESSION") : self::DEFAULT_COMPRESSION;
            try {
                $this->db = new \LevelDB($dbPath, [
                    "compression" => $compression,
                    "create_if_missing" => true
                ]);
            } catch (\Throwable $e) {
                throw new UnsupportedWorldFormatException("Failed to open LevelDB database: " . $e->getMessage(), 0, $e);
            }
        }

        public static function isValid(string $path): bool
        {
            return is_dir($path) &&
                file_exists($path . DIRECTORY_SEPARATOR . "level.dat") &&
                is_dir($path . DIRECTORY_SEPARATOR . "db");
        }

        public static function generate(string $path, string $name, WorldCreationOptions $options): void
        {
            if (!is_dir($path) && !@mkdir($path, 0777, true) && !is_dir($path)) {
                throw new \RuntimeException("Could not create world directory at $path");
            }
            BedrockWorldData::generate($path, $name, $options);
            if (!is_dir($path . DIRECTORY_SEPARATOR . "db") && !@mkdir($path . DIRECTORY_SEPARATOR . "db", 0777, true)) {
                throw new \RuntimeException("Could not create LevelDB directory for world at $path");
            }
        }

        public function getWorldMinY(): int
        {
            return -64;
        }

        public function getWorldMaxY(): int
        {
            return 320;
        }

        private static function chunkKey(int $chunkX, int $chunkZ): string
        {
            return self::CHUNK_KEY_PREFIX . pack("V2", $chunkX, $chunkZ);
        }

        /**
         * @return array{int, int}|null
         */
        private static function decodeChunkKey(string $key): ?array
        {
            if (!str_starts_with($key, self::CHUNK_KEY_PREFIX)) {
                return null;
            }
            $raw = substr($key, strlen(self::CHUNK_KEY_PREFIX));
            if (strlen($raw) !== 8) {
                return null;
            }
            $unpacked = unpack("Vx/Vz", $raw);
            if ($unpacked === false) {
                return null;
            }

            return [self::toSignedInt($unpacked["x"]), self::toSignedInt($unpacked["z"])];
        }

        private static function toSignedInt(int $value): int
        {
            return $value >= 0x80000000 ? $value - 0x100000000 : $value;
        }

        public function loadChunk(int $chunkX, int $chunkZ): ?LoadedChunkData
        {
            $payload = $this->db->get(self::chunkKey($chunkX, $chunkZ));
            if ($payload === false) {
                return null;
            }

            try {
                $chunk = FastChunkSerializer::deserializeTerrain($payload);
            } catch (\Throwable $e) {
                throw new CorruptedChunkException("Failed to deserialize chunk $chunkX,$chunkZ: " . $e->getMessage(), 0, $e);
            }

            return new LoadedChunkData(
                new ChunkData($chunk->getSubChunks(), $chunk->isPopulated(), [], []),
                false,
                LoadedChunkData::FIXER_FLAG_NONE
            );
        }

        public function saveChunk(int $chunkX, int $chunkZ, ChunkData $chunkData, int $dirtyFlags): void
        {
            $chunk = new Chunk("", 24, $chunkX, $chunkZ, null, null, null, $chunkData->isPopulated());

            foreach ($chunkData->getSubChunks() as $subChunkIndex => $subChunk) {
                if (!is_int($subChunkIndex) || $subChunkIndex < Chunk::MIN_SUBCHUNK_INDEX || $subChunkIndex > Chunk::MAX_SUBCHUNK_INDEX) {
                    continue;
                }
                $baseY = $subChunkIndex << 4;
                for ($y = 0; $y < 16; ++$y) {
                    for ($x = 0; $x < 16; ++$x) {
                        for ($z = 0; $z < 16; ++$z) {
                            $chunk->setBlockStateId($x, $baseY + $y, $z, $subChunk->getBlockStateId($x, $y, $z));
                        }
                    }
                }
                // DEGRADACION: SubChunk no expone biomas; se conserva el bioma
                // por defecto del chunk (los biomas reales viven en Rust).
            }

            $this->db->put(self::chunkKey($chunkX, $chunkZ), FastChunkSerializer::serializeTerrain($chunk));
        }

        public function doGarbageCollection(): void
        {
            // LevelDB compacta por su cuenta; PM5 tampoco hace nada aqui.
        }

        public function close(): void
        {
            if (isset($this->db)) {
                if (method_exists($this->db, "close")) {
                    $this->db->close();
                }
                unset($this->db);
            }
        }

        public function calculateChunkCount(): int
        {
            $count = 0;
            $iterator = new \LevelDBIterator($this->db);
            foreach ($iterator as $key => $_) {
                if (is_string($key) && str_starts_with($key, self::CHUNK_KEY_PREFIX)) {
                    ++$count;
                }
            }

            return $count;
        }

        public function getAllChunks(bool $skipCorrupted = false, ?\Logger $logger = null): \Generator
        {
            $iterator = new \LevelDBIterator($this->db);
            foreach ($iterator as $key => $_) {
                if (!is_string($key)) {
                    continue;
                }
                $coords = self::decodeChunkKey($key);
                if ($coords === null) {
                    continue;
                }
                [$chunkX, $chunkZ] = $coords;
                try {
                    $loaded = $this->loadChunk($chunkX, $chunkZ);
                    if ($loaded !== null) {
                        yield [$chunkX, $chunkZ] => $loaded;
                    }
                } catch (CorruptedChunkException $e) {
                    if (!$skipCorrupted) {
                        throw $e;
                    }
                    $logger?->error("Skipped corrupted chunk $chunkX $chunkZ (" . $e->getMessage() . ")");
                }
            }
        }
    }
}


namespace pocketmine\world\format\io\region {

    use pocketmine\world\WorldException;

    /**
     * PM \pocketmine\world\format\io\region\RegionException.
     */
    class RegionException extends WorldException
    {
    }

    /**
     * PM \pocketmine\world\format\io\region\CorruptedRegionException.
     */
    class CorruptedRegionException extends RegionException
    {
    }

    /**
     * PM \pocketmine\world\format\io\region\RegionLocationTableEntry: entrada
     * de la tabla de localizacion de un archivo de region.
     */
    class RegionLocationTableEntry
    {
        private int $firstSector;
        private int $sectorCount;
        private int $timestamp;

        public function __construct(int $firstSector, int $sectorCount, int $timestamp)
        {
            if ($firstSector < 0 || $firstSector >= 2 ** 24) {
                throw new \InvalidArgumentException("Start sector must be positive, got $firstSector");
            }
            $this->firstSector = $firstSector;
            if ($sectorCount < 1) {
                throw new \InvalidArgumentException("Sector count must be positive, got $sectorCount");
            }
            $this->sectorCount = $sectorCount;
            $this->timestamp = $timestamp;
        }

        public function getFirstSector(): int
        {
            return $this->firstSector;
        }

        public function getLastSector(): int
        {
            return $this->firstSector + $this->sectorCount - 1;
        }

        /**
         * @return int[]
         */
        public function getUsedSectors(): array
        {
            return range($this->getFirstSector(), $this->getLastSector());
        }

        public function getSectorCount(): int
        {
            return $this->sectorCount;
        }

        public function getTimestamp(): int
        {
            return $this->timestamp;
        }

        public function overlaps(RegionLocationTableEntry $other): bool
        {
            $overlapCheck = static function (RegionLocationTableEntry $entry1, RegionLocationTableEntry $entry2): bool {
                $entry1Last = $entry1->getLastSector();
                $entry2Last = $entry2->getLastSector();
                return (
                    ($entry2->firstSector >= $entry1->firstSector && $entry2->firstSector <= $entry1Last) ||
                    ($entry2Last >= $entry1->firstSector && $entry2Last <= $entry1Last)
                );
            };
            return $overlapCheck($this, $other) || $overlapCheck($other, $this);
        }
    }

    /**
     * PM \pocketmine\world\format\io\region\RegionGarbageMap: mapa de sectores
     * libres reutilizables dentro de un archivo de region.
     */
    final class RegionGarbageMap
    {
        /** @var array<int, RegionLocationTableEntry> */
        private array $entries = [];
        private bool $clean = false;

        /**
         * @param RegionLocationTableEntry[] $entries
         */
        public function __construct(array $entries)
        {
            foreach ($entries as $entry) {
                $this->entries[$entry->getFirstSector()] = $entry;
            }
        }

        /**
         * @param array<int, RegionLocationTableEntry|null> $locationTable
         */
        public static function buildFromLocationTable(array $locationTable): self
        {
            $usedMap = [];
            foreach ($locationTable as $entry) {
                if ($entry === null) {
                    continue;
                }
                if (isset($usedMap[$entry->getFirstSector()])) {
                    throw new \InvalidArgumentException("Overlapping entries detected");
                }
                $usedMap[$entry->getFirstSector()] = $entry;
            }
            ksort($usedMap, SORT_NUMERIC);
            $garbageMap = [];
            $prevEntry = null;
            foreach ($usedMap as $entry) {
                $prevEndPlusOne = ($prevEntry !== null ? $prevEntry->getLastSector() + 1 : RegionLoader::FIRST_SECTOR);
                $currentStart = $entry->getFirstSector();
                if ($prevEndPlusOne < $currentStart) {
                    $garbageMap[$prevEndPlusOne] = new RegionLocationTableEntry($prevEndPlusOne, $currentStart - $prevEndPlusOne, 0);
                } elseif ($prevEndPlusOne > $currentStart) {
                    throw new \InvalidArgumentException("Overlapping entries detected");
                }
                $prevEntry = $entry;
            }

            return new self($garbageMap);
        }

        /**
         * @return array<int, RegionLocationTableEntry>
         */
        public function getArray(): array
        {
            if (!$this->clean) {
                ksort($this->entries, SORT_NUMERIC);
                $prevIndex = null;
                foreach ($this->entries as $k => $entry) {
                    if ($prevIndex !== null && $this->entries[$prevIndex]->getLastSector() + 1 === $entry->getFirstSector()) {
                        $this->entries[$prevIndex] = new RegionLocationTableEntry(
                            $this->entries[$prevIndex]->getFirstSector(),
                            $this->entries[$prevIndex]->getSectorCount() + $entry->getSectorCount(),
                            0
                        );
                        unset($this->entries[$k]);
                    } else {
                        $prevIndex = $k;
                    }
                }
                $this->clean = true;
            }

            return $this->entries;
        }

        public function add(RegionLocationTableEntry $entry): void
        {
            if (isset($this->entries[$k = $entry->getFirstSector()])) {
                throw new \InvalidArgumentException("Overlapping entry starting at " . $k);
            }
            $this->entries[$k] = $entry;
            $this->clean = false;
        }

        public function remove(RegionLocationTableEntry $entry): void
        {
            if (isset($this->entries[$k = $entry->getFirstSector()])) {
                unset($this->entries[$k]);
            }
        }

        public function end(): ?RegionLocationTableEntry
        {
            $array = $this->getArray();
            $end = end($array);

            return $end !== false ? $end : null;
        }

        public function allocate(int $newSize): ?RegionLocationTableEntry
        {
            foreach ($this->getArray() as $start => $candidate) {
                $candidateSize = $candidate->getSectorCount();
                if ($candidateSize < $newSize) {
                    continue;
                }
                $newLocation = new RegionLocationTableEntry($candidate->getFirstSector(), $newSize, time());
                $this->remove($candidate);
                if ($candidateSize > $newSize) {
                    $newGarbageStart = $candidate->getFirstSector() + $newSize;
                    $newGarbageSize = $candidateSize - $newSize;
                    $this->add(new RegionLocationTableEntry($newGarbageStart, $newGarbageSize, 0));
                }

                return $newLocation;
            }

            return null;
        }
    }

    use pocketmine\utils\Binary;
    use pocketmine\utils\BinaryDataException;
    use pocketmine\utils\BinaryStream;
    use pocketmine\world\ChunkException;
    use pocketmine\world\format\io\exception\CorruptedChunkException;

    /**
     * PM \pocketmine\world\format\io\region\RegionLoader: lectura/escritura de
     * un archivo de region (cabecera de 8 KiB + sectores de 4 KiB).
     */
    class RegionLoader
    {
        public const FIRST_SECTOR = 2;
        public const REGION_HEADER_LENGTH = 8192;
        public const MAX_SECTOR_LENGTH = 255 << 12;
        public const COMPRESSION_GZIP = 1;
        public const COMPRESSION_ZLIB = 2;

        /** @var resource|null */
        private $filePointer;
        private string $filePath;
        /** @var array<int, RegionLocationTableEntry|null> */
        private array $locationTable = [];
        private int $nextSector = self::FIRST_SECTOR;
        private RegionGarbageMap $garbageTable;
        public int $lastUsed;

        /**
         * @param resource $filePointer
         */
        private function __construct(string $filePath, $filePointer)
        {
            $this->filePath = $filePath;
            $this->filePointer = $filePointer;
            $this->garbageTable = new RegionGarbageMap([]);
            $this->lastUsed = time();
        }

        public function __destruct()
        {
            if (is_resource($this->filePointer)) {
                fclose($this->filePointer);
            }
        }

        public static function loadExisting(string $filePath): RegionLoader
        {
            $filePointer = fopen($filePath, "r+b");
            if ($filePointer === false) {
                throw new RegionException("Failed to open region file $filePath");
            }
            $region = new self($filePath, $filePointer);
            $region->loadLocationTable();

            return $region;
        }

        public static function createNew(string $filePath): RegionLoader
        {
            $filePointer = fopen($filePath, "w+b");
            if ($filePointer === false) {
                throw new RegionException("Failed to create region file $filePath");
            }
            $region = new self($filePath, $filePointer);
            $region->createBlank();

            return $region;
        }

        public static function createNewIfNeeded(string $filePath): RegionLoader
        {
            if (!file_exists($filePath)) {
                return self::createNew($filePath);
            }

            return self::loadExisting($filePath);
        }

        protected function isChunkGenerated(int $index): bool
        {
            return ($this->locationTable[$index] ?? null) !== null;
        }

        public function readChunk(int $x, int $z): ?string
        {
            $index = self::getChunkOffset($x, $z);
            $this->lastUsed = time();
            if (($this->locationTable[$index] ?? null) === null) {
                return null;
            }
            fseek($this->filePointer, $this->locationTable[$index]->getFirstSector() << 12);
            $bytesToRead = $this->locationTable[$index]->getSectorCount() << 12;
            $payload = fread($this->filePointer, $bytesToRead);
            if ($payload === false || strlen($payload) !== $bytesToRead) {
                throw new CorruptedChunkException("Corrupted chunk detected (unexpected EOF, truncated or non-padded chunk found)");
            }
            $stream = new BinaryStream($payload);
            try {
                $length = $stream->getInt();
                if ($length <= 0) {
                    return null;
                }
                $compression = $stream->getByte();
                if ($compression !== self::COMPRESSION_ZLIB && $compression !== self::COMPRESSION_GZIP) {
                    throw new CorruptedChunkException("Invalid compression type (got $compression, expected " . self::COMPRESSION_ZLIB . " or " . self::COMPRESSION_GZIP . ")");
                }

                return $stream->get($length - 1);
            } catch (BinaryDataException $e) {
                throw new CorruptedChunkException("Corrupted chunk detected: " . $e->getMessage(), 0, $e);
            }
        }

        public function chunkExists(int $x, int $z): bool
        {
            return $this->isChunkGenerated(self::getChunkOffset($x, $z));
        }

        private function disposeGarbageArea(RegionLocationTableEntry $oldLocation): void
        {
            $this->garbageTable->add($oldLocation);
            $endGarbage = $this->garbageTable->end();
            $nextSector = $this->nextSector;
            for (; $endGarbage !== null && $endGarbage->getLastSector() + 1 === $nextSector; $endGarbage = $this->garbageTable->end()) {
                $nextSector = $endGarbage->getFirstSector();
                $this->garbageTable->remove($endGarbage);
            }
            if ($nextSector !== $this->nextSector) {
                $this->nextSector = $nextSector;
                ftruncate($this->filePointer, $this->nextSector << 12);
            }
        }

        public function writeChunk(int $x, int $z, string $chunkData): void
        {
            $this->lastUsed = time();
            $length = strlen($chunkData) + 1;
            if ($length + 4 > self::MAX_SECTOR_LENGTH) {
                throw new ChunkException("Chunk is too big! " . ($length + 4) . " > " . self::MAX_SECTOR_LENGTH);
            }
            $newSize = (int) ceil(($length + 4) / 4096);
            $index = self::getChunkOffset($x, $z);
            $newLocation = $this->garbageTable->allocate($newSize);
            if ($newLocation === null) {
                $newLocation = new RegionLocationTableEntry($this->nextSector, $newSize, time());
                $this->bumpNextFreeSector($newLocation);
            }
            fseek($this->filePointer, $newLocation->getFirstSector() << 12);
            fwrite($this->filePointer, str_pad(Binary::writeInt($length) . chr(self::COMPRESSION_ZLIB) . $chunkData, $newSize << 12, "\x00", STR_PAD_RIGHT));
            $oldLocation = $this->locationTable[$index] ?? null;
            $this->locationTable[$index] = $newLocation;
            $this->writeLocationIndex($index);
            if ($oldLocation !== null) {
                $this->disposeGarbageArea($oldLocation);
            }
        }

        public function removeChunk(int $x, int $z): void
        {
            $index = self::getChunkOffset($x, $z);
            $oldLocation = $this->locationTable[$index] ?? null;
            $this->locationTable[$index] = null;
            $this->writeLocationIndex($index);
            if ($oldLocation !== null) {
                $this->disposeGarbageArea($oldLocation);
            }
        }

        protected static function getChunkOffset(int $x, int $z): int
        {
            if ($x < 0 || $x > 31 || $z < 0 || $z > 31) {
                throw new \InvalidArgumentException("Invalid chunk position in region, expected x/z in range 0-31, got x=$x, z=$z");
            }

            return $x | ($z << 5);
        }

        protected static function getChunkCoords(int $offset, ?int &$x, ?int &$z): void
        {
            $x = $offset & 0x1f;
            $z = ($offset >> 5) & 0x1f;
        }

        public function close(): void
        {
            if (is_resource($this->filePointer)) {
                fclose($this->filePointer);
            }
        }

        protected function loadLocationTable(): void
        {
            fseek($this->filePointer, 0);
            $headerRaw = fread($this->filePointer, self::REGION_HEADER_LENGTH);
            if ($headerRaw === false || strlen($headerRaw) !== self::REGION_HEADER_LENGTH) {
                throw new CorruptedRegionException("Corrupted region header (unexpected end of file)");
            }
            $data = unpack("N*", $headerRaw);
            for ($i = 0; $i < 1024; ++$i) {
                $index = $data[$i + 1];
                $offset = $index >> 8;
                $sectorCount = $index & 0xff;
                $timestamp = $data[$i + 1025];
                if ($offset === 0 || $sectorCount === 0) {
                    $this->locationTable[$i] = null;
                } elseif ($offset >= self::FIRST_SECTOR) {
                    $this->bumpNextFreeSector($this->locationTable[$i] = new RegionLocationTableEntry($offset, $sectorCount, $timestamp));
                } else {
                    self::getChunkCoords($i, $chunkXX, $chunkZZ);
                    throw new CorruptedRegionException("Invalid region header entry for x=$chunkXX z=$chunkZZ, offset overlaps with header");
                }
            }
            $this->checkLocationTableValidity();
            $this->garbageTable = RegionGarbageMap::buildFromLocationTable($this->locationTable);
            fseek($this->filePointer, 0);
        }

        private function checkLocationTableValidity(): void
        {
            $usedOffsets = [];
            $fileSize = filesize($this->filePath);
            if ($fileSize === false) {
                throw new RegionException("Could not determine size of region file " . $this->filePath);
            }
            for ($i = 0; $i < 1024; ++$i) {
                $entry = $this->locationTable[$i] ?? null;
                if ($entry === null) {
                    continue;
                }
                self::getChunkCoords($i, $x, $z);
                $offset = $entry->getFirstSector();
                $fileOffset = $offset << 12;
                if ($fileOffset >= $fileSize) {
                    throw new CorruptedRegionException("Region file location offset x=$x,z=$z points to invalid file location $fileOffset");
                }
                if (isset($usedOffsets[$offset])) {
                    self::getChunkCoords($usedOffsets[$offset], $existingX, $existingZ);
                    throw new CorruptedRegionException("Found two chunk offsets (chunk1: x=$existingX,z=$existingZ, chunk2: x=$x,z=$z) pointing to the file location $fileOffset");
                }
                $usedOffsets[$offset] = $i;
            }
            ksort($usedOffsets, SORT_NUMERIC);
            $prevLocationIndex = null;
            foreach ($usedOffsets as $locationTableIndex) {
                $current = $this->locationTable[$locationTableIndex] ?? null;
                $previous = $prevLocationIndex !== null ? ($this->locationTable[$prevLocationIndex] ?? null) : null;
                if ($current !== null && $previous !== null && $current->overlaps($previous)) {
                    self::getChunkCoords($locationTableIndex, $chunkXX, $chunkZZ);
                    self::getChunkCoords($prevLocationIndex, $prevChunkXX, $prevChunkZZ);
                    throw new CorruptedRegionException("Overlapping chunks detected in region header (chunk1: x=$chunkXX,z=$chunkZZ, chunk2: x=$prevChunkXX,z=$prevChunkZZ)");
                }
                $prevLocationIndex = $locationTableIndex;
            }
        }

        protected function writeLocationIndex(int $index): void
        {
            $entry = $this->locationTable[$index] ?? null;
            fseek($this->filePointer, $index << 2);
            fwrite($this->filePointer, Binary::writeInt($entry !== null ? ($entry->getFirstSector() << 8) | $entry->getSectorCount() : 0), 4);
            fseek($this->filePointer, 4096 + ($index << 2));
            fwrite($this->filePointer, Binary::writeInt($entry !== null ? $entry->getTimestamp() : 0), 4);
            clearstatcache(false, $this->filePath);
        }

        protected function createBlank(): void
        {
            fseek($this->filePointer, 0);
            ftruncate($this->filePointer, 8192);
            for ($i = 0; $i < 1024; ++$i) {
                $this->locationTable[$i] = null;
            }
        }

        private function bumpNextFreeSector(RegionLocationTableEntry $entry): void
        {
            $this->nextSector = max($this->nextSector, $entry->getLastSector() + 1);
        }

        public function generateSectorMap(string $usedChar, string $freeChar): string
        {
            $result = str_repeat($freeChar, $this->nextSector);
            for ($i = 0; $i < self::FIRST_SECTOR; ++$i) {
                $result[$i] = $usedChar;
            }
            foreach ($this->locationTable as $locationTableEntry) {
                if ($locationTableEntry === null) {
                    continue;
                }
                foreach ($locationTableEntry->getUsedSectors() as $sectorIndex) {
                    if ($sectorIndex >= strlen($result)) {
                        throw new RegionException("Sector index $sectorIndex beyond allocated sector map");
                    }
                    if ($result[$sectorIndex] === $usedChar) {
                        throw new RegionException("Overlap detected in region sector map");
                    }
                    $result[$sectorIndex] = $usedChar;
                }
            }

            return $result;
        }

        public function getProportionUnusedSpace(): float
        {
            $size = $this->nextSector;
            $used = self::FIRST_SECTOR;
            foreach ($this->locationTable as $entry) {
                if ($entry !== null) {
                    $used += $entry->getSectorCount();
                }
            }

            return 1 - ($used / $size);
        }

        public function getFilePath(): string
        {
            return $this->filePath;
        }

        public function calculateChunkCount(): int
        {
            $count = 0;
            for ($i = 0; $i < 1024; ++$i) {
                if ($this->isChunkGenerated($i)) {
                    $count++;
                }
            }

            return $count;
        }
    }
}


namespace pocketmine\world\format\io\region {

    use pocketmine\data\bedrock\BiomeIds;
    use pocketmine\nbt\BigEndianNbtSerializer;
    use pocketmine\nbt\NbtDataException;
    use pocketmine\nbt\tag\ByteArrayTag;
    use pocketmine\nbt\tag\ByteTag;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\tag\IntArrayTag;
    use pocketmine\nbt\tag\ListTag;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\io\BaseWorldProvider;
    use pocketmine\world\format\io\ChunkData;
    use pocketmine\world\format\io\ChunkUtils;
    use pocketmine\world\format\io\data\JavaWorldData;
    use pocketmine\world\format\io\exception\CorruptedChunkException;
    use pocketmine\world\format\io\LoadedChunkData;
    use pocketmine\world\format\io\WorldData;
    use pocketmine\world\format\io\WritableWorldProvider;
    use pocketmine\world\format\PalettedBlockArray;
    use pocketmine\world\WorldCreationOptions;

    /**
     * PM \pocketmine\world\format\io\region\LegacyAnvilChunkTrait: lectura de
     * chunks NBT de los formatos Anvil/PMAnvil.
     *
     * DEGRADACION: el puente no permite construir un SubChunk suelto (su
     * constructor exige un Chunk), asi que el chunk se materializa con
     * \pocketmine\world\format\Chunk y se copian bloque a bloque desde la capa
     * paletizada devuelta por deserializeSubChunk().
     */
    trait LegacyAnvilChunkTrait
    {
        protected function deserializeChunk(string $data, \Logger $logger): ?LoadedChunkData
        {
            $decompressed = @zlib_decode($data);
            if ($decompressed === false) {
                throw new CorruptedChunkException("Failed to decompress chunk NBT");
            }
            $nbt = new BigEndianNbtSerializer();
            try {
                $root = $nbt->read($decompressed)->getTag();
            } catch (NbtDataException $e) {
                throw new CorruptedChunkException($e->getMessage(), 0, $e);
            }
            if (!($root instanceof CompoundTag)) {
                throw new CorruptedChunkException("Chunk NBT root is not a compound tag");
            }
            $chunkTag = $root->getTag("Level");
            if (!($chunkTag instanceof CompoundTag)) {
                throw new CorruptedChunkException("'Level' key is missing from chunk NBT");
            }

            $makeBiomeArray = function (string $biomeIds): PalettedBlockArray {
                if (strlen($biomeIds) !== 256) {
                    throw new CorruptedChunkException("Expected biome array to be exactly 256 bytes, got " . strlen($biomeIds));
                }

                return ChunkUtils::extrapolate3DBiomes($biomeIds);
            };
            if (($biomeColorsTag = $chunkTag->getTag("BiomeColors")) instanceof IntArrayTag) {
                $biomes3d = $makeBiomeArray(ChunkUtils::convertBiomeColors($biomeColorsTag->getValue()));
            } elseif (($biomesTag = $chunkTag->getTag("Biomes")) instanceof ByteArrayTag) {
                $biomes3d = $makeBiomeArray($biomesTag->getValue());
            } else {
                $biomes3d = new PalettedBlockArray(BiomeIds::OCEAN);
            }

            $populatedTag = $chunkTag->getTag("TerrainPopulated");
            $populated = $populatedTag instanceof ByteTag && $populatedTag->getValue() !== 0;

            $chunk = new Chunk("", 24, 0, 0, null, null, null, $populated);

            $sectionsTag = $chunkTag->getTag("Sections");
            if ($sectionsTag instanceof ListTag) {
                foreach ($sectionsTag->getValue() as $section) {
                    if (!($section instanceof CompoundTag)) {
                        throw new CorruptedChunkException("Expected TAG_Compound entries in 'Sections'");
                    }
                    $yTag = $section->getTag("Y");
                    if (!($yTag instanceof ByteTag)) {
                        throw new CorruptedChunkException("Missing 'Y' in chunk section");
                    }
                    $subChunkY = $yTag->getValue();
                    if ($subChunkY < Chunk::MIN_SUBCHUNK_INDEX || $subChunkY > Chunk::MAX_SUBCHUNK_INDEX) {
                        continue;
                    }
                    $layer = $this->deserializeSubChunk($section, $biomes3d, $logger);
                    $baseY = $subChunkY << 4;
                    for ($x = 0; $x < 16; ++$x) {
                        for ($z = 0; $z < 16; ++$z) {
                            for ($y = 0; $y < 16; ++$y) {
                                $chunk->setBlockStateId($x, $baseY + $y, $z, $layer->get($x, $y, $z));
                            }
                        }
                    }
                }
            }

            // Los biomas viven en un array 16x16x16 que PM replica en cada
            // subchunk. Se copian solo si la paleta tiene mas de una entrada,
            // para no hacer 98k escrituras con biomas uniformes.
            if (count($biomes3d->getPalette()) > 1) {
                for ($subChunkY = Chunk::MIN_SUBCHUNK_INDEX; $subChunkY <= Chunk::MAX_SUBCHUNK_INDEX; ++$subChunkY) {
                    $baseY = $subChunkY << 4;
                    for ($x = 0; $x < 16; ++$x) {
                        for ($z = 0; $z < 16; ++$z) {
                            for ($y = 0; $y < 16; ++$y) {
                                $chunk->setBiomeId($x, $baseY + $y, $z, $biomes3d->get($x, $y, $z));
                            }
                        }
                    }
                }
            }

            return new LoadedChunkData(
                new ChunkData(
                    $chunk->getSubChunks(),
                    $populated,
                    ($entitiesTag = $chunkTag->getTag("Entities")) instanceof ListTag ? self::getCompoundList("Entities", $entitiesTag) : [],
                    ($tilesTag = $chunkTag->getTag("TileEntities")) instanceof ListTag ? self::getCompoundList("TileEntities", $tilesTag) : []
                ),
                true,
                LoadedChunkData::FIXER_FLAG_ALL
            );
        }

        abstract protected function deserializeSubChunk(CompoundTag $subChunk, PalettedBlockArray $biomes3d, \Logger $logger): PalettedBlockArray;
    }

    /**
     * PM \pocketmine\world\format\io\region\RegionWorldProvider: base de los
     * providers basados en archivos .mca/.mcr (formato region de Java).
     *
     * DEGRADACION: sin Symfony Path se usa un joinPath() local; sin
     * PrefixedLogger se pasa el logger tal cual. La clave del mapa de regiones
     * es "regionX:regionZ" en vez de morton2d_encode().
     */
    abstract class RegionWorldProvider extends BaseWorldProvider
    {
        abstract protected static function getRegionFileExtension(): string;

        abstract protected static function getPcWorldFormatVersion(): int;

        /** @var array<string, RegionLoader> */
        protected array $regions = [];

        public function __construct(string $path, \Logger $logger)
        {
            parent::__construct($path, $logger);
            $this->worldData = new JavaWorldData($this->path . DIRECTORY_SEPARATOR . "level.dat");
        }

        protected static function joinPath(string ...$parts): string
        {
            return implode(DIRECTORY_SEPARATOR, array_map(static fn (string $p): string => rtrim($p, "/\\"), $parts));
        }

        public static function isValid(string $path): bool
        {
            if (file_exists(self::joinPath($path, "level.dat")) && is_dir($regionPath = self::joinPath($path, "region"))) {
                $files = scandir($regionPath, SCANDIR_SORT_NONE);
                if ($files === false) {
                    return false;
                }
                foreach ($files as $file) {
                    $extPos = strrpos($file, ".");
                    if ($extPos !== false && substr($file, $extPos + 1) === static::getRegionFileExtension()) {
                        return true;
                    }
                }
            }

            return false;
        }

        protected function loadLevelData(): WorldData
        {
            return new JavaWorldData(self::joinPath($this->getPath(), "level.dat"));
        }

        public function doGarbageCollection(): void
        {
            $limit = time() - 300;
            foreach ($this->regions as $index => $region) {
                if ($region->lastUsed <= $limit) {
                    $region->close();
                    unset($this->regions[$index]);
                }
            }
        }

        public static function getRegionIndex(int $chunkX, int $chunkZ, ?int &$regionX, ?int &$regionZ): void
        {
            $regionX = $chunkX >> 5;
            $regionZ = $chunkZ >> 5;
        }

        private static function regionKey(int $regionX, int $regionZ): string
        {
            return $regionX . ":" . $regionZ;
        }

        protected function getRegion(int $regionX, int $regionZ): ?RegionLoader
        {
            return $this->regions[self::regionKey($regionX, $regionZ)] ?? null;
        }

        protected function pathToRegion(int $regionX, int $regionZ): string
        {
            return self::joinPath($this->path, "region", "r.$regionX.$regionZ." . static::getRegionFileExtension());
        }

        protected function loadRegion(int $regionX, int $regionZ): RegionLoader
        {
            $key = self::regionKey($regionX, $regionZ);
            if (!isset($this->regions[$key])) {
                $path = $this->pathToRegion($regionX, $regionZ);
                try {
                    $this->regions[$key] = RegionLoader::loadExisting($path);
                } catch (CorruptedRegionException $e) {
                    $this->logger->error("Corrupted region file detected: " . $e->getMessage());
                    $backupPath = $path . ".bak." . time();
                    rename($path, $backupPath);
                    $this->logger->error("Corrupted region file has been backed up to " . $backupPath);
                    $this->regions[$key] = RegionLoader::createNew($path);
                }
            }

            return $this->regions[$key];
        }

        protected function unloadRegion(int $regionX, int $regionZ): void
        {
            $key = self::regionKey($regionX, $regionZ);
            if (isset($this->regions[$key])) {
                $this->regions[$key]->close();
                unset($this->regions[$key]);
            }
        }

        public function close(): void
        {
            foreach ($this->regions as $index => $region) {
                $region->close();
                unset($this->regions[$index]);
            }
        }

        abstract protected function deserializeChunk(string $data, \Logger $logger): ?LoadedChunkData;

        /**
         * @return CompoundTag[]
         */
        protected static function getCompoundList(string $context, ListTag $list): array
        {
            $result = [];
            foreach ($list->getValue() as $tag) {
                if (!($tag instanceof CompoundTag)) {
                    throw new CorruptedChunkException("Expected TAG_List<TAG_Compound> for '$context'");
                }
                $result[] = $tag;
            }

            return $result;
        }

        protected static function readFixedSizeByteArray(CompoundTag $chunk, string $tagName, int $length): string
        {
            $tag = $chunk->getTag($tagName);
            if (!($tag instanceof ByteArrayTag)) {
                if ($tag === null) {
                    throw new CorruptedChunkException("'$tagName' key is missing from chunk NBT");
                }
                throw new CorruptedChunkException("Expected TAG_ByteArray for '$tagName'");
            }
            $data = $tag->getValue();
            if (strlen($data) !== $length) {
                throw new CorruptedChunkException("Expected '$tagName' payload to have exactly $length bytes, but have " . strlen($data));
            }

            return $data;
        }

        public function loadChunk(int $chunkX, int $chunkZ): ?LoadedChunkData
        {
            $regionX = $regionZ = null;
            self::getRegionIndex($chunkX, $chunkZ, $regionX, $regionZ);
            if (!file_exists($this->pathToRegion($regionX, $regionZ))) {
                return null;
            }
            $chunkData = $this->loadRegion($regionX, $regionZ)->readChunk($chunkX & 0x1f, $chunkZ & 0x1f);
            if ($chunkData !== null) {
                return $this->deserializeChunk($chunkData, $this->logger);
            }

            return null;
        }

        private function createRegionIterator(): \RegexIterator
        {
            return new \RegexIterator(
                new \FilesystemIterator(
                    self::joinPath($this->path, "region"),
                    \FilesystemIterator::CURRENT_AS_PATHNAME | \FilesystemIterator::SKIP_DOTS | \FilesystemIterator::UNIX_PATHS
                ),
                '/\/r\.(-?\d+)\.(-?\d+)\.' . static::getRegionFileExtension() . '$/',
                \RegexIterator::GET_MATCH
            );
        }

        public function getAllChunks(bool $skipCorrupted = false, ?\Logger $logger = null): \Generator
        {
            $iterator = $this->createRegionIterator();
            foreach ($iterator as $region) {
                $regionX = ((int) $region[1]);
                $regionZ = ((int) $region[2]);
                $rX = $regionX << 5;
                $rZ = $regionZ << 5;
                for ($chunkX = $rX; $chunkX < $rX + 32; ++$chunkX) {
                    for ($chunkZ = $rZ; $chunkZ < $rZ + 32; ++$chunkZ) {
                        try {
                            $chunk = $this->loadChunk($chunkX, $chunkZ);
                            if ($chunk !== null) {
                                yield [$chunkX, $chunkZ] => $chunk;
                            }
                        } catch (CorruptedChunkException $e) {
                            if (!$skipCorrupted) {
                                throw $e;
                            }
                            $logger?->error("Skipped corrupted chunk $chunkX $chunkZ (" . $e->getMessage() . ")");
                        }
                    }
                }
            }
        }

        public function calculateChunkCount(): int
        {
            $count = 0;
            foreach ($this->createRegionIterator() as $region) {
                try {
                    $loader = RegionLoader::loadExisting((string) $region[0]);
                    $count += $loader->calculateChunkCount();
                    $loader->close();
                } catch (RegionException $e) {
                    $this->logger->error("Failed to count chunks in region file " . $region[0] . ": " . $e->getMessage());
                }
            }

            return $count;
        }
    }
}

namespace pocketmine\world\format\io\region {

    use pocketmine\world\format\io\ChunkData;
    use pocketmine\world\format\io\data\JavaWorldData;
    use pocketmine\world\format\io\exception\CorruptedChunkException;
    use pocketmine\world\format\io\LoadedChunkData;
    use pocketmine\world\format\io\WritableWorldProvider;
    use pocketmine\world\WorldCreationOptions;

    /**
     * PM \pocketmine\world\format\io\region\WritableRegionWorldProvider: base
     * de los providers region que pueden escribir. En PM5 ningun provider
     * concreto lo implementa (Anvil/McRegion/PMAnvil son de solo lectura), y
     * aqui se mantiene igual por compatibilidad de API.
     */
    abstract class WritableRegionWorldProvider extends RegionWorldProvider implements WritableWorldProvider
    {
        public static function generate(string $path, string $name, WorldCreationOptions $options): void
        {
            if (!file_exists($path)) {
                mkdir($path, 0777, true);
            }
            $regionPath = self::joinPath($path, "region");
            if (!file_exists($regionPath)) {
                mkdir($regionPath, 0777);
            }
            JavaWorldData::generate($path, $name, $options, static::getPcWorldFormatVersion());
        }

        abstract protected function serializeChunk(ChunkData $chunk): string;

        public function saveChunk(int $chunkX, int $chunkZ, ChunkData $chunkData, int $dirtyFlags): void
        {
            self::getRegionIndex($chunkX, $chunkZ, $regionX, $regionZ);
            $this->loadRegion($regionX, $regionZ)->writeChunk($chunkX & 0x1f, $chunkZ & 0x1f, $this->serializeChunk($chunkData));
        }
    }
}

namespace pocketmine\world\format\io\region {

    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\world\format\PalettedBlockArray;

    /**
     * PM \pocketmine\world\format\io\region\Anvil: mundo Java "anvil" (.mca).
     *
     * DEGRADACION: deserializeSubChunk() devuelve la capa paletizada en vez de
     * un SubChunk; ver LegacyAnvilChunkTrait. La traduccion de paletas legacy
     * lanza UnsupportedWorldFormatException (sin BlockDataUpgrader).
     */
    class Anvil extends RegionWorldProvider
    {
        use LegacyAnvilChunkTrait;

        protected function deserializeSubChunk(CompoundTag $subChunk, PalettedBlockArray $biomes3d, \Logger $logger): PalettedBlockArray
        {
            return $this->palettizeLegacySubChunkYZX(
                self::readFixedSizeByteArray($subChunk, "Blocks", 4096),
                self::readFixedSizeByteArray($subChunk, "Data", 2048),
                $logger
            );
        }

        protected static function getRegionFileExtension(): string
        {
            return "mca";
        }

        protected static function getPcWorldFormatVersion(): int
        {
            return 19133;
        }

        public function getWorldMinY(): int
        {
            return 0;
        }

        public function getWorldMaxY(): int
        {
            return 256;
        }
    }

    /**
     * PM \pocketmine\world\format\io\region\PMAnvil: formato "anvil" propio de
     * PocketMine-MP (.mcapm).
     */
    class PMAnvil extends RegionWorldProvider
    {
        use LegacyAnvilChunkTrait;

        protected function deserializeSubChunk(CompoundTag $subChunk, PalettedBlockArray $biomes3d, \Logger $logger): PalettedBlockArray
        {
            return $this->palettizeLegacySubChunkXZY(
                self::readFixedSizeByteArray($subChunk, "Blocks", 4096),
                self::readFixedSizeByteArray($subChunk, "Data", 2048),
                $logger
            );
        }

        protected static function getRegionFileExtension(): string
        {
            return "mcapm";
        }

        protected static function getPcWorldFormatVersion(): int
        {
            return -1; //No es un formato de PC, solo de PocketMine-MP
        }

        public function getWorldMinY(): int
        {
            return 0;
        }

        public function getWorldMaxY(): int
        {
            return 256;
        }
    }

    /**
     * PM \pocketmine\world\format\io\region\McRegion: formato region antiguo
     * de Minecraft Beta 1.3+ (.mcr), 128 bloques de altura.
     */
    class McRegion extends RegionWorldProvider
    {
        protected function deserializeChunk(string $data, \Logger $logger): ?\pocketmine\world\format\io\LoadedChunkData
        {
            $decompressed = @zlib_decode($data);
            if ($decompressed === false) {
                throw new CorruptedChunkException("Failed to decompress chunk NBT");
            }
            $nbt = new \pocketmine\nbt\BigEndianNbtSerializer();
            try {
                $root = $nbt->read($decompressed)->getTag();
            } catch (\pocketmine\nbt\NbtDataException $e) {
                throw new CorruptedChunkException($e->getMessage(), 0, $e);
            }
            if (!($root instanceof \pocketmine\nbt\tag\CompoundTag)) {
                throw new CorruptedChunkException("Chunk NBT root is not a compound tag");
            }
            $chunkTag = $root->getTag("Level");
            if (!($chunkTag instanceof \pocketmine\nbt\tag\CompoundTag)) {
                throw new CorruptedChunkException("'Level' key is missing from chunk NBT");
            }
            $legacyGeneratedTag = $chunkTag->getTag("TerrainGenerated");
            if ($legacyGeneratedTag instanceof \pocketmine\nbt\tag\ByteTag && $legacyGeneratedTag->getValue() === 0) {
                return null;
            }

            $makeBiomeArray = function (string $biomeIds): \pocketmine\world\format\PalettedBlockArray {
                if (strlen($biomeIds) !== 256) {
                    throw new CorruptedChunkException("Expected biome array to be exactly 256 bytes, got " . strlen($biomeIds));
                }

                return \pocketmine\world\format\io\ChunkUtils::extrapolate3DBiomes($biomeIds);
            };
            if (($biomeColorsTag = $chunkTag->getTag("BiomeColors")) instanceof \pocketmine\nbt\tag\IntArrayTag) {
                $biomes3d = $makeBiomeArray(\pocketmine\world\format\io\ChunkUtils::convertBiomeColors($biomeColorsTag->getValue()));
            } elseif (($biomesTag = $chunkTag->getTag("Biomes")) instanceof \pocketmine\nbt\tag\ByteArrayTag) {
                $biomes3d = $makeBiomeArray($biomesTag->getValue());
            } else {
                $biomes3d = new \pocketmine\world\format\PalettedBlockArray(\pocketmine\data\bedrock\BiomeIds::OCEAN);
            }

            $populatedTag = $chunkTag->getTag("TerrainPopulated");
            $populated = $populatedTag instanceof \pocketmine\nbt\tag\ByteTag && $populatedTag->getValue() !== 0;

            $chunk = new \pocketmine\world\format\Chunk("", 24, 0, 0, null, null, null, $populated);

            $fullIds = self::readFixedSizeByteArray($chunkTag, "Blocks", 32768);
            $fullData = self::readFixedSizeByteArray($chunkTag, "Data", 16384);
            for ($y = 0; $y < 8; ++$y) {
                $layer = $this->palettizeLegacySubChunkFromColumn($fullIds, $fullData, $y, $logger);
                $baseY = $y << 4;
                for ($x = 0; $x < 16; ++$x) {
                    for ($z = 0; $z < 16; ++$z) {
                        for ($yy = 0; $yy < 16; ++$yy) {
                            $chunk->setBlockStateId($x, $baseY + $yy, $z, $layer->get($x, $yy, $z));
                        }
                    }
                }
            }

            if (count($biomes3d->getPalette()) > 1) {
                for ($x = 0; $x < 16; ++$x) {
                    for ($z = 0; $z < 16; ++$z) {
                        for ($y = 0; $y < 128; ++$y) {
                            $chunk->setBiomeId($x, $y, $z, $biomes3d->get($x, $y & 0x0f, $z));
                        }
                    }
                }
            }

            return new LoadedChunkData(
                new ChunkData(
                    $chunk->getSubChunks(),
                    $populated,
                    ($entitiesTag = $chunkTag->getTag("Entities")) instanceof \pocketmine\nbt\tag\ListTag ? self::getCompoundList("Entities", $entitiesTag) : [],
                    ($tilesTag = $chunkTag->getTag("TileEntities")) instanceof \pocketmine\nbt\tag\ListTag ? self::getCompoundList("TileEntities", $tilesTag) : []
                ),
                true,
                LoadedChunkData::FIXER_FLAG_ALL
            );
        }

        protected static function getRegionFileExtension(): string
        {
            return "mcr";
        }

        protected static function getPcWorldFormatVersion(): int
        {
            return 19132;
        }

        public function getWorldMinY(): int
        {
            return 0;
        }

        public function getWorldMaxY(): int
        {
            return 128;
        }
    }
}


namespace pocketmine\world\generator {

    use pocketmine\utils\Random;
    use pocketmine\world\ChunkManager;

    /**
     * PM \pocketmine\world\generator\Generator: base de todos los generadores.
     *
     * En el puente el terreno real lo produce Rust; estas clases replican la
     * API de PM5 para que los plugins que instancian o extienden generadores
     * sigan funcionando. Los generadores incluidos escriben en el ChunkManager
     * recibido, igual que en PM5.
     */
    abstract class Generator
    {
        public static function convertSeed(string $seed): ?int
        {
            if ($seed === "") {
                return null;
            }
            if (preg_match('/^-?\d+$/', $seed) === 1) {
                return (int) $seed;
            }

            // DEGRADACION: Utils::javaStringHash() no existe en el puente; se
            // calcula aqui el mismo hash que usa Java para String.hashCode().
            return self::javaStringHash($seed);
        }

        private static function javaStringHash(string $string): int
        {
            $hash = 0;
            $length = strlen($string);
            for ($i = 0; $i < $length; ++$i) {
                $hash = (($hash << 5) - $hash + ord($string[$i])) & 0xFFFFFFFF;
            }

            return $hash >= 0x80000000 ? $hash - 0x100000000 : $hash;
        }

        protected Random $random;

        public function __construct(
            protected int $seed,
            protected string $preset
        ) {
            $this->random = new Random($seed);
        }

        abstract public function generateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void;

        abstract public function populateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void;
    }

    /**
     * PM \pocketmine\world\generator\InvalidGeneratorOptionsException.
     */
    class InvalidGeneratorOptionsException extends \UnexpectedValueException
    {
    }

    /**
     * PM \pocketmine\world\generator\GeneratorManagerEntry: registro de un
     * generador (clase, validador de preset, rapidez y spawn opcional).
     */
    final class GeneratorManagerEntry
    {
        public function __construct(
            private string $generatorClass,
            private \Closure $presetValidator,
            private readonly bool $fast,
            private ?\Closure $spawnPositionProvider = null
        ) {
        }

        public function getGeneratorClass(): string
        {
            return $this->generatorClass;
        }

        public function isFast(): bool
        {
            return $this->fast;
        }

        public function validateGeneratorOptions(string $generatorOptions): void
        {
            if (($exception = ($this->presetValidator)($generatorOptions)) !== null) {
                throw $exception;
            }
        }

        public function getSpawnPosition(int $seed): ?\pocketmine\math\Vector3
        {
            return $this->spawnPositionProvider !== null
                ? ($this->spawnPositionProvider)($seed)
                : null;
        }
    }

    /**
     * PM \pocketmine\world\generator\GeneratorManager: registro de generadores
     * y alias.
     *
     * DEGRADACION: SingletonTrait no existe en el puente; se implementa el
     * singleton a mano.
     */
    final class GeneratorManager
    {
        private static ?GeneratorManager $instance = null;

        public static function getInstance(): GeneratorManager
        {
            return self::$instance ??= new self();
        }

        public static function setInstance(?GeneratorManager $instance): void
        {
            self::$instance = $instance;
        }

        /** @var array<string, GeneratorManagerEntry> */
        private array $list = [];

        public function __construct()
        {
            $this->addGenerator(Flat::class, "flat", function (string $preset): ?InvalidGeneratorOptionsException {
                if ($preset === "") {
                    return null;
                }
                try {
                    FlatGeneratorOptions::parsePreset($preset);

                    return null;
                } catch (InvalidGeneratorOptionsException $e) {
                    return $e;
                }
            }, fast: true);
            $this->addGenerator(\pocketmine\world\generator\normal\Normal::class, "normal", fn () => null);
            $this->addAlias("normal", "default");
            $this->addGenerator(\pocketmine\world\generator\hell\Nether::class, "nether", fn () => null);
            $this->addAlias("nether", "hell");
            $this->addGenerator(
                VoidGenerator::class,
                "void",
                fn () => null,
                fast: true,
                spawnPositionProvider: fn (int $seed) => new \pocketmine\math\Vector3(0, -63, 0)
            );
        }

        public function addGenerator(string $class, string $name, \Closure $presetValidator, bool $overwrite = false, bool $fast = false, ?\Closure $spawnPositionProvider = null): void
        {
            if (!is_a($class, Generator::class, true)) {
                throw new \InvalidArgumentException("Class $class is not a Generator");
            }
            $name = strtolower($name);
            if (!$overwrite && isset($this->list[$name])) {
                throw new \InvalidArgumentException("Alias \"$name\" is already assigned");
            }
            $this->list[$name] = new GeneratorManagerEntry($class, $presetValidator, $fast, $spawnPositionProvider);
        }

        public function addAlias(string $name, string $alias): void
        {
            $name = strtolower($name);
            $alias = strtolower($alias);
            if (!isset($this->list[$name])) {
                throw new \InvalidArgumentException("Alias \"$name\" is not assigned");
            }
            if (isset($this->list[$alias])) {
                throw new \InvalidArgumentException("Alias \"$alias\" is already assigned");
            }
            $this->list[$alias] = $this->list[$name];
        }

        /**
         * @return string[]
         */
        public function getGeneratorList(): array
        {
            return array_keys($this->list);
        }

        public function getGenerator(string $name): ?GeneratorManagerEntry
        {
            return $this->list[strtolower($name)] ?? null;
        }

        public function getGeneratorName(string $class): string
        {
            if (!is_a($class, Generator::class, true)) {
                throw new \InvalidArgumentException("Class $class is not a Generator");
            }
            foreach ($this->list as $name => $c) {
                if ($c->getGeneratorClass() === $class) {
                    return $name;
                }
            }

            throw new \InvalidArgumentException("Generator class $class is not registered");
        }
    }

    /**
     * PM \pocketmine\world\generator\FlatGeneratorOptions: parser de presets
     * del generador plano ("2;bedrock,2xdirt,grass;1;decoration").
     */
    final class FlatGeneratorOptions
    {
        public function __construct(
            private array $structure,
            private int $biomeId,
            private array $extraOptions = []
        ) {
        }

        public function getStructure(): array
        {
            return $this->structure;
        }

        public function getBiomeId(): int
        {
            return $this->biomeId;
        }

        public function getExtraOptions(): array
        {
            return $this->extraOptions;
        }

        /**
         * @return array<int, int> estado de bloque por Y
         */
        public static function parseLayers(string $layers): array
        {
            $result = [];
            $split = array_map('\trim', explode(',', $layers, \pocketmine\world\World::Y_MAX - \pocketmine\world\World::Y_MIN));
            $y = 0;
            $itemParser = \pocketmine\item\LegacyStringToItemParser::getInstance();
            foreach ($split as $line) {
                if (preg_match('#^(?:(\d+)[x|*])?(.+)$#', $line, $matches) !== 1) {
                    throw new InvalidGeneratorOptionsException("Invalid preset layer \"$line\"");
                }
                $cnt = $matches[1] !== "" ? (int) $matches[1] : 1;
                try {
                    $b = $itemParser->parse($matches[2])->getBlock();
                } catch (\Throwable $e) {
                    // DEGRADACION: sin LegacyStringToItemParserException en el
                    // puente se captura Throwable y se reenvuelve.
                    throw new InvalidGeneratorOptionsException("Invalid preset layer \"$line\": " . $e->getMessage(), 0, $e);
                }
                for ($cY = $y, $y += $cnt; $cY < $y; ++$cY) {
                    $result[$cY] = $b->getStateId();
                }
            }

            return $result;
        }

        public static function parsePreset(string $presetString): self
        {
            $preset = explode(";", $presetString, 4);
            $blocks = $preset[1] ?? "";
            $biomeId = (int) ($preset[2] ?? \pocketmine\data\bedrock\BiomeIds::PLAINS);
            $optionsString = $preset[3] ?? "";
            $structure = self::parseLayers($blocks);
            $options = [];
            preg_match_all('#(([0-9a-z_]{1,})\(?([0-9a-z_ =:]{0,})\)?),?#', $optionsString, $matches);
            foreach ($matches[2] as $i => $option) {
                $params = true;
                if ($matches[3][$i] !== "") {
                    $params = [];
                    $p = explode(" ", $matches[3][$i], PHP_INT_MAX);
                    foreach ($p as $k) {
                        $k = explode("=", $k, 3);
                        if (isset($k[1])) {
                            $params[$k[0]] = $k[1];
                        }
                    }
                }
                $options[$option] = $params;
            }

            return new self($structure, $biomeId, $options);
        }
    }

    /**
     * PM \pocketmine\world\generator\Gaussian: distribucion normal (Box-Muller)
     * usada por el generador normal para la altura del terreno.
     */
    final class Gaussian
    {
        /** @var array<int, array<int, float>> */
        public array $kernel = [];
        public readonly float $weightSum;
        /** @var array<int, float> */
        public array $kernel1D = [];
        public readonly float $weightSum1D;

        public function __construct(public int $smoothSize)
        {
            $bellSize = 1 / $this->smoothSize;
            $bellHeight = 2 * $this->smoothSize;
            for ($sx = -$this->smoothSize; $sx <= $this->smoothSize; ++$sx) {
                $bx = $bellSize * $sx;
                $this->kernel1D[$sx + $this->smoothSize] = sqrt($bellHeight) * exp(-($bx * $bx) / 2);
                $this->kernel[$sx + $this->smoothSize] = [];
                for ($sz = -$this->smoothSize; $sz <= $this->smoothSize; ++$sz) {
                    $bz = $bellSize * $sz;
                    $this->kernel[$sx + $this->smoothSize][$sz + $this->smoothSize] = $bellHeight * exp(-($bx * $bx + $bz * $bz) / 2);
                }
            }
            $this->weightSum1D = array_sum($this->kernel1D);
            $this->weightSum = $this->weightSum1D ** 2;
        }
    }

    /**
     * PM \pocketmine\world\generator\Flat: generador plano.
     *
     * DEGRADACION: el puente no permite crear SubChunk sueltos ni reemplazar
     * los de un Chunk, asi que las capas se escriben bloque a bloque.
     */
    class Flat extends Generator
    {
        private \pocketmine\world\format\Chunk $chunk;
        /** @var \pocketmine\world\generator\populator\Populator[] */
        private array $populators = [];
        private FlatGeneratorOptions $options;

        public function __construct(int $seed, string $preset)
        {
            parent::__construct($seed, $preset !== "" ? $preset : "2;bedrock,2xdirt,grass;1;");
            $this->options = FlatGeneratorOptions::parsePreset($this->preset);
            if (isset($this->options->getExtraOptions()["decoration"])) {
                $ores = new \pocketmine\world\generator\populator\Ore();
                $stone = \pocketmine\block\VanillaBlocks::STONE();
                $ores->setOreTypes([
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::COAL_ORE(), $stone, 20, 16, 0, 128),
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::IRON_ORE(), $stone, 20, 8, 0, 64),
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::REDSTONE_ORE(), $stone, 8, 7, 0, 16),
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::LAPIS_LAZULI_ORE(), $stone, 1, 6, 0, 32),
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::GOLD_ORE(), $stone, 2, 8, 0, 32),
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::DIAMOND_ORE(), $stone, 1, 7, 0, 16),
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::DIRT(), $stone, 20, 32, 0, 128),
                    new \pocketmine\world\generator\object\OreType(\pocketmine\block\VanillaBlocks::GRAVEL(), $stone, 10, 16, 0, 128)
                ]);
                $this->populators[] = $ores;
            }
            $this->generateBaseChunk();
        }

        protected function generateBaseChunk(): void
        {
            $this->chunk = new \pocketmine\world\format\Chunk("", 24);
            $biomeId = $this->options->getBiomeId();
            for ($subChunkY = \pocketmine\world\format\Chunk::MIN_SUBCHUNK_INDEX; $subChunkY <= \pocketmine\world\format\Chunk::MAX_SUBCHUNK_INDEX; ++$subChunkY) {
                $baseY = $subChunkY << 4;
                for ($x = 0; $x < 16; ++$x) {
                    for ($z = 0; $z < 16; ++$z) {
                        for ($y = 0; $y < 16; ++$y) {
                            $this->chunk->setBiomeId($x, $baseY + $y, $z, $biomeId);
                        }
                    }
                }
            }

            foreach ($this->options->getStructure() as $y => $id) {
                if ($y < \pocketmine\world\World::Y_MIN || $y >= \pocketmine\world\World::Y_MAX) {
                    continue;
                }
                for ($x = 0; $x < 16; ++$x) {
                    for ($z = 0; $z < 16; ++$z) {
                        $this->chunk->setBlockStateId($x, $y, $z, $id);
                    }
                }
            }
        }

        public function generateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
            $world->setChunk($chunkX, $chunkZ, clone $this->chunk);
        }

        public function populateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
            $this->random->setSeed(0xdeadbeef ^ ($chunkX << 8) ^ $chunkZ ^ $this->seed);
            foreach ($this->populators as $populator) {
                $populator->populate($world, $chunkX, $chunkZ, $this->random);
            }
        }
    }

    /**
     * PM \pocketmine\world\generator\VoidGenerator: mundo vacio con una
     * plataforma de piedra centrada en 0,0.
     */
    class VoidGenerator extends Generator
    {
        public function __construct(int $seed, string $preset)
        {
            parent::__construct($seed, $preset);
        }

        public function generateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
            $chunk = new \pocketmine\world\format\Chunk("", 24);
            $biomeId = \pocketmine\data\bedrock\BiomeIds::PLAINS;
            for ($subChunkY = \pocketmine\world\format\Chunk::MIN_SUBCHUNK_INDEX; $subChunkY <= \pocketmine\world\format\Chunk::MAX_SUBCHUNK_INDEX; ++$subChunkY) {
                $baseY = $subChunkY << 4;
                for ($x = 0; $x < 16; ++$x) {
                    for ($z = 0; $z < 16; ++$z) {
                        for ($y = 0; $y < 16; ++$y) {
                            $chunk->setBiomeId($x, $baseY + $y, $z, $biomeId);
                        }
                    }
                }
            }

            $stoneState = \pocketmine\block\VanillaBlocks::STONE()->getStateId();
            $cobbleState = \pocketmine\block\VanillaBlocks::COBBLESTONE()->getStateId();
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $worldX = ($chunkX * 16) + $x;
                    $worldZ = ($chunkZ * 16) + $z;
                    if ($worldX >= -16 && $worldX <= 16 && $worldZ >= -16 && $worldZ <= 16) {
                        $chunk->setBlockStateId($x, -64, $z, ($worldX === 0 && $worldZ === 0) ? $cobbleState : $stoneState);
                    }
                }
            }
            $world->setChunk($chunkX, $chunkZ, $chunk);
        }

        public function populateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
        }
    }
}


namespace pocketmine\world\generator {

    use pocketmine\scheduler\AsyncTask;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\io\FastChunkSerializer;
    use pocketmine\world\generator\executor\ThreadLocalGeneratorContext;
    use pocketmine\world\SimpleChunkManager;

    /**
     * PM \pocketmine\world\generator\PopulationUtils: helpers para poblar un
     * chunk junto a sus vecinos durante la generacion.
     */
    final class PopulationUtils
    {
        private static function setOrGenerateChunk(
            SimpleChunkManager $manager,
            Generator $generator,
            int $chunkX,
            int $chunkZ,
            ?Chunk $chunk
        ): Chunk {
            $manager->setChunk($chunkX, $chunkZ, $chunk ?? new Chunk("", 24));
            if ($chunk === null) {
                $generator->generateChunk($manager, $chunkX, $chunkZ);
                $chunk = $manager->getChunk($chunkX, $chunkZ);
                if ($chunk === null) {
                    throw new \InvalidArgumentException("Chunk $chunkX $chunkZ should exist after generation");
                }
            }

            return $chunk;
        }

        /**
         * @param array<int, Chunk|null> $adjacentChunks
         * @return array{Chunk, array<int, Chunk>}
         */
        public static function populateChunkWithAdjacents(
            int $minY,
            int $maxY,
            Generator $generator,
            int $chunkX,
            int $chunkZ,
            ?Chunk $centerChunk,
            array $adjacentChunks
        ): array {
            $manager = new SimpleChunkManager($minY, $maxY);
            self::setOrGenerateChunk($manager, $generator, $chunkX, $chunkZ, $centerChunk);
            $resultChunks = [];
            foreach ($adjacentChunks as $relativeChunkHash => $c) {
                // DEGRADACION: World::getXZ() no existe en el puente; se
                // descodifica el hash de chunk con la misma formula.
                $relativeX = $relativeChunkHash >> 32;
                $relativeZ = $relativeChunkHash & 0xFFFFFFFF;
                if ($relativeZ >= 0x80000000) {
                    $relativeZ -= 0x100000000;
                }
                $resultChunks[$relativeChunkHash] = self::setOrGenerateChunk($manager, $generator, $chunkX + $relativeX, $chunkZ + $relativeZ, $c);
            }
            $generator->populateChunk($manager, $chunkX, $chunkZ);
            $centerChunk = $manager->getChunk($chunkX, $chunkZ);
            if ($centerChunk === null) {
                throw new \InvalidArgumentException("Center chunk should exist after population");
            }
            $centerChunk->setPopulated();

            return [$centerChunk, $resultChunks];
        }
    }

    /**
     * PM \pocketmine\world\generator\PopulationTask: tarea asincrona que
     * genera y popula un chunk y sus vecinos en un worker.
     *
     * DEGRADACION: igbinary no es obligatorio en el puente, se usa
     * serialize()/unserialize(). Tampoco existe Chunk::isTerrainDirty(), asi
     * que todos los chunks vecinos se devuelven serializados.
     */
    class PopulationTask extends AsyncTask
    {
        private const TLS_KEY_ON_COMPLETION = "onCompletion";

        private ?string $chunk;
        private string $adjacentChunks;

        /**
         * @param array<int, Chunk|null> $adjacentChunks
         */
        public function __construct(
            private int $worldId,
            private int $chunkX,
            private int $chunkZ,
            ?Chunk $chunk,
            array $adjacentChunks,
            \Closure $onCompletion
        ) {
            $this->chunk = $chunk !== null ? FastChunkSerializer::serializeTerrain($chunk) : null;
            $this->adjacentChunks = serialize(array_map(
                fn (?Chunk $c) => $c !== null ? FastChunkSerializer::serializeTerrain($c) : null,
                $adjacentChunks
            ));
            $this->storeLocal(self::TLS_KEY_ON_COMPLETION, $onCompletion);
        }

        public function onRun(): void
        {
            $context = ThreadLocalGeneratorContext::fetch($this->worldId);
            if ($context === null) {
                throw new \InvalidArgumentException("Generator context should have been initialized before any PopulationTask execution");
            }
            $chunk = $this->chunk !== null ? FastChunkSerializer::deserializeTerrain($this->chunk) : null;
            $serialChunks = unserialize($this->adjacentChunks);
            $chunks = array_map(
                function (?string $serialized): ?Chunk {
                    return $serialized !== null ? FastChunkSerializer::deserializeTerrain($serialized) : null;
                },
                $serialChunks
            );
            [$chunk, $chunks] = PopulationUtils::populateChunkWithAdjacents(
                $context->getWorldMinY(),
                $context->getWorldMaxY(),
                $context->getGenerator(),
                $this->chunkX,
                $this->chunkZ,
                $chunk,
                $chunks
            );
            $this->chunk = FastChunkSerializer::serializeTerrain($chunk);
            $serialChunks = [];
            foreach ($chunks as $relativeChunkHash => $c) {
                $serialChunks[$relativeChunkHash] = FastChunkSerializer::serializeTerrain($c);
            }
            $this->adjacentChunks = serialize($serialChunks);
        }

        public function onCompletion(): void
        {
            $onCompletion = $this->fetchLocal(self::TLS_KEY_ON_COMPLETION);
            if ($this->chunk === null) {
                throw new \InvalidArgumentException("Center chunk should never be null");
            }
            $chunk = FastChunkSerializer::deserializeTerrain($this->chunk);
            $adjacentChunks = [];
            foreach (unserialize($this->adjacentChunks) as $relativeChunkHash => $c) {
                if ($c !== null) {
                    $adjacentChunks[$relativeChunkHash] = FastChunkSerializer::deserializeTerrain($c);
                }
            }
            $onCompletion($chunk, $adjacentChunks);
        }
    }
}

namespace pocketmine\world\generator\noise {

    /**
     * PM \pocketmine\world\generator\noise\Noise: base del ruido Perlin/Simplex
     * con octavas, persistencia y expansion.
     *
     * DEGRADACION: se reimplementa el muestreo con interpolacion trilineal
     * propia; los valores no son identicos bit a bit a PM5, pero la API y la
     * forma del terreno son equivalentes.
     */
    abstract class Noise
    {
        /** @var int[] */
        protected array $perm = [];

        /**
         * Interpolacion lineal entre $q0 y $q1, como en PM5 Noise.
         */
        public static function linearLerp($x, $x1, $x2, $q0, $q1)
        {
            return (($x2 - $x) / ($x2 - $x1)) * $q0 + (($x - $x1) / ($x2 - $x1)) * $q1;
        }

        /**
         * Interpolacion bilineal, como en PM5 Noise.
         */
        public static function bilinearLerp($x, $y, $q00, $q01, $q10, $q11, $x1, $x2, $y1, $y2)
        {
            $dx1 = (($x2 - $x) / ($x2 - $x1));
            $dx2 = (($x - $x1) / ($x2 - $x1));

            return (($y2 - $y) / ($y2 - $y1)) * (
                $dx1 * $q00 + $dx2 * $q10
            ) + (($y - $y1) / ($y2 - $y1)) * (
                $dx1 * $q01 + $dx2 * $q11
            );
        }

        /**
         * Interpolacion trilineal, como en PM5 Noise.
         */
        public static function trilinearLerp($x, $y, $z, $q000, $q001, $q010, $q011, $q100, $q101, $q110, $q111, $x1, $x2, $y1, $y2, $z1, $z2)
        {
            $dx1 = (($x2 - $x) / ($x2 - $x1));
            $dx2 = (($x - $x1) / ($x2 - $x1));
            $dy1 = (($y2 - $y) / ($y2 - $y1));
            $dy2 = (($y - $y1) / ($y2 - $y1));

            return (($z2 - $z) / ($z2 - $z1)) * (
                $dy1 * (
                    $dx1 * $q000 + $dx2 * $q100
                ) + $dy2 * (
                    $dx1 * $q001 + $dx2 * $q101
                )
            ) + (($z - $z1) / ($z2 - $z1)) * (
                $dy1 * (
                    $dx1 * $q010 + $dx2 * $q110
                ) + $dy2 * (
                    $dx1 * $q011 + $dx2 * $q111
                )
            );
        }

        public function __construct(
            protected int $octaves,
            protected float $persistence,
            protected float $expansion
        ) {
        }

        abstract public function getNoise2D($x, $z);

        abstract public function getNoise3D($x, $y, $z);

        /**
         * Suma las octavas de getNoise2D() escalando la entrada por expansion;
         * divide por la amplitud total solo si $normalized === true (PM5).
         */
        public function noise2D($x, $z, $normalized = false)
        {
            $result = 0;
            $amp = 1;
            $freq = 1;
            $max = 0;

            $x *= $this->expansion;
            $z *= $this->expansion;

            for ($i = 0; $i < $this->octaves; ++$i) {
                $result += $this->getNoise2D($x * $freq, $z * $freq) * $amp;
                $max += $amp;
                $freq *= 2;
                $amp *= $this->persistence;
            }

            if ($normalized === true) {
                $result /= $max;
            }

            return $result;
        }

        /**
         * Suma las octavas de getNoise3D() escalando la entrada por expansion;
         * divide por la amplitud total solo si $normalized === true (PM5).
         */
        public function noise3D($x, $y, $z, $normalized = false)
        {
            $result = 0;
            $amp = 1;
            $freq = 1;
            $max = 0;

            $x *= $this->expansion;
            $y *= $this->expansion;
            $z *= $this->expansion;

            for ($i = 0; $i < $this->octaves; ++$i) {
                $result += $this->getNoise3D($x * $freq, $y * $freq, $z * $freq) * $amp;
                $max += $amp;
                $freq *= 2;
                $amp *= $this->persistence;
            }

            if ($normalized === true) {
                $result /= $max;
            }

            return $result;
        }

        protected function noise1D(float $x): float
        {
            return $this->noise2D($x, 0);
        }

        private static function lerp(float $t, float $a, float $b): float
        {
            return $a + $t * ($b - $a);
        }

        /**
         * @return float[]
         */
        public function getFastNoise1D(int $xSize, int $xSamplingRate, float $xOffset): array
        {
            $xSamplingRate = max(1, $xSamplingRate);
            $result = [];
            for ($x = 0; $x < $xSize; ++$x) {
                $result[$x] = $this->noise2D(($x + $xOffset) * $xSamplingRate, 0.0);
            }

            return $result;
        }

        /**
         * @return array<int, array<int, float>> [x][z]
         */
        public function getFastNoise2D(int $xSize, int $zSize, int $xSamplingRate, int $zSamplingRate, float $xOffset, float $zOffset): array
        {
            $xSamplingRate = max(1, $xSamplingRate);
            $zSamplingRate = max(1, $zSamplingRate);
            $result = [];
            for ($x = 0; $x < $xSize; ++$x) {
                $row = [];
                for ($z = 0; $z < $zSize; ++$z) {
                    $row[$z] = $this->noise2D(($x + $xOffset) * $xSamplingRate, ($z + $zOffset) * $zSamplingRate);
                }
                $result[$x] = $row;
            }

            return $result;
        }

        /**
         * @return array<int, array<int, array<int, float>>> [x][z][y]
         */
        public function getFastNoise3D(
            int $xSize,
            int $ySize,
            int $zSize,
            int $xSamplingRate,
            int $ySamplingRate,
            int $zSamplingRate,
            float $xOffset,
            float $yOffset,
            float $zOffset
        ): array {
            $xSamplingRate = max(1, $xSamplingRate);
            $ySamplingRate = max(1, $ySamplingRate);
            $zSamplingRate = max(1, $zSamplingRate);
            $result = [];
            for ($x = 0; $x < $xSize; ++$x) {
                $row = [];
                for ($z = 0; $z < $zSize; ++$z) {
                    $column = [];
                    for ($y = 0; $y < $ySize; ++$y) {
                        $column[$y] = $this->noise3D(
                            ($x + $xOffset) * $xSamplingRate,
                            ($y + $yOffset) * $ySamplingRate,
                            ($z + $zOffset) * $zSamplingRate,
                            true
                        );
                    }
                    $row[$z] = $column;
                }
                $result[$x] = $row;
            }

            return $result;
        }
    }
}

namespace pocketmine\world\generator\noise {

    use pocketmine\utils\Random;

    /**
     * PM \pocketmine\world\generator\noise\Simplex: ruido Simplex 2D/3D con
     * octavas. Implementacion propia del algoritmo de Stefan Gustavson.
     */
    class Simplex extends Noise
    {
        private const GRAD3 = [
            [1, 1, 0], [-1, 1, 0], [1, -1, 0], [-1, -1, 0],
            [1, 0, 1], [-1, 0, 1], [1, 0, -1], [-1, 0, -1],
            [0, 1, 1], [0, -1, 1], [0, 1, -1], [0, -1, -1]
        ];

        /** @var int[] */
        protected array $perm;

        public function __construct(Random $random, int $octaves, float $persistence, float $expansion)
        {
            parent::__construct($octaves, $persistence, $expansion);
            $p = range(0, 255);
            // Random::shuffleArray() no existe en el puente: Fisher-Yates.
            for ($i = 255; $i > 0; --$i) {
                $j = $random->nextRange(0, $i);
                [$p[$i], $p[$j]] = [$p[$j], $p[$i]];
            }
            $this->perm = array_merge($p, $p);
        }

        private static function dot3(array $g, float $x, float $y, float $z): float
        {
            return $g[0] * $x + $g[1] * $y + $g[2] * $z;
        }

        public function getNoise3D($x, $y, $z)
        {
            // Una sola octava: el bucle de octavas vive en Noise::noise3D().
            return $this->single3D($x, $y, $z);
        }

        private function single3D(float $x, float $y, float $z): float
        {
            $f3 = 1.0 / 3.0;
            $g3 = 1.0 / 6.0;
            $s = ($x + $y + $z) * $f3;
            $i = (int) floor($x + $s);
            $j = (int) floor($y + $s);
            $k = (int) floor($z + $s);
            $t = ($i + $j + $k) * $g3;
            $x0 = $x - ($i - $t);
            $y0 = $y - ($j - $t);
            $z0 = $z - ($k - $t);

            if ($x0 >= $y0) {
                if ($y0 >= $z0) {
                    $i1 = 1; $j1 = 0; $k1 = 0; $i2 = 1; $j2 = 1; $k2 = 0;
                } elseif ($x0 >= $z0) {
                    $i1 = 1; $j1 = 0; $k1 = 0; $i2 = 1; $j2 = 0; $k2 = 1;
                } else {
                    $i1 = 0; $j1 = 0; $k1 = 1; $i2 = 1; $j2 = 0; $k2 = 1;
                }
            } else {
                if ($y0 < $z0) {
                    $i1 = 0; $j1 = 0; $k1 = 1; $i2 = 0; $j2 = 1; $k2 = 1;
                } elseif ($x0 < $z0) {
                    $i1 = 0; $j1 = 1; $k1 = 0; $i2 = 0; $j2 = 1; $k2 = 1;
                } else {
                    $i1 = 0; $j1 = 1; $k1 = 0; $i2 = 1; $j2 = 1; $k2 = 0;
                }
            }

            $x1 = $x0 - $i1 + $g3;
            $y1 = $y0 - $j1 + $g3;
            $z1 = $z0 - $k1 + $g3;
            $x2 = $x0 - $i2 + 2 * $g3;
            $y2 = $y0 - $j2 + 2 * $g3;
            $z2 = $z0 - $k2 + 2 * $g3;
            $x3 = $x0 - 1 + 3 * $g3;
            $y3 = $y0 - 1 + 3 * $g3;
            $z3 = $z0 - 1 + 3 * $g3;

            $ii = $i & 255;
            $jj = $j & 255;
            $kk = $k & 255;
            $gi0 = $this->perm[$ii + $this->perm[$jj + $this->perm[$kk]]] % 12;
            $gi1 = $this->perm[$ii + $i1 + $this->perm[$jj + $j1 + $this->perm[$kk + $k1]]] % 12;
            $gi2 = $this->perm[$ii + $i2 + $this->perm[$jj + $j2 + $this->perm[$kk + $k2]]] % 12;
            $gi3 = $this->perm[$ii + 1 + $this->perm[$jj + 1 + $this->perm[$kk + 1]]] % 12;

            $n = 0.0;
            foreach ([[$gi0, $x0, $y0, $z0], [$gi1, $x1, $y1, $z1], [$gi2, $x2, $y2, $z2], [$gi3, $x3, $y3, $z3]] as [$gi, $dx, $dy, $dz]) {
                $t = 0.6 - $dx * $dx - $dy * $dy - $dz * $dz;
                if ($t > 0) {
                    $t *= $t;
                    $n += $t * $t * self::dot3(self::GRAD3[$gi], $dx, $dy, $dz);
                }
            }

            return 32.0 * $n;
        }

        public function getNoise2D($x, $z)
        {
            // Una sola octava: el bucle de octavas vive en Noise::noise2D().
            return $this->single2D($x, $z);
        }

        private function single2D(float $x, float $z): float
        {
            $f2 = 0.5 * (sqrt(3.0) - 1.0);
            $g2 = (3.0 - sqrt(3.0)) / 6.0;
            $s = ($x + $z) * $f2;
            $i = (int) floor($x + $s);
            $j = (int) floor($z + $s);
            $t = ($i + $j) * $g2;
            $x0 = $x - ($i - $t);
            $z0 = $z - ($j - $t);
            [$i1, $j1] = $x0 > $z0 ? [1, 0] : [0, 1];
            $x1 = $x0 - $i1 + $g2;
            $z1 = $z0 - $j1 + $g2;
            $x2 = $x0 - 1 + 2 * $g2;
            $z2 = $z0 - 1 + 2 * $g2;
            $ii = $i & 255;
            $jj = $j & 255;
            $gi0 = $this->perm[$ii + $this->perm[$jj]] % 12;
            $gi1 = $this->perm[$ii + $i1 + $this->perm[$jj + $j1]] % 12;
            $gi2 = $this->perm[$ii + 1 + $this->perm[$jj + 1]] % 12;

            $n = 0.0;
            foreach ([[$gi0, $x0, $z0], [$gi1, $x1, $z1], [$gi2, $x2, $z2]] as [$gi, $dx, $dz]) {
                $t = 0.5 - $dx * $dx - $dz * $dz;
                if ($t > 0) {
                    $t *= $t;
                    $n += $t * $t * (self::GRAD3[$gi][0] * $dx + self::GRAD3[$gi][2] * $dz);
                }
            }

            return 70.0 * $n;
        }
    }
}

namespace pocketmine\world\generator\biome {

    use pocketmine\utils\Random;
    use pocketmine\world\biome\Biome;
    use pocketmine\world\biome\BiomeRegistry;
    use pocketmine\world\biome\UnknownBiome;
    use pocketmine\world\generator\noise\Simplex;

    /**
     * PM \pocketmine\world\generator\biome\BiomeSelector: selector de bioma por
     * temperatura/humedad con una tabla precalculada de 64x64.
     */
    abstract class BiomeSelector
    {
        private Simplex $temperature;
        private Simplex $rainfall;
        private \SplFixedArray $map;

        public function __construct(Random $random)
        {
            $this->temperature = new Simplex($random, 2, 1 / 16, 1 / 512);
            $this->rainfall = new Simplex($random, 2, 1 / 16, 1 / 512);
            $this->map = new \SplFixedArray(64 * 64);
            $this->recalculate();
        }

        abstract protected function lookup(float $temperature, float $rainfall): int;

        public function recalculate(): void
        {
            $this->map = new \SplFixedArray(64 * 64);
            $biomeRegistry = BiomeRegistry::getInstance();
            for ($i = 0; $i < 64; ++$i) {
                for ($j = 0; $j < 64; ++$j) {
                    $biome = $biomeRegistry->getBiome($this->lookup($i / 63, $j / 63));
                    if ($biome instanceof UnknownBiome) {
                        throw new \RuntimeException("Unknown biome returned by selector with ID " . $biome->getId());
                    }
                    $this->map[$i + ($j << 6)] = $biome;
                }
            }
        }

        public function getTemperature(float $x, float $z): float
        {
            return ($this->temperature->noise2D($x, $z) + 1) / 2;
        }

        public function getRainfall(float $x, float $z): float
        {
            return ($this->rainfall->noise2D($x, $z) + 1) / 2;
        }

        public function pickBiome(float $x, float $z): Biome
        {
            $temperature = (int) ($this->getTemperature($x, $z) * 63);
            $rainfall = (int) ($this->getRainfall($x, $z) * 63);

            return $this->map[$temperature + ($rainfall << 6)];
        }
    }
}


namespace pocketmine\world\generator\executor {

    use pocketmine\world\format\Chunk;

    /**
     * PM \pocketmine\world\generator\executor\GeneratorExecutor: contrato de
     * los ejecutores de poblacion (sincrono o asincrono).
     */
    interface GeneratorExecutor
    {
        /**
         * @param array<int, Chunk|null> $adjacentChunks
         */
        public function populate(int $chunkX, int $chunkZ, ?Chunk $centerChunk, array $adjacentChunks, \Closure $onCompletion): void;

        public function shutdown(): void;
    }
}

namespace pocketmine\world\generator\executor {

    use pmmp\thread\ThreadSafe;
    use pocketmine\world\generator\Generator;

    /**
     * PM \pocketmine\world\generator\executor\GeneratorExecutorSetupParameters:
     * parametros inmutables compartidos con los workers.
     */
    final class GeneratorExecutorSetupParameters extends ThreadSafe
    {
        public function __construct(
            public readonly int $worldMinY,
            public readonly int $worldMaxY,
            public readonly int $generatorSeed,
            public readonly string $generatorClass,
            public readonly string $generatorSettings
        ) {
        }

        public function createGenerator(): Generator
        {
            $class = $this->generatorClass;

            return new $class($this->generatorSeed, $this->generatorSettings);
        }
    }
}

namespace pocketmine\world\generator\executor {

    use pocketmine\world\generator\Generator;

    /**
     * PM \pocketmine\world\generator\executor\ThreadLocalGeneratorContext:
     * generador activo por hilo/worker, indexado por id de mundo.
     */
    final class ThreadLocalGeneratorContext
    {
        /** @var array<int, self> */
        private static array $contexts = [];

        public static function register(self $context, int $worldId): void
        {
            self::$contexts[$worldId] = $context;
        }

        public static function unregister(int $worldId): void
        {
            unset(self::$contexts[$worldId]);
        }

        public static function fetch(int $worldId): ?self
        {
            return self::$contexts[$worldId] ?? null;
        }

        public function __construct(
            private Generator $generator,
            private int $worldMinY,
            private int $worldMaxY
        ) {
        }

        public function getGenerator(): Generator
        {
            return $this->generator;
        }

        public function getWorldMinY(): int
        {
            return $this->worldMinY;
        }

        public function getWorldMaxY(): int
        {
            return $this->worldMaxY;
        }
    }
}

namespace pocketmine\world\generator\executor {

    use pocketmine\world\format\Chunk;
    use pocketmine\world\generator\Generator;
    use pocketmine\world\generator\PopulationUtils;

    /**
     * PM \pocketmine\world\generator\executor\SyncGeneratorExecutor: ejecuta
     * la poblacion en el hilo principal.
     */
    final class SyncGeneratorExecutor implements GeneratorExecutor
    {
        private readonly Generator $generator;
        private readonly int $worldMinY;
        private readonly int $worldMaxY;

        public function __construct(GeneratorExecutorSetupParameters $setupParameters)
        {
            $this->generator = $setupParameters->createGenerator();
            $this->worldMinY = $setupParameters->worldMinY;
            $this->worldMaxY = $setupParameters->worldMaxY;
        }

        public function populate(int $chunkX, int $chunkZ, ?Chunk $centerChunk, array $adjacentChunks, \Closure $onCompletion): void
        {
            [$centerChunk, $adjacentChunks] = PopulationUtils::populateChunkWithAdjacents(
                $this->worldMinY,
                $this->worldMaxY,
                $this->generator,
                $chunkX,
                $chunkZ,
                $centerChunk,
                $adjacentChunks
            );
            $onCompletion($centerChunk, $adjacentChunks);
        }

        public function shutdown(): void
        {
        }
    }
}

namespace pocketmine\world\generator\executor {

    use pocketmine\scheduler\AsyncPool;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\generator\PopulationTask;

    /**
     * PM \pocketmine\world\generator\executor\AsyncGeneratorExecutor: reparte
     * la poblacion entre los workers del AsyncPool, registrando el generador
     * en cada worker que lo necesite.
     *
     * DEGRADACION: PrefixedLogger no existe en el puente; el prefijo se anade
     * al mensaje.
     */
    final class AsyncGeneratorExecutor implements GeneratorExecutor
    {
        private static int $nextAsyncContextId = 1;

        private readonly \Logger $logger;
        private readonly \Closure $workerStartHook;
        private readonly int $asyncContextId;
        /** @var array<int, true> */
        private array $generatorRegisteredWorkers = [];

        public function __construct(
            \Logger $logger,
            private readonly AsyncPool $workerPool,
            private readonly GeneratorExecutorSetupParameters $setupParameters,
            ?int $asyncContextId = null
        ) {
            $this->logger = $logger;
            $this->asyncContextId = $asyncContextId ?? self::$nextAsyncContextId++;
            $this->workerStartHook = function (int $workerId): void {
                if (array_key_exists($workerId, $this->generatorRegisteredWorkers)) {
                    $this->logger->debug("[AsyncGeneratorExecutor] Worker $workerId with previously registered generator restarted, flagging as unregistered");
                    unset($this->generatorRegisteredWorkers[$workerId]);
                }
            };
            $this->workerPool->addWorkerStartHook($this->workerStartHook);
        }

        private function registerGeneratorToWorker(int $worker): void
        {
            $this->logger->debug("[AsyncGeneratorExecutor] Registering generator on worker $worker");
            $this->workerPool->submitTaskToWorker(new AsyncGeneratorRegisterTask($this->setupParameters, $this->asyncContextId), $worker);
            $this->generatorRegisteredWorkers[$worker] = true;
        }

        private function unregisterGenerator(): void
        {
            foreach ($this->workerPool->getRunningWorkers() as $i) {
                if (isset($this->generatorRegisteredWorkers[$i])) {
                    $this->workerPool->submitTaskToWorker(new AsyncGeneratorUnregisterTask($this->asyncContextId), $i);
                }
            }
            $this->generatorRegisteredWorkers = [];
        }

        public function populate(int $chunkX, int $chunkZ, ?Chunk $centerChunk, array $adjacentChunks, \Closure $onCompletion): void
        {
            $task = new PopulationTask(
                $this->asyncContextId,
                $chunkX,
                $chunkZ,
                $centerChunk,
                $adjacentChunks,
                $onCompletion
            );
            $workerId = $this->workerPool->selectWorker();
            $running = $this->workerPool->getRunningWorkers();
            if (!isset($running[$workerId]) && isset($this->generatorRegisteredWorkers[$workerId])) {
                $this->logger->debug("[AsyncGeneratorExecutor] Selected worker $workerId previously had generator registered, but is now offline");
                unset($this->generatorRegisteredWorkers[$workerId]);
            }
            if (!isset($this->generatorRegisteredWorkers[$workerId])) {
                $this->registerGeneratorToWorker($workerId);
            }
            $this->workerPool->submitTaskToWorker($task, $workerId);
        }

        public function shutdown(): void
        {
            $this->unregisterGenerator();
            $this->workerPool->removeWorkerStartHook($this->workerStartHook);
        }
    }
}

namespace pocketmine\world\generator\executor {

    use pocketmine\scheduler\AsyncTask;

    /**
     * PM \pocketmine\world\generator\executor\AsyncGeneratorRegisterTask:
     * instancia el generador dentro del worker.
     */
    class AsyncGeneratorRegisterTask extends AsyncTask
    {
        public function __construct(
            private readonly GeneratorExecutorSetupParameters $setupParameters,
            private readonly int $contextId
        ) {
        }

        public function onRun(): void
        {
            $setupParameters = $this->setupParameters;
            $generator = $setupParameters->createGenerator();
            ThreadLocalGeneratorContext::register(
                new ThreadLocalGeneratorContext($generator, $setupParameters->worldMinY, $setupParameters->worldMaxY),
                $this->contextId
            );
        }
    }

    /**
     * PM \pocketmine\world\generator\executor\AsyncGeneratorUnregisterTask:
     * libera el contexto del worker.
     */
    class AsyncGeneratorUnregisterTask extends AsyncTask
    {
        public function __construct(
            private readonly int $contextId
        ) {
        }

        public function onRun(): void
        {
            ThreadLocalGeneratorContext::unregister($this->contextId);
        }
    }
}


namespace pocketmine\world\generator\hell {

    use pocketmine\block\VanillaBlocks;
    use pocketmine\data\bedrock\BiomeIds;
    use pocketmine\world\biome\BiomeRegistry;
    use pocketmine\world\ChunkManager;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\generator\Generator;
    use pocketmine\world\generator\noise\Simplex;
    use pocketmine\world\generator\object\OreType;
    use pocketmine\world\generator\populator\Ore;
    use pocketmine\world\World;

    /**
     * PM \pocketmine\world\generator\hell\Nether: generador del Nether.
     *
     * DEGRADACION: el chunk debe existir de antemano (igual que en PM5) y se
     * escribe bloque a bloque; no hay SubChunk nativo que reemplazar.
     */
    class Nether extends Generator
    {
        private int $waterHeight = 32;
        private int $emptyHeight = 64;
        private int $emptyAmplitude = 1;
        private float $density = 0.5;
        /** @var \pocketmine\world\generator\populator\Populator[] */
        private array $populators = [];
        /** @var \pocketmine\world\generator\populator\Populator[] */
        private array $generationPopulators = [];
        private Simplex $noiseBase;

        public function __construct(int $seed, string $preset)
        {
            parent::__construct($seed, $preset);
            $this->noiseBase = new Simplex($this->random, 4, 1 / 4, 1 / 64);
            $this->random->setSeed($this->seed);
            $ores = new Ore();
            $ores->setOreTypes([
                new OreType(VanillaBlocks::NETHER_QUARTZ_ORE(), VanillaBlocks::NETHERRACK(), 16, 14, 10, 117)
            ]);
            $this->populators[] = $ores;
        }

        public function generateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
            $this->random->setSeed(0xdeadbeef ^ ($chunkX << 8) ^ $chunkZ ^ $this->seed);
            $noise = $this->noiseBase->getFastNoise3D(16, 128, 16, 4, 8, 4, $chunkX * 16, 0, $chunkZ * 16);
            $chunk = $world->getChunk($chunkX, $chunkZ) ?? throw new \InvalidArgumentException("Chunk $chunkX $chunkZ does not yet exist");
            $bedrock = VanillaBlocks::BEDROCK()->getStateId();
            $netherrack = VanillaBlocks::NETHERRACK()->getStateId();
            $stillLava = VanillaBlocks::LAVA()->getStateId();
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    for ($y = World::Y_MIN; $y < World::Y_MAX; $y++) {
                        $chunk->setBiomeId($x, $y, $z, BiomeIds::HELL);
                    }
                    for ($y = 0; $y < 128; ++$y) {
                        if ($y === 0 || $y === 127) {
                            $chunk->setBlockStateId($x, $y, $z, $bedrock);
                            continue;
                        }
                        $noiseValue = (abs($this->emptyHeight - $y) / $this->emptyHeight) * $this->emptyAmplitude - $noise[$x][$z][$y];
                        $noiseValue -= 1 - $this->density;
                        if ($noiseValue > 0) {
                            $chunk->setBlockStateId($x, $y, $z, $netherrack);
                        } elseif ($y <= $this->waterHeight) {
                            $chunk->setBlockStateId($x, $y, $z, $stillLava);
                        }
                    }
                }
            }
            foreach ($this->generationPopulators as $populator) {
                $populator->populate($world, $chunkX, $chunkZ, $this->random);
            }
        }

        public function populateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
            $this->random->setSeed(0xdeadbeef ^ ($chunkX << 8) ^ $chunkZ ^ $this->seed);
            foreach ($this->populators as $populator) {
                $populator->populate($world, $chunkX, $chunkZ, $this->random);
            }
            $chunk = $world->getChunk($chunkX, $chunkZ);
            if ($chunk === null) {
                return;
            }
            $biome = BiomeRegistry::getInstance()->getBiome($chunk->getBiomeId(7, 7, 7));
            $biome->populateChunk($world, $chunkX, $chunkZ, $this->random);
        }
    }
}

namespace pocketmine\world\generator\normal {

    use pocketmine\block\VanillaBlocks;
    use pocketmine\data\bedrock\BiomeIds;
    use pocketmine\world\biome\Biome;
    use pocketmine\world\biome\BiomeRegistry;
    use pocketmine\world\ChunkManager;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\generator\biome\BiomeSelector;
    use pocketmine\world\generator\Gaussian;
    use pocketmine\world\generator\Generator;
    use pocketmine\world\generator\noise\Simplex;
    use pocketmine\world\generator\object\OreType;
    use pocketmine\world\generator\populator\GroundCover;
    use pocketmine\world\generator\populator\Ore;
    use pocketmine\world\World;

    /**
     * PM \pocketmine\world\generator\normal\Normal: generador de mundo normal.
     *
     * DEGRADACION: PM5 reparte el terreno en clases auxiliares (biomas,
     * normal\populator y normal\object) que no forman parte de este encargo.
     * Aqui se reproduce el ruido base, el selector de bioma y el suavizado
     * gaussiano de PM5, pero la forma final del terreno es una version
     * simplificada (colinas por ruido 2D) y los arboles usan los populadores
     * genericos. El terreno definitivo del puente lo produce Rust.
     */
    class Normal extends Generator
    {
        private int $waterHeight = 62;
        /** @var \pocketmine\world\generator\populator\Populator[] */
        private array $populators = [];
        /** @var \pocketmine\world\generator\populator\Populator[] */
        private array $generationPopulators = [];
        private Simplex $noiseBase;
        private BiomeSelector $selector;
        private Gaussian $gaussian;

        private const NOISE_SAMPLING_RATE_Y = 8;

        public function __construct(int $seed, string $preset)
        {
            parent::__construct($seed, $preset);
            $this->gaussian = new Gaussian(2);
            $this->noiseBase = new Simplex($this->random, 4, 1 / 4, 1 / 32);
            $this->random->setSeed($this->seed);

            $this->selector = new class($this->random) extends BiomeSelector {
                protected function lookup(float $temperature, float $rainfall): int
                {
                    if ($rainfall < 0.25) {
                        if ($temperature < 0.7) {
                            return BiomeIds::OCEAN;
                        } elseif ($temperature < 0.85) {
                            return BiomeIds::RIVER;
                        }

                        return BiomeIds::SWAMPLAND;
                    } elseif ($rainfall < 0.60) {
                        if ($temperature < 0.25) {
                            return BiomeIds::ICE_PLAINS;
                        } elseif ($temperature < 0.75) {
                            return BiomeIds::PLAINS;
                        }

                        return BiomeIds::DESERT;
                    } elseif ($rainfall < 0.80) {
                        if ($temperature < 0.25) {
                            return BiomeIds::TAIGA;
                        } elseif ($temperature < 0.75) {
                            return BiomeIds::FOREST;
                        }

                        return BiomeIds::BIRCH_FOREST;
                    }

                    if ($temperature < 0.20) {
                        return BiomeIds::EXTREME_HILLS;
                    } elseif ($temperature < 0.40) {
                        return BiomeIds::EXTREME_HILLS_EDGE;
                    }

                    return BiomeIds::RIVER;
                }
            };
            $this->selector->recalculate();

            $this->generationPopulators[] = new GroundCover();

            $ores = new Ore();
            $stone = VanillaBlocks::STONE();
            $ores->setOreTypes([
                new OreType(VanillaBlocks::COAL_ORE(), $stone, 20, 16, 0, 128),
                new OreType(VanillaBlocks::IRON_ORE(), $stone, 20, 8, 0, 64),
                new OreType(VanillaBlocks::REDSTONE_ORE(), $stone, 8, 7, 0, 16),
                new OreType(VanillaBlocks::LAPIS_LAZULI_ORE(), $stone, 1, 6, 0, 32),
                new OreType(VanillaBlocks::GOLD_ORE(), $stone, 2, 8, 0, 32),
                new OreType(VanillaBlocks::DIAMOND_ORE(), $stone, 1, 7, 0, 16),
                new OreType(VanillaBlocks::DIRT(), $stone, 20, 32, 0, 128),
                new OreType(VanillaBlocks::GRAVEL(), $stone, 10, 16, 0, 128)
            ]);
            $this->populators[] = $ores;
        }

        private function pickBiome(int $x, int $z): Biome
        {
            $hash = $x * 2345803 ^ $z * 9236449 ^ $this->seed;
            $hash *= $hash + 223;
            $hash = (int) fmod($hash, 2.0 ** 63);
            $xNoise = $hash >> 20 & 3;
            $zNoise = $hash >> 22 & 3;
            if ($xNoise === 3) {
                $xNoise = 1;
            }
            if ($zNoise === 3) {
                $zNoise = 1;
            }

            return $this->selector->pickBiome($x + $xNoise - 1, $z + $zNoise - 1);
        }

        public function generateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
            $this->random->setSeed(0xdeadbeef ^ ($chunkX << 8) ^ $chunkZ ^ $this->seed);
            $chunk = $world->getChunk($chunkX, $chunkZ) ?? throw new \InvalidArgumentException("Chunk $chunkX $chunkZ does not yet exist");

            $baseX = $chunkX * 16;
            $baseZ = $chunkZ * 16;

            $elevation = [];
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $elevation[$x][$z] = $this->noiseBase->noise2D(($baseX + $x) / 32, ($baseZ + $z) / 32);
                }
            }
            $elevation = $this->gaussianSmoothElevation($elevation);

            $bedrock = VanillaBlocks::BEDROCK()->getStateId();
            $stillWater = VanillaBlocks::WATER()->getStateId();
            $stone = VanillaBlocks::STONE()->getStateId();
            $dirt = VanillaBlocks::DIRT()->getStateId();
            $grass = VanillaBlocks::GRASS()->getStateId();
            $sand = VanillaBlocks::SAND()->getStateId();
            $air = VanillaBlocks::AIR()->getStateId();

            $biomeCache = $this->generateBiomes($baseX, $baseZ);
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $biomeId = $biomeCache[$x][$z];
                    $height = max(World::Y_MIN + 2, min(World::Y_MAX - 1, (int) round($this->waterHeight + $elevation[$x][$z] * 24)));
                    $topBlock = ($biomeId === BiomeIds::DESERT || $biomeId === BiomeIds::BEACH) ? $sand : $grass;
                    for ($y = World::Y_MIN; $y < World::Y_MAX; ++$y) {
                        $chunk->setBiomeId($x, $y, $z, $biomeId);
                        if ($y === World::Y_MIN || ($y <= World::Y_MIN + 2 && $this->random->nextBoundedInt(3) === 0)) {
                            $id = $bedrock;
                        } elseif ($y < $height - 4) {
                            $id = $stone;
                        } elseif ($y < $height) {
                            $id = $dirt;
                        } elseif ($y === $height) {
                            $id = $height <= $this->waterHeight ? $sand : $topBlock;
                        } elseif ($y <= $this->waterHeight) {
                            $id = $stillWater;
                        } else {
                            $id = $air;
                        }
                        $chunk->setBlockStateId($x, $y, $z, $id);
                    }
                }
            }

            foreach ($this->generationPopulators as $populator) {
                $populator->populate($world, $chunkX, $chunkZ, $this->random);
            }
        }

        public function populateChunk(ChunkManager $world, int $chunkX, int $chunkZ): void
        {
            $this->random->setSeed(0xdeadbeef ^ ($chunkX << 8) ^ $chunkZ ^ $this->seed);
            foreach ($this->populators as $populator) {
                $populator->populate($world, $chunkX, $chunkZ, $this->random);
            }
            $chunk = $world->getChunk($chunkX, $chunkZ);
            if ($chunk === null) {
                return;
            }
            $biome = BiomeRegistry::getInstance()->getBiome($chunk->getBiomeId(7, 7, 7));
            $biome->populateChunk($world, $chunkX, $chunkZ, $this->random);
        }

        /**
         * @return array<int, array<int, int>>
         */
        private function generateBiomes(int $baseX, int $baseZ): array
        {
            $biomes = [];
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $biomes[$x][$z] = $this->pickBiome($baseX + $x, $baseZ + $z)->getId();
                }
            }

            return $biomes;
        }

        /**
         * Suavizado con el kernel gaussiano 2D de PM5.
         *
         * @param array<int, array<int, float>> $elevation
         * @return array<int, array<int, float>>
         */
        private function gaussianSmoothElevation(array $elevation): array
        {
            $size = $this->gaussian->smoothSize;
            $result = [];
            for ($x = -$size; $x < 16 + $size; ++$x) {
                for ($z = -$size; $z < 16 + $size; ++$z) {
                    $value = 0.0;
                    for ($dx = -$size; $dx <= $size; ++$dx) {
                        for ($dz = -$size; $dz <= $size; ++$dz) {
                            $sx = $x + $dx;
                            $sz = $z + $dz;
                            if ($sx < 0) {
                                $sx = 0;
                            } elseif ($sx > 15) {
                                $sx = 15;
                            }
                            if ($sz < 0) {
                                $sz = 0;
                            } elseif ($sz > 15) {
                                $sz = 15;
                            }
                            $value += $elevation[$sx][$sz] * $this->gaussian->kernel[$dx + $size][$dz + $size];
                        }
                    }
                    $result[$x][$z] = $value / $this->gaussian->weightSum;
                }
            }

            $cropped = [];
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $cropped[$x][$z] = $result[$x][$z];
                }
            }

            return $cropped;
        }
    }
}


namespace pocketmine\world\generator\object {

    use pocketmine\block\Block;
    use pocketmine\block\Leaves;
    use pocketmine\block\Sapling;
    use pocketmine\block\VanillaBlocks;
    use pocketmine\utils\Random;
    use pocketmine\world\BlockTransaction;
    use pocketmine\world\ChunkManager;

    /**
     * PM \pocketmine\world\generator\object\Tree: base de los arboles.
     */
    abstract class Tree
    {
        public function __construct(
            protected Block $trunkBlock,
            protected Block $leafBlock,
            protected int $treeHeight = 7
        ) {
        }

        public function canPlaceObject(ChunkManager $world, int $x, int $y, int $z, Random $random): bool
        {
            $radiusToCheck = 0;
            for ($yy = 0; $yy < $this->treeHeight + 3; ++$yy) {
                if ($yy === 1 || $yy === $this->treeHeight) {
                    ++$radiusToCheck;
                }
                for ($xx = -$radiusToCheck; $xx < ($radiusToCheck + 1); ++$xx) {
                    for ($zz = -$radiusToCheck; $zz < ($radiusToCheck + 1); ++$zz) {
                        if (!$this->canOverride($world->getBlockAt($x + $xx, $y + $yy, $z + $zz))) {
                            return false;
                        }
                    }
                }
            }

            return true;
        }

        public function getBlockTransaction(ChunkManager $world, int $x, int $y, int $z, Random $random): ?BlockTransaction
        {
            if (!$this->canPlaceObject($world, $x, $y, $z, $random)) {
                return null;
            }
            $transaction = new BlockTransaction($world);
            $this->placeTrunk($x, $y, $z, $random, $this->generateTrunkHeight($random), $transaction);
            $this->placeCanopy($x, $y, $z, $random, $transaction);

            return $transaction;
        }

        protected function generateTrunkHeight(Random $random): int
        {
            return $this->treeHeight - 1;
        }

        protected function placeTrunk(int $x, int $y, int $z, Random $random, int $trunkHeight, BlockTransaction $transaction): void
        {
            $transaction->addBlockAt($x, $y - 1, $z, VanillaBlocks::DIRT());
            for ($yy = 0; $yy < $trunkHeight; ++$yy) {
                if ($this->canOverride($transaction->fetchBlockAt($x, $y + $yy, $z))) {
                    $transaction->addBlockAt($x, $y + $yy, $z, $this->trunkBlock);
                }
            }
        }

        protected function placeCanopy(int $x, int $y, int $z, Random $random, BlockTransaction $transaction): void
        {
            for ($yy = $y - 3 + $this->treeHeight; $yy <= $y + $this->treeHeight; ++$yy) {
                $yOff = $yy - ($y + $this->treeHeight);
                $mid = (int) (1 - $yOff / 2);
                for ($xx = $x - $mid; $xx <= $x + $mid; ++$xx) {
                    $xOff = abs($xx - $x);
                    for ($zz = $z - $mid; $zz <= $z + $mid; ++$zz) {
                        $zOff = abs($zz - $z);
                        if ($xOff === $mid && $zOff === $mid && ($yOff === 0 || $random->nextBoundedInt(2) === 0)) {
                            continue;
                        }
                        if (!$transaction->fetchBlockAt($xx, $yy, $zz)->isSolid()) {
                            $transaction->addBlockAt($xx, $yy, $zz, $this->leafBlock);
                        }
                    }
                }
            }
        }

        protected function canOverride(Block $block): bool
        {
            return $block->canBeReplaced() || $block instanceof Sapling || $block instanceof Leaves;
        }
    }

    /**
     * PM \pocketmine\world\generator\object\OakTree.
     */
    class OakTree extends Tree
    {
        public function __construct()
        {
            parent::__construct(VanillaBlocks::OAK_LOG(), VanillaBlocks::OAK_LEAVES());
        }

        public function getBlockTransaction(ChunkManager $world, int $x, int $y, int $z, Random $random): ?BlockTransaction
        {
            $this->treeHeight = $random->nextBoundedInt(3) + 4;

            return parent::getBlockTransaction($world, $x, $y, $z, $random);
        }
    }

    /**
     * PM \pocketmine\world\generator\object\BirchTree.
     */
    class BirchTree extends Tree
    {
        public function __construct(
            protected bool $superBirch = false
        ) {
            parent::__construct(VanillaBlocks::BIRCH_LOG(), VanillaBlocks::BIRCH_LEAVES());
        }

        public function getBlockTransaction(ChunkManager $world, int $x, int $y, int $z, Random $random): ?BlockTransaction
        {
            $this->treeHeight = $random->nextBoundedInt(3) + 5;
            if ($this->superBirch) {
                $this->treeHeight += 5;
            }

            return parent::getBlockTransaction($world, $x, $y, $z, $random);
        }
    }

    /**
     * PM \pocketmine\world\generator\object\SpruceTree.
     */
    class SpruceTree extends Tree
    {
        public function __construct()
        {
            parent::__construct(VanillaBlocks::SPRUCE_LOG(), VanillaBlocks::SPRUCE_LEAVES(), 10);
        }

        protected function generateTrunkHeight(Random $random): int
        {
            return $this->treeHeight - $random->nextBoundedInt(3);
        }

        public function getBlockTransaction(ChunkManager $world, int $x, int $y, int $z, Random $random): ?BlockTransaction
        {
            $this->treeHeight = $random->nextBoundedInt(4) + 6;

            return parent::getBlockTransaction($world, $x, $y, $z, $random);
        }

        protected function placeCanopy(int $x, int $y, int $z, Random $random, BlockTransaction $transaction): void
        {
            $topSize = $this->treeHeight - (1 + $random->nextBoundedInt(2));
            $lRadius = 2 + $random->nextBoundedInt(2);
            $radius = $random->nextBoundedInt(2);
            $maxR = 1;
            $minR = 0;
            for ($yy = 0; $yy <= $topSize; ++$yy) {
                $yyy = $y + $this->treeHeight - $yy;
                for ($xx = $x - $radius; $xx <= $x + $radius; ++$xx) {
                    $xOff = abs($xx - $x);
                    for ($zz = $z - $radius; $zz <= $z + $radius; ++$zz) {
                        $zOff = abs($zz - $z);
                        if ($xOff === $radius && $zOff === $radius && $radius > 0) {
                            continue;
                        }
                        if (!$transaction->fetchBlockAt($xx, $yyy, $zz)->isSolid()) {
                            $transaction->addBlockAt($xx, $yyy, $zz, $this->leafBlock);
                        }
                    }
                }
                if ($radius >= $maxR) {
                    $radius = $minR;
                    $minR = 1;
                    if (++$maxR > $lRadius) {
                        $maxR = $lRadius;
                    }
                } else {
                    ++$radius;
                }
            }
        }
    }

    /**
     * PM \pocketmine\world\generator\object\JungleTree.
     */
    class JungleTree extends Tree
    {
        public function __construct()
        {
            parent::__construct(VanillaBlocks::JUNGLE_LOG(), VanillaBlocks::JUNGLE_LEAVES(), 8);
        }
    }

    /**
     * PM \pocketmine\world\generator\object\AcaciaTree.
     */
    final class AcaciaTree extends Tree
    {
        private const MIN_HEIGHT = 5;

        private ?\pocketmine\math\Vector3 $mainBranchTip = null;
        private ?\pocketmine\math\Vector3 $secondBranchTip = null;

        public function __construct()
        {
            parent::__construct(
                VanillaBlocks::ACACIA_LOG(),
                VanillaBlocks::ACACIA_LEAVES(),
                0
            );
        }

        protected function generateTrunkHeight(Random $random): int
        {
            return self::MIN_HEIGHT + $random->nextRange(0, 2) + $random->nextRange(0, 2);
        }

        protected function placeTrunk(int $x, int $y, int $z, Random $random, int $trunkHeight, BlockTransaction $transaction): void
        {
            $transaction->addBlockAt($x, $y - 1, $z, VanillaBlocks::DIRT());
            $firstBranchHeight = $trunkHeight - 1 - $random->nextRange(0, 3);
            for ($yy = 0; $yy <= $firstBranchHeight; ++$yy) {
                $transaction->addBlockAt($x, $y + $yy, $z, $this->trunkBlock);
            }
            $mainBranchFacing = \pocketmine\math\Facing::HORIZONTAL[array_rand(\pocketmine\math\Facing::HORIZONTAL)];
            $this->mainBranchTip = $this->placeBranch(
                $transaction,
                new \pocketmine\math\Vector3($x, $y + $firstBranchHeight, $z),
                $mainBranchFacing,
                $random->nextRange(1, 3),
                $trunkHeight - $firstBranchHeight
            );
            $secondBranchFacing = \pocketmine\math\Facing::HORIZONTAL[array_rand(\pocketmine\math\Facing::HORIZONTAL)];
            if ($secondBranchFacing !== $mainBranchFacing) {
                $secondBranchLength = $random->nextRange(1, 3);
                $this->secondBranchTip = $this->placeBranch(
                    $transaction,
                    new \pocketmine\math\Vector3($x, $y + ($firstBranchHeight - $random->nextRange(0, 1)), $z),
                    $secondBranchFacing,
                    $secondBranchLength,
                    $secondBranchLength
                );
            }
        }

        protected function placeBranch(BlockTransaction $transaction, \pocketmine\math\Vector3 $start, int $branchFacing, int $maxDiagonal, int $length): \pocketmine\math\Vector3
        {
            $diagonalPlaced = 0;
            $nextBlockPos = $start;
            for ($yy = 0; $yy < $length; $yy++) {
                $nextBlockPos = $nextBlockPos->up();
                if ($diagonalPlaced < $maxDiagonal) {
                    $nextBlockPos = $nextBlockPos->getSide($branchFacing);
                    $diagonalPlaced++;
                }
                $transaction->addBlock($nextBlockPos, $this->trunkBlock);
            }

            return $nextBlockPos;
        }

        protected function placeCanopyLayer(BlockTransaction $transaction, \pocketmine\math\Vector3 $center, int $radius, int $maxTaxicabDistance): void
        {
            $centerX = $center->getFloorX();
            $centerY = $center->getFloorY();
            $centerZ = $center->getFloorZ();
            for ($x = $centerX - $radius; $x <= $centerX + $radius; ++$x) {
                for ($z = $centerZ - $radius; $z <= $centerZ + $radius; ++$z) {
                    if (
                        abs($x - $centerX) + abs($z - $centerZ) <= $maxTaxicabDistance &&
                        $transaction->fetchBlockAt($x, $centerY, $z)->canBeReplaced()
                    ) {
                        $transaction->addBlockAt($x, $centerY, $z, $this->leafBlock);
                    }
                }
            }
        }

        protected function placeCanopy(int $x, int $y, int $z, Random $random, BlockTransaction $transaction): void
        {
            $mainBranchTip = $this->mainBranchTip;
            if ($mainBranchTip !== null) {
                $this->placeCanopyLayer($transaction, $mainBranchTip, 3, 5);
                $this->placeCanopyLayer($transaction, $mainBranchTip->up(), 2, 2);
            }
            $secondBranchTip = $this->secondBranchTip;
            if ($secondBranchTip !== null) {
                $this->placeCanopyLayer($transaction, $secondBranchTip, 2, 3);
                $this->placeCanopyLayer($transaction, $secondBranchTip->up(), 1, 2);
            }
        }
    }

    /**
     * PM \pocketmine\world\generator\object\AzaleaTree.
     *
     * DEGRADACION: se omite el tipo de tierra enraizada y la comprobacion de
     * AZALEA/FLOWERING_AZALEA en canOverride() (BlockTypeIds no los expone).
     */
    final class AzaleaTree extends Tree
    {
        /** @var \pocketmine\math\Vector3[] */
        private array $foliageAttachments = [];

        private const TREE_HEIGHT_BASE = 4;
        private const TREE_HEIGHT_RANDOM = 3;
        private const MIN_HEIGHT_FOR_LEAVES = 3;
        private const LEADUP_SMALL = 2;
        private const LEADUP_LARGE = 3;
        private const SIDE_UP_STEPS = 2;

        public function __construct()
        {
            parent::__construct(VanillaBlocks::OAK_LOG(), VanillaBlocks::AZALEA_LEAVES(), 0);
        }

        public function getBlockTransaction(ChunkManager $world, int $x, int $y, int $z, Random $random): ?BlockTransaction
        {
            $this->treeHeight = $random->nextBoundedInt(self::TREE_HEIGHT_RANDOM) + self::TREE_HEIGHT_BASE;
            $this->foliageAttachments = [];

            return parent::getBlockTransaction($world, $x, $y, $z, $random);
        }

        protected function generateTrunkHeight(Random $random): int
        {
            return min(self::TREE_HEIGHT_BASE + $random->nextBoundedInt(2), 5);
        }

        protected function placeTrunk(int $x, int $y, int $z, Random $random, int $trunkHeight, BlockTransaction $transaction): void
        {
            $transaction->addBlockAt($x, $y - 1, $z, VanillaBlocks::DIRT()->setDirtType(\pocketmine\block\utils\DirtType::ROOTED));
            $direction = \pocketmine\math\Facing::HORIZONTAL[$random->nextRange(0, count(\pocketmine\math\Facing::HORIZONTAL) - 1)];
            $cx = $x;
            $cy = $y;
            $cz = $z;
            $sideUpCount = min(self::SIDE_UP_STEPS, max(0, $trunkHeight - self::LEADUP_SMALL));
            $leadUpCount = min($trunkHeight - $sideUpCount, self::LEADUP_LARGE);
            $total = $leadUpCount + $sideUpCount + 1;
            if ($total < $trunkHeight) {
                $leadUpCount += ($trunkHeight - $total);
            }
            for ($i = 0; $i < $total; ++$i) {
                $isLeadUp = $i < $leadUpCount;
                $isSideUp = $i < $leadUpCount + $sideUpCount - 1;
                if (!$isLeadUp) {
                    $cx += \pocketmine\math\Facing::OFFSET[$direction][0];
                    $cz += \pocketmine\math\Facing::OFFSET[$direction][2];
                }
                if ($this->canOverride($transaction->fetchBlockAt($cx, $cy, $cz))) {
                    $transaction->addBlockAt($cx, $cy, $cz, $this->trunkBlock);
                }
                if ($i >= self::MIN_HEIGHT_FOR_LEAVES) {
                    $this->foliageAttachments[] = new \pocketmine\math\Vector3($cx, $cy, $cz);
                }
                if ($isLeadUp || $isSideUp) {
                    $cy++;
                }
            }
        }

        protected function placeCanopy(int $x, int $y, int $z, Random $random, BlockTransaction $transaction): void
        {
            $radius = 3;
            $foliageHeight = 2;
            $attempts = 50;
            $visited = [];
            foreach ($this->foliageAttachments as $attachment) {
                $centerX = $attachment->getFloorX();
                $centerY = $attachment->getFloorY();
                $centerZ = $attachment->getFloorZ();
                for ($a = 0; $a < $attempts; ++$a) {
                    $dx = $random->nextBoundedInt($radius) - $random->nextBoundedInt($radius);
                    $dy = $random->nextBoundedInt($foliageHeight) - $random->nextBoundedInt($foliageHeight);
                    $dz = $random->nextBoundedInt($radius) - $random->nextBoundedInt($radius);
                    $xx = $centerX + $dx;
                    $yy = $centerY + $dy;
                    $zz = $centerZ + $dz;
                    $hash = self::blockHash($xx, $yy, $zz);
                    if (isset($visited[$hash])) {
                        continue;
                    }
                    $visited[$hash] = true;
                    $existing = $transaction->fetchBlockAt($xx, $yy, $zz);
                    if ($existing->isTransparent()) {
                        $leafBlock = ($random->nextBoundedInt(4) === 0) ? VanillaBlocks::FLOWERING_AZALEA_LEAVES() : VanillaBlocks::AZALEA_LEAVES();
                        $transaction->addBlockAt($xx, $yy, $zz, $leafBlock);
                    }
                }
            }
        }

        private static function blockHash(int $x, int $y, int $z): int
        {
            return (($x & 0x3FFFFFF) << 38) | (($z & 0x3FFFFFF) << 12) | ($y & 0xFFF);
        }
    }

    /**
     * PM \pocketmine\world\generator\object\NetherTree (hongos del Nether).
     */
    class NetherTree extends Tree
    {
        public function __construct(
            Block $stemBlock,
            Block $hatBlock,
            private readonly Block $decorBlock,
            int $treeHeight,
            private readonly bool $hasVines,
            private readonly bool $huge
        ) {
            parent::__construct($stemBlock, $hatBlock, $treeHeight);
        }

        public function canPlaceObject(ChunkManager $world, int $x, int $y, int $z, Random $random): bool
        {
            return true;
        }

        protected function placeTrunk(int $x, int $y, int $z, Random $random, int $trunkHeight, BlockTransaction $transaction): void
        {
            $i = $this->huge ? 1 : 0;
            for ($j = -$i; $j <= $i; ++$j) {
                for ($k = -$i; $k <= $i; ++$k) {
                    $isCorner = $this->huge && abs($j) === $i && abs($k) === $i;
                    for ($l = 0; $l < $trunkHeight; ++$l) {
                        $blockX = $x + $j;
                        $blockY = $y + $l;
                        $blockZ = $z + $k;
                        if ((!$isCorner || $random->nextFloat() < 0.1) && $this->canOverride($transaction->fetchBlockAt($blockX, $blockY, $blockZ))) {
                            $transaction->addBlockAt($blockX, $blockY, $blockZ, $this->trunkBlock);
                        }
                    }
                }
            }
        }

        protected function placeCanopy(int $x, int $y, int $z, Random $random, BlockTransaction $transaction): void
        {
            $isCrimson = $this->hasVines;
            $i = min($random->nextBoundedInt(1 + (int) ($this->treeHeight / 3)) + 5, $this->treeHeight);
            $j = $this->treeHeight - $i;
            for ($k = $j; $k <= $this->treeHeight; ++$k) {
                $l = $k < $this->treeHeight - $random->nextBoundedInt(3) ? 2 : 1;
                if ($i > 8 && $k < $j + 4) {
                    $l = 3;
                }
                if ($this->huge) {
                    ++$l;
                }
                for ($i1 = -$l; $i1 <= $l; ++$i1) {
                    for ($j1 = -$l; $j1 <= $l; ++$j1) {
                        $isEdgeX = $i1 === -$l || $i1 === $l;
                        $isEdgeZ = $j1 === -$l || $j1 === $l;
                        $isInner = !$isEdgeX && !$isEdgeZ && $k !== $this->treeHeight;
                        $isCorner = $isEdgeX && $isEdgeZ;
                        $isLowerSection = $k < $j + 3;
                        $blockX = $x + $i1;
                        $blockY = $y + $k;
                        $blockZ = $z + $j1;
                        if ($this->canOverride($transaction->fetchBlockAt($blockX, $blockY, $blockZ))) {
                            if ($isLowerSection) {
                                if (!$isInner) {
                                    $this->placeHatDropBlock($blockX, $blockY, $blockZ, $random, $transaction, $isCrimson);
                                }
                            } elseif ($isInner) {
                                $this->placeHatBlock($blockX, $blockY, $blockZ, $random, $transaction, 0.1, 0.2, $isCrimson ? 0.1 : 0.0);
                            } elseif ($isCorner) {
                                $this->placeHatBlock($blockX, $blockY, $blockZ, $random, $transaction, 0.01, 0.7, $isCrimson ? 0.083 : 0.0);
                            } else {
                                $this->placeHatBlock($blockX, $blockY, $blockZ, $random, $transaction, 0.0005, 0.98, $isCrimson ? 0.07 : 0.0);
                            }
                        }
                    }
                }
            }
        }

        protected function placeHatBlock(int $x, int $y, int $z, Random $random, BlockTransaction $transaction, float $decorChance, float $hatChance, float $vineChance): void
        {
            if ($random->nextFloat() < $decorChance) {
                $transaction->addBlockAt($x, $y, $z, $this->decorBlock);
            } elseif ($random->nextFloat() < $hatChance) {
                $transaction->addBlockAt($x, $y, $z, $this->leafBlock);
                if ($random->nextFloat() < $vineChance) {
                    $this->tryPlaceWeepingVines($x, $y, $z, $random, $transaction);
                }
            }
        }

        protected function placeHatDropBlock(int $x, int $y, int $z, Random $random, BlockTransaction $transaction, bool $isCrimson): void
        {
            $blockBelow = $transaction->fetchBlockAt($x, $y - 1, $z);
            if ($blockBelow->getTypeId() === $this->leafBlock->getTypeId()) {
                $transaction->addBlockAt($x, $y, $z, $this->leafBlock);
            } elseif ($random->nextFloat() < 0.15) {
                $transaction->addBlockAt($x, $y, $z, $this->leafBlock);
                if ($isCrimson && $random->nextBoundedInt(11) === 0) {
                    $this->tryPlaceWeepingVines($x, $y, $z, $random, $transaction);
                }
            }
        }

        protected function tryPlaceWeepingVines(int $x, int $y, int $z, Random $random, BlockTransaction $transaction): void
        {
            $currentY = $y - 1;
            if ($this->canOverride($transaction->fetchBlockAt($x, $currentY, $z))) {
                $i = $random->nextBoundedInt(5) + 1;
                if ($random->nextBoundedInt(7) === 0) {
                    $i *= 2;
                }
                $maxAge = \pocketmine\block\NetherVines::MAX_AGE;
                $startAge = 23;
                for ($v = 0; $v < $i; ++$v) {
                    $vy = $currentY - $v;
                    if ($vy < 0) {
                        break;
                    }
                    if ($this->canOverride($transaction->fetchBlockAt($x, $vy, $z))) {
                        $vineAge = min($maxAge, $startAge + $v);
                        $transaction->addBlockAt($x, $vy, $z, VanillaBlocks::WEEPING_VINES()->setAge($vineAge));
                    } else {
                        break;
                    }
                }
            }
        }

        protected function canOverride(Block $block): bool
        {
            return $block->canBeReplaced() || $block->hasTypeTag(\pocketmine\block\BlockTypeTags::HUGE_FUNGUS_REPLACEABLE);
        }

        protected function generateTrunkHeight(Random $random): int
        {
            return $this->treeHeight;
        }
    }

    /**
     * PM \pocketmine\world\generator\object\OreType: descripcion de un filon.
     */
    class OreType
    {
        public function __construct(
            public Block $material,
            public Block $replaces,
            public int $clusterCount,
            public int $clusterSize,
            public int $minHeight,
            public int $maxHeight
        ) {
        }
    }

    /**
     * PM \pocketmine\world\generator\object\Ore: coloca un filon elipsoidal.
     *
     * DEGRADACION: PM5 usa SubChunkExplorer y World::blockHash(); aqui se
     * escribe directamente con ChunkManager::getBlockAt()/setBlockAt() y una
     * clave de visitados local.
     */
    class Ore
    {
        public function __construct(
            private Random $random,
            public OreType $type
        ) {
        }

        public function getType(): OreType
        {
            return $this->type;
        }

        public function canPlaceObject(ChunkManager $world, int $x, int $y, int $z): bool
        {
            return $world->getBlockAt($x, $y, $z)->hasSameTypeId($this->type->replaces);
        }

        public function placeObject(ChunkManager $world, int $x, int $y, int $z): void
        {
            $clusterSize = $this->type->clusterSize;
            $angle = $this->random->nextFloat() * M_PI;
            $offsetX = cos($angle) * ($clusterSize / 8);
            $offsetZ = sin($angle) * ($clusterSize / 8);
            $x1 = $x + 8 + $offsetX;
            $x2 = $x + 8 - $offsetX;
            $z1 = $z + 8 + $offsetZ;
            $z2 = $z + 8 - $offsetZ;
            $y1 = $y + $this->random->nextBoundedInt(3) + 2;
            $y2 = $y + $this->random->nextBoundedInt(3) + 2;
            $tried = [];
            $replaceableStateIds = [];
            $materialStateId = $this->type->material->getStateId();
            for ($count = 0; $count <= $clusterSize; ++$count) {
                $centerX = $x1 + ($x2 - $x1) * $count / $clusterSize;
                $centerY = $y1 + ($y2 - $y1) * $count / $clusterSize;
                $centerZ = $z1 + ($z2 - $z1) * $count / $clusterSize;
                $radius = ((sin($count * (M_PI / $clusterSize)) + 1) * $this->random->nextFloat() * $clusterSize / 16 + 1) / 2;
                $this->placeSphere($world, $centerX, $centerY, $centerZ, $radius, $tried, $replaceableStateIds, $materialStateId);
            }
        }

        /**
         * @param array<int, true> $visited
         * @param array<int, bool> $replaceableStateIds
         */
        private function placeSphere(
            ChunkManager $world,
            float $centerX,
            float $centerY,
            float $centerZ,
            float $radius,
            array &$visited,
            array &$replaceableStateIds,
            int $materialStateId
        ): void {
            $startX = (int) ($centerX - $radius);
            $startY = (int) ($centerY - $radius);
            $startZ = (int) ($centerZ - $radius);
            $endX = (int) ($centerX + $radius);
            $endY = (int) ($centerY + $radius);
            $endZ = (int) ($centerZ + $radius);
            for ($xx = $startX; $xx <= $endX; ++$xx) {
                $sizeX = ($xx + 0.5 - $centerX) / $radius;
                $sizeX *= $sizeX;
                if ($sizeX < 1) {
                    for ($yy = $startY; $yy <= $endY; ++$yy) {
                        $sizeY = ($yy + 0.5 - $centerY) / $radius;
                        $sizeY *= $sizeY;
                        if ($yy > 0 && ($sizeX + $sizeY) < 1) {
                            for ($zz = $startZ; $zz <= $endZ; ++$zz) {
                                $sizeZ = ($zz + 0.5 - $centerZ) / $radius;
                                $sizeZ *= $sizeZ;
                                if (($sizeX + $sizeY + $sizeZ) < 1) {
                                    $hash = (($xx & 0x3FFFFFF) << 38) | (($zz & 0x3FFFFFF) << 12) | ($yy & 0xFFF);
                                    if (isset($visited[$hash])) {
                                        continue;
                                    }
                                    $visited[$hash] = true;
                                    $stateId = $world->getBlockAt($xx, $yy, $zz)->getStateId();
                                    $replaceable = $replaceableStateIds[$stateId] ??= $world->getBlockAt($xx, $yy, $zz)->hasSameTypeId($this->type->replaces);
                                    if ($replaceable) {
                                        $world->setBlockAt($xx, $yy, $zz, $this->type->material);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /**
     * PM \pocketmine\world\generator\object\TallGrass: helper para esparcir
     * hierba alta y flores alrededor de una posicion.
     */
    class TallGrass
    {
        public static function growGrass(ChunkManager $world, \pocketmine\math\Vector3 $pos, Random $random, int $count = 15, int $radius = 10): void
        {
            $tallGrass = VanillaBlocks::TALL_GRASS();
            $arr = [
                VanillaBlocks::DANDELION(),
                VanillaBlocks::POPPY(),
                $tallGrass,
                $tallGrass,
                $tallGrass,
                $tallGrass
            ];
            $arrC = count($arr) - 1;
            for ($c = 0; $c < $count; ++$c) {
                $x = $random->nextRange($pos->x - $radius, $pos->x + $radius);
                $z = $random->nextRange($pos->z - $radius, $pos->z + $radius);
                if (
                    $world->getBlockAt($x, $pos->y + 1, $z)->getTypeId() === \pocketmine\block\BlockTypeIds::AIR &&
                    $world->getBlockAt($x, $pos->y, $z)->getTypeId() === \pocketmine\block\BlockTypeIds::GRASS
                ) {
                    $world->setBlockAt($x, $pos->y + 1, $z, $arr[$random->nextRange(0, $arrC)]);
                }
            }
        }
    }

    /**
     * PM \pocketmine\world\generator\object\TreeFactory: crea el arbol segun
     * TreeType.
     */
    final class TreeFactory
    {
        public static function get(Random $random, ?\pocketmine\world\generator\object\TreeType $type = null): ?Tree
        {
            return match ($type) {
                null, \pocketmine\world\generator\object\TreeType::OAK => new OakTree(),
                \pocketmine\world\generator\object\TreeType::SPRUCE => new SpruceTree(),
                \pocketmine\world\generator\object\TreeType::JUNGLE => new JungleTree(),
                \pocketmine\world\generator\object\TreeType::ACACIA => new AcaciaTree(),
                \pocketmine\world\generator\object\TreeType::BIRCH => new BirchTree($random->nextBoundedInt(39) === 0),
                \pocketmine\world\generator\object\TreeType::AZALEA => new AzaleaTree(),
                \pocketmine\world\generator\object\TreeType::CRIMSON => new NetherTree(
                    VanillaBlocks::CRIMSON_STEM(),
                    VanillaBlocks::NETHER_WART_BLOCK(),
                    VanillaBlocks::SHROOMLIGHT(),
                    ($random->nextBoundedInt(9) + 4) * ($random->nextBoundedInt(12) === 0 ? 2 : 1),
                    hasVines: true,
                    huge: $random->nextFloat() < 0.06
                ),
                \pocketmine\world\generator\object\TreeType::WARPED => new NetherTree(
                    VanillaBlocks::WARPED_STEM(),
                    VanillaBlocks::WARPED_WART_BLOCK(),
                    VanillaBlocks::SHROOMLIGHT(),
                    ($random->nextBoundedInt(9) + 4) * ($random->nextBoundedInt(12) === 0 ? 2 : 1),
                    hasVines: false,
                    huge: $random->nextFloat() < 0.06
                ),
                default => null,
            };
        }
    }
}


namespace pocketmine\world\generator\populator {

    use pocketmine\utils\Random;
    use pocketmine\world\ChunkManager;

    /**
     * PM \pocketmine\world\generator\populator\Populator: contrato de los
     * pobladores que decoran un chunk ya generado.
     */
    interface Populator
    {
        public function populate(ChunkManager $world, int $chunkX, int $chunkZ, Random $random): void;
    }
}

namespace pocketmine\world\generator\populator {

    use pocketmine\block\BlockTypeIds;
    use pocketmine\block\Liquid;
    use pocketmine\block\RuntimeBlockStateRegistry;
    use pocketmine\utils\Random;
    use pocketmine\world\biome\BiomeRegistry;
    use pocketmine\world\ChunkManager;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\World;

    /**
     * PM \pocketmine\world\generator\populator\GroundCover: coloca la capa de
     * suelo que define cada bioma.
     */
    class GroundCover implements Populator
    {
        public function populate(ChunkManager $world, int $chunkX, int $chunkZ, Random $random): void
        {
            $chunk = $world->getChunk($chunkX, $chunkZ) ?? throw new \InvalidArgumentException("Chunk $chunkX $chunkZ does not yet exist");
            $factory = RuntimeBlockStateRegistry::getInstance();
            $biomeRegistry = BiomeRegistry::getInstance();
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $biome = $biomeRegistry->getBiome($chunk->getBiomeId($x, 0, $z));
                    $cover = $biome->getGroundCover();
                    if (count($cover) > 0) {
                        $diffY = 0;
                        if (!$cover[0]->isSolid()) {
                            $diffY = 1;
                        }
                        $startY = $chunk->getHighestBlockAt($x, $z);
                        if ($startY === null) {
                            continue;
                        }
                        for (; $startY > World::Y_MIN; --$startY) {
                            if (!$factory->fromStateId($chunk->getBlockStateId($x, $startY, $z))->isTransparent()) {
                                break;
                            }
                        }
                        $startY = min(World::Y_MAX - 1, $startY + $diffY);
                        $endY = $startY - count($cover);
                        for ($y = $startY; $y > $endY && $y >= World::Y_MIN; --$y) {
                            $b = $cover[$startY - $y];
                            $id = $factory->fromStateId($chunk->getBlockStateId($x, $y, $z));
                            if ($id->getTypeId() === BlockTypeIds::AIR && $b->isSolid()) {
                                break;
                            }
                            if ($b->canBeFlowedInto() && $id instanceof Liquid) {
                                continue;
                            }
                            $chunk->setBlockStateId($x, $y, $z, $b->getStateId());
                        }
                    }
                }
            }
        }
    }
}

namespace pocketmine\world\generator\populator {

    use pocketmine\utils\Random;
    use pocketmine\world\ChunkManager;
    use pocketmine\world\generator\object\Ore as ObjectOre;
    use pocketmine\world\generator\object\OreType;

    /**
     * PM \pocketmine\world\generator\populator\Ore: reparte los filones de un
     * conjunto de OreType por el chunk.
     */
    class Ore implements Populator
    {
        /** @var OreType[] */
        private array $oreTypes = [];

        public function populate(ChunkManager $world, int $chunkX, int $chunkZ, Random $random): void
        {
            foreach ($this->oreTypes as $type) {
                $ore = new ObjectOre($random, $type);
                for ($i = 0; $i < $ore->type->clusterCount; ++$i) {
                    $x = $random->nextRange($chunkX << 4, ($chunkX << 4) + 15);
                    $y = $random->nextRange($ore->type->minHeight, $ore->type->maxHeight);
                    $z = $random->nextRange($chunkZ << 4, ($chunkZ << 4) + 15);
                    if ($ore->canPlaceObject($world, $x, $y, $z)) {
                        $ore->placeObject($world, $x, $y, $z);
                    }
                }
            }
        }

        /**
         * @param OreType[] $types
         */
        public function setOreTypes(array $types): void
        {
            $this->oreTypes = $types;
        }
    }
}

namespace pocketmine\world\generator\populator {

    use pocketmine\block\BlockTypeIds;
    use pocketmine\block\Leaves;
    use pocketmine\block\VanillaBlocks;
    use pocketmine\utils\Random;
    use pocketmine\world\ChunkManager;
    use pocketmine\world\World;

    /**
     * PM \pocketmine\world\generator\populator\TallGrass.
     */
    class TallGrass implements Populator
    {
        private int $randomAmount = 1;
        private int $baseAmount = 0;

        public function setRandomAmount(int $amount): void
        {
            $this->randomAmount = $amount;
        }

        public function setBaseAmount(int $amount): void
        {
            $this->baseAmount = $amount;
        }

        public function populate(ChunkManager $world, int $chunkX, int $chunkZ, Random $random): void
        {
            $amount = $random->nextRange(0, $this->randomAmount) + $this->baseAmount;
            $block = VanillaBlocks::TALL_GRASS();
            for ($i = 0; $i < $amount; ++$i) {
                $x = $random->nextRange($chunkX * 16, $chunkX * 16 + 15);
                $z = $random->nextRange($chunkZ * 16, $chunkZ * 16 + 15);
                $y = $this->getHighestWorkableBlock($world, $x, $z);
                if ($y !== -1 && $this->canTallGrassStay($world, $x, $y, $z)) {
                    $world->setBlockAt($x, $y, $z, $block);
                }
            }
        }

        private function canTallGrassStay(ChunkManager $world, int $x, int $y, int $z): bool
        {
            $b = $world->getBlockAt($x, $y, $z)->getTypeId();

            return ($b === BlockTypeIds::AIR || $b === BlockTypeIds::SNOW_LAYER) && $world->getBlockAt($x, $y - 1, $z)->getTypeId() === BlockTypeIds::GRASS;
        }

        private function getHighestWorkableBlock(ChunkManager $world, int $x, int $z): int
        {
            $highestBlock = $world->getChunk($x >> 4, $z >> 4)?->getHighestBlockAt($x & 0x0f, $z & 0x0f);
            if ($highestBlock === null) {
                return -1;
            }
            for ($y = $highestBlock; $y >= World::Y_MIN; --$y) {
                $b = $world->getBlockAt($x, $y, $z);
                if ($b->getTypeId() !== BlockTypeIds::AIR && !($b instanceof Leaves) && $b->getTypeId() !== BlockTypeIds::SNOW_LAYER) {
                    return $y + 1;
                }
            }

            return -1;
        }
    }
}

namespace pocketmine\world\generator\populator {

    use pocketmine\block\BlockTypeIds;
    use pocketmine\block\BlockTypeTags;
    use pocketmine\utils\Random;
    use pocketmine\world\ChunkManager;
    use pocketmine\world\generator\object\TreeFactory;
    use pocketmine\world\generator\object\TreeType;
    use pocketmine\world\World;

    /**
     * PM \pocketmine\world\generator\populator\Tree: planta arboles aleatorios
     * sobre tierra/hierba.
     */
    class Tree implements Populator
    {
        private int $randomAmount = 1;
        private int $baseAmount = 0;
        private TreeType $type;

        public function __construct(?TreeType $type = null)
        {
            $this->type = $type ?? TreeType::OAK;
        }

        public function setRandomAmount(int $amount): void
        {
            $this->randomAmount = $amount;
        }

        public function setBaseAmount(int $amount): void
        {
            $this->baseAmount = $amount;
        }

        public function populate(ChunkManager $world, int $chunkX, int $chunkZ, Random $random): void
        {
            $amount = $random->nextRange(0, $this->randomAmount) + $this->baseAmount;
            for ($i = 0; $i < $amount; ++$i) {
                $x = $random->nextRange($chunkX << 4, ($chunkX << 4) + 16);
                $z = $random->nextRange($chunkZ << 4, ($chunkZ << 4) + 16);
                $y = $this->getHighestWorkableBlock($world, $x, $z);
                if ($y === -1) {
                    continue;
                }
                $tree = TreeFactory::get($random, $this->type);
                $transaction = $tree?->getBlockTransaction($world, $x, $y, $z, $random);
                $transaction?->apply();
            }
        }

        private function getHighestWorkableBlock(ChunkManager $world, int $x, int $z): int
        {
            $highestBlock = $world->getChunk($x >> 4, $z >> 4)?->getHighestBlockAt($x & 0x0f, $z & 0x0f);
            if ($highestBlock === null) {
                return -1;
            }
            for ($y = $highestBlock; $y >= World::Y_MIN; --$y) {
                $b = $world->getBlockAt($x, $y, $z);
                if ($b->hasTypeTag(BlockTypeTags::DIRT) || $b->hasTypeTag(BlockTypeTags::MUD)) {
                    return $y + 1;
                } elseif ($b->getTypeId() !== BlockTypeIds::AIR && $b->getTypeId() !== BlockTypeIds::SNOW_LAYER) {
                    return -1;
                }
            }

            return -1;
        }
    }
}


namespace pocketmine\world\utils {

    /**
     * PM \pocketmine\world\utils\SubChunkExplorerStatus.
     */
    final class SubChunkExplorerStatus
    {
        private function __construct()
        {
        }

        public const INVALID = 0;
        public const OK = 1;
        public const MOVED = 2;
    }
}

namespace pocketmine\world\utils {

    use pocketmine\world\ChunkManager;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\SubChunk;

    /**
     * PM \pocketmine\world\utils\SubChunkExplorer: cache de chunk/subchunk para
     * recorrer el mundo sin resolver coordenadas en cada acceso.
     */
    class SubChunkExplorer
    {
        public ?Chunk $currentChunk = null;
        public ?SubChunk $currentSubChunk = null;
        public int $currentChunkX = PHP_INT_MAX;
        public int $currentChunkZ = PHP_INT_MAX;
        public int $currentSubChunkY = PHP_INT_MAX;

        public function __construct(
            private ChunkManager $world
        ) {
        }

        public function moveTo(int $x, int $y, int $z): int
        {
            $chunkX = $x >> 4;
            $chunkY = $y >> 4;
            $chunkZ = $z >> 4;
            if ($chunkY < Chunk::MIN_SUBCHUNK_INDEX || $chunkY > Chunk::MAX_SUBCHUNK_INDEX) {
                $this->invalidate();

                return SubChunkExplorerStatus::INVALID;
            }
            if ($this->currentChunkX !== $chunkX || $this->currentChunkZ !== $chunkZ) {
                return $this->moveToChunk($chunkX, $chunkY, $chunkZ);
            }
            if ($this->currentSubChunkY !== $chunkY) {
                $this->currentSubChunkY = $chunkY;
                $this->currentSubChunk = $this->currentChunk?->getSubChunk($chunkY);

                return SubChunkExplorerStatus::MOVED;
            }

            return SubChunkExplorerStatus::OK;
        }

        public function moveToChunk(int $chunkX, int $chunkY, int $chunkZ): int
        {
            if ($chunkY < Chunk::MIN_SUBCHUNK_INDEX || $chunkY > Chunk::MAX_SUBCHUNK_INDEX) {
                $this->invalidate();

                return SubChunkExplorerStatus::INVALID;
            }
            $chunk = $this->world->getChunk($chunkX, $chunkZ);
            if ($chunk === null) {
                $this->invalidate();

                return SubChunkExplorerStatus::INVALID;
            }
            $this->currentChunk = $chunk;
            $this->currentChunkX = $chunkX;
            $this->currentChunkZ = $chunkZ;
            $this->currentSubChunkY = $chunkY;
            $this->currentSubChunk = $chunk->getSubChunk($chunkY);

            return SubChunkExplorerStatus::MOVED;
        }

        public function isValid(): bool
        {
            return $this->currentChunk !== null && $this->currentSubChunk !== null;
        }

        public function invalidate(): void
        {
            $this->currentChunk = null;
            $this->currentSubChunk = null;
            $this->currentChunkX = PHP_INT_MAX;
            $this->currentChunkZ = PHP_INT_MAX;
            $this->currentSubChunkY = PHP_INT_MAX;
        }
    }
}

namespace pocketmine\world\light {

    use pocketmine\world\format\LightArray;

    /**
     * PM \pocketmine\world\light\LightPropagationContext: colas y visitados
     * usados durante la propagacion de luz.
     */
    final class LightPropagationContext
    {
        /** @var array<int, array{int, int, int, int}> */
        public array $removeQueue = [];
        /** @var array<int, array{int, int, int, int}> */
        public array $spreadQueue = [];
        /** @var array<int, true> */
        public array $removeVisited = [];
        /** @var array<int, true> */
        public array $spreadVisited = [];
        public int $removeQueueIndex = 0;
        public int $spreadQueueIndex = 0;

        public function __construct()
        {
        }

        public static function blockHash(int $x, int $y, int $z): int
        {
            return (($x & 0x3FFFFFF) << 38) | (($z & 0x3FFFFFF) << 12) | ($y & 0xFFF);
        }
    }
}

namespace pocketmine\world\light {

    use pocketmine\world\format\LightArray;
    use pocketmine\world\format\SubChunk;
    use pocketmine\world\utils\SubChunkExplorer;
    use pocketmine\world\utils\SubChunkExplorerStatus;

    /**
     * PM \pocketmine\world\light\LightUpdate: motor generico de propagacion.
     *
     * DEGRADACION: el SubChunk del puente no expone LightArray (la luz real la
     * gestiona Rust). Los niveles se guardan en un almacen estatico por
     * chunk/subchunk, de modo que la API y el algoritmo funcionan y los
     * plugins pueden consultarlos, pero no se serializan en el chunk.
     */
    abstract class LightUpdate
    {
        public const BASE_LIGHT_FILTER = 1;

        /** @var array<string, LightArray> */
        protected static array $lightArrays = [];

        /** @var array<int, array{int, int, int, int}> */
        protected array $updateNodes = [];

        /**
         * @param int[] $lightFilters
         */
        public function __construct(
            protected SubChunkExplorer $subChunkExplorer,
            protected array $lightFilters
        ) {
        }

        abstract protected function getCurrentLightArray(): LightArray;

        abstract public function recalculateNode(int $x, int $y, int $z): void;

        abstract public function recalculateChunk(int $chunkX, int $chunkZ): int;

        protected static function storeKey(int $chunkX, int $chunkY, int $chunkZ): string
        {
            return $chunkX . ":" . $chunkY . ":" . $chunkZ;
        }

        public static function getOrCreateLightArray(int $chunkX, int $chunkY, int $chunkZ): LightArray
        {
            $key = self::storeKey($chunkX, $chunkY, $chunkZ);
            if (!isset(self::$lightArrays[$key])) {
                // LightArray recibe el payload crudo de 2048 bytes (nibbles).
                self::$lightArrays[$key] = new LightArray(str_repeat("\x00", 2048));
            }

            return self::$lightArrays[$key];
        }

        protected function getEffectiveLight(int $x, int $y, int $z): int
        {
            if ($this->subChunkExplorer->moveTo($x, $y, $z) !== SubChunkExplorerStatus::INVALID) {
                return $this->getCurrentLightArray()->get($x & 0x0f, $y & 0x0f, $z & 0x0f);
            }

            return 0;
        }

        protected function getHighestAdjacentLight(int $x, int $y, int $z): int
        {
            $max = 0;
            foreach ([[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] as [$dx, $dy, $dz]) {
                $level = $this->getEffectiveLight($x + $dx, $y + $dy, $z + $dz);
                if ($level > $max) {
                    $max = $level;
                }
            }

            return $max;
        }

        public function setAndUpdateLight(int $x, int $y, int $z, int $newLevel): void
        {
            $this->updateNodes[LightPropagationContext::blockHash($x, $y, $z)] = [$x, $y, $z, $newLevel];
        }

        private function prepareNodes(): LightPropagationContext
        {
            $context = new LightPropagationContext();
            foreach ($this->updateNodes as [$x, $y, $z, $newLevel]) {
                $key = LightPropagationContext::blockHash($x, $y, $z);
                $oldLevel = $this->getEffectiveLight($x, $y, $z);
                if ($oldLevel > $newLevel) {
                    $context->removeQueue[] = [$x, $y, $z, $oldLevel];
                }
                $context->spreadQueue[] = [$x, $y, $z, $newLevel];
                $context->removeVisited[$key] = true;
                $context->spreadVisited[$key] = true;
            }

            return $context;
        }

        public function execute(): int
        {
            $context = $this->prepareNodes();
            $changed = 0;

            // Fase 1: apagar la luz que ya no corresponde (BFS de eliminacion).
            while (isset($context->removeQueue[$context->removeQueueIndex])) {
                [$x, $y, $z, $oldLevel] = $context->removeQueue[$context->removeQueueIndex++];
                if ($this->subChunkExplorer->moveTo($x, $y, $z) === SubChunkExplorerStatus::INVALID) {
                    continue;
                }
                $this->getCurrentLightArray()->set($x & 0x0f, $y & 0x0f, $z & 0x0f, 0);
                $changed++;
                foreach ([[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] as [$dx, $dy, $dz]) {
                    $nx = $x + $dx;
                    $ny = $y + $dy;
                    $nz = $z + $dz;
                    $key = LightPropagationContext::blockHash($nx, $ny, $nz);
                    if (isset($context->removeVisited[$key])) {
                        continue;
                    }
                    $level = $this->getEffectiveLight($nx, $ny, $nz);
                    if ($level === 0) {
                        continue;
                    }
                    if ($level < $oldLevel) {
                        $context->removeVisited[$key] = true;
                        $context->removeQueue[] = [$nx, $ny, $nz, $level];
                    } else {
                        $context->spreadQueue[] = [$nx, $ny, $nz, $level];
                    }
                }
            }

            // Fase 2: propagar la luz nueva (BFS de difusion).
            while (isset($context->spreadQueue[$context->spreadQueueIndex])) {
                [$x, $y, $z, $level] = $context->spreadQueue[$context->spreadQueueIndex++];
                if ($this->subChunkExplorer->moveTo($x, $y, $z) === SubChunkExplorerStatus::INVALID) {
                    continue;
                }
                if ($level <= 0) {
                    continue;
                }
                $this->getCurrentLightArray()->set($x & 0x0f, $y & 0x0f, $z & 0x0f, $level);
                $changed++;
                foreach ([[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] as [$dx, $dy, $dz]) {
                    $nx = $x + $dx;
                    $ny = $y + $dy;
                    $nz = $z + $dz;
                    $key = LightPropagationContext::blockHash($nx, $ny, $nz);
                    if (isset($context->spreadVisited[$key])) {
                        continue;
                    }
                    $context->spreadVisited[$key] = true;
                    $target = $this->subChunkExplorer->moveTo($nx, $ny, $nz);
                    if ($target === SubChunkExplorerStatus::INVALID) {
                        continue;
                    }
                    $stateId = $this->subChunkExplorer->currentSubChunk?->getBlockStateId($nx & 0x0f, $ny & 0x0f, $nz & 0x0f) ?? 0;
                    $filter = max(self::BASE_LIGHT_FILTER, $this->lightFilters[$stateId] ?? self::BASE_LIGHT_FILTER);
                    $newLevel = $level - $filter;
                    if ($newLevel > 0 && $newLevel > $this->getEffectiveLight($nx, $ny, $nz)) {
                        $context->spreadQueue[] = [$nx, $ny, $nz, $newLevel];
                    }
                }
            }

            $this->updateNodes = [];

            return $changed;
        }

        protected function computeRemoveLight(int $x, int $y, int $z, int $oldAdjacentLevel, LightPropagationContext $context, LightArray $lightArray): void
        {
            $context->removeQueue[] = [$x, $y, $z, $oldAdjacentLevel];
        }

        protected function computeSpreadLight(int $x, int $y, int $z, int $newAdjacentLevel, LightPropagationContext $context, LightArray $lightArray, SubChunk $subChunk, int $side): void
        {
            $context->spreadQueue[] = [$x, $y, $z, $newAdjacentLevel];
        }
    }
}

namespace pocketmine\world\light {

    use pocketmine\block\RuntimeBlockStateRegistry;
    use pocketmine\world\format\LightArray;
    use pocketmine\world\format\SubChunk;
    use pocketmine\world\utils\SubChunkExplorer;

    /**
     * PM \pocketmine\world\light\BlockLightUpdate: luz de bloque (antorchas,
     * lava, etc.).
     *
     * DEGRADACION: los filtros de luz se calculan desde
     * RuntimeBlockStateRegistry::getAllStates() porque el registro del puente no
     * expone lightFilter/light; ver LightUpdate para el almacen de niveles.
     */
    class BlockLightUpdate extends LightUpdate
    {
        /** @var array<int, int>|null */
        private static ?array $filters = null;

        public function __construct(SubChunkExplorer $subChunkExplorer, array $lightFilters = [], array $light = [])
        {
            if (self::$filters === null) {
                self::$filters = [];
                foreach (RuntimeBlockStateRegistry::getInstance()->getAllStates() as $stateId => $block) {
                    self::$filters[$stateId] = max(1, 15 - $block->getLightLevel());
                }
            }
            parent::__construct($subChunkExplorer, $lightFilters !== [] ? $lightFilters : self::$filters);
        }

        protected function getCurrentLightArray(): LightArray
        {
            return self::getOrCreateLightArray(
                $this->subChunkExplorer->currentChunkX,
                $this->subChunkExplorer->currentSubChunkY,
                $this->subChunkExplorer->currentChunkZ
            );
        }

        public function recalculateNode(int $x, int $y, int $z): void
        {
            if ($this->subChunkExplorer->moveTo($x, $y, $z) === \pocketmine\world\utils\SubChunkExplorerStatus::INVALID) {
                return;
            }
            $stateId = $this->subChunkExplorer->currentSubChunk?->getBlockStateId($x & 0x0f, $y & 0x0f, $z & 0x0f) ?? 0;
            $emission = 15 - (self::$filters[$stateId] ?? 15);
            $this->setAndUpdateLight($x, $y, $z, $emission > 0 ? $emission : $this->getHighestAdjacentLight($x, $y, $z) - 1);
        }

        public function recalculateChunk(int $chunkX, int $chunkZ): int
        {
            $count = 0;
            for ($subChunkY = \pocketmine\world\format\Chunk::MIN_SUBCHUNK_INDEX; $subChunkY <= \pocketmine\world\format\Chunk::MAX_SUBCHUNK_INDEX; ++$subChunkY) {
                $array = self::getOrCreateLightArray($chunkX, $subChunkY, $chunkZ);
                $array->fill(0);
            }
            $chunk = $this->subChunkExplorer->moveToChunk($chunkX, 0, $chunkZ) !== \pocketmine\world\utils\SubChunkExplorerStatus::INVALID
                ? $this->subChunkExplorer->currentChunk
                : null;
            if ($chunk === null) {
                return 0;
            }
            foreach ($chunk->getSubChunks() as $y => $subChunk) {
                $count += $this->scanForLightEmittingBlocks($subChunk, $chunkX << 4, $y << 4, $chunkZ << 4);
            }

            return $count;
        }

        private function scanForLightEmittingBlocks(SubChunk $subChunk, int $baseX, int $baseY, int $baseZ): int
        {
            $count = 0;
            for ($x = 0; $x < 16; ++$x) {
                for ($y = 0; $y < 16; ++$y) {
                    for ($z = 0; $z < 16; ++$z) {
                        $stateId = $subChunk->getBlockStateId($x, $y, $z);
                        $emission = 15 - (self::$filters[$stateId] ?? 15);
                        if ($emission > 0) {
                            $this->setAndUpdateLight($baseX + $x, $baseY + $y, $baseZ + $z, $emission);
                            $count++;
                        }
                    }
                }
            }

            return $count;
        }
    }
}

namespace pocketmine\world\light {

    use pocketmine\block\RuntimeBlockStateRegistry;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\LightArray;
    use pocketmine\world\utils\SubChunkExplorer;
    use pocketmine\world\World;

    /**
     * PM \pocketmine\world\light\SkyLightUpdate: luz solar con altura de cielo.
     *
     * DEGRADACION: la altura de cielo se calcula con Chunk::getHighestBlockAt()
     * (el puente no expone HeightArray propio); los niveles viven en el almacen
     * estatico de LightUpdate.
     */
    class SkyLightUpdate extends LightUpdate
    {
        /** @var array<int, bool>|null */
        private static ?array $directSkyLightBlockers = null;

        public function __construct(SubChunkExplorer $subChunkExplorer, array $lightFilters = [], array $directSkyLightBlockers = [])
        {
            if (self::$directSkyLightBlockers === null) {
                self::$directSkyLightBlockers = [];
                foreach (RuntimeBlockStateRegistry::getInstance()->getAllStates() as $stateId => $block) {
                    if ($block->blocksDirectSkyLight()) {
                        self::$directSkyLightBlockers[$stateId] = true;
                    }
                }
            }
            parent::__construct($subChunkExplorer, $lightFilters);
        }

        protected function getCurrentLightArray(): LightArray
        {
            return self::getOrCreateLightArray(
                $this->subChunkExplorer->currentChunkX,
                $this->subChunkExplorer->currentSubChunkY,
                $this->subChunkExplorer->currentChunkZ
            );
        }

        protected function getEffectiveLight(int $x, int $y, int $z): int
        {
            return $this->subChunkExplorer->moveTo($x, $y, $z) === \pocketmine\world\utils\SubChunkExplorerStatus::INVALID
                ? 0
                : $this->getCurrentLightArray()->get($x & 0x0f, $y & 0x0f, $z & 0x0f);
        }

        public function recalculateNode(int $x, int $y, int $z): void
        {
            if ($this->subChunkExplorer->moveTo($x, $y, $z) === \pocketmine\world\utils\SubChunkExplorerStatus::INVALID) {
                return;
            }
            $chunk = $this->subChunkExplorer->currentChunk;
            if ($chunk === null) {
                return;
            }
            $height = $chunk->getHighestBlockAt($x & 0x0f, $z & 0x0f);
            $this->setAndUpdateLight($x, $y, $z, $height !== null && $y > $height ? 15 : $this->getHighestAdjacentLight($x, $y, $z) - 1);
        }

        public function recalculateChunk(int $chunkX, int $chunkZ): int
        {
            for ($subChunkY = Chunk::MIN_SUBCHUNK_INDEX; $subChunkY <= Chunk::MAX_SUBCHUNK_INDEX; ++$subChunkY) {
                self::getOrCreateLightArray($chunkX, $subChunkY, $chunkZ)->fill(0);
            }
            if ($this->subChunkExplorer->moveToChunk($chunkX, 0, $chunkZ) === \pocketmine\world\utils\SubChunkExplorerStatus::INVALID) {
                return 0;
            }
            $chunk = $this->subChunkExplorer->currentChunk;
            if ($chunk === null) {
                return 0;
            }
            $count = 0;
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $height = $chunk->getHighestBlockAt($x, $z);
                    if ($height === null) {
                        continue;
                    }
                    for ($y = $height + 1; $y < World::Y_MAX; ++$y) {
                        $this->setAndUpdateLight(($chunkX << 4) + $x, $y, ($chunkZ << 4) + $z, 15);
                        $count++;
                    }
                }
            }

            return $count;
        }

        private static function recalculateHeightMap(Chunk $chunk, array $directSkyLightBlockers): array
        {
            $heightMap = [];
            for ($x = 0; $x < 16; ++$x) {
                for ($z = 0; $z < 16; ++$z) {
                    $heightMap[$x + ($z << 4)] = self::recalculateHeightMapColumn($chunk, $x, $z, $directSkyLightBlockers);
                }
            }

            return $heightMap;
        }

        private static function recalculateHeightMapColumn(Chunk $chunk, int $x, int $z, array $directSkyLightBlockers): int
        {
            $height = $chunk->getHighestBlockAt($x, $z);

            return $height ?? World::Y_MIN - 1;
        }
    }
}

namespace pocketmine\world\light {

    use pocketmine\scheduler\AsyncTask;
    use pocketmine\world\format\Chunk;
    use pocketmine\world\format\io\FastChunkSerializer;
    use pocketmine\world\format\LightArray;
    use pocketmine\world\SimpleChunkManager;
    use pocketmine\world\utils\SubChunkExplorer;
    use pocketmine\world\World;

    /**
     * PM \pocketmine\world\light\LightPopulationTask: calcula luz de bloque y
     * solar de un chunk en un worker.
     *
     * DEGRADACION: el chunk del puente no guarda LightArrays, asi que el
     * callback recibe los arrays calculados (como PM5) y el chunk en si no se
     * modifica; tampoco hay setLightPopulated() ni getHeightMapArray().
     */
    class LightPopulationTask extends AsyncTask
    {
        private const TLS_KEY_COMPLETION_CALLBACK = "onCompletion";

        public string $chunk;
        private string $resultBlockLightArrays;
        private string $resultSkyLightArrays;

        public function __construct(Chunk $chunk, \Closure $onCompletion)
        {
            $this->chunk = FastChunkSerializer::serializeTerrain($chunk);
            $this->storeLocal(self::TLS_KEY_COMPLETION_CALLBACK, $onCompletion);
        }

        public function onRun(): void
        {
            $chunk = FastChunkSerializer::deserializeTerrain($this->chunk);
            $manager = new SimpleChunkManager(World::Y_MIN, World::Y_MAX);
            $manager->setChunk(0, 0, $chunk);
            $blockLightArrays = [];
            $skyLightArrays = [];
            foreach ([
                "Block" => new BlockLightUpdate(new SubChunkExplorer($manager)),
                "Sky" => new SkyLightUpdate(new SubChunkExplorer($manager))
            ] as $name => $update) {
                $update->recalculateChunk(0, 0);
                $update->execute();
                $arrays = [];
                for ($subChunkY = Chunk::MIN_SUBCHUNK_INDEX; $subChunkY <= Chunk::MAX_SUBCHUNK_INDEX; ++$subChunkY) {
                    $arrays[$subChunkY] = $update instanceof SkyLightUpdate
                        ? SkyLightUpdate::getOrCreateLightArray(0, $subChunkY, 0)
                        : BlockLightUpdate::getOrCreateLightArray(0, $subChunkY, 0);
                    $arrays[$subChunkY] = $arrays[$subChunkY]->getData();
                }
                if ($name === "Block") {
                    $blockLightArrays = $arrays;
                } else {
                    $skyLightArrays = $arrays;
                }
            }
            $this->resultBlockLightArrays = serialize($blockLightArrays);
            $this->resultSkyLightArrays = serialize($skyLightArrays);
        }

        public function onCompletion(): void
        {
            $callback = $this->fetchLocal(self::TLS_KEY_COMPLETION_CALLBACK);
            $callback(unserialize($this->resultBlockLightArrays), unserialize($this->resultSkyLightArrays), []);
        }
    }
}
