<?php

declare(strict_types=1);

/*
 * Crafteo, utilidades y clases raíz de PM5 — puerto de paridad (fase 22).
 *
 * 38 tipos portados desde `target/axolotl-pm/src`: 7 clases raíz de `pocketmine`,
 * 6 de `pocketmine\crafting` (incluido el enum ShapelessRecipeType), 8 modelos
 * de `pocketmine\crafting\json` y 17 de `pocketmine\utils`.
 *
 * Reglas del puerto:
 * - Se respetan FQCN, namespace, constantes, propiedades tipadas y firmas
 *   públicas de PM5.
 * - La lógica es PHP puro; cuando el puente no expone un host call, un tipo o
 *   un ayudante de PM5, se degrada y se documenta con DEGRADACION.
 * - Los padres, interfaces y traits viven en los módulos del runtime
 *   (`thread.php`, `crafting.php`, `text.php`, `registry.php`, ...) y NO se
 *   redeclaran aquí.
 *
 * DEGRADACIONES GLOBALES
 * - `\PrefixedLogger` no existe en el runtime: el prefijo se escribe a mano en
 *   los mensajes (`GarbageCollectorManager`, `MemoryManager`) o se usa el
 *   logger recibido tal cual.
 * - `\GlobalLogger` no existe: `Process::kill()` y `Timezone::init()` no
 *   sincronizan el buffer del MainLogger; escriben a STDERR cuando hace falta.
 * - `pocketmine\utils\Utils::getOS()`/constantes `OS_*` no están portados:
 *   se usa `PHP_OS_FAMILY`/`PHP_OS`.
 * - `pocketmine\errorhandler\ErrorToExceptionHandler` no existe: los
 *   wrappers de `Filesystem` usan `@` + `error_get_last()`.
 * - `Symfony\Component\Filesystem\Path` no está disponible: las rutas se
 *   unen con `DIRECTORY_SEPARATOR`.
 */

namespace pocketmine {

    use pocketmine\timings\TimingsHandler;
    use pocketmine\utils\Config;

    /**
     * PM `pocketmine\BootstrapOptions`: constantes de las opciones de línea de
     * comandos soportadas por el servidor.
     *
     * @internal
     */
    final class BootstrapOptions
    {
        private function __construct()
        {
            // NOOP
        }

        /** Desactiva el asistente de configuración del primer arranque. */
        public const NO_WIZARD = 'no-wizard';
        /** Fuerza la desactivación de color y formato en consola. */
        public const DISABLE_ANSI = 'disable-ansi';
        /** Fuerza la activación de color y formato en consola. */
        public const ENABLE_ANSI = 'enable-ansi';
        /** Ruta donde buscar plugins. */
        public const PLUGINS = 'plugins';
        /** Ruta donde guardar y cargar los datos del servidor. */
        public const DATA = 'data';
        /** Muestra la versión básica del servidor y sale. */
        public const VERSION = 'version';
        /** Desactiva la escritura de logs en server.log. */
        public const NO_LOG_FILE = 'no-log-file';
    }

    /**
     * PM `pocketmine\ServerProperties`: constantes de las propiedades de
     * `server.properties`.
     *
     * @internal
     */
    final class ServerProperties
    {
        private function __construct()
        {
            // NOOP
        }

        public const AUTO_SAVE = 'auto-save';
        public const DEFAULT_WORLD_GENERATOR = 'level-type';
        public const DEFAULT_WORLD_GENERATOR_SETTINGS = 'generator-settings';
        public const DEFAULT_WORLD_NAME = 'level-name';
        public const DEFAULT_WORLD_SEED = 'level-seed';
        public const DIFFICULTY = 'difficulty';
        public const ENABLE_IPV6 = 'enable-ipv6';
        public const ENABLE_QUERY = 'enable-query';
        public const FORCE_GAME_MODE = 'force-gamemode';
        public const GAME_MODE = 'gamemode';
        public const HARDCORE = 'hardcore';
        public const LANGUAGE = 'language';
        public const MAX_PLAYERS = 'max-players';
        public const MOTD = 'motd';
        public const PVP = 'pvp';
        public const SERVER_IPV4 = 'server-ip';
        public const SERVER_IPV6 = 'server-ipv6';
        public const SERVER_PORT_IPV4 = 'server-port';
        public const SERVER_PORT_IPV6 = 'server-portv6';
        public const VIEW_DISTANCE = 'view-distance';
        public const WHITELIST = 'white-list';
        public const XBOX_AUTH = 'xbox-auth';
    }

    /**
     * PM `pocketmine\ServerConfigGroup`: vista combinada de `pocketmine.yml`
     * (`getProperty*`) y `server.properties` (`getConfig*`), con las opciones de
     * línea de comandos tomando prioridad.
     *
     * Las claves de `getProperty*` son anidadas (`memory.main-limit`) y las de
     * `getConfig*` planas, igual que en PM5.
     */
    final class ServerConfigGroup
    {
        /**
         * @var mixed[]
         * @phpstan-var array<string, mixed>
         */
        private array $propertyCache = [];

        public function __construct(
            private Config $pocketmineYml,
            private Config $serverProperties
        ) {
        }

        public function getProperty(string $variable, mixed $defaultValue = null): mixed
        {
            if (!array_key_exists($variable, $this->propertyCache)) {
                $v = getopt('', ["$variable::"]);
                if (isset($v[$variable])) {
                    $this->propertyCache[$variable] = $v[$variable];
                } else {
                    $this->propertyCache[$variable] = $this->pocketmineYml->getNested($variable);
                }
            }

            return $this->propertyCache[$variable] ?? $defaultValue;
        }

        public function getPropertyBool(string $variable, bool $defaultValue): bool
        {
            return (bool) $this->getProperty($variable, $defaultValue);
        }

        public function getPropertyInt(string $variable, int $defaultValue): int
        {
            return (int) $this->getProperty($variable, $defaultValue);
        }

        public function getPropertyString(string $variable, string $defaultValue): string
        {
            return (string) $this->getProperty($variable, $defaultValue);
        }

        public function getConfigString(string $variable, string $defaultValue = ''): string
        {
            $v = getopt('', ["$variable::"]);
            if (isset($v[$variable])) {
                return (string) $v[$variable];
            }

            return $this->serverProperties->exists($variable) ? (string) $this->serverProperties->get($variable) : $defaultValue;
        }

        public function setConfigString(string $variable, string $value): void
        {
            $this->serverProperties->set($variable, $value);
        }

        public function getConfigInt(string $variable, int $defaultValue = 0): int
        {
            $v = getopt('', ["$variable::"]);
            if (isset($v[$variable])) {
                return (int) $v[$variable];
            }

            return $this->serverProperties->exists($variable) ? (int) $this->serverProperties->get($variable) : $defaultValue;
        }

        public function setConfigInt(string $variable, int $value): void
        {
            $this->serverProperties->set($variable, $value);
        }

        public function getConfigBool(string $variable, bool $defaultValue = false): bool
        {
            $v = getopt('', ["$variable::"]);
            if (isset($v[$variable])) {
                $value = $v[$variable];
            } else {
                $value = $this->serverProperties->exists($variable) ? $this->serverProperties->get($variable) : $defaultValue;
            }
            if (is_bool($value)) {
                return $value;
            }
            if (is_int($value)) {
                return $value !== 0;
            }
            if (is_string($value)) {
                switch (strtolower($value)) {
                    case 'on':
                    case 'true':
                    case '1':
                    case 'yes':
                        return true;
                }
            }

            return false;
        }

        public function setConfigBool(string $variable, bool $value): void
        {
            $this->serverProperties->set($variable, $value ? '1' : '0');
        }

        /**
         * Guarda los dos ficheros si cambiaron.
         *
         * DEGRADACION: el `Config` del puente no registra cambios ni expone
         * `hasChanged()`; sin esa información no se puede distinguir un fichero
         * sucio, así que se guarda siempre (equivalente a "guardar todo").
         */
        public function save(): void
        {
            if (!method_exists($this->serverProperties, 'hasChanged') || $this->serverProperties->hasChanged()) {
                $this->serverProperties->save();
            }
            if (!method_exists($this->pocketmineYml, 'hasChanged') || $this->pocketmineYml->hasChanged()) {
                $this->pocketmineYml->save();
            }
        }
    }

    /**
     * PM `pocketmine\GarbageCollectorManager`: dispara el recolector de ciclos
     * de PHP de forma manual, con un umbral dinámico parecido al de Zend.
     *
     * El comportamiento de disparo está adaptado de `Zend/zend_gc.c` (PHP
     * 8.3.14) tal como en PM5.
     *
     * DEGRADACION
     * - `\PrefixedLogger` no existe: el prefijo "Cyclic Garbage Collector" se
     *   añade al mensaje.
     * - PHP 8.2 no expone `gc_status()["roots"]` (llegó en 8.3): se usa
     *   `threshold` como aproximación y, si tampoco existe, 0.
     */
    final class GarbageCollectorManager
    {
        private const GC_THRESHOLD_TRIGGER = 100;
        private const GC_THRESHOLD_MAX = 1_000_000_000;
        private const GC_THRESHOLD_DEFAULT = 10_001;
        private const GC_THRESHOLD_STEP = 10_000;

        private int $threshold = self::GC_THRESHOLD_DEFAULT;
        private int $collectionTimeTotalNs = 0;
        private int $runs = 0;

        private \Logger $logger;
        private TimingsHandler $timings;
        private string $logPrefix = 'Cyclic Garbage Collector';

        public function __construct(
            \Logger $logger,
            ?TimingsHandler $parentTimings
        ) {
            gc_disable();
            $this->logger = $logger;
            $this->timings = new TimingsHandler('Cyclic Garbage Collector', $parentTimings);
        }

        private function adjustGcThreshold(int $cyclesCollected, int $rootsAfterGC): void
        {
            // Heurística sencilla de Zend: si se recolectaron "pocos" ciclos o
            // quedan demasiadas raíces, se sube el umbral en un paso fijo; si
            // sobra margen, se baja hasta el valor por defecto.
            if ($cyclesCollected < self::GC_THRESHOLD_TRIGGER || $rootsAfterGC >= $this->threshold) {
                $this->threshold = min(self::GC_THRESHOLD_MAX, $this->threshold + self::GC_THRESHOLD_STEP);
            } elseif ($this->threshold > self::GC_THRESHOLD_DEFAULT) {
                $this->threshold = max(self::GC_THRESHOLD_DEFAULT, $this->threshold - self::GC_THRESHOLD_STEP);
            }
        }

        public function getThreshold(): int
        {
            return $this->threshold;
        }

        public function getCollectionTimeTotalNs(): int
        {
            return $this->collectionTimeTotalNs;
        }

        public function maybeCollectCycles(): int
        {
            $status = gc_status();
            $rootsBefore = (int) ($status['roots'] ?? $status['threshold'] ?? 0);
            if ($rootsBefore < $this->threshold) {
                return 0;
            }

            $this->timings->startTiming();

            $start = hrtime(true);
            $cycles = gc_collect_cycles();
            $end = hrtime(true);

            $status = gc_status();
            $rootsAfter = (int) ($status['roots'] ?? $status['threshold'] ?? 0);
            $this->adjustGcThreshold($cycles, $rootsAfter);

            $this->timings->stopTiming();

            $time = $end - $start;
            $this->collectionTimeTotalNs += $time;
            $this->runs++;
            $this->logger->info(sprintf(
                '[%s] Run #%d took %s ms (%s -> %s roots, %s cycles collected) - cumulative GC time: %s ms',
                $this->logPrefix,
                $this->runs,
                number_format($time / 1_000_000, 2),
                $rootsBefore,
                $rootsAfter,
                $cycles,
                number_format($this->collectionTimeTotalNs / 1_000_000, 2)
            ));

            return $cycles;
        }
    }

    /**
     * PM `pocketmine\MemoryDump`: volcado estático de memoria a una carpeta en
     * formato JavaScript, invocable desde cualquier hilo.
     *
     * DEGRADACION
     * - `Utils::assumeNotFalse()`, `promoteKeys()`, `stringifyKeys()`,
     *   `printable()` y `getNiceClosureName()` no están portados: se sustituyen
     *   por helpers privados equivalentes.
     * - `Symfony\...\Path::join()` no existe: `joinPath()` propio.
     * - `file_exists`/`mkdir`/`fopen` se usan con `@` y comprobación explícita,
     *   porque `ErrorToExceptionHandler` tampoco está en el runtime.
     */
    final class MemoryDump
    {
        private function __construct()
        {
            // NOOP
        }

        /**
         * Volcado de memoria estático accesible desde cualquier hilo.
         */
        public static function dumpMemory(mixed $startingObject, string $outputFolder, int $maxNesting, int $maxStringSize, \Logger $logger): void
        {
            $hardLimit = ini_get('memory_limit');
            if ($hardLimit === false) {
                $hardLimit = '-1';
            }
            @ini_set('memory_limit', '-1');
            $gcEnabled = gc_enabled();
            gc_disable();

            if (!file_exists($outputFolder)) {
                @mkdir($outputFolder, 0777, true);
            }

            $obData = fopen(self::joinPath($outputFolder, 'objects.js'), 'wb+');
            if ($obData === false) {
                throw new \pocketmine\utils\AssumptionFailedError("No se pudo abrir objects.js en $outputFolder");
            }

            $objects = [];
            $refCounts = [];
            $instanceCounts = [];
            $staticProperties = [];
            $staticCount = 0;
            $functionStaticVars = [];
            $functionStaticVarsCount = 0;

            foreach (get_declared_classes() as $className) {
                $reflection = new \ReflectionClass($className);
                $staticProperties[$className] = [];
                foreach ($reflection->getProperties() as $property) {
                    if (!$property->isStatic() || $property->getDeclaringClass()->getName() !== $className) {
                        continue;
                    }
                    if (!$property->isInitialized()) {
                        continue;
                    }

                    $staticCount++;
                    $staticProperties[$className][$property->getName()] = self::continueDump($property->getValue(), $objects, $refCounts, 0, $maxNesting, $maxStringSize);
                }

                if (count($staticProperties[$className]) === 0) {
                    unset($staticProperties[$className]);
                }

                foreach ($reflection->getMethods() as $method) {
                    if ($method->getDeclaringClass()->getName() !== $reflection->getName()) {
                        continue;
                    }
                    $methodStatics = [];
                    foreach (self::stringifyKeys($method->getStaticVariables()) as $name => $variable) {
                        $methodStatics[$name] = self::continueDump($variable, $objects, $refCounts, 0, $maxNesting, $maxStringSize);
                    }
                    if (count($methodStatics) > 0) {
                        $functionStaticVars[$className . '::' . $method->getName()] = $methodStatics;
                        $functionStaticVarsCount += count($methodStatics);
                    }
                }
            }

            file_put_contents(self::joinPath($outputFolder, 'staticProperties.js'), json_encode($staticProperties, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR));
            $logger->info("Wrote $staticCount static properties");

            $globalVariables = [];
            $globalCount = 0;

            $ignoredGlobals = [
                'GLOBALS' => true,
                '_SERVER' => true,
                '_REQUEST' => true,
                '_POST' => true,
                '_GET' => true,
                '_FILES' => true,
                '_ENV' => true,
                '_COOKIE' => true,
                '_SESSION' => true,
            ];

            foreach (self::stringifyKeys($GLOBALS) as $varName => $value) {
                if (isset($ignoredGlobals[$varName])) {
                    continue;
                }
                $globalCount++;
                $globalVariables[$varName] = self::continueDump($value, $objects, $refCounts, 0, $maxNesting, $maxStringSize);
            }

            file_put_contents(self::joinPath($outputFolder, 'globalVariables.js'), json_encode($globalVariables, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR));
            $logger->info("Wrote $globalCount global variables");

            foreach (get_defined_functions()['user'] as $function) {
                $reflect = new \ReflectionFunction($function);

                $vars = [];
                foreach (self::stringifyKeys($reflect->getStaticVariables()) as $varName => $variable) {
                    $vars[$varName] = self::continueDump($variable, $objects, $refCounts, 0, $maxNesting, $maxStringSize);
                }
                if (count($vars) > 0) {
                    $functionStaticVars[$function] = $vars;
                    $functionStaticVarsCount += count($vars);
                }
            }
            file_put_contents(self::joinPath($outputFolder, 'functionStaticVars.js'), json_encode($functionStaticVars, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR));
            $logger->info("Wrote $functionStaticVarsCount function static variables");

            $data = self::continueDump($startingObject, $objects, $refCounts, 0, $maxNesting, $maxStringSize);

            do {
                $continue = false;
                foreach ($objects as $hash => $object) {
                    if (!is_object($object)) {
                        continue;
                    }
                    $continue = true;

                    $className = get_class($object);
                    if (!isset($instanceCounts[$className])) {
                        $instanceCounts[$className] = 1;
                    } else {
                        $instanceCounts[$className]++;
                    }

                    $objects[$hash] = true;
                    $info = [
                        'information' => "$hash@$className",
                    ];
                    if ($object instanceof \Closure) {
                        $info['definition'] = self::getNiceClosureName($object);
                        $info['referencedVars'] = [];
                        $reflect = new \ReflectionFunction($object);
                        if (($closureThis = $reflect->getClosureThis()) !== null) {
                            $info['this'] = self::continueDump($closureThis, $objects, $refCounts, 0, $maxNesting, $maxStringSize);
                        }

                        foreach (self::stringifyKeys($reflect->getStaticVariables()) as $name => $variable) {
                            $info['referencedVars'][$name] = self::continueDump($variable, $objects, $refCounts, 0, $maxNesting, $maxStringSize);
                        }
                    } else {
                        $reflection = new \ReflectionObject($object);

                        $info['properties'] = [];

                        for ($original = $reflection; $reflection !== false; $reflection = $reflection->getParentClass()) {
                            foreach ($reflection->getProperties() as $property) {
                                if ($property->isStatic()) {
                                    continue;
                                }

                                $name = $property->getName();
                                if ($reflection !== $original) {
                                    if ($property->isPrivate()) {
                                        $name = $reflection->getName() . ':' . $name;
                                    } else {
                                        continue;
                                    }
                                }
                                if (!$property->isInitialized($object)) {
                                    continue;
                                }

                                $info['properties'][$name] = self::continueDump($property->getValue($object), $objects, $refCounts, 0, $maxNesting, $maxStringSize);
                            }
                        }
                    }

                    fwrite($obData, json_encode($info, JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR) . "\n");
                }
            } while ($continue);

            $logger->info('Wrote ' . count($objects) . ' objects');

            fclose($obData);

            file_put_contents(self::joinPath($outputFolder, 'serverEntry.js'), json_encode($data, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR));
            file_put_contents(self::joinPath($outputFolder, 'referenceCounts.js'), json_encode($refCounts, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR));

            arsort($instanceCounts, SORT_NUMERIC);
            file_put_contents(self::joinPath($outputFolder, 'instanceCounts.js'), json_encode($instanceCounts, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR));

            $logger->info('Finished!');

            @ini_set('memory_limit', $hardLimit);
            if ($gcEnabled) {
                gc_enable();
            }
        }

        /**
         * @param object[]|true[] $objects   parámetro por referencia
         * @param int[]           $refCounts parámetro por referencia
         *
         * @phpstan-param array<string, object|true> $objects
         * @phpstan-param array<string, int> $refCounts
         */
        private static function continueDump(mixed $from, array &$objects, array &$refCounts, int $recursion, int $maxNesting, int $maxStringSize): mixed
        {
            if ($maxNesting <= 0) {
                return '(error) NESTING LIMIT REACHED';
            }

            --$maxNesting;

            if (is_object($from)) {
                if (!isset($objects[$hash = spl_object_hash($from)])) {
                    $objects[$hash] = $from;
                    $refCounts[$hash] = 0;
                }

                ++$refCounts[$hash];

                $data = "(object) $hash";
            } elseif (is_array($from)) {
                if ($recursion >= 5) {
                    return '(error) ARRAY RECURSION LIMIT REACHED';
                }
                $data = [];
                $numeric = 0;
                foreach (self::stringifyKeys($from) as $key => $value) {
                    $data[$numeric] = [
                        'k' => self::continueDump($key, $objects, $refCounts, $recursion + 1, $maxNesting, $maxStringSize),
                        'v' => self::continueDump($value, $objects, $refCounts, $recursion + 1, $maxNesting, $maxStringSize),
                    ];
                    $numeric++;
                }
            } elseif (is_string($from)) {
                $data = '(string) len(' . strlen($from) . ') ' . substr(self::printable($from), 0, $maxStringSize);
            } elseif (is_resource($from)) {
                $data = '(resource) ' . print_r($from, true);
            } elseif (is_float($from)) {
                $data = "(float) $from";
            } else {
                $data = $from;
            }

            return $data;
        }

        private static function joinPath(string $base, string $name): string
        {
            return rtrim($base, '\\/') . DIRECTORY_SEPARATOR . $name;
        }

        /**
         * Equivalente a `Utils::stringifyKeys()`: convierte claves numéricas en
         * cadenas para que `foreach` devuelva siempre strings.
         *
         * @param mixed[] $array
         * @return mixed[]
         */
        private static function stringifyKeys(array $array): array
        {
            $result = [];
            foreach ($array as $key => $value) {
                $result[(string) $key] = $value;
            }
            return $result;
        }

        /** Versión imprimible y corta de una cadena binaria. */
        private static function printable(string $string): string
        {
            return preg_replace_callback('/[^\x20-\x7E\t\r\n]/', static fn(array $m): string => sprintf('%sx%02X', chr(92), ord($m[0])), $string) ?? $string;
        }

        /** Equivalente a `Utils::getNiceClosureName()`. */
        private static function getNiceClosureName(\Closure $closure): string
        {
            $reflect = new \ReflectionFunction($closure);
            if ($reflect->getName() !== '{closure}') {
                return $reflect->getName();
            }
            $file = $reflect->getFileName();
            return $file === false ? 'Closure' : 'Closure@' . $file . ':' . $reflect->getStartLine();
        }
    }
}

namespace pocketmine {

    use pocketmine\event\server\LowMemoryEvent;
    use pocketmine\network\mcpe\cache\ChunkCache;
    use pocketmine\timings\TimingsHandler;
    use pocketmine\utils\Config;
    use pocketmine\utils\Process;

    /**
     * PM pocketmine\MemoryManager: vigila el uso de memoria cada N ticks y
     * dispara GC, limpieza de cachés y eventos de poca memoria.
     *
     * DEGRADACION
     * - PrefixedLogger no existe: "Memory Manager" se antepone al mensaje.
     * - Timings::$memoryManager y Timings::$garbageCollector no existen en el
     *   puente: el tiempo se mide con dos TimingsHandler propios, que siguen
     *   enviando los datos a los padres recibidos del servidor.
     * - GarbageCollectionTask y DumpWorkerMemoryTask no están portados: no se
     *   envía trabajo de GC ni de volcado a los workers asíncronos; el GC se
     *   ejecuta en el hilo principal y dumpWorkers queda documentado pero sin
     *   efecto.
     * - ChunkCache (network_mcpe_compat) y LowMemoryEvent (event_compat)
     *   pueden no estar cargados: se comprueba class_exists() antes de usarlos.
     * - YmlServerProperties no se usa: las claves van como literales de PM5
     *   para no depender de un módulo de compatibilidad opcional.
     * - World::clearCache() no existe en el puente: se comprueba con
     *   method_exists().
     */
    class MemoryManager
    {
        private const DEFAULT_CHECK_RATE = 20; // Server::TARGET_TICKS_PER_SECOND
        private const DEFAULT_CONTINUOUS_TRIGGER_RATE = 40; // 20 * 2
        private const DEFAULT_TICKS_PER_GC = 36_000; // 30 * 60 * 20

        private GarbageCollectorManager $cycleGcManager;

        private int $memoryLimit;
        private int $globalMemoryLimit;
        private int $checkRate;
        private int $checkTicker = 0;
        private bool $lowMemory = false;

        private bool $continuousTrigger = true;
        private int $continuousTriggerRate;
        private int $continuousTriggerCount = 0;
        private int $continuousTriggerTicker = 0;

        private int $garbageCollectionPeriod;
        private int $garbageCollectionTicker = 0;

        private int $lowMemChunkRadiusOverride;

        private bool $dumpWorkers = true;

        private \Logger $logger;
        private string $logPrefix = 'Memory Manager';
        private TimingsHandler $timings;
        private TimingsHandler $garbageCollectorTimings;

        public function __construct(
            private Server $server
        ) {
            $this->logger = $server->getLogger();
            $this->timings = new TimingsHandler('Memory Manager');
            $this->garbageCollectorTimings = new TimingsHandler('Garbage Collector');
            $this->cycleGcManager = new GarbageCollectorManager($this->logger, $this->timings);

            $config = $server->getConfigGroup();
            if (!$config instanceof ServerConfigGroup) {
                // DEGRADACION: Server::getConfigGroup() del puente devuelve el
                // Config de pocketmine.yml, no un ServerConfigGroup; se
                // reconstruye el grupo con lo que el Server expone.
                $basePath = method_exists($server, 'getDataPath') ? $server->getDataPath() : '';
                $config = new ServerConfigGroup(
                    $server->getConfig(),
                    new Config($basePath . 'server.properties', Config::PROPERTIES, [])
                );
            }

            $this->init($config);
        }

        private function init(ServerConfigGroup $config): void
        {
            $this->memoryLimit = $config->getPropertyInt('memory.main-limit', 0) * 1024 * 1024;

            $defaultMemory = 1024;

            if (preg_match('/([0-9]+)([KMGkmg])/', $config->getConfigString('memory-limit', ''), $matches) > 0) {
                $m = (int) $matches[1];
                if ($m <= 0) {
                    $defaultMemory = 0;
                } else {
                    $defaultMemory = match (mb_strtoupper($matches[2])) {
                        'K' => intdiv($m, 1024),
                        'M' => $m,
                        'G' => $m * 1024,
                        default => $m,
                    };
                }
            }

            $hardLimit = $config->getPropertyInt('memory.main-hard-limit', $defaultMemory);

            if ($hardLimit <= 0) {
                @ini_set('memory_limit', '-1');
            } else {
                @ini_set('memory_limit', $hardLimit . 'M');
            }

            $this->globalMemoryLimit = $config->getPropertyInt('memory.global-limit', 0) * 1024 * 1024;
            $this->checkRate = $config->getPropertyInt('memory.check-rate', self::DEFAULT_CHECK_RATE);
            $this->continuousTrigger = $config->getPropertyBool('memory.continuous-trigger', true);
            $this->continuousTriggerRate = $config->getPropertyInt('memory.continuous-trigger-rate', self::DEFAULT_CONTINUOUS_TRIGGER_RATE);

            $this->garbageCollectionPeriod = $config->getPropertyInt('memory.garbage-collection.period', self::DEFAULT_TICKS_PER_GC);

            $this->lowMemChunkRadiusOverride = $config->getPropertyInt('memory.max-chunks.chunk-radius', 4);

            $this->dumpWorkers = $config->getPropertyBool('memory.memory-dump.dump-async-worker', true);
        }

        public function isLowMemory(): bool
        {
            return $this->lowMemory;
        }

        public function getGlobalMemoryLimit(): int
        {
            return $this->globalMemoryLimit;
        }

        /**
         * @deprecated
         */
        public function canUseChunkCache(): bool
        {
            return !$this->lowMemory;
        }

        /**
         * Devuelve el radio de chunks permitido según el uso de memoria actual.
         */
        public function getViewDistance(int $distance): int
        {
            return ($this->lowMemory && $this->lowMemChunkRadiusOverride > 0) ? min($this->lowMemChunkRadiusOverride, $distance) : $distance;
        }

        /**
         * Dispara GC y limpieza de cachés para intentar liberar memoria.
         */
        public function trigger(int $memory, int $limit, bool $global = false, int $triggerCount = 0): void
        {
            $this->logger->debug(sprintf(
                '[%s] %sLow memory triggered, limit %gMB, using %gMB',
                $this->logPrefix,
                $global ? 'Global ' : '',
                round(($limit / 1024) / 1024, 2),
                round(($memory / 1024) / 1024, 2)
            ));
            foreach ($this->server->getWorldManager()->getWorlds() as $world) {
                if (method_exists($world, 'clearCache')) {
                    $world->clearCache(true);
                }
            }
            if (class_exists(ChunkCache::class, false)) {
                ChunkCache::pruneCaches();
            }

            foreach ($this->server->getWorldManager()->getWorlds() as $world) {
                if (method_exists($world, 'doChunkGarbageCollection')) {
                    $world->doChunkGarbageCollection();
                }
            }

            $memoryFreed = 0;
            if (class_exists(LowMemoryEvent::class, false)) {
                $ev = new LowMemoryEvent($memory, $limit, $global, $triggerCount);
                if (method_exists($ev, 'call')) {
                    $ev->call();
                }
                if (method_exists($ev, 'getMemoryFreed')) {
                    $memoryFreed = (int) $ev->getMemoryFreed();
                }
            }

            $cycles = $this->triggerGarbageCollector();

            $this->logger->debug(sprintf('[%s] Freed %gMB, %d cycles', $this->logPrefix, round(($memoryFreed / 1024) / 1024, 2), $cycles));
        }

        /**
         * Llamado cada tick para actualizar el estado del gestor de memoria.
         */
        public function check(): void
        {
            $this->timings->startTiming();

            if (($this->memoryLimit > 0 || $this->globalMemoryLimit > 0) && ++$this->checkTicker >= $this->checkRate) {
                $this->checkTicker = 0;
                $memory = Process::getAdvancedMemoryUsage();
                $trigger = false;
                if ($this->memoryLimit > 0 && $memory[0] > $this->memoryLimit) {
                    $trigger = 0;
                } elseif ($this->globalMemoryLimit > 0 && $memory[1] > $this->globalMemoryLimit) {
                    $trigger = 1;
                }

                if ($trigger !== false) {
                    if ($this->lowMemory && $this->continuousTrigger) {
                        if (++$this->continuousTriggerTicker >= $this->continuousTriggerRate) {
                            $this->continuousTriggerTicker = 0;
                            $this->trigger($memory[$trigger], $this->memoryLimit, $trigger > 0, ++$this->continuousTriggerCount);
                        }
                    } else {
                        $this->lowMemory = true;
                        $this->continuousTriggerCount = 0;
                        $this->trigger($memory[$trigger], $this->memoryLimit, $trigger > 0);
                    }
                } else {
                    $this->lowMemory = false;
                }
            }

            if ($this->garbageCollectionPeriod > 0 && ++$this->garbageCollectionTicker >= $this->garbageCollectionPeriod) {
                $this->garbageCollectionTicker = 0;
                $this->triggerGarbageCollector();
            } else {
                $this->cycleGcManager->maybeCollectCycles();
            }

            $this->timings->stopTiming();
        }

        public function triggerGarbageCollector(): int
        {
            $this->garbageCollectorTimings->startTiming();

            $pool = $this->server->getAsyncPool();
            if (($w = $pool->shutdownUnusedWorkers()) > 0) {
                $this->logger->debug('[' . $this->logPrefix . "] Shut down $w idle async pool workers");
            }
            // DEGRADACION: no existe GarbageCollectionTask; los workers no
            // reciben la tarea de GC, solo se recolecta en el hilo actual.

            $cycles = gc_collect_cycles();
            if (function_exists('gc_mem_caches')) {
                gc_mem_caches();
            }

            $this->garbageCollectorTimings->stopTiming();

            return $cycles;
        }

        /**
         * Vuelca la memoria del servidor en la carpeta indicada.
         */
        public function dumpServerMemory(string $outputFolder, int $maxNesting, int $maxStringSize): void
        {
            $this->logger->notice('[' . $this->logPrefix . '] After the memory dump is done, the server might crash');
            MemoryDump::dumpMemory($this->server, $outputFolder, $maxNesting, $maxStringSize, $this->logger);

            // DEGRADACION: DumpWorkerMemoryTask no está portado, así que no se
            // puede volcar la memoria de los workers asíncronos.
            if ($this->dumpWorkers) {
                $this->logger->debug('[' . $this->logPrefix . '] Async worker memory dump skipped (DumpWorkerMemoryTask no portado)');
            }
        }

        /**
         * Volcado estático accesible desde cualquier hilo.
         *
         * @deprecated
         * @see MemoryDump
         */
        public static function dumpMemory(mixed $startingObject, string $outputFolder, int $maxNesting, int $maxStringSize, \Logger $logger): void
        {
            MemoryDump::dumpMemory($startingObject, $outputFolder, $maxNesting, $maxStringSize, $logger);
        }
    }

    /**
     * PM pocketmine\TimeTrackingSleeperHandler: mide el tiempo de proceso de
     * las notificaciones del SleeperHandler.
     *
     * DEGRADACION: PM5 sobrescribe addNotifier(\Closure): SleeperHandlerEntry
     * para envolver cada handler con timings, pero el SleeperHandler del puente
     * (thread.php) declara addNotifier(SleeperNotifier, \Closure): int. Una
     * firma incompatible impediría declarar la clase, así que addNotifier se
     * hereda sin cambios y solo se instrumenta processNotifications().
     */
    final class TimeTrackingSleeperHandler extends \pocketmine\snooze\SleeperHandler
    {
        private int $notificationProcessingTimeNs = 0;

        public function __construct(
            private TimingsHandler $timings
        ) {
            parent::__construct();
        }

        /**
         * Devuelve el tiempo en nanosegundos dedicado a procesar notificaciones
         * desde el último reinicio del contador.
         */
        public function getNotificationProcessingTime(): int
        {
            return $this->notificationProcessingTimeNs;
        }

        /**
         * Reinicia a cero el contador de tiempo de notificaciones.
         */
        public function resetNotificationProcessingTime(): void
        {
            $this->notificationProcessingTimeNs = 0;
        }

        public function processNotifications(): void
        {
            $startTime = hrtime(true);
            $this->timings->startTiming();
            try {
                parent::processNotifications();
            } finally {
                $this->notificationProcessingTimeNs += hrtime(true) - $startTime;
                $this->timings->stopTiming();
            }
        }
    }
}

namespace pocketmine\crafting {

    use pocketmine\item\Item;
    use pocketmine\item\ItemFactory;

    /**
     * PM pocketmine\crafting\BrewingRecipe: contrato de las recetas de
     * alquimia (contenedor y tipo de poción).
     */
    interface BrewingRecipe
    {
        public function getResultFor(Item $input): ?Item;
    }

    /**
     * PM pocketmine\crafting\PotionContainerChangeRecipe: convierte un
     * contenedor de poción en otro (botella -> poción arrojadiza, etc.).
     *
     * DEGRADACION: PM5 identifica el item de entrada con
     * GlobalItemDataHandlers::getSerializer()->serializeType() y reconstruye la
     * salida con getDeserializer()->deserializeType(). El serializador del
     * puente no expone serializeType() y SavedItemData no lleva block states,
     * así que:
     * - la entrada se reconoce por la clase de item (Potion / SplashPotion);
     * - la salida se crea con ItemFactory::fromString() y se le copia el
     *   PotionType de la entrada.
     * Cubre todos los usos reales de PM5 (poción, splash y lingering), pero no
     * un contenedor futuro con otro id.
     */
    class PotionContainerChangeRecipe implements BrewingRecipe
    {
        public function __construct(
            private string $inputItemId,
            private RecipeIngredient $ingredient,
            private string $outputItemId
        ) {
        }

        public function getInputItemId(): string
        {
            return $this->inputItemId;
        }

        public function getIngredient(): RecipeIngredient
        {
            return $this->ingredient;
        }

        public function getOutputItemId(): string
        {
            return $this->outputItemId;
        }

        /**
         * Identificador PM5 del contenedor de entrada, o null si el item no es
         * un contenedor de poción conocido.
         */
        private function resolveItemId(Item $input): ?string
        {
            if ($input instanceof \pocketmine\item\Potion) {
                return 'minecraft:potion';
            }
            if ($input instanceof \pocketmine\item\SplashPotion) {
                return $input->willLinger() ? 'minecraft:lingering_potion' : 'minecraft:splash_potion';
            }
            return null;
        }

        public function getResultFor(Item $input): ?Item
        {
            if ($this->resolveItemId($input) !== $this->inputItemId) {
                return null;
            }

            $result = ItemFactory::fromString($this->outputItemId);
            if ($result->isNull()) {
                return null;
            }
            if ($input instanceof \pocketmine\item\Potion && $result instanceof \pocketmine\item\Potion) {
                $result->setType($input->getType());
            } elseif ($input instanceof \pocketmine\item\SplashPotion && $result instanceof \pocketmine\item\SplashPotion) {
                $result->setType($input->getType());
            }

            return $result;
        }
    }

    /**
     * PM pocketmine\crafting\PotionTypeRecipe: convierte una poción en otra
     * añadiendo un ingrediente (p. ej. poción de agua + blaze powder).
     */
    class PotionTypeRecipe implements BrewingRecipe
    {
        public function __construct(
            private RecipeIngredient $input,
            private RecipeIngredient $ingredient,
            private Item $output
        ) {
            $this->output = clone $output;
        }

        public function getInput(): RecipeIngredient
        {
            return $this->input;
        }

        public function getIngredient(): RecipeIngredient
        {
            return $this->ingredient;
        }

        public function getOutput(): Item
        {
            return clone $this->output;
        }

        public function getResultFor(Item $input): ?Item
        {
            return $this->input->accepts($input) ? $this->getOutput() : null;
        }
    }

    /**
     * PM pocketmine\crafting\ShapelessRecipeType: tipo de mesa de la receta
     * sin forma. Se conserva por compatibilidad con PM5 (PM6 lo eliminará).
     *
     * @method static ShapelessRecipeType CARTOGRAPHY()
     * @method static ShapelessRecipeType CRAFTING()
     * @method static ShapelessRecipeType SMITHING()
     * @method static ShapelessRecipeType STONECUTTER()
     */
    enum ShapelessRecipeType
    {
        use \pocketmine\utils\LegacyEnumShimTrait;

        case CRAFTING;
        case STONECUTTER;
        case SMITHING;
        case CARTOGRAPHY;
    }

    /**
     * PM pocketmine\crafting\TagWildcardRecipeIngredient: ingrediente que
     * acepta cualquier item cuyo id pertenezca a una etiqueta (tag) de items.
     *
     * DEGRADACION: PM5 compara el nombre devuelto por
     * GlobalItemDataHandlers::getSerializer()->serializeType($item)->getName().
     * El serializador del puente no expone serializeType(), así que se
     * reconstruye cada id de la etiqueta con ItemFactory::fromString() y se
     * compara el type id del item resultante. Los ids que el ItemFactory no
     * reconoce se ignoran (es el mismo filtro que PM5 aplica a items
     * desconocidos).
     *
     * @internal
     */
    final class TagWildcardRecipeIngredient implements RecipeIngredient
    {
        public function __construct(
            private string $tagName
        ) {
        }

        public function getTagName(): string
        {
            return $this->tagName;
        }

        public function accepts(Item $item): bool
        {
            if ($item->getCount() < 1) {
                return false;
            }
            if (!class_exists(\pocketmine\data\bedrock\ItemTagToIdMap::class)) {
                return false;
            }

            $map = \pocketmine\data\bedrock\ItemTagToIdMap::getInstance();
            foreach ($map->getIdsForTag($this->tagName) as $id) {
                $template = ItemFactory::fromString($id);
                if (!$template->isNull() && $template->getTypeId() === $item->getTypeId()) {
                    return true;
                }
            }

            return false;
        }

        public function __toString(): string
        {
            return "TagWildcardRecipeIngredient($this->tagName)";
        }
    }
}

namespace pocketmine\crafting {

    use pocketmine\crafting\json\ItemStackData;
    use pocketmine\crafting\json\PotionContainerChangeRecipeData;
    use pocketmine\crafting\json\PotionTypeRecipeData;
    use pocketmine\crafting\json\RecipeIngredientData;
    use pocketmine\crafting\json\ShapedRecipeData;
    use pocketmine\crafting\json\ShapelessRecipeData;
    use pocketmine\data\bedrock\block\BlockStateData;
    use pocketmine\data\bedrock\item\BlockItemIdMap;
    use pocketmine\data\bedrock\item\SavedItemStackData;
    use pocketmine\data\SavedDataLoadingException;
    use pocketmine\item\Item;
    use pocketmine\nbt\LittleEndianNbtSerializer;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\utils\Filesystem;
    use pocketmine\world\format\io\GlobalItemDataHandlers;

    /**
     * PM pocketmine\crafting\CraftingManagerFromDataHelper: carga las recetas
     * vanilla desde JSON y las registra en un CraftingManager.
     *
     * DEGRADACION
     * - \JsonMapper no está disponible: la hidratación de los modelos se hace
     *   por reflexión (hydrate()) respetando @required y los tipos de propiedad.
     * - ErrorToExceptionHandler no existe: base64_decode() y el serializador NBT
     *   se comprueban a mano y lanzan SavedDataLoadingException.
     * - Symfony Path::join() no existe: joinPath() propio.
     * - SavedItemStackData del puente no lleva block states, block_name ni
     *   can_place_on/can_destroy: se descartan esos campos (el NBT sí se
     *   conserva). Los items de bloque con block_states pierden por tanto su
     *   estado exacto.
     * - TreeRoot::mustGetCompoundTag() no existe: se valida con
     *   getTag() instanceof CompoundTag.
     * - ShapelessRecipe del puente no acepta ShapelessRecipeType (solo
     *   ingredientes y resultados): el tipo se calcula pero se ignora al
     *   registrar; se deja constancia en el código.
     * - FurnaceRecipe del puente invierte el orden de PM5:
     *   (RecipeIngredient $input, Item $result).
     * - CraftingManager del puente no tiene registerPotionTypeRecipe() ni
     *   registerPotionContainerChangeRecipe(): las recetas de alquimia se
     *   omiten si esos métodos no existen.
     */
    final class CraftingManagerFromDataHelper
    {
        private function __construct()
        {
            // NOOP
        }

        private static function resolveTypeName(string $name): string
        {
            return str_contains($name, '\\') ? $name : 'pocketmine\\crafting\\json\\' . $name;
        }

        private static function hydrateValue(string $modelClass, string $propertyName, \ReflectionProperty $property, mixed $value): mixed
        {
            $type = $property->getType();
            $typeName = $type instanceof \ReflectionNamedType ? $type->getName() : null;

            if ($typeName === 'array' || $typeName === 'iterable') {
                $doc = (string) $property->getDocComment();
                if (preg_match('/array<string,\s*([A-Za-z_\\\\]+)>/', $doc, $m) === 1) {
                    $elementClass = self::resolveTypeName($m[1]);
                    $result = [];
                    foreach ((array) $value as $key => $element) {
                        $result[$key] = is_object($element) ? self::hydrate($elementClass, $element) : $element;
                    }
                    return $result;
                }
                if (preg_match('/([A-Za-z_\\\\]+)\[\]/', $doc, $m) === 1) {
                    $elementType = $m[1];
                    if ($elementType === 'string') {
                        return array_map(static fn(mixed $v): string => (string) $v, (array) $value);
                    }
                    $elementClass = self::resolveTypeName($elementType);
                    return array_map(
                        static fn(mixed $v): object => is_object($v) ? self::hydrate($elementClass, $v) : throw new SavedDataLoadingException("Invalid $propertyName entry, expected object"),
                        (array) $value
                    );
                }
                return (array) $value;
            }

            if ($typeName === 'string') {
                return (string) $value;
            }
            if ($typeName === 'int') {
                return (int) $value;
            }
            if ($typeName === 'float') {
                return (float) $value;
            }
            if ($typeName === 'bool') {
                return (bool) $value;
            }

            if ($typeName !== null && class_exists($typeName)) {
                if (!is_object($value)) {
                    throw new SavedDataLoadingException("Invalid value for $propertyName, expected object");
                }
                return self::hydrate($typeName, $value);
            }

            return $value;
        }

        private static function hydrate(string $modelClass, object $data): object
        {
            $reflection = new \ReflectionClass($modelClass);
            $instance = $reflection->newInstanceWithoutConstructor();

            $properties = [];
            for ($class = $reflection; $class !== false; $class = $class->getParentClass()) {
                foreach ($class->getProperties() as $property) {
                    if ($property->isStatic()) {
                        continue;
                    }
                    $properties[$property->getName()] = $property;
                }
            }

            $values = get_object_vars($data);
            foreach ($values as $key => $unused) {
                if (!isset($properties[$key])) {
                    throw new SavedDataLoadingException("Undefined property $modelClass::\$key");
                }
            }

            foreach ($properties as $name => $property) {
                if (!array_key_exists($name, $values)) {
                    if (str_contains((string) $property->getDocComment(), '@required')) {
                        throw new SavedDataLoadingException("Missing required property $modelClass::\$$name");
                    }
                    continue;
                }
                $property->setValue($instance, self::hydrateValue($modelClass, $name, $property, $values[$name]));
            }

            return $instance;
        }

        private static function deserializeIngredient(RecipeIngredientData $data): ?RecipeIngredient
        {
            if (isset($data->count) && $data->count !== 1) {
                // Cada caso visto hasta ahora donde no era 1 era un error del
                // dato y el count se ignoraba igualmente.
                throw new SavedDataLoadingException('Recipe inputs should have a count of exactly 1');
            }
            if (isset($data->tag)) {
                return new TagWildcardRecipeIngredient($data->tag);
            }

            $meta = $data->meta ?? null;
            if ($meta === RecipeIngredientData::WILDCARD_META_VALUE) {
                // Puede ser un item no implementado; no importa porque no se
                // puede obtener. Filtrar desconocidos solo es crítico en salidas.
                $item = ItemFactory::fromString($data->name);
                return $item->isNull() ? null : new MetaWildcardRecipeIngredient($item->getTypeId());
            }

            $itemStack = self::deserializeItemStackFromFields(
                $data->name,
                $meta,
                $data->count ?? null,
                $data->block_states ?? null,
                null
            );
            if ($itemStack === null) {
                return null;
            }
            return new ExactRecipeIngredient($itemStack);
        }

        public static function deserializeItemStack(ItemStackData $data): ?Item
        {
            return self::deserializeItemStackFromFields(
                $data->name,
                $data->meta ?? null,
                $data->count ?? null,
                $data->block_states ?? null,
                $data->nbt ?? null
            );
        }

        /**
         * DEGRADACION: los block states y las listas can_place_on/can_destroy de
         * PM5 no caben en el SavedItemStackData del puente; se descartan.
         */
        private static function deserializeItemStackFromFields(string $name, ?int $meta, ?int $count, ?string $blockStatesRaw, ?string $nbtRaw): ?Item
        {
            $meta ??= 0;
            $count ??= 1;

            $blockName = BlockItemIdMap::getInstance()->lookupBlockId($name);
            if ($blockName !== null && $meta !== 0) {
                throw new SavedDataLoadingException('Meta should not be specified for blockitems');
            }

            $nbt = $nbtRaw === null ? null : self::readCompoundTag($nbtRaw, 'item NBT');

            if (!class_exists(GlobalItemDataHandlers::class)) {
                return null;
            }

            $itemStackData = new SavedItemStackData(
                $name,
                $meta,
                $count,
                null,
                $nbt
            );

            try {
                return GlobalItemDataHandlers::getDeserializer()->deserializeStack($itemStackData);
            } catch (\pocketmine\data\bedrock\item\ItemTypeDeserializeException) {
                // Probablemente un item desconocido.
                return null;
            }
        }

        private static function readCompoundTag(string $raw, string $what): CompoundTag
        {
            $decoded = base64_decode($raw, true);
            if ($decoded === false) {
                throw new SavedDataLoadingException("Invalid base64 $what");
            }
            $root = (new LittleEndianNbtSerializer())->read($decoded);
            $tag = $root->getTag();
            if (!$tag instanceof CompoundTag) {
                throw new SavedDataLoadingException("$what root should be a compound tag, got " . get_debug_type($tag));
            }
            return $tag;
        }

        private static function joinPath(string $base, string $name): string
        {
            return rtrim($base, '\\/') . DIRECTORY_SEPARATOR . $name;
        }

        /**
         * @return mixed[]
         *
         * @phpstan-template TData of object
         * @phpstan-param class-string<TData> $modelClass
         * @phpstan-return list<TData>
         */
        public static function loadJsonArrayOfObjectsFile(string $filePath, string $modelClass): array
        {
            $recipes = json_decode(Filesystem::fileGetContents($filePath));
            if (!is_array($recipes)) {
                throw new SavedDataLoadingException("$filePath root should be an array, got " . get_debug_type($recipes));
            }

            return self::loadJsonObjectListIntoModel($modelClass, $recipes);
        }

        /**
         * @param mixed[] $data
         * @return object[]
         *
         * @phpstan-template TRecipeData of object
         * @phpstan-param class-string<TRecipeData> $modelClass
         * @phpstan-return list<TRecipeData>
         */
        private static function loadJsonObjectListIntoModel(string $modelClass, array $data): array
        {
            $result = [];
            foreach (array_values($data) as $i => $item) {
                if (!is_object($item)) {
                    throw new SavedDataLoadingException("Invalid entry at index $i: expected object, got " . get_debug_type($item));
                }
                try {
                    $result[] = self::hydrate($modelClass, $item);
                } catch (SavedDataLoadingException $e) {
                    throw new SavedDataLoadingException("Invalid entry at index $i: " . $e->getMessage(), 0, $e);
                }
            }
            return $result;
        }

        public static function make(string $directoryPath): CraftingManager
        {
            $result = new CraftingManager();

            foreach (self::loadJsonArrayOfObjectsFile(self::joinPath($directoryPath, 'shapeless_crafting.json'), ShapelessRecipeData::class) as $recipe) {
                $recipeType = match ($recipe->block) {
                    'crafting_table' => ShapelessRecipeType::CRAFTING,
                    'stonecutter' => ShapelessRecipeType::STONECUTTER,
                    'smithing_table' => ShapelessRecipeType::SMITHING,
                    'cartography_table' => ShapelessRecipeType::CARTOGRAPHY,
                    'furnace' => FurnaceType::FURNACE,
                    'blast_furnace' => FurnaceType::BLAST_FURNACE,
                    'smoker' => FurnaceType::SMOKER,
                    'campfire' => FurnaceType::CAMPFIRE,
                    'soul_campfire' => FurnaceType::SOUL_CAMPFIRE,
                    default => null
                };
                if ($recipeType === null) {
                    continue;
                }
                $inputs = [];
                foreach ($recipe->input as $inputData) {
                    $input = self::deserializeIngredient($inputData);
                    if ($input === null) {
                        // Item de entrada desconocido.
                        continue 2;
                    }
                    $inputs[] = $input;
                }
                $outputs = [];
                foreach ($recipe->output as $outputData) {
                    $output = self::deserializeItemStack($outputData);
                    if ($output === null) {
                        // Item de salida desconocido.
                        continue 2;
                    }
                    $outputs[] = $output;
                }
                // TODO: comprobar requisitos de desbloqueo; el sistema actual no
                // los soporta.

                if ($recipeType instanceof FurnaceType) {
                    if (count($inputs) !== 1 || count($outputs) !== 1) {
                        throw new SavedDataLoadingException('Furnace recipes must have exactly 1 input and 1 output');
                    }

                    // DEGRADACION: el FurnaceRecipe del puente recibe primero el
                    // ingrediente y después el resultado (PM5 los invierte).
                    $result->getFurnaceRecipeManager($recipeType)->register(new FurnaceRecipe(
                        $inputs[0],
                        $outputs[0]
                    ));
                } else {
                    // DEGRADACION: ShapelessRecipe del puente no admite el tipo,
                    // así que $recipeType se descarta aquí.
                    $result->registerShapelessRecipe(new ShapelessRecipe(
                        $inputs,
                        $outputs
                    ));
                }
            }

            foreach (self::loadJsonArrayOfObjectsFile(self::joinPath($directoryPath, 'shaped_crafting.json'), ShapedRecipeData::class) as $recipe) {
                if ($recipe->block !== 'crafting_table') {
                    // TODO: filtrar el resto para no romper la economía.
                    continue;
                }
                $inputs = [];
                foreach (get_object_vars($recipe->input) as $symbol => $inputData) {
                    $input = self::deserializeIngredient($inputData);
                    if ($input === null) {
                        continue 2;
                    }
                    $inputs[$symbol] = $input;
                }
                $outputs = [];
                foreach ($recipe->output as $outputData) {
                    $output = self::deserializeItemStack($outputData);
                    if ($output === null) {
                        continue 2;
                    }
                    $outputs[] = $output;
                }
                // TODO: comprobar requisitos de desbloqueo.
                $result->registerShapedRecipe(new ShapedRecipe(
                    $recipe->shape,
                    $inputs,
                    $outputs
                ));
            }

            foreach (self::loadJsonArrayOfObjectsFile(self::joinPath($directoryPath, 'potion_type.json'), PotionTypeRecipeData::class) as $recipe) {
                $input = self::deserializeIngredient($recipe->input);
                $ingredient = self::deserializeIngredient($recipe->ingredient);
                $output = self::deserializeItemStack($recipe->output);
                if ($input === null || $ingredient === null || $output === null) {
                    continue;
                }
                // DEGRADACION: CraftingManager del puente no expone el registro
                // de recetas de alquimia.
                if (method_exists($result, 'registerPotionTypeRecipe')) {
                    $result->registerPotionTypeRecipe(new PotionTypeRecipe(
                        $input,
                        $ingredient,
                        $output
                    ));
                }
            }

            foreach (self::loadJsonArrayOfObjectsFile(self::joinPath($directoryPath, 'potion_container_change.json'), PotionContainerChangeRecipeData::class) as $recipe) {
                $ingredient = self::deserializeIngredient($recipe->ingredient);
                if ($ingredient === null) {
                    continue;
                }

                $inputId = $recipe->input_item_name;
                $outputId = $recipe->output_item_name;

                if (
                    self::deserializeItemStackFromFields($inputId, null, null, null, null) === null ||
                    self::deserializeItemStackFromFields($outputId, null, null, null, null) === null
                ) {
                    // Item desconocido.
                    continue;
                }
                if (method_exists($result, 'registerPotionContainerChangeRecipe')) {
                    $result->registerPotionContainerChangeRecipe(new PotionContainerChangeRecipe(
                        $inputId,
                        $ingredient,
                        $outputId
                    ));
                }
            }

            // TODO: smithing (el puente no tiene recetas de herrería).

            return $result;
        }
    }
}

namespace pocketmine\crafting\json {

    /**
     * PM pocketmine\crafting\json\ItemStackData: modelo JSON de un item stack.
     */
    final class ItemStackData implements \JsonSerializable
    {
        /** @required */
        public string $name;

        public int $count;
        public string $block_states;
        public int $meta;
        public string $nbt;
        /** @var string[] */
        public array $can_place_on;
        /** @var string[] */
        public array $can_destroy;

        public function __construct(string $name)
        {
            $this->name = $name;
        }

        /**
         * @return mixed[]|string
         */
        public function jsonSerialize(): array|string
        {
            $result = (array) $this;
            if (count($result) === 1 && isset($result['name'])) {
                return $this->name;
            }
            return $result;
        }
    }

    /**
     * PM pocketmine\crafting\json\PotionContainerChangeRecipeData: modelo JSON
     * de una receta de cambio de contenedor de poción.
     */
    final class PotionContainerChangeRecipeData
    {
        /** @required */
        public string $input_item_name;

        /** @required */
        public RecipeIngredientData $ingredient;

        /** @required */
        public string $output_item_name;

        public function __construct(string $input_item_name, RecipeIngredientData $ingredient, string $output_item_name)
        {
            $this->input_item_name = $input_item_name;
            $this->ingredient = $ingredient;
            $this->output_item_name = $output_item_name;
        }
    }

    /**
     * PM pocketmine\crafting\json\PotionTypeRecipeData: modelo JSON de una
     * receta de tipo de poción.
     */
    final class PotionTypeRecipeData
    {
        /** @required */
        public RecipeIngredientData $input;

        /** @required */
        public RecipeIngredientData $ingredient;

        /** @required */
        public ItemStackData $output;

        public function __construct(RecipeIngredientData $input, RecipeIngredientData $ingredient, ItemStackData $output)
        {
            $this->input = $input;
            $this->ingredient = $ingredient;
            $this->output = $output;
        }
    }

    /**
     * PM pocketmine\crafting\json\RecipeIngredientData: modelo JSON de un
     * ingrediente de receta.
     */
    final class RecipeIngredientData
    {
        public const WILDCARD_META_VALUE = 32767;

        public string $name;
        public int $meta;
        public string $block_states;

        public string $tag;

        public string $molang_expression;
        public int $molang_version;

        public int $count;
    }

    /**
     * PM pocketmine\crafting\json\ShapedRecipeData: modelo JSON de una receta
     * con forma.
     */
    final class ShapedRecipeData implements \JsonSerializable
    {
        /**
         * @required
         * @var string[]
         * @phpstan-var list<string>
         */
        public array $shape;

        /**
         * @required
         * @var RecipeIngredientData[]
         * @phpstan-var array<string, RecipeIngredientData>
         */
        public array $input;

        /**
         * @required
         * @var ItemStackData[]
         * @phpstan-var list<ItemStackData>
         */
        public array $output;

        /** @required */
        public string $block;

        /** @required */
        public int $priority;

        /** @var RecipeIngredientData[] */
        public array $unlockingIngredients = [];

        /**
         * @param string[]               $shape
         * @param RecipeIngredientData[] $input
         * @param ItemStackData[]        $output
         * @param RecipeIngredientData[] $unlockingIngredients
         *
         * @phpstan-param list<string> $shape
         * @phpstan-param array<string, RecipeIngredientData> $input
         * @phpstan-param list<ItemStackData> $output
         * @phpstan-param list<RecipeIngredientData> $unlockingIngredients
         */
        public function __construct(array $shape, array $input, array $output, string $block, int $priority, array $unlockingIngredients = [])
        {
            $this->block = $block;
            $this->priority = $priority;
            $this->shape = $shape;
            $this->input = $input;
            $this->output = $output;
            $this->unlockingIngredients = $unlockingIngredients;
        }

        /**
         * @return mixed[]
         */
        public function jsonSerialize(): array
        {
            $result = (array) $this;
            if (count($this->unlockingIngredients) === 0) {
                unset($result['unlockingIngredients']);
            }
            return $result;
        }
    }

    /**
     * PM pocketmine\crafting\json\ShapelessRecipeData: modelo JSON de una
     * receta sin forma.
     */
    final class ShapelessRecipeData implements \JsonSerializable
    {
        /**
         * @required
         * @var RecipeIngredientData[]
         * @phpstan-var list<RecipeIngredientData>
         */
        public array $input;

        /**
         * @required
         * @var ItemStackData[]
         * @phpstan-var list<ItemStackData>
         */
        public array $output;

        /** @required */
        public string $block;

        /** @required */
        public int $priority;

        /** @var RecipeIngredientData[] */
        public array $unlockingIngredients = [];

        /**
         * @param RecipeIngredientData[] $input
         * @param ItemStackData[]        $output
         * @param RecipeIngredientData[] $unlockingIngredients
         *
         * @phpstan-param list<RecipeIngredientData> $input
         * @phpstan-param list<ItemStackData> $output
         * @phpstan-param list<RecipeIngredientData> $unlockingIngredients
         */
        public function __construct(array $input, array $output, string $block, int $priority, array $unlockingIngredients = [])
        {
            $this->block = $block;
            $this->priority = $priority;
            $this->input = $input;
            $this->output = $output;
            $this->unlockingIngredients = $unlockingIngredients;
        }

        /**
         * @return mixed[]
         */
        public function jsonSerialize(): array
        {
            $result = (array) $this;
            if (count($this->unlockingIngredients) === 0) {
                unset($result['unlockingIngredients']);
            }
            return $result;
        }
    }

    /**
     * PM pocketmine\crafting\json\SmithingTransformRecipeData: modelo JSON de
     * una receta de transformación de herrería.
     */
    final class SmithingTransformRecipeData
    {
        /** @required */
        public RecipeIngredientData $template;
        /** @required */
        public RecipeIngredientData $input;
        /** @required */
        public RecipeIngredientData $addition;
        /** @required */
        public ItemStackData $output;
        /** @required */
        public string $block;

        public function __construct(RecipeIngredientData $template, RecipeIngredientData $input, RecipeIngredientData $addition, ItemStackData $output, string $block)
        {
            $this->template = $template;
            $this->input = $input;
            $this->addition = $addition;
            $this->output = $output;
            $this->block = $block;
        }
    }

    /**
     * PM pocketmine\crafting\json\SmithingTrimRecipeData: modelo JSON de una
     * receta de adorno de herrería.
     */
    final class SmithingTrimRecipeData
    {
        /** @required */
        public RecipeIngredientData $template;
        /** @required */
        public RecipeIngredientData $input;
        /** @required */
        public RecipeIngredientData $addition;
        /** @required */
        public string $block;

        public function __construct(RecipeIngredientData $template, RecipeIngredientData $input, RecipeIngredientData $addition, string $block)
        {
            $this->template = $template;
            $this->input = $input;
            $this->addition = $addition;
            $this->block = $block;
        }
    }
}

namespace pocketmine\utils {

    /**
     * PM pocketmine\utils\AssumptionFailedError: error lanzado cuando una
     * suposición del tipo no se cumple en tiempo de ejecución.
     */
    final class AssumptionFailedError extends \Error
    {
    }

    /**
     * PM pocketmine\utils\ConfigLoadException: fallo al cargar un fichero de
     * configuración.
     */
    final class ConfigLoadException extends \RuntimeException
    {
        public static function wrap(string $fileName, \Exception $e): self
        {
            return new self("Failed to parse config $fileName: " . $e->getMessage(), 0, $e);
        }
    }

    /**
     * PM pocketmine\utils\DestructorCallbackTrait: permite registrar callbacks
     * que se ejecutan al destruir el objeto (sustituto de WeakMap en PHP 7).
     */
    trait DestructorCallbackTrait
    {
        /**
         * @var ObjectSet
         * @phpstan-var ObjectSet<\Closure() : void>|null
         */
        private $destructorCallbacks = null;

        /** @phpstan-return ObjectSet<\Closure() : void> */
        public function getDestructorCallbacks(): ObjectSet
        {
            return $this->destructorCallbacks === null ? ($this->destructorCallbacks = new ObjectSet()) : $this->destructorCallbacks;
        }

        public function __destruct()
        {
            if ($this->destructorCallbacks !== null) {
                foreach ($this->destructorCallbacks as $callback) {
                    $callback();
                }
            }
        }
    }

    /**
     * PM pocketmine\utils\ObjectSet: conjunto de objetos indexado por
     * spl_object_id(), sin comparaciones por valor.
     *
     * @phpstan-template T of object
     * @phpstan-implements \IteratorAggregate<int, T>
     */
    final class ObjectSet implements \IteratorAggregate
    {
        /**
         * @var object[]
         * @phpstan-var array<int, T>
         */
        private array $objects = [];

        /** @phpstan-param T ...$objects */
        public function add(object ...$objects): void
        {
            foreach ($objects as $object) {
                $this->objects[spl_object_id($object)] = $object;
            }
        }

        /** @phpstan-param T ...$objects */
        public function remove(object ...$objects): void
        {
            foreach ($objects as $object) {
                unset($this->objects[spl_object_id($object)]);
            }
        }

        public function clear(): void
        {
            $this->objects = [];
        }

        public function contains(object $object): bool
        {
            return array_key_exists(spl_object_id($object), $this->objects);
        }

        /** @phpstan-return \ArrayIterator<int, T> */
        public function getIterator(): \ArrayIterator
        {
            return new \ArrayIterator($this->objects);
        }

        /**
         * @return object[]
         * @phpstan-return array<int, T>
         */
        public function toArray(): array
        {
            return $this->objects;
        }
    }

    /**
     * PM pocketmine\utils\ReversePriorityQueue: SplPriorityQueue con el orden
     * de prioridad invertido (la prioridad más baja sale primero).
     *
     * @phpstan-template TPriority of numeric
     * @phpstan-template TValue
     * @phpstan-extends \SplPriorityQueue<TPriority, TValue>
     */
    class ReversePriorityQueue extends \SplPriorityQueue
    {
        /**
         * @param mixed $priority1
         * @param mixed $priority2
         * @phpstan-param TPriority $priority1
         * @phpstan-param TPriority $priority2
         */
        #[\ReturnTypeWillChange]
        public function compare($priority1, $priority2)
        {
            // TODO: esto falla si se usan prioridades no numéricas.
            return (int) -($priority1 - $priority2);
        }
    }

    /**
     * PM pocketmine\utils\VersionString: parsea y compara versiones
     * semánticas de PocketMine-MP.
     */
    class VersionString
    {
        private int $major;
        private int $minor;
        private int $patch;
        private string $suffix;

        public function __construct(
            private string $baseVersion,
            private bool $isDevBuild = false,
            private int $buildNumber = 0
        ) {
            preg_match('/^(\d+)\.(\d+)\.(\d+)(?:-(.*))?$/', $this->baseVersion, $matches);
            if (count($matches) < 4) {
                throw new \InvalidArgumentException("Invalid base version \"$baseVersion\", should contain at least 3 version digits");
            }

            $this->major = (int) $matches[1];
            $this->minor = (int) $matches[2];
            $this->patch = (int) $matches[3];
            $this->suffix = $matches[4] ?? '';
        }

        public static function isValidBaseVersion(string $baseVersion): bool
        {
            return preg_match('/^\d+\.\d+\.\d+(?:-(.*))?$/', $baseVersion, $matches) === 1;
        }

        public function getNumber(): int
        {
            return (($this->major * 1_000_000) + ($this->minor * 1_000) + $this->patch);
        }

        public function getBaseVersion(): string
        {
            return $this->baseVersion;
        }

        public function getFullVersion(bool $build = false): string
        {
            $retval = $this->baseVersion;
            if ($this->isDevBuild) {
                $retval .= '+dev';
                if ($build && $this->buildNumber > 0) {
                    $retval .= '.' . $this->buildNumber;
                }
            }

            return $retval;
        }

        public function getMajor(): int
        {
            return $this->major;
        }

        public function getMinor(): int
        {
            return $this->minor;
        }

        public function getPatch(): int
        {
            return $this->patch;
        }

        public function getSuffix(): string
        {
            return $this->suffix;
        }

        public function getBuild(): int
        {
            return $this->buildNumber;
        }

        public function isDev(): bool
        {
            return $this->isDevBuild;
        }

        public function __toString(): string
        {
            return $this->getFullVersion();
        }

        public function compare(VersionString $target, bool $diff = false): int
        {
            $number = $this->getNumber();
            $tNumber = $target->getNumber();
            if ($diff) {
                return $tNumber - $number;
            }

            if (($result = $tNumber <=> $number) !== 0) {
                return $result;
            }
            if ($target->isDev() !== $this->isDev()) {
                return $this->isDev() ? 1 : -1; // Las builds dev de la misma versión son siempre más antiguas.
            }
            if (($target->getSuffix() === '') !== ($this->suffix === '')) {
                return $this->suffix !== '' ? 1 : -1; // alpha/beta son más antiguas que una versión sin sufijo.
            }
            return $target->getBuild() <=> $this->getBuild();
        }
    }

    /**
     * PM pocketmine\utils\Git: consulta el estado del repositorio git.
     *
     * DEGRADACION: requiere el binario git y Process::execute(); si git no
     * está disponible devuelve null (o ceros en la variante "pretty"), igual
     * que PM5 cuando falla el comando.
     */
    final class Git
    {
        private function __construct()
        {
            // NOOP
        }

        /**
         * Devuelve el hash del HEAD del repositorio o null si falla.
         *
         * @param bool $dirty parámetro por referencia; indica cambios locales
         */
        public static function getRepositoryState(string $dir, bool &$dirty): ?string
        {
            if (Process::execute("git -C \"$dir\" rev-parse HEAD", $out) === 0 && strlen($out = trim($out)) === 40) {
                if (Process::execute("git -C \"$dir\" diff --quiet") === 1 || Process::execute("git -C \"$dir\" diff --cached --quiet") === 1) {
                    $dirty = true;
                }
                return $out;
            }
            return null;
        }

        /**
         * Infalible: devuelve el estado de git, o 40 ceros si falla. Añade
         * "-dirty" si el repositorio tiene cambios locales.
         */
        public static function getRepositoryStatePretty(string $dir): string
        {
            $dirty = false;
            $detectedHash = self::getRepositoryState($dir, $dirty);
            if ($detectedHash !== null) {
                return $detectedHash . ($dirty ? '-dirty' : '');
            }
            return str_repeat('00', 20);
        }
    }

    /**
     * PM pocketmine\utils\EnumTrait: emula enums de Java con miembros estáticos
     * expuestos por __callStatic().
     *
     * DEGRADACION: el RegistryTrait del puente indexa por nombre en minúsculas
     * (__callStatic aplica strtolower), así que register() guarda el nombre en
     * minúsculas y getAll() reconstruye las claves originales con name(). El
     * puente tampoco trae verifyName() ni expone _registryRegister() con las
     * mismas garantías, así que se valida el nombre aquí.
     *
     * @deprecated Usar enums nativos de PHP 8.1 o LegacyEnumShimTrait.
     */
    trait EnumTrait
    {
        use RegistryTrait;
        use NotCloneable;
        use NotSerializable;

        /**
         * Registra el objeto dado como miembro del enum.
         *
         * @throws \InvalidArgumentException
         */
        protected static function register(self $member): void
        {
            // El registro del puente busca en minúsculas desde __callStatic().
            self::_registryRegister(strtolower($member->name()), $member);
        }

        protected static function registerAll(self ...$members): void
        {
            foreach ($members as $member) {
                self::register($member);
            }
        }

        /**
         * Devuelve todos los miembros del enum, con las claves originales.
         *
         * @return self[]
         * @phpstan-return array<string, self>
         */
        public static function getAll(): array
        {
            /** @var self[] $result */
            $result = [];
            foreach (self::_registryGetAll() as $member) {
                /** @var self $member */
                $result[$member->name()] = $member;
            }
            return $result;
        }

        /** @var int|null */
        private static $nextId = null;

        /** @var string */
        private $enumName;
        /** @var int */
        private $runtimeId;

        /**
         * @throws \InvalidArgumentException
         */
        private function __construct(string $enumName)
        {
            self::verifyName($enumName);
            $this->enumName = $enumName;
            if (self::$nextId === null) {
                self::$nextId = Process::pid(); // Entropía suficiente para evitar hardcodear ids.
            }
            $this->runtimeId = self::$nextId++;
        }

        /**
         * Comprueba que el nombre siga el formato de constante de Java.
         *
         * @throws \InvalidArgumentException
         */
        private static function verifyName(string $name): void
        {
            if (preg_match('/^[A-Z][A-Z0-9_]*$/', $name) !== 1) {
                throw new \InvalidArgumentException('Invalid enum name "' . $name . '", should be a valid constant name');
            }
        }

        public function name(): string
        {
            return $this->enumName;
        }

        /**
         * Identificador de ejecución del miembro; cambia en cada arranque.
         */
        public function id(): int
        {
            return $this->runtimeId;
        }

        /**
         * Devuelve si los dos objetos son equivalentes.
         */
        public function equals(self $other): bool
        {
            return $this->enumName === $other->enumName;
        }
    }
}

namespace pocketmine\utils {

    /**
     * PM pocketmine\utils\Filesystem: utilidades de ficheros y directorios del
     * arranque (limpieza de rutas, locks de instancia, escritura atómica).
     *
     * DEGRADACION
     * - ErrorToExceptionHandler no existe: trap()/trapAndRemoveFalse() instalan
     *   un manejador temporal que lanza ErrorException y respeta el operador @.
     * - Symfony Path::join() no está disponible: joinPath() propio.
     * - La tabla inicial cleanedPaths de PM5 mapea \pocketmine\PATH a "pmsrc".
     *   Esa constante puede no estar definida en el puente, así que la tabla
     *   arranca vacía y se rellena de forma perezosa si la constante existe.
     */
    final class Filesystem
    {
        /** @var resource[] */
        private static array $lockFileHandles = [];
        /**
         * @var string[]
         * @phpstan-var array<string, string>
         */
        private static array $cleanedPaths = [];

        public const CLEAN_PATH_SRC_PREFIX = 'pmsrc';
        public const CLEAN_PATH_PLUGINS_PREFIX = 'plugins';

        private function __construct()
        {
            // NOOP
        }

        /**
         * Ejecuta el callback convirtiendo cualquier warning/notice en
         * ErrorException, respetando la supresión con @.
         */
        private static function trap(callable $callback): mixed
        {
            set_error_handler(static function (int $errno, string $errstr, string $errfile, int $errline): bool {
                if ((error_reporting() & $errno) === 0) {
                    return false;
                }
                throw new \ErrorException($errstr, 0, $errno, $errfile, $errline);
            });
            try {
                return $callback();
            } finally {
                restore_error_handler();
            }
        }

        private static function trapAndRemoveFalse(callable $callback): mixed
        {
            $result = self::trap($callback);
            if ($result === false) {
                throw new \RuntimeException('Operation failed and returned false');
            }
            return $result;
        }

        private static function joinPath(string $base, string $name): string
        {
            return rtrim($base, '\\/') . DIRECTORY_SEPARATOR . $name;
        }

        private static function ensureCleanedPaths(): void
        {
            if (self::$cleanedPaths === [] && defined('pocketmine\PATH')) {
                self::$cleanedPaths[(string) constant('pocketmine\PATH')] = self::CLEAN_PATH_SRC_PREFIX;
            }
        }

        public static function recursiveUnlink(string $dir): void
        {
            if (is_dir($dir)) {
                $objects = self::trapAndRemoveFalse(static fn() => scandir($dir, SCANDIR_SORT_NONE));
                foreach ($objects as $object) {
                    if ($object !== '.' && $object !== '..') {
                        $fullObject = self::joinPath($dir, $object);
                        if (is_dir($fullObject)) {
                            self::recursiveUnlink($fullObject);
                        } else {
                            unlink($fullObject);
                        }
                    }
                }
                rmdir($dir);
            } elseif (is_file($dir)) {
                unlink($dir);
            }
        }

        /**
         * Copia recursivamente un directorio a otra ubicación. El directorio
         * padre del destino debe existir.
         */
        public static function recursiveCopy(string $origin, string $destination): void
        {
            if (!is_dir($origin)) {
                throw new \RuntimeException("$origin does not exist, or is not a directory");
            }
            if (!is_dir($destination)) {
                if (file_exists($destination)) {
                    throw new \RuntimeException("$destination already exists, and is not a directory");
                }
                if (!is_dir(dirname($destination))) {
                    throw new \RuntimeException("The parent directory of $destination does not exist, or is not a directory");
                }
                try {
                    self::trap(static fn() => mkdir($destination));
                } catch (\ErrorException $e) {
                    if (!is_dir($destination)) {
                        throw new \RuntimeException("Failed to create output directory $destination: " . $e->getMessage());
                    }
                }
            }
            self::recursiveCopyInternal($origin, $destination);
        }

        private static function recursiveCopyInternal(string $origin, string $destination): void
        {
            if (is_dir($origin)) {
                if (!is_dir($destination)) {
                    if (file_exists($destination)) {
                        throw new \RuntimeException("Path $destination does not exist, or is not a directory");
                    }
                    // TODO: ¿permisos de acceso?
                    mkdir($destination);
                }
                $objects = self::trapAndRemoveFalse(static fn() => scandir($origin, SCANDIR_SORT_NONE));
                foreach ($objects as $object) {
                    if ($object === '.' || $object === '..') {
                        continue;
                    }
                    self::recursiveCopyInternal(self::joinPath($origin, $object), self::joinPath($destination, $object));
                }
            } else {
                $dirName = dirname($destination);
                if (!is_dir($dirName)) {
                    throw new AssumptionFailedError('The destination folder should have been created in the parent call');
                }
                copy($origin, $destination);
            }
        }

        public static function addCleanedPath(string $path, string $replacement): void
        {
            self::$cleanedPaths[$path] = $replacement;
            uksort(self::$cleanedPaths, function (string $str1, string $str2): int {
                return strlen($str2) <=> strlen($str1); // Las más largas primero.
            });
        }

        /**
         * @return string[]
         * @phpstan-return array<string, string>
         */
        public static function getCleanedPaths(): array
        {
            self::ensureCleanedPaths();
            return self::$cleanedPaths;
        }

        public static function cleanPath(string $path): string
        {
            self::ensureCleanedPaths();
            $result = str_replace([DIRECTORY_SEPARATOR, '.php', 'phar://'], ['/', '', ''], $path);

            // Elimina rutas relativas; las claves no deberían ser enteros, pero
            // es más seguro que ignorarlo.
            foreach (self::$cleanedPaths as $cleanPath => $replacement) {
                $cleanPath = rtrim(str_replace([DIRECTORY_SEPARATOR, 'phar://'], ['/', ''], (string) $cleanPath), '/');
                if (str_starts_with($result, $cleanPath)) {
                    $result = ltrim(str_replace($cleanPath, $replacement, $result), '/');
                }
            }
            return $result;
        }

        /**
         * Intenta bloquear el fichero indicado, creándolo si no existe. Si
         * consigue el bloqueo, escribe el PID actual. Devuelve null en éxito, o
         * el PID del proceso que ya tenía el bloqueo (-1 si no se pudo leer).
         *
         * @throws \InvalidArgumentException si la ruta del lock es inválida
         */
        public static function createLockFile(string $lockFilePath): ?int
        {
            try {
                $resource = self::trapAndRemoveFalse(static fn() => fopen($lockFilePath, 'a+b'));
            } catch (\ErrorException | \RuntimeException $e) {
                throw new \InvalidArgumentException('Failed to open lock file: ' . $e->getMessage(), 0, $e);
            }
            if (!flock($resource, LOCK_EX | LOCK_NB)) {
                // Espera un lock compartido para evitar condiciones de carrera
                // si dos servidores arrancan a la vez.
                flock($resource, LOCK_SH);
                $pid = stream_get_contents($resource);
                if ($pid === false) {
                    $pid = '';
                }
                if (preg_match('/^\d+$/', $pid) === 1) {
                    return (int) $pid;
                }
                return -1;
            }
            ftruncate($resource, 0);
            fwrite($resource, (string) getmypid());
            fflush($resource);
            flock($resource, LOCK_SH); // Impide que otro proceso tome el lock exclusivo, pero permite leer.
            $realPath = realpath($lockFilePath);
            if ($realPath !== false) {
                self::$lockFileHandles[$realPath] = $resource; // Mantiene vivo el recurso para conservar el lock.
            }
            return null;
        }

        /**
         * Libera un bloqueo adquirido con createLockFile() y borra el fichero.
         *
         * @throws \InvalidArgumentException si la ruta del lock es inválida
         */
        public static function releaseLockFile(string $lockFilePath): void
        {
            $lockFilePath = realpath($lockFilePath);
            if ($lockFilePath === false) {
                throw new \InvalidArgumentException('Invalid lock file path');
            }
            if (isset(self::$lockFileHandles[$lockFilePath])) {
                flock(self::$lockFileHandles[$lockFilePath], LOCK_UN);
                fclose(self::$lockFileHandles[$lockFilePath]);
                unset(self::$lockFileHandles[$lockFilePath]);
                @unlink($lockFilePath);
            }
        }

        /**
         * Wrapper de file_put_contents() que escribe primero a un fichero
         * temporal y luego lo renombra, para no destruir el original si el
         * disco está lleno.
         *
         * @param resource|null $context Contexto para file_put_contents
         * @throws \RuntimeException si la operación falla
         */
        public static function safeFilePutContents(string $fileName, string $contents, int $flags = 0, $context = null): void
        {
            $directory = dirname($fileName);
            if (!is_dir($directory)) {
                throw new \RuntimeException('Target directory path does not exist or is not a directory');
            }
            if (is_dir($fileName)) {
                throw new \RuntimeException('Target file path already exists and is not a file');
            }

            $counter = 0;
            do {
                $temporaryFileName = $fileName . ".$counter.tmp";
                $counter++;
            } while (is_dir($temporaryFileName));

            try {
                self::trap(static fn() => $context !== null ?
                    file_put_contents($temporaryFileName, $contents, $flags, $context) :
                    file_put_contents($temporaryFileName, $contents, $flags)
                );
            } catch (\ErrorException $filePutContentsException) {
                @unlink($temporaryFileName);
                throw new \RuntimeException("Failed to write to temporary file $temporaryFileName: " . $filePutContentsException->getMessage(), 0, $filePutContentsException);
            }

            $renameTemporaryFileResult = $context !== null ?
                @rename($temporaryFileName, $fileName, $context) :
                @rename($temporaryFileName, $fileName);
            if (!$renameTemporaryFileResult) {
                // Workaround del bug de Windows con rename() intermitente.
                try {
                    self::trap(static fn() => $context !== null ?
                        copy($temporaryFileName, $fileName, $context) :
                        copy($temporaryFileName, $fileName)
                    );
                } catch (\ErrorException $copyException) {
                    throw new \RuntimeException('Failed to move temporary file contents into target file: ' . $copyException->getMessage(), 0, $copyException);
                }
                @unlink($temporaryFileName);
            }
        }

        /**
         * Wrapper de file_get_contents() que lanza excepción en vez de generar
         * errores E_*.
         *
         * @param resource|null $context
         *
         * @throws \RuntimeException
         */
        public static function fileGetContents(string $fileName, bool $useIncludePath = false, $context = null, int $offset = 0, ?int $length = null): string
        {
            try {
                $result = self::trap(static fn() => file_get_contents($fileName, $useIncludePath, $context, $offset, $length));
            } catch (\ErrorException $e) {
                throw new \RuntimeException("Failed to read file $fileName: " . $e->getMessage(), 0, $e);
            }
            if ($result === false) {
                throw new \RuntimeException("Failed to read file $fileName");
            }
            return $result;
        }
    }
}

namespace pocketmine\utils {

    /**
     * PM pocketmine\utils\Terminal: colores ANSI y códigos de formato para la
     * consola.
     *
     * DEGRADACION: Utils::getOS()/OS_* no existen en el puente; init() usa
     * PHP_OS_FAMILY. TextFormat del puente no define PARTY_BLUE (el arm del
     * match usa su equivalente "§w" mediante TextFormat::ESCAPE . 'w').
     */
    abstract class Terminal
    {
        public static string $FORMAT_BOLD = '';
        public static string $FORMAT_OBFUSCATED = '';
        public static string $FORMAT_ITALIC = '';
        public static string $FORMAT_UNDERLINE = '';
        public static string $FORMAT_STRIKETHROUGH = '';

        public static string $FORMAT_RESET = '';

        public static string $COLOR_BLACK = '';
        public static string $COLOR_DARK_BLUE = '';
        public static string $COLOR_DARK_GREEN = '';
        public static string $COLOR_DARK_AQUA = '';
        public static string $COLOR_DARK_RED = '';
        public static string $COLOR_PURPLE = '';
        public static string $COLOR_GOLD = '';
        public static string $COLOR_GRAY = '';
        public static string $COLOR_DARK_GRAY = '';
        public static string $COLOR_BLUE = '';
        public static string $COLOR_GREEN = '';
        public static string $COLOR_AQUA = '';
        public static string $COLOR_RED = '';
        public static string $COLOR_LIGHT_PURPLE = '';
        public static string $COLOR_YELLOW = '';
        public static string $COLOR_WHITE = '';
        public static string $COLOR_MINECOIN_GOLD = '';
        public static string $COLOR_MATERIAL_QUARTZ = '';
        public static string $COLOR_MATERIAL_IRON = '';
        public static string $COLOR_MATERIAL_NETHERITE = '';
        public static string $COLOR_MATERIAL_REDSTONE = '';
        public static string $COLOR_MATERIAL_COPPER = '';
        public static string $COLOR_MATERIAL_GOLD = '';
        public static string $COLOR_MATERIAL_EMERALD = '';
        public static string $COLOR_MATERIAL_DIAMOND = '';
        public static string $COLOR_MATERIAL_LAPIS = '';
        public static string $COLOR_MATERIAL_AMETHYST = '';
        public static string $COLOR_MATERIAL_RESIN = '';
        public static string $COLOR_PARTY_BLUE = '';

        private static ?bool $formattingCodes = null;

        public static function hasFormattingCodes(): bool
        {
            if (self::$formattingCodes === null) {
                throw new \LogicException('Formatting codes have not been initialized');
            }
            return self::$formattingCodes;
        }

        private static function detectFormattingCodesSupport(): bool
        {
            $stdout = fopen('php://stdout', 'w');
            if ($stdout === false) {
                throw new AssumptionFailedError('Opening php://stdout should never fail');
            }
            $result = (
                stream_isatty($stdout) && // STDOUT no está siendo redirigido
                (
                    getenv('TERM') !== false || // La consola dice que soporta color
                    (function_exists('sapi_windows_vt100_support') && sapi_windows_vt100_support($stdout)) // Windows con vt100
                )
            );
            fclose($stdout);
            return $result;
        }

        protected static function getFallbackEscapeCodes(): void
        {
            self::$FORMAT_BOLD = "\x1b[1m";
            self::$FORMAT_OBFUSCATED = '';
            self::$FORMAT_ITALIC = "\x1b[3m";
            self::$FORMAT_UNDERLINE = "\x1b[4m";
            self::$FORMAT_STRIKETHROUGH = "\x1b[9m";

            self::$FORMAT_RESET = "\x1b[m";

            $color = fn(int $code) => "\x1b[38;5;{$code}m";

            self::$COLOR_BLACK = $color(16);
            self::$COLOR_DARK_BLUE = $color(19);
            self::$COLOR_DARK_GREEN = $color(34);
            self::$COLOR_DARK_AQUA = $color(37);
            self::$COLOR_DARK_RED = $color(124);
            self::$COLOR_PURPLE = $color(127);
            self::$COLOR_GOLD = $color(214);
            self::$COLOR_GRAY = $color(145);
            self::$COLOR_DARK_GRAY = $color(59);
            self::$COLOR_BLUE = $color(63);
            self::$COLOR_GREEN = $color(83);
            self::$COLOR_AQUA = $color(87);
            self::$COLOR_RED = $color(203);
            self::$COLOR_LIGHT_PURPLE = $color(207);
            self::$COLOR_YELLOW = $color(227);
            self::$COLOR_WHITE = $color(231);
            self::$COLOR_MINECOIN_GOLD = $color(184);
            self::$COLOR_MATERIAL_QUARTZ = $color(188);
            self::$COLOR_MATERIAL_IRON = $color(251);
            self::$COLOR_MATERIAL_NETHERITE = $color(237);
            self::$COLOR_MATERIAL_REDSTONE = $color(88);
            self::$COLOR_MATERIAL_COPPER = $color(131);
            self::$COLOR_MATERIAL_GOLD = $color(178);
            self::$COLOR_MATERIAL_EMERALD = $color(35);
            self::$COLOR_MATERIAL_DIAMOND = $color(37);
            self::$COLOR_MATERIAL_LAPIS = $color(24);
            self::$COLOR_MATERIAL_AMETHYST = $color(98);
            self::$COLOR_MATERIAL_RESIN = $color(208);
            self::$COLOR_PARTY_BLUE = $color(111);
        }

        protected static function getEscapeCodes(): void
        {
            $tput = fn(string $args) => is_string($result = shell_exec("tput $args")) ? $result : '';
            $setaf = fn(int $code) => $tput("setaf $code");

            self::$FORMAT_BOLD = $tput('bold');
            self::$FORMAT_OBFUSCATED = $tput('smacs');
            self::$FORMAT_ITALIC = $tput('sitm');
            self::$FORMAT_UNDERLINE = $tput('smul');
            self::$FORMAT_STRIKETHROUGH = "\x1b[9m";

            self::$FORMAT_RESET = $tput('sgr0');

            $colors = (int) $tput('colors');
            if ($colors > 8) {
                self::$COLOR_BLACK = $colors >= 256 ? $setaf(16) : $setaf(0);
                self::$COLOR_DARK_BLUE = $colors >= 256 ? $setaf(19) : $setaf(4);
                self::$COLOR_DARK_GREEN = $colors >= 256 ? $setaf(34) : $setaf(2);
                self::$COLOR_DARK_AQUA = $colors >= 256 ? $setaf(37) : $setaf(6);
                self::$COLOR_DARK_RED = $colors >= 256 ? $setaf(124) : $setaf(1);
                self::$COLOR_PURPLE = $colors >= 256 ? $setaf(127) : $setaf(5);
                self::$COLOR_GOLD = $colors >= 256 ? $setaf(214) : $setaf(3);
                self::$COLOR_GRAY = $colors >= 256 ? $setaf(145) : $setaf(7);
                self::$COLOR_DARK_GRAY = $colors >= 256 ? $setaf(59) : $setaf(8);
                self::$COLOR_BLUE = $colors >= 256 ? $setaf(63) : $setaf(12);
                self::$COLOR_GREEN = $colors >= 256 ? $setaf(83) : $setaf(10);
                self::$COLOR_AQUA = $colors >= 256 ? $setaf(87) : $setaf(14);
                self::$COLOR_RED = $colors >= 256 ? $setaf(203) : $setaf(9);
                self::$COLOR_LIGHT_PURPLE = $colors >= 256 ? $setaf(207) : $setaf(13);
                self::$COLOR_YELLOW = $colors >= 256 ? $setaf(227) : $setaf(11);
                self::$COLOR_WHITE = $colors >= 256 ? $setaf(231) : $setaf(15);
                self::$COLOR_MINECOIN_GOLD = $colors >= 256 ? $setaf(184) : $setaf(11);
                self::$COLOR_MATERIAL_QUARTZ = $colors >= 256 ? $setaf(188) : $setaf(7);
                self::$COLOR_MATERIAL_IRON = $colors >= 256 ? $setaf(251) : $setaf(7);
                self::$COLOR_MATERIAL_NETHERITE = $colors >= 256 ? $setaf(237) : $setaf(1);
                self::$COLOR_MATERIAL_REDSTONE = $colors >= 256 ? $setaf(88) : $setaf(9);
                self::$COLOR_MATERIAL_COPPER = $colors >= 256 ? $setaf(131) : $setaf(3);
                self::$COLOR_MATERIAL_GOLD = $colors >= 256 ? $setaf(178) : $setaf(11);
                self::$COLOR_MATERIAL_EMERALD = $colors >= 256 ? $setaf(35) : $setaf(2);
                self::$COLOR_MATERIAL_DIAMOND = $colors >= 256 ? $setaf(37) : $setaf(14);
                self::$COLOR_MATERIAL_LAPIS = $colors >= 256 ? $setaf(24) : $setaf(12);
                self::$COLOR_MATERIAL_AMETHYST = $colors >= 256 ? $setaf(98) : $setaf(13);
                self::$COLOR_MATERIAL_RESIN = $colors >= 256 ? $setaf(208) : $setaf(11);
                self::$COLOR_PARTY_BLUE = $colors >= 256 ? $setaf(111) : $setaf(12);
            } else {
                self::$COLOR_BLACK = self::$COLOR_DARK_GRAY = self::$COLOR_MATERIAL_NETHERITE = $setaf(0);
                self::$COLOR_RED = self::$COLOR_DARK_RED = self::$COLOR_MATERIAL_REDSTONE = self::$COLOR_MATERIAL_COPPER = $setaf(1);
                self::$COLOR_GREEN = self::$COLOR_DARK_GREEN = self::$COLOR_MATERIAL_EMERALD = $setaf(2);
                self::$COLOR_YELLOW = self::$COLOR_GOLD = self::$COLOR_MINECOIN_GOLD = self::$COLOR_MATERIAL_GOLD = self::$COLOR_MATERIAL_RESIN = $setaf(3);
                self::$COLOR_BLUE = self::$COLOR_DARK_BLUE = self::$COLOR_MATERIAL_LAPIS = self::$COLOR_PARTY_BLUE = $setaf(4);
                self::$COLOR_LIGHT_PURPLE = self::$COLOR_PURPLE = self::$COLOR_MATERIAL_AMETHYST = $setaf(5);
                self::$COLOR_AQUA = self::$COLOR_DARK_AQUA = self::$COLOR_MATERIAL_DIAMOND = $setaf(6);
                self::$COLOR_GRAY = self::$COLOR_WHITE = self::$COLOR_MATERIAL_QUARTZ = self::$COLOR_MATERIAL_IRON = $setaf(7);
            }
        }

        public static function init(?bool $enableFormatting = null): void
        {
            self::$formattingCodes = $enableFormatting ?? self::detectFormattingCodesSupport();
            if (!self::$formattingCodes) {
                return;
            }

            // DEGRADACION: en PM5 es un switch sobre Utils::getOS().
            switch (PHP_OS_FAMILY) {
                case 'Linux':
                case 'Darwin':
                case 'BSD':
                    if (getenv('TERM') !== false) {
                        self::getEscapeCodes();
                        return;
                    }
                    self::getFallbackEscapeCodes();
                    return;

                case 'Windows':
                    self::getFallbackEscapeCodes();
                    return;
            }

            // TODO: iOS
        }

        public static function isInit(): bool
        {
            return self::$formattingCodes !== null;
        }

        /**
         * Devuelve la cadena con códigos ANSI para la terminal actual. El
         * resultado depende de la plataforma y del tipo de terminal.
         */
        public static function toANSI(string $string): string
        {
            $newString = '';
            foreach (TextFormat::tokenize($string) as $token) {
                $newString .= match ($token) {
                    TextFormat::BOLD => Terminal::$FORMAT_BOLD,
                    TextFormat::OBFUSCATED => Terminal::$FORMAT_OBFUSCATED,
                    TextFormat::ITALIC => Terminal::$FORMAT_ITALIC,
                    TextFormat::RESET => Terminal::$FORMAT_RESET,
                    TextFormat::BLACK => Terminal::$COLOR_BLACK,
                    TextFormat::DARK_BLUE => Terminal::$COLOR_DARK_BLUE,
                    TextFormat::DARK_GREEN => Terminal::$COLOR_DARK_GREEN,
                    TextFormat::DARK_AQUA => Terminal::$COLOR_DARK_AQUA,
                    TextFormat::DARK_RED => Terminal::$COLOR_DARK_RED,
                    TextFormat::DARK_PURPLE => Terminal::$COLOR_PURPLE,
                    TextFormat::GOLD => Terminal::$COLOR_GOLD,
                    TextFormat::GRAY => Terminal::$COLOR_GRAY,
                    TextFormat::DARK_GRAY => Terminal::$COLOR_DARK_GRAY,
                    TextFormat::BLUE => Terminal::$COLOR_BLUE,
                    TextFormat::GREEN => Terminal::$COLOR_GREEN,
                    TextFormat::AQUA => Terminal::$COLOR_AQUA,
                    TextFormat::RED => Terminal::$COLOR_RED,
                    TextFormat::LIGHT_PURPLE => Terminal::$COLOR_LIGHT_PURPLE,
                    TextFormat::YELLOW => Terminal::$COLOR_YELLOW,
                    TextFormat::WHITE => Terminal::$COLOR_WHITE,
                    TextFormat::MINECOIN_GOLD => Terminal::$COLOR_MINECOIN_GOLD,
                    TextFormat::MATERIAL_QUARTZ => Terminal::$COLOR_MATERIAL_QUARTZ,
                    TextFormat::MATERIAL_IRON => Terminal::$COLOR_MATERIAL_IRON,
                    TextFormat::MATERIAL_NETHERITE => Terminal::$COLOR_MATERIAL_NETHERITE,
                    TextFormat::MATERIAL_REDSTONE => Terminal::$COLOR_MATERIAL_REDSTONE,
                    TextFormat::MATERIAL_COPPER => Terminal::$COLOR_MATERIAL_COPPER,
                    TextFormat::MATERIAL_GOLD => Terminal::$COLOR_MATERIAL_GOLD,
                    TextFormat::MATERIAL_EMERALD => Terminal::$COLOR_MATERIAL_EMERALD,
                    TextFormat::MATERIAL_DIAMOND => Terminal::$COLOR_MATERIAL_DIAMOND,
                    TextFormat::MATERIAL_LAPIS => Terminal::$COLOR_MATERIAL_LAPIS,
                    TextFormat::MATERIAL_AMETHYST => Terminal::$COLOR_MATERIAL_AMETHYST,
                    TextFormat::MATERIAL_RESIN => Terminal::$COLOR_MATERIAL_RESIN,
                    // El puente no define TextFormat::PARTY_BLUE.
                    \pocketmine\utils\TextFormat::ESCAPE . 'w' => Terminal::$COLOR_PARTY_BLUE,
                    default => $token,
                };
            }

            return $newString;
        }

        /**
         * Escribe una cadena con códigos de color de Minecraft a la consola con
         * colores nativos.
         */
        public static function write(string $line): void
        {
            echo self::toANSI($line);
        }

        /**
         * Como write(), añadiendo un salto de línea.
         */
        public static function writeLine(string $line): void
        {
            echo self::toANSI($line) . self::$FORMAT_RESET . PHP_EOL;
        }
    }
}

namespace pocketmine\utils {

    use pmmp\thread\Thread as NativeThread;
    use pmmp\thread\ThreadSafeArray;
    use pocketmine\thread\log\AttachableThreadSafeLogger;
    use pocketmine\thread\log\ThreadSafeLoggerAttachment;
    use pocketmine\thread\Thread as PmThread;
    use pocketmine\thread\Worker as PmWorker;

    /**
     * PM pocketmine\utils\MainLoggerThread: hilo escritor asíncrono del
     * fichero de log y su archivado por tamaño.
     */
    final class MainLoggerThread extends NativeThread
    {
        /** @phpstan-var ThreadSafeArray<int, string> */
        private ThreadSafeArray $buffer;
        private bool $syncFlush = false;
        private bool $shutdown = false;

        public function __construct(
            private string $logFile,
            private ?string $archiveDir,
            private readonly int $maxFileSize = 32 * 1024 * 1024 // 32 MB
        ) {
            $this->buffer = new ThreadSafeArray();
            touch($this->logFile);
            if ($this->archiveDir !== null && !@mkdir($this->archiveDir) && !is_dir($this->archiveDir)) {
                throw new \RuntimeException('Unable to create archive directory: ' . (
                    is_file($this->archiveDir) ? 'it already exists and is not a directory' : 'permission denied'
                ));
            }
        }

        public function write(string $line): void
        {
            $this->synchronized(function () use ($line): void {
                $this->buffer[] = $line;
                $this->notify();
            });
        }

        public function syncFlushBuffer(): void
        {
            $this->synchronized(function (): void {
                $this->syncFlush = true;
                $this->notify();
            });
            $this->synchronized(function (): void {
                while ($this->syncFlush) {
                    $this->wait();
                }
            });
        }

        public function shutdown(): void
        {
            $this->synchronized(function (): void {
                $this->shutdown = true;
                $this->notify();
            });
            $this->join();
        }

        /** @return resource */
        private function openLogFile(string $file, int &$size)
        {
            $logResource = fopen($file, 'ab');
            if (!is_resource($logResource)) {
                throw new \RuntimeException("Couldn't open log file");
            }
            $stat = fstat($logResource);
            if ($stat === false) {
                throw class_exists(AssumptionFailedError::class, false)
                    ? new AssumptionFailedError('fstat() should not fail here')
                    : new \RuntimeException('fstat() should not fail here');
            }
            $size = $stat['size'];
            return $logResource;
        }

        /**
         * @param resource $logResource
         * @return resource
         */
        private function archiveLogFile($logResource, int &$size, string $archiveDir)
        {
            fclose($logResource);
            clearstatcache();

            $i = 0;
            $date = date("Y-m-d\TH.i.s");
            $baseName = pathinfo($this->logFile, PATHINFO_FILENAME);
            $extension = pathinfo($this->logFile, PATHINFO_EXTENSION);
            do {
                $fileName = "$baseName.$date.$i.$extension";
                $out = $this->archiveDir . '/' . $fileName;
                $i++;
            } while (file_exists($out));

            @mkdir($archiveDir);
            rename($this->logFile, $out);

            $logResource = $this->openLogFile($this->logFile, $size);
            fwrite($logResource, "--- Starting new log file - old log file archived as $fileName ---\n");

            return $logResource;
        }

        private function logFileReadyToArchive(int $size): bool
        {
            return $size >= $this->maxFileSize;
        }

        /**
         * @param resource $logResource
         */
        private function writeLogStream(&$logResource, int &$size, ?string $archiveDir): void
        {
            while (($chunk = $this->buffer->shift()) !== null) {
                fwrite($logResource, $chunk);
                $size += strlen($chunk);
                if ($archiveDir !== null && $this->logFileReadyToArchive($size)) {
                    $logResource = $this->archiveLogFile($logResource, $size, $archiveDir);
                }
            }

            $this->synchronized(function (): void {
                if ($this->syncFlush) {
                    $this->syncFlush = false;
                    $this->notify();
                }
            });
        }

        public function run(): void
        {
            $size = 0;
            $logResource = $this->openLogFile($this->logFile, $size);
            $archiveDir = $this->archiveDir;
            if ($archiveDir !== null && $this->logFileReadyToArchive($size)) {
                $logResource = $this->archiveLogFile($logResource, $size, $archiveDir);
            }

            while (!$this->shutdown) {
                $this->writeLogStream($logResource, $size, $archiveDir);
                $this->synchronized(function (): void {
                    if (!$this->shutdown && !$this->syncFlush) {
                        $this->wait();
                    }
                });
            }

            $this->writeLogStream($logResource, $size, $archiveDir);
            fclose($logResource);
        }
    }

    /**
     * PM pocketmine\utils\MainLogger: logger principal del servidor con salida
     * formateada a consola y escritura asíncrona en disco mediante
     * MainLoggerThread.
     *
     * DEGRADACION
     * - La interfaz global `\BufferedLogger` no está declarada en el puente;
     *   se implementa igualmente el método `buffer(\Closure $c): void`.
     * - `\LogLevel` no existe en el puente: se usan los literales PSR-3
     *   equivalentes (`emergency`, `alert`, `critical`, `error`, `warning`,
     *   `notice`, `info`, `debug`).
     * - `Utils::printableExceptionInfo()` y `TextFormat::addBase()` no existen
     *   en `text.php`, ni `TextFormat::clean()` admite el segundo parámetro
     *   `$removeFormat`: se sustituyen por helpers privados equivalentes.
     */
    class MainLogger extends AttachableThreadSafeLogger
    {
        protected bool $logDebug;

        private string $format = TextFormat::AQUA . '[%s] ' . TextFormat::RESET . '%s[%s/%s]: %s' . TextFormat::RESET;
        private bool $useFormattingCodes = false;
        private string $mainThreadName;
        private string $timezone;
        private ?MainLoggerThread $logWriterThread = null;

        /**
         * @throws \RuntimeException
         */
        public function __construct(?string $logFile, bool $useFormattingCodes, string $mainThreadName, \DateTimeZone $timezone, bool $logDebug = false, ?string $logArchiveDir = null)
        {
            parent::__construct();
            $this->logDebug = $logDebug;

            $this->useFormattingCodes = $useFormattingCodes;
            $this->mainThreadName = $mainThreadName;
            $this->timezone = $timezone->getName();

            if ($logFile !== null) {
                $this->logWriterThread = new MainLoggerThread($logFile, $logArchiveDir);
                $this->logWriterThread->start(NativeThread::INHERIT_NONE);
            }
        }

        /**
         * Devuelve el formato actual del logger para la consola.
         */
        public function getFormat(): string
        {
            return $this->format;
        }

        /**
         * Fija el formato sprintf() de la salida en consola (5 argumentos string:
         * hora, color, nombre del hilo, prefijo y mensaje).
         */
        public function setFormat(string $format): void
        {
            $this->format = $format;
        }

        public function emergency($message)
        {
            $this->send((string) $message, 'emergency', 'EMERGENCY', TextFormat::RED);
        }

        public function alert($message)
        {
            $this->send((string) $message, 'alert', 'ALERT', TextFormat::RED);
        }

        public function critical($message)
        {
            $this->send((string) $message, 'critical', 'CRITICAL', TextFormat::RED);
        }

        public function error($message)
        {
            $this->send((string) $message, 'error', 'ERROR', TextFormat::DARK_RED);
        }

        public function warning($message)
        {
            $this->send((string) $message, 'warning', 'WARNING', TextFormat::YELLOW);
        }

        public function notice($message)
        {
            $this->send((string) $message, 'notice', 'NOTICE', TextFormat::AQUA);
        }

        public function info($message)
        {
            $this->send((string) $message, 'info', 'INFO', TextFormat::WHITE);
        }

        public function debug($message, bool $force = false)
        {
            if (!$this->logDebug && !$force) {
                return;
            }
            $this->send((string) $message, 'debug', 'DEBUG', TextFormat::GRAY);
        }

        public function setLogDebug(bool $logDebug): void
        {
            $this->logDebug = $logDebug;
        }

        /**
         * @param mixed[][]|null $trace
         * @phpstan-param list<array<string, mixed>>|null $trace
         *
         * @return void
         */
        public function logException(\Throwable $e, $trace = null)
        {
            $this->critical(implode("\n", self::formatExceptionInfo($e, $trace)));
            $this->syncFlushBuffer();
        }

        public function log($level, $message)
        {
            switch (strtolower((string) $level)) {
                case 'emergency':
                    $this->emergency($message);
                    break;
                case 'alert':
                    $this->alert($message);
                    break;
                case 'critical':
                    $this->critical($message);
                    break;
                case 'error':
                    $this->error($message);
                    break;
                case 'warning':
                case 'warn':
                    $this->warning($message);
                    break;
                case 'notice':
                    $this->notice($message);
                    break;
                case 'info':
                    $this->info($message);
                    break;
                case 'debug':
                    $this->debug($message);
                    break;
            }
        }

        /**
         * @phpstan-param \Closure() : void $c
         */
        public function buffer(\Closure $c): void
        {
            $this->synchronized($c);
        }

        public function shutdownLogWriterThread(): void
        {
            if ($this->logWriterThread !== null) {
                if (NativeThread::getCurrentThreadId() === $this->logWriterThread->getCreatorId()) {
                    $this->logWriterThread->shutdown();
                } else {
                    throw new \LogicException('Only the creator thread can shutdown the logger thread');
                }
            }
        }

        protected function send(string $message, string $level, string $prefix, string $color): void
        {
            $time = new \DateTime('now', new \DateTimeZone($this->timezone));

            $thread = NativeThread::getCurrentThread();
            if ($thread === null) {
                $threadName = $this->mainThreadName . ' thread';
            } elseif ($thread instanceof PmThread || $thread instanceof PmWorker) {
                $threadName = $thread->getThreadName() . ' thread';
            } else {
                $threadName = (new \ReflectionClass($thread))->getShortName() . ' thread';
            }

            $clean = self::cleanKeepColors($message);
            $formattedMessage = self::addBaseColor($color, $clean);
            $message = sprintf($this->format, $time->format('H:i:s.v'), $color, $threadName, $prefix, $formattedMessage);

            if (!Terminal::isInit()) {
                Terminal::init($this->useFormattingCodes);
            }

            $this->synchronized(function () use ($message, $level, $time): void {
                Terminal::writeLine($message);
                if ($this->logWriterThread !== null) {
                    $this->logWriterThread->write($time->format('Y-m-d') . ' ' . TextFormat::clean($message) . PHP_EOL);
                }

                /**
                 * @var ThreadSafeLoggerAttachment $attachment
                 */
                foreach ($this->attachments as $attachment) {
                    $attachment->log($level, $message);
                }
            });
        }

        public function syncFlushBuffer(): void
        {
            $this->logWriterThread?->syncFlushBuffer();
        }

        public function __destruct()
        {
            if ($this->logWriterThread !== null && !$this->logWriterThread->isJoined() && NativeThread::getCurrentThreadId() === $this->logWriterThread->getCreatorId()) {
                $this->shutdownLogWriterThread();
            }
        }

        private static function cleanKeepColors(string $string): string
        {
            $string = preg_replace('/\x1b\[[0-9;]*[a-zA-Z]/', '', $string) ?? $string;
            return preg_replace('/[\x00-\x09\x0b-\x1f\x7f]/', '', $string) ?? $string;
        }

        private static function addBaseColor(string $baseFormat, string $string): string
        {
            $baseFormat = $baseFormat . '';
            return $baseFormat . str_replace(TextFormat::RESET, TextFormat::RESET . $baseFormat, $string);
        }

        /**
         * @param mixed[][]|null $trace
         * @return string[]
         */
        private static function formatExceptionInfo(\Throwable $e, ?array $trace = null): array
        {
            if ($trace === null) {
                $trace = $e->getTrace();
            }
            $lines = [
                sprintf('%s: "%s" (%s) in "%s" at line %d', $e::class, $e->getMessage(), (string) $e->getCode(), Filesystem::cleanPath($e->getFile()), $e->getLine()),
            ];
            foreach ($trace as $i => $frame) {
                $file = isset($frame['file']) ? Filesystem::cleanPath((string) $frame['file']) : '<internal>';
                $line = $frame['line'] ?? '';
                $func = ($frame['class'] ?? '') . ($frame['type'] ?? '') . ($frame['function'] ?? '');
                $lines[] = sprintf('#%d %s(%s): %s()', $i, $file, (string) $line, $func);
            }
            if (($prev = $e->getPrevious()) !== null) {
                $lines[] = 'Previous: ' . $prev::class . ': ' . $prev->getMessage();
            }
            return $lines;
        }
    }
}

namespace pocketmine\utils {

    /**
     * PM pocketmine\utils\Timezone: detecta y fija la zona horaria del proceso.
     *
     * DEGRADACION
     * - Utils::assumeNotFalse()/Utils::getOS()/OS_* no existen: se comprueban
     *   los valores a mano y se usa PHP_OS_FAMILY.
     * - \GlobalLogger no existe: los avisos van al logger del servidor y, si
     *   falla, a error_log().
     * - Internet::getURL() puede no estar disponible: la consulta de
     *   geolocalización se protege con try/catch.
     */
    abstract class Timezone
    {
        private static function warn(string $message): void
        {
            try {
                \pocketmine\Server::getInstance()->getLogger()->warning($message);
                return;
            } catch (\Throwable) {
                // Sin servidor todavía; se usa el log de PHP.
            }
            error_log($message);
        }

        public static function get(): string
        {
            $tz = ini_get('date.timezone');
            if ($tz === false) {
                throw new AssumptionFailedError('date.timezone INI entry should always exist');
            }
            return $tz;
        }

        public static function init(): void
        {
            $timezone = ini_get('date.timezone');
            if ($timezone === false) {
                throw new AssumptionFailedError('date.timezone should always be set in ini');
            }
            if ($timezone !== '') {
                /*
                 * Se comprueba aquí para que nadie abra un issue porque puso una
                 * abreviatura de zona horaria incorrecta en php.ini.
                 */
                if (!str_contains($timezone, '/')) {
                    $default_timezone = timezone_name_from_abbr($timezone);
                    if ($default_timezone !== false) {
                        ini_set('date.timezone', $default_timezone);
                        date_default_timezone_set($default_timezone);
                        return;
                    }

                    // Valor inválido en php.ini; se intenta otro método.
                    self::warn("Timezone \"$timezone\" could not be parsed as a valid timezone from php.ini, falling back to auto-detection");
                } else {
                    date_default_timezone_set($timezone);
                    return;
                }
            }

            if (($timezone = self::detectSystemTimezone()) !== false && date_default_timezone_set($timezone)) {
                // Éxito: la zona ya se validó en la condición.
                ini_set('date.timezone', $timezone);
                return;
            }

            $ip_geolocation_data = null;
            try {
                $response = Internet::getURL('http://ip-api.com/json');
                if ($response !== null && method_exists($response, 'getBody')) {
                    $ip_geolocation_data = json_decode((string) $response->getBody(), true);
                }
            } catch (\Throwable) {
                $ip_geolocation_data = null;
            }
            if (
                is_array($ip_geolocation_data)
                && isset($ip_geolocation_data['status'])
                && $ip_geolocation_data['status'] !== 'fail'
                && isset($ip_geolocation_data['timezone'])
                && is_string($ip_geolocation_data['timezone'])
                && date_default_timezone_set($ip_geolocation_data['timezone'])
            ) {
                ini_set('date.timezone', $ip_geolocation_data['timezone']);
                return;
            }

            ini_set('date.timezone', 'UTC');
            date_default_timezone_set('UTC');
            self::warn('Timezone could not be automatically determined or was set to an invalid value. An incorrect timezone will result in incorrect timestamps on console logs. It has been set to "UTC" by default. You can change it on the php.ini file.');
        }

        public static function detectSystemTimezone(): string|false
        {
            // DEGRADACION: en PM5 es un switch sobre Utils::getOS().
            switch (PHP_OS_FAMILY) {
                case 'Windows':
                    $keyPath = 'HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation';
                    $output = [];
                    @exec('reg query ' . escapeshellarg($keyPath), $output);

                    foreach ($output as $line) {
                        if (preg_match('/ActiveTimeBias\s+REG_DWORD\s+0x([0-9a-fA-F]+)/', $line, $matches) > 0) {
                            $offsetMinutes = Binary::signInt((int) hexdec(trim($matches[1])));

                            if ($offsetMinutes === 0) {
                                return 'UTC';
                            }

                            $sign = $offsetMinutes <= 0 ? '+' : '-'; // En Windows el signo está invertido.
                            $absMinutes = abs($offsetMinutes);
                            $hours = floor($absMinutes / 60);
                            $minutes = $absMinutes % 60;

                            $offset = sprintf(
                                '%s%02d:%02d',
                                $sign,
                                $hours,
                                $minutes
                            );

                            return self::parseOffset($offset);
                        }
                    }
                    return false;
                case 'Linux':
                    // Ubuntu / Debian.
                    $data = @file_get_contents('/etc/timezone');
                    if ($data !== false) {
                        return trim($data);
                    }

                    // RHEL / CentOS.
                    $data = @parse_ini_file('/etc/sysconfig/clock');
                    if ($data !== false && isset($data['ZONE']) && is_string($data['ZONE'])) {
                        return trim($data['ZONE']);
                    }

                    // Método portable para distribuciones incompatibles.
                    $offset = trim((string) @exec('date +%:z'));

                    if ($offset === '+00:00') {
                        return 'UTC';
                    }

                    return self::parseOffset($offset);
                case 'Darwin':
                    $filename = @readlink('/etc/localtime');
                    if ($filename !== false && str_starts_with($filename, '/usr/share/zoneinfo/')) {
                        $timezone = substr($filename, 20);
                        return trim($timezone);
                    }

                    return false;
                default:
                    return false;
            }
        }

        /**
         * @param string $offset Formato +09:00, +02:00, -04:00, etc.
         */
        private static function parseOffset(string $offset): string|false
        {
            // date_parse() no admite signos, así que se separa el signo.
            if (str_starts_with($offset, '-')) {
                $negative_offset = true;
                $offset = str_replace('-', '', $offset);
            } else {
                if (str_starts_with($offset, '+')) {
                    $negative_offset = false;
                    $offset = str_replace('+', '', $offset);
                } else {
                    return false;
                }
            }

            $parsed = date_parse($offset);
            $offset = $parsed['hour'] * 3600 + $parsed['minute'] * 60 + $parsed['second'];

            // Se vuelve a aplicar el signo.
            if ($negative_offset) {
                $offset = -abs($offset);
            }

            // Se busca el offset entre las abreviaturas conocidas.
            foreach (timezone_abbreviations_list() as $zones) {
                foreach ($zones as $timezone) {
                    if ($timezone['timezone_id'] !== null && $timezone['offset'] === $offset) {
                        return $timezone['timezone_id'];
                    }
                }
            }

            return false;
        }
    }

    /**
     * PM pocketmine\utils\Process: información del proceso y ejecución de
     * comandos externos.
     *
     * DEGRADACION
     * - Utils::getOS()/OS_* no existen: se usa PHP_OS_FAMILY.
     * - \GlobalLogger no existe: kill() intenta el logger del servidor dentro
     *   de un try/catch antes de matar el proceso.
     */
    final class Process
    {
        private function __construct()
        {
            // NOOP
        }

        /**
         * @return int[]
         * @phpstan-return array{int,int,int}
         */
        public static function getAdvancedMemoryUsage(): array
        {
            $reserved = memory_get_usage();
            $VmSize = null;
            $VmRSS = null;
            if (PHP_OS_FAMILY === 'Linux') {
                $status = @file_get_contents('/proc/self/status');
                if ($status === false) {
                    throw new AssumptionFailedError('/proc/self/status should always be accessible');
                }

                if (preg_match('/VmRSS:[ \t]+([0-9]+) kB/', $status, $matches) > 0) {
                    $VmRSS = ((int) $matches[1]) * 1024;
                }

                if (preg_match('/VmSize:[ \t]+([0-9]+) kB/', $status, $matches) > 0) {
                    $VmSize = ((int) $matches[1]) * 1024;
                }
            }

            // TODO: más sistemas operativos.

            if ($VmRSS === null) {
                $VmRSS = memory_get_usage();
            }

            if ($VmSize === null) {
                $VmSize = memory_get_usage(true);
            }

            return [$reserved, $VmRSS, $VmSize];
        }

        public static function getMemoryUsage(): int
        {
            return self::getAdvancedMemoryUsage()[1];
        }

        /**
         * @return int[]
         */
        public static function getRealMemoryUsage(): array
        {
            $stack = 0;
            $heap = 0;

            if (PHP_OS_FAMILY === 'Linux') {
                $mappings = @file('/proc/self/maps');
                if ($mappings === false) {
                    throw new AssumptionFailedError('/proc/self/maps should always be accessible');
                }
                foreach ($mappings as $line) {
                    if (preg_match('#([a-z0-9]+)\-([a-z0-9]+) [rwxp\-]{4} [a-z0-9]+ [^\[]*\[([a-zA-z0-9]+)\]#', trim($line), $matches) > 0) {
                        if (str_starts_with($matches[3], 'heap')) {
                            $heap += (int) hexdec($matches[2]) - (int) hexdec($matches[1]);
                        } elseif (str_starts_with($matches[3], 'stack')) {
                            $stack += (int) hexdec($matches[2]) - (int) hexdec($matches[1]);
                        }
                    }
                }
            }

            return [$heap, $stack];
        }

        public static function getThreadCount(): int
        {
            if (PHP_OS_FAMILY === 'Linux') {
                $status = @file_get_contents('/proc/self/status');
                if ($status === false) {
                    throw new AssumptionFailedError('/proc/self/status should always be accessible');
                }
                if (preg_match('/Threads:[ \t]+([0-9]+)/', $status, $matches) > 0) {
                    return (int) $matches[1];
                }
            }

            // TODO: más sistemas operativos.

            return \pmmp\thread\Thread::getRunningCount() + 1; // pmmpthread no cuenta el hilo principal.
        }

        /**
         * @param bool $subprocesses @deprecated
         */
        public static function kill(int $pid, bool $subprocesses = false): void
        {
            try {
                $logger = \pocketmine\Server::getInstance()->getLogger();
                if ($logger instanceof MainLogger) {
                    $logger->syncFlushBuffer();
                }
            } catch (\Throwable) {
                // Sin logger disponible; se continúa con el kill.
            }
            switch (PHP_OS_FAMILY) {
                case 'Windows':
                    exec('taskkill.exe /F ' . ($subprocesses ? '/T ' : '') . "/PID $pid > NUL 2> NUL");
                    break;
                default:
                    if ($subprocesses) {
                        $pid = -$pid;
                    }
                    if (function_exists('posix_kill')) {
                        posix_kill($pid, 9); // SIGKILL
                    } else {
                        exec("kill -9 $pid > /dev/null 2>&1");
                    }
            }
        }

        /**
         * @param string|null $stdout parámetro por referencia con la salida estándar
         * @param string|null $stderr parámetro por referencia con la salida de error
         *
         * @return int código de salida del proceso
         */
        public static function execute(string $command, ?string &$stdout = null, ?string &$stderr = null): int
        {
            $process = proc_open($command, [
                ['pipe', 'r'],
                ['pipe', 'w'],
                ['pipe', 'w']
            ], $pipes);

            if ($process === false) {
                $stderr = 'Failed to open process';
                $stdout = '';

                return -1;
            }

            $out = stream_get_contents($pipes[1]);
            if ($out === false) {
                throw new AssumptionFailedError("Presume this can't happen for proc_open ... ???");
            }
            $stdout = $out;

            $err = stream_get_contents($pipes[2]);
            if ($err === false) {
                throw new AssumptionFailedError("Presume this can't happen for proc_open ... ???");
            }
            $stderr = $err;

            foreach ($pipes as $p) {
                fclose($p);
            }

            return proc_close($process);
        }

        public static function pid(): int
        {
            $result = getmypid();
            if ($result === false) {
                throw new \LogicException("getmypid() doesn't work on this platform");
            }
            return $result;
        }

        public static function uid(): int
        {
            $result = getmyuid();
            if ($result === false) {
                throw new \LogicException("getmyuid() doesn't work on this platform");
            }
            return $result;
        }
    }

    /**
     * PM pocketmine\utils\ServerKiller: mata el servidor si tarda demasiado en
     * apagarse.
     */
    class ServerKiller extends \pocketmine\thread\Thread
    {
        private bool $stopped = false;

        public function __construct(
            public int $time = 15
        ) {
        }

        protected function onRun(): void
        {
            $start = hrtime(true);
            $remaining = $this->time * 1_000_000;
            $this->synchronized(function () use (&$remaining, $start): void {
                while (!$this->stopped && $remaining > 0) {
                    $this->wait($remaining);
                    $remaining -= intdiv(hrtime(true) - $start, 1000);
                }
            });
            if ($remaining <= 0) {
                echo "\nTook too long to stop, server was killed forcefully!\n";
                @Process::kill(Process::pid());
            }
        }

        public function quit(): void
        {
            $this->synchronized(function (): void {
                $this->stopped = true;
                $this->notify();
            });
            parent::quit();
        }

        public function getThreadName(): string
        {
            return 'Server Killer';
        }
    }

    /**
     * PM pocketmine\utils\SignalHandler: registra y desregistra el manejador de
     * Ctrl+C / señales de terminación.
     *
     * DEGRADACION: en plataformas sin sapi_windows_set_ctrl_handler() ni
     * pcntl_signal() no hace nada, igual que PM5.
     */
    final class SignalHandler
    {
        /** @phpstan-var (\Closure(int) : void)|null */
        private ?\Closure $interruptCallback = null;

        /**
         * @phpstan-param \Closure() : void $interruptCallback
         */
        public function __construct(\Closure $interruptCallback)
        {
            if (function_exists('sapi_windows_set_ctrl_handler')) {
                sapi_windows_set_ctrl_handler($this->interruptCallback = function (int $signo) use ($interruptCallback): void {
                    if ($signo === PHP_WINDOWS_EVENT_CTRL_C || $signo === PHP_WINDOWS_EVENT_CTRL_BREAK) {
                        $interruptCallback();
                    }
                });
            } elseif (function_exists('pcntl_signal')) {
                foreach ([
                    SIGTERM,
                    SIGINT,
                    SIGHUP
                ] as $signal) {
                    pcntl_signal($signal, $this->interruptCallback = fn(int $signo) => $interruptCallback());
                }
                pcntl_async_signals(true);
            } else {
                // No hay manejadores de señales soportados.
            }
        }

        public function unregister(): void
        {
            if (function_exists('sapi_windows_set_ctrl_handler')) {
                if ($this->interruptCallback !== null) {
                    sapi_windows_set_ctrl_handler($this->interruptCallback, false);
                }
            } elseif (function_exists('pcntl_signal')) {
                foreach ([
                    SIGTERM,
                    SIGINT,
                    SIGHUP
                ] as $signal) {
                    pcntl_signal($signal, SIG_DFL);
                }
            }
        }
    }
}

namespace pocketmine\utils {

    use pocketmine\command\CommandSender;
    use pocketmine\lang\Language;
    use pocketmine\lang\Translatable;
    use pocketmine\permission\Permission;
    use pocketmine\permission\PermissibleInternal;
    use pocketmine\Server;
    use const PHP_INT_MAX;

    /**
     * PM pocketmine\utils\BroadcastLoggerForwarder: reenvía los mensajes
     * recibidos por sendMessage() al logger dado.
     *
     * DEGRADACION: el puente no declara `PermissibleBase` ni
     * `PermissibleDelegateTrait`; se delega en `PermissibleInternal` igual que
     * `ConsoleCommandSender` en `infra_compat.php`, y `hasPermission()` deja
     * el parámetro sin tipo para respetar la interfaz `CommandSender` del puente.
     */
    final class BroadcastLoggerForwarder implements CommandSender
    {
        private PermissibleInternal $perm;

        public function __construct(
            private Server $server,
            private \Logger $logger,
            private Language $language
        ) {
            $this->perm = new PermissibleInternal([]);
        }

        public function getLanguage(): Language
        {
            return $this->language;
        }

        public function sendMessage(Translatable|string $message): void
        {
            if ($message instanceof Translatable) {
                $this->logger->info($this->language->translate($message));
            } else {
                $this->logger->info($message);
            }
        }

        public function getServer(): Server
        {
            return $this->server;
        }

        public function getName(): string
        {
            return 'Broadcast Logger Forwarder';
        }

        public function getScreenLineHeight(): int
        {
            return PHP_INT_MAX;
        }

        public function setScreenLineHeight(?int $height): void
        {
            // NOOP
        }

        public function setBasePermission(Permission|string $name, bool $grant): void
        {
            $this->perm->setBasePermission($name, $grant);
        }

        public function unsetBasePermission(Permission|string $name): void
        {
            $this->perm->unsetBasePermission($name);
        }

        public function isPermissionSet(Permission|string $name): bool
        {
            return $this->perm->isPermissionSet($name);
        }

        /**
         * @param Permission|string $permission
         */
        public function hasPermission($permission): bool
        {
            return $this->perm->hasPermission($permission);
        }

        public function recalculatePermissions(): void
        {
            $this->perm->recalculatePermissions();
        }

        public function isPlayer(): bool
        {
            return false;
        }

        public function isOp(): bool
        {
            return false;
        }
    }
}
// __MISC_PART_END__
