<?php

declare(strict_types=1);

/*
 * Puerto a PHP de `src/command/` de PocketMine-MP 5: `SimpleCommandMap`, los
 * 42 comandos de `src/command/defaults/` y los 3 de `src/command/utils/`.
 *
 * El objetivo es que el codigo de plugins escrito contra PM5 (`use
 * pocketmine\command\defaults\GiveCommand;`, `extends VanillaCommand`, etc.)
 * encuentre las clases con las mismas firmas y el mismo comportamiento.
 *
 * Adaptaciones respecto a PM5 (el resto replica firmas y logica):
 *
 * - Este fichero NO registra nada en el `CommandMap` nativo: el despacho de
 *   la consola lo hace Rust. `SimpleCommandMap` es un mapa propio (con su
 *   `setDefaultCommands()`), pensado para plugins que lo instancian; no toca
 *   `Server::getCommandMap()`.
 * - `pocketmine\command\VanillaCommand` (shim ya existente del bridge) aporta
 *   `getInteger()`, `getBoundedInt()` y `fetchPermittedPlayerTarget()` (con
 *   selectores `@s/@p/@a/@r/...`). `defaults\VanillaCommand` extiende ese shim
 *   y anade solo `MAX_COORD`/`MIN_COORD`, `getRelativeDouble()` y la variante
 *   acotada de `getDouble()`; asi los comandos son `instanceof` ambos.
 * - i18n: `KnownTranslationFactory` no existe en el bridge (el stub de
 *   `enchantment.php` revienta al instanciar `Translatable`), de modo que los
 *   textos son ingles plano + `TextFormat`, como los mensajes de Rust.
 * - `Player::getNetworkSession()` devuelve `object` (no hay clase
 *   `NetworkSession`): la IP se lee con `method_exists()`.
 * - `Server::getNameBans()`/`getIPBans()` devuelven `Config`, no `BanList`
 *   (TODO(A1) del bridge). Los comandos de baneo usan `BanList` sobre
 *   `banned-players.txt`/`banned-ips.txt` (formato PM5), que es el almacen
 *   coherente entre `ban`/`banlist`/`pardon`; el `Config` del `Server` sigue
 *   siendo otro almacen (pendiente de unificar).
 * - Sin `MemoryManager`, `Network`, `Process`, `ServerProperties`,
 *   `World::getDifficultyFromString()`, `World::unloadChunks()`,
 *   `World::clearCache()`, `Player::isValidUserName()`, `Player::setSpawn()`,
 *   `Player::transfer()`, `Player::removeTitles()`/`resetTitles()`/
 *   `setTitleDuration()`, `JsonNbtParser`, `TimingsHandler` (solo
 *   `startTiming()`/`stopTiming()`) ni `KnownTranslationFactory`: cada comando
 *   degrada en esos puntos y lo documenta en su propio metodo.
 */

namespace pocketmine\command\utils {

    /**
     * PM5 `CommandException`: errores de comando que el mapa traduce a
     * "uso correcto" en vez de propagarse como fallo interno.
     */
    class CommandException extends \RuntimeException
    {
    }

    /** PM5 `InvalidCommandSyntaxException`: argumentos invalidos. */
    class InvalidCommandSyntaxException extends CommandException
    {
    }

    /**
     * PM5 `CommandStringHelper`: parseo de lineas de comando respetando
     * comillas dobles y escapes (`give "steve jobs" apple`).
     */
    final class CommandStringHelper
    {
        private function __construct()
        {
        }

        /**
         * @return string[]
         */
        public static function parseQuoteAware(string $commandLine): array
        {
            $args = [];
            preg_match_all('/"((?:\\\\.|[^\\\\"])*)"|(\S+)/u', $commandLine, $matches);
            foreach ($matches[0] as $k => $_) {
                for ($i = 1; $i <= 2; ++$i) {
                    if ($matches[$i][$k] !== '') {
                        // PM5 usa AssumptionFailedError; aqui CommandException.
                        $args[] = preg_replace('/\\\\([\\\\"])/u', '$1', $matches[$i][$k])
                            ?? throw new CommandException(preg_last_error_msg());
                        break;
                    }
                }
            }

            return $args;
        }
    }
}

namespace pocketmine\command\defaults {

    use pocketmine\block\BlockTypeIds;
    use pocketmine\color\Color;
    use pocketmine\command\Command;
    use pocketmine\command\CommandSender;
    use pocketmine\command\utils\InvalidCommandSyntaxException;
    use pocketmine\entity\effect\EffectInstance;
    use pocketmine\entity\effect\StringToEffectParser;
    use pocketmine\item\enchantment\EnchantingHelper;
    use pocketmine\item\enchantment\EnchantmentInstance;
    use pocketmine\item\enchantment\StringToEnchantmentParser;
    use pocketmine\item\Item;
    use pocketmine\item\LegacyStringToItemParser;
    use pocketmine\item\LegacyStringToItemParserException;
    use pocketmine\item\StringToItemParser;
    use pocketmine\item\VanillaItems;
    use pocketmine\math\Vector3;
    use pocketmine\permission\BanEntry;
    use pocketmine\permission\BanList;
    use pocketmine\permission\DefaultPermissionNames;
    use pocketmine\player\GameMode;
    use pocketmine\player\Player;
    use pocketmine\plugin\Plugin;
    use pocketmine\Server;
    use pocketmine\utils\Limits;
    use pocketmine\utils\Random;
    use pocketmine\utils\TextFormat;
    use pocketmine\world\particle\AngryVillagerParticle;
    use pocketmine\world\particle\BlockForceFieldParticle;
    use pocketmine\world\particle\BubbleParticle;
    use pocketmine\world\particle\CriticalParticle;
    use pocketmine\world\particle\DustParticle;
    use pocketmine\world\particle\EnchantmentTableParticle;
    use pocketmine\world\particle\EnchantParticle;
    use pocketmine\world\particle\EntityFlameParticle;
    use pocketmine\world\particle\ExplodeParticle;
    use pocketmine\world\particle\FlameParticle;
    use pocketmine\world\particle\HappyVillagerParticle;
    use pocketmine\world\particle\HeartParticle;
    use pocketmine\world\particle\HugeExplodeParticle;
    use pocketmine\world\particle\HugeExplodeSeedParticle;
    use pocketmine\world\particle\InkParticle;
    use pocketmine\world\particle\InstantEnchantParticle;
    use pocketmine\world\particle\ItemBreakParticle;
    use pocketmine\world\particle\LavaDripParticle;
    use pocketmine\world\particle\LavaParticle;
    use pocketmine\world\particle\Particle;
    use pocketmine\world\particle\PortalParticle;
    use pocketmine\world\particle\RainSplashParticle;
    use pocketmine\world\particle\RedstoneParticle;
    use pocketmine\world\particle\SmokeParticle;
    use pocketmine\world\particle\SonicExplosionParticle;
    use pocketmine\world\particle\SplashParticle;
    use pocketmine\world\particle\SporeParticle;
    use pocketmine\world\particle\TerrainParticle;
    use pocketmine\world\particle\WaterDripParticle;
    use pocketmine\world\particle\WaterParticle;
    use pocketmine\world\Position;
    use pocketmine\world\World;

    /**
     * PM5 `abstract class VanillaCommand extends Command`.
     *
     * El shim `pocketmine\command\VanillaCommand` del bridge ya implementa
     * `getInteger()`/`getBoundedInt()`/`fetchPermittedPlayerTarget()` (este
     * ultimo con selectores), asi que aqui solo se anaden los limites de
     * coordenadas y los helpers de coma flotante que PM5 declara en esta
     * clase. Extender el shim mantiene `instanceof` para ambas rutas.
     */
    abstract class VanillaCommand extends \pocketmine\command\VanillaCommand
    {
        public const MAX_COORD = 30000000;
        public const MIN_COORD = -30000000;

        /**
         * PM5 `getInteger()`: `(int)` con recorte a `[min, max]` (por defecto
         * los limites de coordenadas).
         */
        protected function getInteger(CommandSender $sender, string $value, int $min = self::MIN_COORD, int $max = self::MAX_COORD): int
        {
            $i = (int) $value;

            if ($i < $min) {
                $i = $min;
            } elseif ($i > $max) {
                $i = $max;
            }

            return $i;
        }

        /**
         * PM5 `getRelativeDouble()`: `~` delante del valor significa
         * "relativo a `$original`".
         */
        protected function getRelativeDouble(float $original, CommandSender $sender, string $input, float $min = self::MIN_COORD, float $max = self::MAX_COORD): float
        {
            if ($input !== '' && $input[0] === '~') {
                return $original + $this->getDouble($sender, substr($input, 1), $min, $max);
            }

            return $this->getDouble($sender, $input, $min, $max);
        }

        /**
         * PM5 `getDouble()`: `(float)` acotado. Sobrescribe el del shim, que
         * solo acepta dos parametros y no recorta.
         */
        protected function getDouble(CommandSender $sender, string $value, float $min = self::MIN_COORD, float $max = self::MAX_COORD): float
        {
            $i = (float) $value;

            if ($i < $min) {
                $i = $min;
            } elseif ($i > $max) {
                $i = $max;
            }

            return $i;
        }
    }

    /**
     * PM5 `BanCommand`. El baneo se guarda en `banned-players.txt` mediante
     * `BanList` (ver nota de cabecera sobre `Server::getNameBans()`).
     */
    class BanCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "ban",
                "Prevents the specified player from using this server",
                "/ban <player> [reason ...]"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_BAN_PLAYER);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            $name = array_shift($args);
            $reason = implode(" ", $args);

            $server = $sender->getServer();
            $list = self::playerBans($server);
            $list->addBan($name, $reason, null, $sender->getName());
            $list->save();

            $player = $server->getPlayerExact($name);
            if ($player instanceof Player) {
                $player->kick($reason !== "" ? "You have been banned: " . $reason : "You have been banned from this server.");
            }

            Command::broadcastCommandMessage($sender, "Banned player " . ($player instanceof Player ? $player->getName() : $name));

            return true;
        }

        /** Lista PM5 de jugadores baneados (`banned-players.txt`). */
        private static function playerBans(Server $server): BanList
        {
            $list = new BanList(rtrim($server->getDataPath(), "/\\") . DIRECTORY_SEPARATOR . "banned-players.txt");
            $list->load();

            return $list;
        }
    }

    /**
     * PM5 `BanIpCommand`. Sin `Network::blockAddress()` en el bridge: se
     * guarda la entrada en `banned-ips.txt` y se expulsa a los jugadores
     * cuya IP coincida (leida de la sesion cuando expone `getIp()`).
     */
    class BanIpCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "ban-ip",
                "Prevents the specified IP address from using this server",
                "/ban-ip <address|player> [reason ...]"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_BAN_IP);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            $value = array_shift($args);
            $reason = implode(" ", $args);

            if (inet_pton($value) !== false) {
                $this->processIPBan($value, $sender, $reason);
                Command::broadcastCommandMessage($sender, "Banned IP address " . $value);
            } else {
                $player = $sender->getServer()->getPlayerByPrefix($value);
                if ($player instanceof Player) {
                    $ip = self::playerIp($player);
                    $this->processIPBan($ip, $sender, $reason);
                    Command::broadcastCommandMessage($sender, "Banned IP address " . $ip . " (" . $player->getName() . ")");
                } else {
                    $sender->sendMessage(TextFormat::RED . "Invalid IP address or unknown player");

                    return false;
                }
            }

            return true;
        }

        private function processIPBan(string $ip, CommandSender $sender, string $reason): void
        {
            $server = $sender->getServer();

            $list = self::ipBans($server);
            $list->addBan($ip, $reason, null, $sender->getName());
            $list->save();

            foreach ($server->getOnlinePlayers() as $player) {
                if (self::playerIp($player) === $ip) {
                    $player->kick($reason !== "" ? "You have been IP banned: " . $reason : "Your IP address has been banned from this server.");
                }
            }
        }

        /**
         * PM5 lee `NetworkSession::getIp()`; el bridge tipa la sesion como
         * `object`, asi que se comprueba el metodo antes de usarlo.
         */
        private static function playerIp(Player $player): string
        {
            $session = $player->getNetworkSession();
            if (is_object($session) && method_exists($session, "getIp")) {
                return (string) $session->getIp();
            }

            return "";
        }

        /** Lista PM5 de IPs baneadas (`banned-ips.txt`). */
        private static function ipBans(Server $server): BanList
        {
            $list = new BanList(rtrim($server->getDataPath(), "/\\") . DIRECTORY_SEPARATOR . "banned-ips.txt");
            $list->load();

            return $list;
        }
    }

    /** PM5 `BanListCommand`: lista las entradas de jugadores o de IPs. */
    class BanListCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "banlist",
                "List all IP bans or player bans",
                "/banlist <players|ips>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_BAN_LIST);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $server = $sender->getServer();

            if (isset($args[0])) {
                $args[0] = strtolower($args[0]);
                if ($args[0] === "ips") {
                    $list = self::ipBans($server);
                } elseif ($args[0] === "players") {
                    $list = self::playerBans($server);
                } else {
                    throw new InvalidCommandSyntaxException();
                }
            } else {
                $list = self::playerBans($server);
                $args[0] = "players";
            }

            $names = array_map(function (BanEntry $entry): string {
                return $entry->getName();
            }, $list->getEntries());
            sort($names, SORT_STRING);
            $message = implode(", ", $names);

            if ($args[0] === "ips") {
                $sender->sendMessage(TextFormat::GREEN . "There are " . count($names) . " banned IP addresses:");
            } else {
                $sender->sendMessage(TextFormat::GREEN . "There are " . count($names) . " banned players:");
            }

            $sender->sendMessage($message);

            return true;
        }

        private static function playerBans(Server $server): BanList
        {
            $list = new BanList(rtrim($server->getDataPath(), "/\\") . DIRECTORY_SEPARATOR . "banned-players.txt");
            $list->load();

            return $list;
        }

        private static function ipBans(Server $server): BanList
        {
            $list = new BanList(rtrim($server->getDataPath(), "/\\") . DIRECTORY_SEPARATOR . "banned-ips.txt");
            $list->load();

            return $list;
        }
    }

    /**
     * PM5 `ClearCommand`. El bridge no tiene `getArmorInventory()` ni
     * `getOffHandInventory()`, asi que solo se vacian inventario y cursor
     * (el resto de la logica, incluido `maxCount`, es la de PM5).
     */
    class ClearCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "clear",
                "Clears the inventory of a player",
                "/clear <player> [item] [maxCount]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_CLEAR_SELF,
                DefaultPermissionNames::COMMAND_CLEAR_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) > 3) {
                throw new InvalidCommandSyntaxException();
            }

            $target = $this->fetchPermittedPlayerTarget($sender, $args[0] ?? null, DefaultPermissionNames::COMMAND_CLEAR_SELF, DefaultPermissionNames::COMMAND_CLEAR_OTHER);
            if ($target === null) {
                return true;
            }

            $targetItem = null;
            $maxCount = -1;
            if (isset($args[1])) {
                try {
                    $targetItem = StringToItemParser::getInstance()->parse($args[1]) ?? LegacyStringToItemParser::getInstance()->parse($args[1]);

                    if (isset($args[2])) {
                        $targetItem->setCount($maxCount = $this->getInteger($sender, $args[2], -1));
                    }
                } catch (LegacyStringToItemParserException $e) {
                    $sender->sendMessage(TextFormat::RED . "Could not find item " . $args[1]);
                    return true;
                }
            }

            // PM5: inventario, cursor, armadura y mano secundaria; el bridge
            // solo implementa las dos primeras.
            $inventories = [$target->getInventory(), $target->getCursorInventory()];

            if ($targetItem !== null && $maxCount === 0) {
                $count = $this->countItems($inventories, $targetItem);
                if ($count > 0) {
                    $sender->sendMessage(TextFormat::GREEN . $target->getName() . " has " . $count . " of the specified items");
                } else {
                    $sender->sendMessage(TextFormat::RED . $target->getName() . " has none of the specified items");
                }

                return true;
            }

            $clearedCount = 0;
            if ($targetItem === null) {
                $clearedCount += $this->countItems($inventories, null);
                foreach ($inventories as $inventory) {
                    $inventory->clearAll();
                }
            } elseif ($maxCount === -1) {
                $clearedCount += $this->countItems($inventories, $targetItem);
                foreach ($inventories as $inventory) {
                    $inventory->removeItem($targetItem);
                }
            } else {
                foreach ($inventories as $inventory) {
                    foreach ($inventory->getContents(true) as $index => $item) {
                        if ($item->isNull() || $item->getTypeId() !== $targetItem->getTypeId()) {
                            continue;
                        }

                        $reductionCount = min($item->getCount(), $maxCount);
                        $item->pop($reductionCount);
                        $clearedCount += $reductionCount;
                        $inventory->setItem($index, $item);

                        $maxCount -= $reductionCount;
                        if ($maxCount <= 0) {
                            break 2;
                        }
                    }
                }
            }

            if ($clearedCount > 0) {
                Command::broadcastCommandMessage($sender, "Cleared the inventory of " . $target->getName() . ", removing " . $clearedCount . " items");
            } else {
                $sender->sendMessage(TextFormat::RED . $target->getName() . " has no items to remove");
            }

            return true;
        }

        /**
         * @param \pocketmine\inventory\PlayerInventory[] $inventories
         */
        private function countItems(array $inventories, ?Item $filter): int
        {
            $count = 0;
            foreach ($inventories as $inventory) {
                foreach ($inventory->getContents(true) as $item) {
                    if ($item->isNull()) {
                        continue;
                    }
                    if ($filter === null || $item->getTypeId() === $filter->getTypeId()) {
                        $count += $item->getCount();
                    }
                }
            }

            return $count;
        }
    }

    /**
     * PM5 `DefaultGamemodeCommand`. `Server::getConfigGroup()` devuelve el
     * `Config` del servidor, asi que se escribe ahi la clave `gamemode`
     * (mismo formato que lee `Server::getGamemode()`).
     */
    class DefaultGamemodeCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "defaultgamemode",
                "Set the default gamemode",
                "/defaultgamemode <mode>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_DEFAULTGAMEMODE);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            $gameMode = GameMode::fromString($args[0]);
            if ($gameMode === null) {
                $sender->sendMessage(TextFormat::RED . "Unknown game mode: " . $args[0]);
                return true;
            }

            $config = $sender->getServer()->getConfig();
            $config->set("gamemode", strtolower($gameMode->getEnglishName()));
            $config->save();

            $sender->sendMessage(TextFormat::GREEN . "The default game mode has been set to " . $gameMode->getEnglishName());

            return true;
        }
    }

    /** PM5 `DeopCommand` (`COMMAND_OP_TAKE`). */
    class DeopCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "deop",
                "Takes the specified player's operator status",
                "/deop <player>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_OP_TAKE);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            $name = array_shift($args);
            if (!self::isValidUserName($name)) {
                throw new InvalidCommandSyntaxException();
            }

            $server = $sender->getServer();
            $server->removeOp($name);
            $player = $server->getPlayerExact($name);
            if ($player !== null) {
                $player->sendMessage(TextFormat::GRAY . "You have been removed from the operator list.");
            }

            Command::broadcastCommandMessage($sender, "Removed " . $name . " from the operator list");

            return true;
        }

        /**
         * PM5 usa `Player::isValidUserName()`; el bridge no lo implementa, asi
         * que se aplica la misma regla (1-16 caracteres alfanumericos o `_`).
         */
        private static function isValidUserName(string $name): bool
        {
            return preg_match('/^[A-Za-z0-9_]{1,16}$/', $name) === 1;
        }
    }

    /**
     * PM5 `DifficultyCommand`. `World::getDifficultyFromString()` no existe en
     * el bridge y `Server::isHardcore()` tampoco, asi que el mapeo y el modo
     * hardcore se resuelven aqui (hardcore via `method_exists`).
     */
    class DifficultyCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "difficulty",
                "Sets the difficulty of the world",
                "/difficulty <difficulty>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_DIFFICULTY);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) !== 1) {
                throw new InvalidCommandSyntaxException();
            }

            $server = $sender->getServer();
            $difficulty = self::difficultyFromString($args[0]);

            if (method_exists($server, "isHardcore") && $server->isHardcore()) {
                $difficulty = 3; // World::DIFFICULTY_HARD
            }

            if ($difficulty !== -1) {
                $config = $server->getConfig();
                $config->set("difficulty", $difficulty);
                $config->save();

                // TODO: soporte por mundo (igual que PM5).
                foreach ($server->getWorldManager()->getWorlds() as $world) {
                    $world->setDifficulty($difficulty);
                }

                Command::broadcastCommandMessage($sender, "The difficulty has been set to " . $difficulty);
            } else {
                throw new InvalidCommandSyntaxException();
            }

            return true;
        }

        /** Equivalente a `World::getDifficultyFromString()` de PM5. */
        private static function difficultyFromString(string $value): int
        {
            return match (strtolower($value)) {
                "peaceful", "0" => 0,
                "easy", "1" => 1,
                "normal", "2" => 2,
                "hard", "3" => 3,
                default => -1,
            };
        }
    }

    /**
     * PM5 `DumpMemoryCommand`. Sin `MemoryManager::dumpServerMemory()` se
     * escribe un volcado de texto equivalente (memoria, clases, mundos y
     * entidades) en la misma ruta por defecto.
     */
    class DumpMemoryCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "dumpmemory",
                "Dumps the memory usage of the server to a file",
                "/dumpmemory [path]"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_DUMPMEMORY);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $server = $sender->getServer();
            $path = $args[0] ?? (rtrim($server->getDataPath(), "/\\") . DIRECTORY_SEPARATOR . "memory_dumps" . DIRECTORY_SEPARATOR . date("D_M_j-H.i.s-T_Y"));

            $lines = [
                "PocketMine-MP memory dump",
                "generated: " . date("c"),
                "server: " . $server->getName() . " " . $server->getVersion(),
                "php: " . PHP_VERSION . " (" . PHP_SAPI . ")",
                "memory usage: " . number_format(memory_get_usage(true) / 1024, 2) . " KiB",
                "memory peak: " . number_format(memory_get_peak_usage(true) / 1024, 2) . " KiB",
                "loaded classes: " . count(get_declared_classes()),
                "players online: " . count($server->getOnlinePlayers()),
            ];

            foreach ($server->getWorldManager()->getWorlds() as $world) {
                $lines[] = "world " . $world->getFolderName() . ": " . count($world->getLoadedChunks()) . " chunks, " . count($world->getEntities()) . " entities";
            }

            $dir = dirname($path);
            if (!is_dir($dir) && !@mkdir($dir, 0777, true) && !is_dir($dir)) {
                $sender->sendMessage(TextFormat::RED . "Could not create the directory " . $dir);
                return false;
            }

            if (@file_put_contents($path, implode(PHP_EOL, $lines) . PHP_EOL) === false) {
                $sender->sendMessage(TextFormat::RED . "Could not write the memory dump to " . $path);
                return false;
            }

            $sender->sendMessage(TextFormat::GREEN . "Memory dump written to " . $path);

            return true;
        }
    }

    /** PM5 `EffectCommand` (duracion en ticks, `infinite` y visibilidad). */
    class EffectCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "effect",
                "Adds or removes a status effect from a player",
                "/effect <player> <effect|clear> [seconds|infinite] [amplifier] [hideParticles]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_EFFECT_SELF,
                DefaultPermissionNames::COMMAND_EFFECT_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 2) {
                throw new InvalidCommandSyntaxException();
            }

            $player = $this->fetchPermittedPlayerTarget($sender, $args[0], DefaultPermissionNames::COMMAND_EFFECT_SELF, DefaultPermissionNames::COMMAND_EFFECT_OTHER);
            if ($player === null) {
                return true;
            }
            $effectManager = $player->getEffects();

            if (strtolower($args[1]) === "clear") {
                $effectManager->clear();
                $sender->sendMessage(TextFormat::GREEN . "Removed all effects from " . $player->getDisplayName());

                return true;
            }

            $effect = StringToEffectParser::getInstance()->parse($args[1]);
            if ($effect === null) {
                $sender->sendMessage(TextFormat::RED . "Unknown effect " . $args[1]);
                return true;
            }

            $amplification = 0;
            $infinite = false;

            if (count($args) >= 3) {
                if (strtolower($args[2]) === "infinite") {
                    $duration = null;
                    $infinite = true;
                } else {
                    $d = $this->getBoundedInt($sender, $args[2], 0, (int) (Limits::INT32_MAX / 20));
                    if ($d === null) {
                        return false;
                    }
                    $duration = $d * 20; // ticks
                }
            } else {
                $duration = null;
            }

            if (count($args) >= 4) {
                $amplification = $this->getBoundedInt($sender, $args[3], 0, 255);
                if ($amplification === null) {
                    return false;
                }
            }

            $visible = true;
            if (count($args) >= 5) {
                $v = strtolower($args[4]);
                if ($v === "on" || $v === "true" || $v === "t" || $v === "1") {
                    $visible = false;
                }
            }

            if ($duration === 0) {
                if (!$effectManager->has($effect)) {
                    if (count($effectManager->all()) === 0) {
                        $sender->sendMessage(TextFormat::RED . $player->getDisplayName() . " has no effects applied");
                    } else {
                        $sender->sendMessage(TextFormat::RED . $player->getDisplayName() . " does not have " . $effect->getName() . " applied");
                    }

                    return true;
                }

                $effectManager->remove($effect);
                $sender->sendMessage(TextFormat::GREEN . "Removed " . $effect->getName() . " from " . $player->getDisplayName());
            } else {
                $instance = new EffectInstance($effect, $duration, $amplification, $visible, infinite: $infinite);
                $effectManager->add($instance);

                if ($infinite) {
                    Command::broadcastCommandMessage($sender, "Applied " . $effect->getName() . " (amplifier " . $instance->getAmplifier() . ") to " . $player->getDisplayName() . " for an infinite time");
                } else {
                    Command::broadcastCommandMessage($sender, "Applied " . $effect->getName() . " (amplifier " . $instance->getAmplifier() . ") to " . $player->getDisplayName() . " for " . ($instance->getDuration() / 20) . " seconds");
                }
            }

            return true;
        }
    }

    /** PM5 `EnchantCommand` (encantamientos al item en la mano). */
    class EnchantCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "enchant",
                "Adds an enchantment to a player's selected item",
                "/enchant <player> <enchantment ID> [level]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_ENCHANT_SELF,
                DefaultPermissionNames::COMMAND_ENCHANT_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 2) {
                throw new InvalidCommandSyntaxException();
            }

            $player = $this->fetchPermittedPlayerTarget($sender, $args[0], DefaultPermissionNames::COMMAND_ENCHANT_SELF, DefaultPermissionNames::COMMAND_ENCHANT_OTHER);
            if ($player === null) {
                return true;
            }

            $item = $player->getInventory()->getItemInHand();
            if ($item->isNull()) {
                $sender->sendMessage(TextFormat::RED . $player->getName() . " is not holding any item (enchantments can only be applied to items in the hand)");
                return true;
            }

            $enchantment = StringToEnchantmentParser::getInstance()->parse($args[1]);
            if ($enchantment === null) {
                $sender->sendMessage(TextFormat::RED . "No such enchantment " . $args[1]);
                return true;
            }

            // PM5 valida `canBeAppliedTo()`; el bridge no lo implementa.

            $level = isset($args[2]) ? $this->getBoundedInt($sender, $args[2], 1, $enchantment->getMaxLevel()) : 1;
            if ($level === null) {
                return false;
            }

            EnchantingHelper::enchantItem($item, [new EnchantmentInstance($enchantment, $level)]);
            $player->getInventory()->setItemInHand($item);

            Command::broadcastCommandMessage($sender, "Enchanted " . $player->getName() . "'s item with " . $enchantment->getName() . " " . $level);

            return true;
        }
    }

    /** PM5 `GamemodeCommand`. */
    class GamemodeCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "gamemode",
                "Changes the game mode of a player",
                "/gamemode <gameModeId: int|string> [player]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_GAMEMODE_SELF,
                DefaultPermissionNames::COMMAND_GAMEMODE_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 1) {
                throw new InvalidCommandSyntaxException();
            }

            $player = $this->fetchPermittedPlayerTarget($sender, $args[1] ?? null, DefaultPermissionNames::COMMAND_GAMEMODE_SELF, DefaultPermissionNames::COMMAND_GAMEMODE_OTHER);
            if ($player === null) {
                return true;
            }

            $gameMode = GameMode::fromString($args[0]);
            if ($gameMode === null) {
                $sender->sendMessage(TextFormat::RED . "Unknown game mode " . $args[0]);
                return true;
            }

            if ($player->getGamemode()->equals($gameMode)) {
                $sender->sendMessage(TextFormat::RED . $player->getName() . " is already in " . $gameMode->getEnglishName() . " mode");
                return true;
            }

            $player->setGamemode($gameMode);
            Command::broadcastCommandMessage($sender, "Set " . $player->getName() . "'s game mode to " . $gameMode->getEnglishName());

            return true;
        }
    }

    /**
     * PM5 `GarbageCollectorCommand`. `Server::getMemoryManager()` devuelve
     * `null` en el bridge, asi que los ciclos los cuenta `gc_collect_cycles()`
     * y la memoria liberada se estima con `memory_get_usage()`.
     */
    class GarbageCollectorCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "gc",
                "Triggers a garbage collection cycle",
                "/gc"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_GC);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $chunksCollected = 0;
            $entitiesCollected = 0;
            $memory = memory_get_usage();

            foreach ($sender->getServer()->getWorldManager()->getWorlds() as $world) {
                $chunkCount = count($world->getLoadedChunks());
                $entityCount = count($world->getEntities());

                $world->doChunkGarbageCollection();

                $chunksCollected += $chunkCount - count($world->getLoadedChunks());
                $entitiesCollected += $entityCount - count($world->getEntities());
            }

            $cyclesCollected = gc_collect_cycles();

            $sender->sendMessage(TextFormat::GREEN . "---- Garbage Collector ----");
            $sender->sendMessage(TextFormat::GREEN . "Chunks: " . $chunksCollected);
            $sender->sendMessage(TextFormat::GREEN . "Entities: " . $entitiesCollected);
            $sender->sendMessage(TextFormat::GREEN . "Cycles: " . $cyclesCollected);
            $sender->sendMessage(TextFormat::GREEN . "Memory freed: " . number_format(($memory - memory_get_usage()) / 1024, 2) . " KiB");

            return true;
        }
    }

    /**
     * PM5 `GiveCommand`. El argumento NBT (4o) no se puede parsear
     * (`JsonNbtParser` no existe en el bridge): se avisa y se entrega el item
     * sin tags.
     */
    class GiveCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "give",
                "Gives the specified player a certain amount of items",
                "/give <player> <item> [amount] [nbt]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_GIVE_SELF,
                DefaultPermissionNames::COMMAND_GIVE_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 2) {
                throw new InvalidCommandSyntaxException();
            }

            $player = $this->fetchPermittedPlayerTarget($sender, $args[0], DefaultPermissionNames::COMMAND_GIVE_SELF, DefaultPermissionNames::COMMAND_GIVE_OTHER);
            if ($player === null) {
                return true;
            }

            try {
                $item = StringToItemParser::getInstance()->parse($args[1]) ?? LegacyStringToItemParser::getInstance()->parse($args[1]);
            } catch (LegacyStringToItemParserException $e) {
                $sender->sendMessage(TextFormat::RED . "Could not find item " . $args[1]);
                return true;
            }

            if (isset($args[2])) {
                $item->setCount($this->getBoundedInt($sender, $args[2], 1, 32767));
            }

            if (isset($args[3])) {
                // PM5: JsonNbtParser::parseJson() sobre $args[3].
                $sender->sendMessage(TextFormat::RED . "NBT tags are not supported by this server (ignoring " . $args[3] . ")");
            }

            if (count($player->getInventory()->addItem($item)) > 0) {
                $sender->sendMessage(TextFormat::RED . "Not enough space in " . $player->getName() . "'s inventory");
                return true;
            }

            Command::broadcastCommandMessage($sender, "Given " . $item->getName() . " x" . $item->getCount() . " to " . $player->getName());

            return true;
        }
    }

    /**
     * PM5 `HelpCommand`. `CommandSender::getScreenLineHeight()` no existe en el
     * bridge: se usa el valor por defecto de consola (10 lineas por pagina).
     */
    class HelpCommand extends VanillaCommand
    {
        private const PAGE_HEIGHT = 10;

        public function __construct()
        {
            parent::__construct(
                "help",
                "Shows the help menu",
                "/help [page|command name]",
                ["?"]
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_HELP);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                $commandName = "";
                $pageNumber = 1;
            } elseif (is_numeric($args[count($args) - 1])) {
                $pageNumber = (int) array_pop($args);
                if ($pageNumber <= 0) {
                    $pageNumber = 1;
                }
                $commandName = implode(" ", $args);
            } else {
                $commandName = implode(" ", $args);
                $pageNumber = 1;
            }

            $server = $sender->getServer();
            $lang = $server->getLanguage();

            if ($commandName === "") {
                $commands = [];
                foreach ($server->getCommandMap()->getCommands() as $command) {
                    if ($command->testPermissionSilent($sender)) {
                        $commands[$command->getLabel()] = $command;
                    }
                }
                ksort($commands, SORT_NATURAL | SORT_FLAG_CASE);
                $commands = array_chunk($commands, self::PAGE_HEIGHT);
                $pageNumber = min(count($commands), $pageNumber);
                if ($pageNumber < 1) {
                    $pageNumber = 1;
                }

                $sender->sendMessage(TextFormat::YELLOW . "--- Showing help page " . $pageNumber . " of " . max(1, count($commands)) . " (/help <page>) ---");
                if (isset($commands[$pageNumber - 1])) {
                    foreach ($commands[$pageNumber - 1] as $command) {
                        $sender->sendMessage(TextFormat::DARK_GREEN . "/" . $command->getLabel() . ": " . TextFormat::RESET . self::resolveMessage($command->getDescription(), $lang));
                    }
                }

                return true;
            }

            $command = $server->getCommandMap()->getCommand(strtolower($commandName));
            if ($command instanceof Command && $command->testPermissionSilent($sender)) {
                $sender->sendMessage(TextFormat::YELLOW . "--------- " . TextFormat::RESET . "Help: /" . $command->getLabel() . TextFormat::YELLOW . " ---------");
                $sender->sendMessage(TextFormat::GOLD . "Description: " . TextFormat::RESET . self::resolveMessage($command->getDescription(), $lang));
                $sender->sendMessage(TextFormat::GOLD . "Usage: " . TextFormat::RESET . implode("\n" . TextFormat::RESET, explode("\n", self::resolveMessage($command->getUsage(), $lang))));

                $aliases = $command->getAliases();
                sort($aliases, SORT_NATURAL);
                $sender->sendMessage(TextFormat::GOLD . "Aliases: " . TextFormat::RESET . implode(", ", $aliases));

                return true;
            }

            $sender->sendMessage(TextFormat::RED . "No help for " . $commandName);

            return true;
        }

        /** Traduce `Translatable` y deja pasar los strings planos. */
        private static function resolveMessage(mixed $message, mixed $lang): string
        {
            return is_object($message) ? (string) $lang->translate($message) : (string) $message;
        }
    }

    /** PM5 `KickCommand` (mensaje de patada por defecto: operador). */
    class KickCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "kick",
                "Kicks a player from the server",
                "/kick <player> [reason]"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_KICK);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            $name = array_shift($args);
            $reason = trim(implode(" ", $args));

            $player = $sender->getServer()->getPlayerByPrefix($name);
            if (!$player instanceof Player) {
                $sender->sendMessage(TextFormat::RED . "Player " . $name . " not found");
                return false;
            }

            $player->kick($reason !== "" ? $reason : "Kicked by an operator.");
            Command::broadcastCommandMessage($sender, "Kicked " . $player->getName() . ($reason !== "" ? ": " . $reason : ""));

            return true;
        }
    }

    /**
     * PM5 `KillCommand`. Sin `EntityDamageEvent` en el bridge, la muerte se
     * dispara con `Player::kill()` (sin causa VOID tipada, mismo efecto).
     */
    class KillCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "kill",
                "Kills a player",
                "/kill <player>"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_KILL_SELF,
                DefaultPermissionNames::COMMAND_KILL_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $target = $this->fetchPermittedPlayerTarget($sender, $args[0] ?? null, DefaultPermissionNames::COMMAND_KILL_SELF, DefaultPermissionNames::COMMAND_KILL_OTHER);
            if ($target === null) {
                return true;
            }

            $target->kill();
            Command::broadcastCommandMessage($sender, "Killed " . $target->getName());

            return true;
        }
    }

    /** PM5 `ListCommand`: jugadores online y aforo. */
    class ListCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "list",
                "Lists players on the server",
                "/list"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_LIST);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $playerList = [];
            $count = 0;

            foreach ($sender->getServer()->getOnlinePlayers() as $player) {
                if ($player->isOnline()) {
                    $playerList[$player->getDisplayName()] = true;
                    ++$count;
                }
            }

            $sender->sendMessage(TextFormat::GOLD . "There are " . $count . "/" . $sender->getServer()->getMaxPlayers() . " players online:");
            $sender->sendMessage(implode(", ", array_keys($playerList)));

            return true;
        }
    }

    /** PM5 `MeCommand`: emote global `* <jugador> <texto>`. */
    class MeCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "me",
                "Broadcasts your message to all players",
                "/me <message>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_ME);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            Command::broadcastCommandMessage($sender, "* " . $sender->getName() . " " . implode(" ", $args));

            return true;
        }
    }

    /** PM5 `OpCommand` (`COMMAND_OP_GIVE`). */
    class OpCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "op",
                "Gives the specified player operator status",
                "/op <player>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_OP_GIVE);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            $name = array_shift($args);
            if (!self::isValidUserName($name)) {
                throw new InvalidCommandSyntaxException();
            }

            $server = $sender->getServer();
            $player = $server->getPlayerExact($name);
            $playerName = $player instanceof Player ? $player->getName() : $name;

            if ($server->isOp($name)) {
                $sender->sendMessage(TextFormat::RED . $playerName . " is already a server operator");
                return true;
            }

            $server->addOp($name);
            if ($player instanceof Player) {
                $player->sendMessage(TextFormat::GRAY . "You are now a server operator.");
            }

            Command::broadcastCommandMessage($sender, "Made " . $playerName . " a server operator");

            return true;
        }

        private static function isValidUserName(string $name): bool
        {
            return preg_match('/^[A-Za-z0-9_]{1,16}$/', $name) === 1;
        }
    }

    /** PM5 `PardonCommand`: quita un jugador de `banned-players.txt`. */
    class PardonCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "pardon",
                "Allows the specified player to use this server",
                "/pardon <player>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_UNBAN_PLAYER);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) !== 1) {
                throw new InvalidCommandSyntaxException();
            }

            $name = array_shift($args);
            $server = $sender->getServer();

            $list = new BanList(rtrim($server->getDataPath(), "/\\") . DIRECTORY_SEPARATOR . "banned-players.txt");
            $list->load();

            if (!$list->isBanned($name)) {
                $sender->sendMessage(TextFormat::RED . "Player " . $name . " is not banned");
                return true;
            }

            $list->remove($name);
            $list->save();

            Command::broadcastCommandMessage($sender, "Removed " . $name . " from the ban list");

            return true;
        }
    }

    /** PM5 `PardonIpCommand`: quita una IP de `banned-ips.txt`. */
    class PardonIpCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "pardon-ip",
                "Allows the specified IP address to use this server",
                "/pardon-ip <address>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_UNBAN_IP);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) !== 1) {
                throw new InvalidCommandSyntaxException();
            }

            $ip = array_shift($args);
            if (inet_pton($ip) === false) {
                $sender->sendMessage(TextFormat::RED . "Invalid IP address provided");
                return true;
            }

            $server = $sender->getServer();
            $list = new BanList(rtrim($server->getDataPath(), "/\\") . DIRECTORY_SEPARATOR . "banned-ips.txt");
            $list->load();

            if (!$list->isBanned($ip)) {
                $sender->sendMessage(TextFormat::RED . "IP address " . $ip . " is not banned");
                return true;
            }

            $list->remove($ip);
            $list->save();

            Command::broadcastCommandMessage($sender, "Removed IP address " . $ip . " from the ban list");

            return true;
        }
    }

    /**
     * PM5 `ParticleCommand` (mismo `switch` de nombres, offsets relativos con
     * `~` y dispersion `xd/yd/zd`).
     */
    class ParticleCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "particle",
                "Adds a particle to the world",
                "/particle <name> <x> <y> <z> <xd> <yd> <zd> [count] [data]"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_PARTICLE);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 7) {
                throw new InvalidCommandSyntaxException();
            }

            if ($sender instanceof Player) {
                $senderPos = $sender->getPosition();
                $world = $senderPos->getWorld();
                $pos = new Vector3(
                    $this->getRelativeDouble($senderPos->getX(), $sender, $args[1]),
                    $this->getRelativeDouble($senderPos->getY(), $sender, $args[2], World::Y_MIN, World::Y_MAX),
                    $this->getRelativeDouble($senderPos->getZ(), $sender, $args[3])
                );
            } else {
                $world = $sender->getServer()->getWorldManager()->getDefaultWorld();
                $pos = new Vector3((float) $args[1], (float) $args[2], (float) $args[3]);
            }

            $name = strtolower($args[0]);

            $xd = (float) $args[4];
            $yd = (float) $args[5];
            $zd = (float) $args[6];

            $count = isset($args[7]) ? max(1, (int) $args[7]) : 1;
            $data = $args[8] ?? null;

            $particle = $this->getParticle($name, $data);
            if ($particle === null) {
                $sender->sendMessage(TextFormat::RED . "Unknown particle effect " . $name);
                return true;
            }

            $sender->sendMessage(TextFormat::GREEN . "Spawned " . $name . " x" . $count . " particle(s)");

            $random = new Random((int) (microtime(true) * 1000) + mt_rand());

            for ($i = 0; $i < $count; ++$i) {
                $world->addParticle($pos->add(
                    $random->nextSignedFloat() * $xd,
                    $random->nextSignedFloat() * $yd,
                    $random->nextSignedFloat() * $zd
                ), $particle);
            }

            return true;
        }

        private function getParticle(string $name, ?string $data = null): ?Particle
        {
            switch ($name) {
                case "explode":
                    return new ExplodeParticle();
                case "hugeexplosion":
                    return new HugeExplodeParticle();
                case "hugeexplosionseed":
                    return new HugeExplodeSeedParticle();
                case "bubble":
                    return new BubbleParticle();
                case "splash":
                    return new SplashParticle();
                case "wake":
                case "water":
                    return new WaterParticle();
                case "crit":
                    return new CriticalParticle();
                case "smoke":
                    return new SmokeParticle((int) ($data ?? 0));
                case "spell":
                    return new EnchantParticle(new Color(0, 0, 0, 255));
                case "instantspell":
                    return new InstantEnchantParticle(new Color(0, 0, 0, 255));
                case "dripwater":
                    return new WaterDripParticle();
                case "driplava":
                    return new LavaDripParticle();
                case "townaura":
                case "spore":
                    return new SporeParticle();
                case "portal":
                    return new PortalParticle();
                case "flame":
                    return new FlameParticle();
                case "lava":
                    return new LavaParticle();
                case "reddust":
                    return new RedstoneParticle((int) ($data ?? 1));
                case "snowballpoof":
                    return new ItemBreakParticle(VanillaItems::SNOWBALL());
                case "slime":
                    return new ItemBreakParticle(VanillaItems::SLIMEBALL());
                case "itembreak":
                    if ($data !== null) {
                        $item = StringToItemParser::getInstance()->parse($data);
                        if ($item !== null && !$item->isNull()) {
                            return new ItemBreakParticle($item);
                        }
                    }
                    break;
                case "terrain":
                    if ($data !== null) {
                        $block = StringToItemParser::getInstance()->parse($data)?->getBlock();
                        if ($block !== null && $block->getTypeId() !== BlockTypeIds::AIR) {
                            return new TerrainParticle($block);
                        }
                    }
                    break;
                case "heart":
                    return new HeartParticle((int) ($data ?? 0));
                case "ink":
                    return new InkParticle((int) ($data ?? 0));
                case "droplet":
                    return new RainSplashParticle();
                case "enchantmenttable":
                    return new EnchantmentTableParticle();
                case "happyvillager":
                    return new HappyVillagerParticle();
                case "angryvillager":
                    return new AngryVillagerParticle();
                case "forcefield":
                    return new BlockForceFieldParticle((int) ($data ?? 0));
                case "mobflame":
                    return new EntityFlameParticle();
                case "iconcrack":
                    if ($data !== null && ($item = StringToItemParser::getInstance()->parse($data)) !== null && !$item->isNull()) {
                        return new ItemBreakParticle($item);
                    }
                    break;
                case "blockcrack":
                    if ($data !== null && ($block = StringToItemParser::getInstance()->parse($data)?->getBlock()) !== null && $block->getTypeId() !== BlockTypeIds::AIR) {
                        return new TerrainParticle($block);
                    }
                    break;
                case "blockdust":
                    if ($data !== null) {
                        $d = explode("_", $data, 5);
                        if (count($d) >= 3) {
                            return new DustParticle(new Color(
                                ((int) $d[0]) & 0xff,
                                ((int) $d[1]) & 0xff,
                                ((int) $d[2]) & 0xff,
                                ((int) ($d[3] ?? 255)) & 0xff
                            ));
                        }
                    }
                    break;
                case "sonicexplosion":
                    return new SonicExplosionParticle();
            }

            return null;
        }
    }

    /** PM5 `PluginsCommand`: lista plugins y estado. */
    class PluginsCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "plugins",
                "Gets a list of plugins running on the server",
                "/plugins"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_PLUGINS);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $plugins = $sender->getServer()->getPluginManager()->getPlugins();
            ksort($plugins);

            $list = "";
            foreach ($plugins as $plugin) {
                $list .= ($plugin->isEnabled() ? TextFormat::GREEN : TextFormat::RED) . $plugin->getDescription()->getFullName() . TextFormat::RESET . " ";
            }

            $sender->sendMessage(TextFormat::GREEN . "Plugins (" . count($plugins) . "): " . $list);

            return true;
        }
    }

    /**
     * PM5 `SaveCommand`: guarda jugadores y mundos. `WorldManager::saveWorlds()`
     * no existe en el bridge, asi que se recorre `getWorlds()`.
     */
    class SaveCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "save",
                "Saves the server to disk",
                "/save"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_SAVE_PERFORM);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $server = $sender->getServer();

            foreach ($server->getOnlinePlayers() as $player) {
                $player->save();
            }
            foreach ($server->getWorldManager()->getWorlds() as $world) {
                $world->save(true);
            }

            Command::broadcastCommandMessage($sender, "Saved the server");

            return true;
        }
    }

    /** PM5 `SaveOffCommand`: desactiva el autosave. */
    class SaveOffCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "save-off",
                "Disables server autosaving",
                "/save-off"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_SAVE_DISABLE);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $sender->getServer()->getWorldManager()->setAutoSave(false);
            Command::broadcastCommandMessage($sender, "Disabled world auto-saving");

            return true;
        }
    }

    /** PM5 `SaveOnCommand`: reactiva el autosave. */
    class SaveOnCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "save-on",
                "Enables server autosaving",
                "/save-on"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_SAVE_ENABLE);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $sender->getServer()->getWorldManager()->setAutoSave(true);
            Command::broadcastCommandMessage($sender, "Enabled world auto-saving");

            return true;
        }
    }

    /** PM5 `SayCommand`: mensaje del servidor a todos. */
    class SayCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "say",
                "Broadcasts a message from the console",
                "/say <message>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_SAY);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                throw new InvalidCommandSyntaxException();
            }

            $sender->getServer()->broadcastMessage(TextFormat::LIGHT_PURPLE . "[Server] " . implode(" ", $args));

            return true;
        }
    }

    /** PM5 `SeedCommand`: semilla del mundo (el del jugador o el por defecto). */
    class SeedCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "seed",
                "Shows the world seed",
                "/seed"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_SEED);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if ($sender instanceof Player) {
                $world = $sender->getWorld();
            } else {
                $world = $sender->getServer()->getWorldManager()->getDefaultWorld();
            }

            $sender->sendMessage(TextFormat::GREEN . "Seed: " . $world->getSeed());

            return true;
        }
    }

    /** PM5 `SetWorldSpawnCommand`. */
    class SetWorldSpawnCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "setworldspawn",
                "Sets the world spawn",
                "/setworldspawn [x y z]"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_SETWORLDSPAWN);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 0) {
                if ($sender instanceof Player) {
                    $location = $sender->getPosition();
                    $world = $location->getWorld();
                    $x = floor($location->getX());
                    $y = floor($location->getY());
                    $z = floor($location->getZ());
                } else {
                    $sender->sendMessage(TextFormat::RED . "This command can only be used in-game");

                    return true;
                }
            } elseif (count($args) === 3) {
                if ($sender instanceof Player) {
                    $base = $sender->getPosition();
                    $world = $base->getWorld();
                } else {
                    $base = new Vector3(0.0, 0.0, 0.0);
                    $world = $sender->getServer()->getWorldManager()->getDefaultWorld();
                }

                $x = floor($this->getRelativeDouble($base->x, $sender, $args[0]));
                $y = floor($this->getRelativeDouble($base->y, $sender, $args[1], World::Y_MIN, World::Y_MAX));
                $z = floor($this->getRelativeDouble($base->z, $sender, $args[2]));
            } else {
                throw new InvalidCommandSyntaxException();
            }

            $world->setSpawnLocation(new Vector3($x, $y, $z));
            Command::broadcastCommandMessage($sender, "Set the world spawn point to (" . $x . ", " . $y . ", " . $z . ")");

            return true;
        }
    }

    /**
     * PM5 `SpawnpointCommand`. `Player::setSpawn()` no existe en el bridge: si
     * el host no lo expone se responde con un aviso (el resto de la validacion
     * de argumentos y permisos es la de PM5).
     */
    class SpawnpointCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "spawnpoint",
                "Sets the spawn point for a player",
                "/spawnpoint [player] [x y z]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_SPAWNPOINT_SELF,
                DefaultPermissionNames::COMMAND_SPAWNPOINT_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $target = $this->fetchPermittedPlayerTarget($sender, $args[0] ?? null, DefaultPermissionNames::COMMAND_SPAWNPOINT_SELF, DefaultPermissionNames::COMMAND_SPAWNPOINT_OTHER);
            if ($target === null) {
                return true;
            }

            if (count($args) === 4) {
                $world = $target->getWorld();
                $pos = $sender instanceof Player ? $sender->getPosition() : $world->getSpawnLocation();
                $x = $this->getRelativeDouble($pos->getX(), $sender, $args[1]);
                $y = $this->getRelativeDouble($pos->getY(), $sender, $args[2], World::Y_MIN, World::Y_MAX);
                $z = $this->getRelativeDouble($pos->getZ(), $sender, $args[3]);

                if (!$this->applySpawn($sender, $target, new Position($x, $y, $z, $world))) {
                    return true;
                }
                Command::broadcastCommandMessage($sender, "Set the spawn point of " . $target->getName() . " to " . round($x, 2) . ", " . round($y, 2) . ", " . round($z, 2));

                return true;
            }

            if (count($args) <= 1 && $sender instanceof Player) {
                $cpos = $sender->getPosition();
                $pos = new Position(floor($cpos->getX()), floor($cpos->getY()), floor($cpos->getZ()), $cpos->getWorld());

                if (!$this->applySpawn($sender, $target, $pos)) {
                    return true;
                }
                Command::broadcastCommandMessage($sender, "Set the spawn point of " . $target->getName() . " to " . round($pos->getX(), 2) . ", " . round($pos->getY(), 2) . ", " . round($pos->getZ(), 2));

                return true;
            }

            throw new InvalidCommandSyntaxException();
        }

        /**
         * `Player::setSpawn()` no existe en el bridge: si el host no lo expone se
         * avisa y se devuelve `false` para no anunciar un exito falso.
         */
        private function applySpawn(CommandSender $sender, Player $target, Position $pos): bool
        {
            if (!method_exists($target, "setSpawn")) {
                $sender->sendMessage(TextFormat::RED . "Player spawn points are not supported by this server");
                return false;
            }

            $target->setSpawn($pos);

            return true;
        }
    }

    /**
     * PM5 `StatusCommand`. Sin `Process::getAdvancedMemoryUsage()`, `Network`,
     * `MemoryManager` ni medias de TPS (`getTicksPerSecondAverage()`), se
     * informa de lo que el bridge expone; el bloque de red/hilos se omite.
     */
    class StatusCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "status",
                "Shows the server status",
                "/status"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_STATUS);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $server = $sender->getServer();
            $sender->sendMessage(TextFormat::GREEN . "---- " . TextFormat::RESET . "Server status" . TextFormat::GREEN . " ----" . TextFormat::RESET);

            $time = (int) (microtime(true) - $server->getStartTime());
            $seconds = (string) ($time % 60);
            $message = $seconds . "s";
            if ($time >= 60) {
                $minutes = (string) floor(($time % 3600) / 60);
                $message = $minutes . "m " . $seconds . "s";
                if ($time >= 3600) {
                    $hours = (string) floor(($time % (3600 * 24)) / 3600);
                    $message = $hours . "h " . $minutes . "m " . $seconds . "s";
                    if ($time >= 3600 * 24) {
                        $message = floor($time / (3600 * 24)) . "d " . $message;
                    }
                }
            }

            $sender->sendMessage(TextFormat::GREEN . "Uptime: " . TextFormat::RED . $message);

            $tps = $server->getTicksPerSecond();
            $tpsColor = $tps < 12 ? TextFormat::RED : ($tps < 17 ? TextFormat::GOLD : TextFormat::GREEN);
            $sender->sendMessage(TextFormat::GREEN . "Current TPS: " . $tpsColor . number_format($tps, 2) . " (" . number_format($server->getTickUsage(), 2) . "% tick usage)");

            $sender->sendMessage(TextFormat::GREEN . "Online players: " . TextFormat::RED . count($server->getOnlinePlayers()) . " (max " . $server->getMaxPlayers() . ")");
            $sender->sendMessage(TextFormat::GREEN . "Memory (main thread): " . TextFormat::RED . number_format(memory_get_usage(true) / 1024 / 1024, 2) . " MB");
            $sender->sendMessage(TextFormat::GREEN . "Memory (peak): " . TextFormat::RED . number_format(memory_get_peak_usage(true) / 1024 / 1024, 2) . " MB");

            foreach ($server->getWorldManager()->getWorlds() as $world) {
                $worldName = $world->getFolderName() !== $world->getDisplayName() ? " (" . $world->getDisplayName() . ")" : "";
                $sender->sendMessage(TextFormat::GREEN . "World \"" . $world->getFolderName() . "\"" . $worldName . ": " . TextFormat::RED . number_format(count($world->getLoadedChunks())) . TextFormat::GREEN . " chunks, " . TextFormat::RED . number_format(count($world->getEntities())) . TextFormat::GREEN . " entities");
            }

            return true;
        }
    }

    /** PM5 `StopCommand`: para el servidor. */
    class StopCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "stop",
                "Stops the server",
                "/stop"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_STOP);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            Command::broadcastCommandMessage($sender, "Stopping the server");
            $sender->getServer()->shutdown();

            return true;
        }
    }

    /**
     * PM5 `TeleportCommand` (`/tp <jugador>`, `/tp <jugador> <destino>`,
     * `/tp [jugador] <x> <y> <z> [yaw pitch]`, con `~` relativo).
     */
    class TeleportCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "tp",
                "Teleports a player to another player or to coordinates",
                "/tp [player] <target|destination> [yaw] [pitch]",
                ["teleport"]
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_TELEPORT_SELF,
                DefaultPermissionNames::COMMAND_TELEPORT_OTHER
            ]);
        }

        private function findPlayer(CommandSender $sender, string $playerName): ?Player
        {
            $subject = $sender->getServer()->getPlayerByPrefix($playerName);
            if ($subject === null) {
                $sender->sendMessage(TextFormat::RED . "Player " . $playerName . " not found");
                return null;
            }

            return $subject;
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            switch (count($args)) {
                case 1: // /tp targetPlayer
                case 3: // /tp x y z
                case 5: // /tp x y z yaw pitch
                    $subjectName = null; // uno mismo
                    break;
                case 2: // /tp player1 player2
                case 4: // /tp player1 x y z
                case 6: // /tp player1 x y z yaw pitch
                    $subjectName = array_shift($args);
                    break;
                default:
                    throw new InvalidCommandSyntaxException();
            }

            $subject = $this->fetchPermittedPlayerTarget($sender, $subjectName, DefaultPermissionNames::COMMAND_TELEPORT_SELF, DefaultPermissionNames::COMMAND_TELEPORT_OTHER);
            if ($subject === null) {
                return true;
            }

            switch (count($args)) {
                case 1:
                    $targetPlayer = $this->findPlayer($sender, $args[0]);
                    if ($targetPlayer === null) {
                        return true;
                    }

                    $subject->teleport($targetPlayer->getLocation());
                    Command::broadcastCommandMessage($sender, "Teleported " . $subject->getName() . " to " . $targetPlayer->getName());

                    return true;
                case 3:
                case 5:
                    $base = $subject->getLocation();
                    if (count($args) === 5) {
                        $yaw = (float) $args[3];
                        $pitch = (float) $args[4];
                    } else {
                        $yaw = $base->getYaw();
                        $pitch = $base->getPitch();
                    }

                    $x = $this->getRelativeDouble($base->x, $sender, $args[0]);
                    $y = $this->getRelativeDouble($base->y, $sender, $args[1], World::Y_MIN, World::Y_MAX);
                    $z = $this->getRelativeDouble($base->z, $sender, $args[2]);

                    // PM5: `new Location($x, $y, $z, $base->getWorld(), $yaw, $pitch)`;
                    // en el bridge el constructor de `Location` recibe yaw/pitch antes
                    // que el nombre del mundo, asi que se usa `fromObject()`.
                    $targetLocation = \pocketmine\world\Location::fromObject(new Vector3($x, $y, $z), $base->getWorld(), $yaw, $pitch);

                    $subject->teleport($targetLocation, $yaw, $pitch);
                    Command::broadcastCommandMessage($sender, "Teleported " . $subject->getName() . " to " . round($x, 2) . ", " . round($y, 2) . ", " . round($z, 2));

                    return true;
                default:
                    throw new InvalidCommandSyntaxException();
            }
        }
    }

    /** PM5 `TellCommand` (`/tell <jugador> <mensaje>`, alias `/msg`, `/w`). */
    class TellCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "tell",
                "Sends a private message to the given player",
                "/tell <player> <message>",
                ["msg", "w", "whisper"]
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_TELL);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 2) {
                throw new InvalidCommandSyntaxException();
            }

            $player = $sender->getServer()->getPlayerByPrefix(array_shift($args));
            if ($player === null) {
                $sender->sendMessage(TextFormat::RED . "Player not found");
                return true;
            }

            $message = TextFormat::GRAY . "[" . $sender->getName() . " -> " . $player->getName() . "] " . implode(" ", $args);
            if ($player !== $sender) {
                $sender->sendMessage($message);
            }
            $player->sendMessage($message);

            return true;
        }
    }

    /**
     * PM5 `TimeCommand`: `query`, `add`, `set` y `start`/`stop`, con permisos
     * por subcomando (`testPermission()` sobre el nodo especifico).
     */
    class TimeCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "time",
                "Changes or queries the world's game time",
                "/time <add|query|set|start|stop> [amount]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_TIME_ADD,
                DefaultPermissionNames::COMMAND_TIME_SET,
                DefaultPermissionNames::COMMAND_TIME_START,
                DefaultPermissionNames::COMMAND_TIME_STOP,
                DefaultPermissionNames::COMMAND_TIME_QUERY
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 1) {
                throw new InvalidCommandSyntaxException();
            }

            $mode = strtolower($args[0]);
            $server = $sender->getServer();

            if ($mode === "start") {
                if (!$this->testPermission($sender, DefaultPermissionNames::COMMAND_TIME_START)) {
                    return true;
                }
                foreach ($server->getWorldManager()->getWorlds() as $world) {
                    $world->startTime();
                }
                Command::broadcastCommandMessage($sender, "Restarted the time");

                return true;
            }

            if ($mode === "stop") {
                if (!$this->testPermission($sender, DefaultPermissionNames::COMMAND_TIME_STOP)) {
                    return true;
                }
                foreach ($server->getWorldManager()->getWorlds() as $world) {
                    $world->stopTime();
                }
                Command::broadcastCommandMessage($sender, "Stopped the time");

                return true;
            }

            if ($mode === "query") {
                if (!$this->testPermission($sender, DefaultPermissionNames::COMMAND_TIME_QUERY)) {
                    return true;
                }
                if ($sender instanceof Player) {
                    $world = $sender->getWorld();
                } else {
                    $world = $server->getWorldManager()->getDefaultWorld();
                }
                $sender->sendMessage(TextFormat::GREEN . "The current time is " . $world->getTime());

                return true;
            }

            if (count($args) < 2) {
                throw new InvalidCommandSyntaxException();
            }

            if ($mode === "set") {
                if (!$this->testPermission($sender, DefaultPermissionNames::COMMAND_TIME_SET)) {
                    return true;
                }

                $value = match ($args[1]) {
                    "day" => World::TIME_DAY,
                    "noon" => World::TIME_NOON,
                    "sunset" => World::TIME_SUNSET,
                    "night" => World::TIME_NIGHT,
                    "midnight" => World::TIME_MIDNIGHT,
                    "sunrise" => World::TIME_SUNRISE,
                    default => $this->getInteger($sender, $args[1], 0),
                };

                foreach ($server->getWorldManager()->getWorlds() as $world) {
                    $world->setTime($value);
                }
                Command::broadcastCommandMessage($sender, "Set the time to " . $value);
            } elseif ($mode === "add") {
                if (!$this->testPermission($sender, DefaultPermissionNames::COMMAND_TIME_ADD)) {
                    return true;
                }

                $value = $this->getInteger($sender, $args[1], 0);
                foreach ($server->getWorldManager()->getWorlds() as $world) {
                    $world->setTime($world->getTime() + $value);
                }
                Command::broadcastCommandMessage($sender, "Added " . $value . " to the time");
            } else {
                throw new InvalidCommandSyntaxException();
            }

            return true;
        }
    }

    /**
     * PM5 `TimingsCommand`. El `TimingsHandler` del bridge solo expone
     * `startTiming()`/`stopTiming()` (no hay `isEnabled()`/`setEnabled()`/
     * `reload()`/`createReportFile()`/`requestPrintTimings()` ni `Path`), asi
     * que todos los modos responden con un aviso en vez de recolectar datos.
     */
    class TimingsCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "timings",
                "Records timings for all plugin events",
                "/timings <on|off|paste|verbose|reset|merged|report>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_TIMINGS);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) !== 1) {
                throw new InvalidCommandSyntaxException();
            }

            $sender->sendMessage(TextFormat::RED . "Timings are not available in this runtime (TimingsHandler only supports startTiming()/stopTiming())");

            return true;
        }
    }

    /**
     * PM5 `TitleCommand`: `/title <jugador> <clear|reset|title|subtitle|
     * actionbar|times> ...`.
     *
     * El bridge no tiene `removeTitles()`/`resetTitles()`/`setTitleDuration()`;
     * `clear`/`reset` vacian el titulo con `sendTitle("")` y `times` guarda la
     * duracion en esta instancia para usarla en los envios posteriores.
     */
    class TitleCommand extends VanillaCommand
    {
        /** @var array<string, array{int, int, int}> */
        private array $titleDurations = [];

        public function __construct()
        {
            parent::__construct(
                "title",
                "Sends a title to a player",
                "/title <player> <clear|reset|title|subtitle|actionbar|times> [text|fadeIn stay fadeOut]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_TITLE_SELF,
                DefaultPermissionNames::COMMAND_TITLE_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 2) {
                throw new InvalidCommandSyntaxException();
            }

            $player = $this->fetchPermittedPlayerTarget($sender, $args[0], DefaultPermissionNames::COMMAND_TITLE_SELF, DefaultPermissionNames::COMMAND_TITLE_OTHER);
            if ($player === null) {
                return true;
            }

            $key = strtolower($player->getName());
            $durations = $this->titleDurations[$key] ?? [0, 0, 0];

            switch ($args[1]) {
                case "clear":
                case "reset":
                    $player->sendTitle("");
                    break;
                case "title":
                    if (count($args) < 3) {
                        throw new InvalidCommandSyntaxException();
                    }
                    $player->sendTitle(implode(" ", array_slice($args, 2)), "", $durations[0], $durations[1], $durations[2]);
                    break;
                case "subtitle":
                    if (count($args) < 3) {
                        throw new InvalidCommandSyntaxException();
                    }
                    $player->sendSubTitle(implode(" ", array_slice($args, 2)));
                    break;
                case "actionbar":
                    if (count($args) < 3) {
                        throw new InvalidCommandSyntaxException();
                    }
                    $player->sendActionBarMessage(implode(" ", array_slice($args, 2)));
                    break;
                case "times":
                    if (count($args) < 5) {
                        throw new InvalidCommandSyntaxException();
                    }
                    $this->titleDurations[$key] = [
                        $this->getInteger($sender, $args[2]),
                        $this->getInteger($sender, $args[3]),
                        $this->getInteger($sender, $args[4])
                    ];
                    break;
                default:
                    throw new InvalidCommandSyntaxException();
            }

            $sender->sendMessage(TextFormat::GREEN . "Title action completed");

            return true;
        }
    }

    /**
     * PM5 `TransferServerCommand`. El bridge no expone `Player::transfer()` ni
     * una accion de host para transferir, asi que se valida la entrada y se
     * responde que la transferencia no esta soportada.
     */
    class TransferServerCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "transferserver",
                "Transfers a player to another server",
                "/transferserver <address> <port>"
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_TRANSFERSERVER);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 1 || count($args) > 2) {
                throw new InvalidCommandSyntaxException();
            }

            if (!$sender instanceof Player) {
                $sender->sendMessage(TextFormat::RED . "This command can only be used in-game");
                return true;
            }

            $address = $args[0];
            $port = isset($args[1]) ? $this->getBoundedInt($sender, $args[1], 1, 65535) : 19132;

            $sender->sendMessage(TextFormat::RED . "Server transfers are not supported by this server (" . $address . ":" . $port . ")");

            return true;
        }
    }

    /**
     * PM5 `VersionCommand`. Sin `Utils::getOS()` ni `VersionInfo::VERSION` se
     * usan `PHP_OS_FAMILY` y los datos del `Server`; con argumento se detalla
     * un plugin (`PluginDescription`).
     */
    class VersionCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "version",
                "Gets the version of this server including any plugins in use",
                "/version [plugin name]",
                ["ver", "about"]
            );
            $this->setPermission(DefaultPermissionNames::COMMAND_VERSION);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            $server = $sender->getServer();

            if (count($args) === 0) {
                $sender->sendMessage(TextFormat::GREEN . "This server is running " . $server->getName() . " version " . $server->getVersion());
                $sender->sendMessage(TextFormat::GREEN . "API version: " . $server->getApiVersion());
                $sender->sendMessage(TextFormat::GREEN . "PHP version: " . PHP_VERSION);
                $sender->sendMessage(TextFormat::GREEN . "OS: " . PHP_OS_FAMILY);
                $sender->sendMessage(TextFormat::GREEN . "Players: " . $server->getPlayerCount() . "/" . $server->getMaxPlayers());

                return true;
            }

            $pluginName = implode(" ", $args);
            foreach ($server->getPluginManager()->getPlugins() as $plugin) {
                $description = $plugin->getDescription();
                if (strcasecmp($description->getName(), $pluginName) === 0 || strcasecmp($description->getFullName(), $pluginName) === 0) {
                    $sender->sendMessage(TextFormat::GREEN . $description->getFullName() . " version " . $description->getVersion());
                    $sender->sendMessage(TextFormat::GREEN . "Description: " . $description->getDescription());
                    $authors = $description->getAuthors();
                    if (count($authors) > 0) {
                        $sender->sendMessage(TextFormat::GREEN . "Authors: " . implode(", ", $authors));
                    }
                    $website = $description->getWebsite();
                    if ($website !== null && $website !== "") {
                        $sender->sendMessage(TextFormat::GREEN . "Website: " . $website);
                    }

                    return true;
                }
            }

            $sender->sendMessage(TextFormat::RED . "Plugin \"" . $pluginName . "\" not found");

            return true;
        }
    }

    /**
     * PM5 `WhitelistCommand` (`reload|on|off|list|add|remove`). Sin
     * `ServerProperties`/`getConfigGroup()->setConfigBool()` se escribe la clave
     * `whitelist` en el `Config` del servidor (lo que lee `hasWhitelist()`).
     */
    class WhitelistCommand extends VanillaCommand
    {
        public function __construct()
        {
            parent::__construct(
                "whitelist",
                "Manages the server whitelist",
                "/whitelist <on|off|list|add|remove|reload> [player]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_WHITELIST_RELOAD,
                DefaultPermissionNames::COMMAND_WHITELIST_ENABLE,
                DefaultPermissionNames::COMMAND_WHITELIST_DISABLE,
                DefaultPermissionNames::COMMAND_WHITELIST_LIST,
                DefaultPermissionNames::COMMAND_WHITELIST_ADD,
                DefaultPermissionNames::COMMAND_WHITELIST_REMOVE
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) === 1) {
                switch (strtolower($args[0])) {
                    case "reload":
                        if ($this->testPermission($sender, DefaultPermissionNames::COMMAND_WHITELIST_RELOAD)) {
                            $server = $sender->getServer();
                            $server->getWhitelisted()->reload();
                            if ($server->hasWhitelist()) {
                                $this->kickNonWhitelistedPlayers($server);
                            }
                            Command::broadcastCommandMessage($sender, "Reloaded the whitelist");
                        }

                        return true;
                    case "on":
                        if ($this->testPermission($sender, DefaultPermissionNames::COMMAND_WHITELIST_ENABLE)) {
                            $server = $sender->getServer();
                            $config = $server->getConfig();
                            $config->set("whitelist", true);
                            $config->save();
                            $this->kickNonWhitelistedPlayers($server);
                            Command::broadcastCommandMessage($sender, "Enabled the whitelist");
                        }

                        return true;
                    case "off":
                        if ($this->testPermission($sender, DefaultPermissionNames::COMMAND_WHITELIST_DISABLE)) {
                            $config = $sender->getServer()->getConfig();
                            $config->set("whitelist", false);
                            $config->save();
                            Command::broadcastCommandMessage($sender, "Disabled the whitelist");
                        }

                        return true;
                    case "list":
                        if ($this->testPermission($sender, DefaultPermissionNames::COMMAND_WHITELIST_LIST)) {
                            $entries = $sender->getServer()->getWhitelisted()->getAll(true);
                            sort($entries, SORT_STRING);
                            $count = count($entries);

                            $sender->sendMessage(TextFormat::GREEN . "There are " . $count . " whitelisted players:");
                            $sender->sendMessage(implode(", ", array_map("strval", $entries)));
                        }

                        return true;
                    case "add":
                        $sender->sendMessage(TextFormat::RED . "Usage: /whitelist add <player>");

                        return true;
                    case "remove":
                        $sender->sendMessage(TextFormat::RED . "Usage: /whitelist remove <player>");

                        return true;
                }
            } elseif (count($args) === 2) {
                if (!self::isValidUserName($args[1])) {
                    throw new InvalidCommandSyntaxException();
                }

                switch (strtolower($args[0])) {
                    case "add":
                        if ($this->testPermission($sender, DefaultPermissionNames::COMMAND_WHITELIST_ADD)) {
                            $sender->getServer()->addWhitelist($args[1]);
                            Command::broadcastCommandMessage($sender, "Added " . $args[1] . " to the whitelist");
                        }

                        return true;
                    case "remove":
                        if ($this->testPermission($sender, DefaultPermissionNames::COMMAND_WHITELIST_REMOVE)) {
                            $server = $sender->getServer();
                            $server->removeWhitelist($args[1]);
                            if (!$server->isWhitelisted($args[1])) {
                                $player = $server->getPlayerExact($args[1]);
                                if ($player !== null) {
                                    $player->kick("You are not whitelisted on this server.");
                                }
                            }
                            Command::broadcastCommandMessage($sender, "Removed " . $args[1] . " from the whitelist");
                        }

                        return true;
                }
            }

            throw new InvalidCommandSyntaxException();
        }

        private function kickNonWhitelistedPlayers(Server $server): void
        {
            foreach ($server->getOnlinePlayers() as $player) {
                if (!$server->isWhitelisted($player->getName())) {
                    $player->kick("You are not whitelisted on this server.");
                }
            }
        }

        private static function isValidUserName(string $name): bool
        {
            return preg_match('/^[A-Za-z0-9_]{1,16}$/', $name) === 1;
        }
    }

    /**
     * PM5 `XpCommand`. `XpManager` del bridge es de solo lectura (sin
     * `addXp()`/`addXpLevels()`/`subtractXpLevels()`), asi que los niveles se
     * aplican con `Player::setXpLevel()` y los puntos se convierten con la
     * tabla vanilla de experiencia antes de repartirlos entre nivel y progreso
     * (`Player::setXp()` recibe progreso 0..1).
     */
    class XpCommand extends VanillaCommand
    {
        /** PM5: `Attribute::EXPERIENCE_LEVEL` maximo. */
        private const MAX_XP_LEVEL = 24791;

        public function __construct()
        {
            parent::__construct(
                "xp",
                "Adds or removes player experience",
                "/xp <amount> [player] | /xp <amount>L [player]"
            );
            $this->setPermissions([
                DefaultPermissionNames::COMMAND_XP_SELF,
                DefaultPermissionNames::COMMAND_XP_OTHER
            ]);
        }

        public function execute(CommandSender $sender, string $commandLabel, array $args)
        {
            if (count($args) < 1) {
                throw new InvalidCommandSyntaxException();
            }

            $player = $this->fetchPermittedPlayerTarget($sender, $args[1] ?? null, DefaultPermissionNames::COMMAND_XP_SELF, DefaultPermissionNames::COMMAND_XP_OTHER);
            if ($player === null) {
                return true;
            }

            $xpManager = $player->getXpManager();

            if (str_ends_with($args[0], "L")) {
                $currentXpLevel = $xpManager->getXpLevel();
                $xpLevels = $this->getInteger($sender, substr($args[0], 0, -1), -$currentXpLevel, self::MAX_XP_LEVEL - $currentXpLevel);

                if ($xpLevels >= 0) {
                    $player->setXpLevel($currentXpLevel + $xpLevels);
                    $sender->sendMessage(TextFormat::GREEN . "Given " . $xpLevels . " experience levels to " . $player->getName());
                } else {
                    $xpLevels = abs($xpLevels);
                    $player->setXpLevel(max(0, $currentXpLevel - $xpLevels));
                    $sender->sendMessage(TextFormat::GREEN . "Taken " . $xpLevels . " experience levels from " . $player->getName());
                }
            } else {
                $xp = $this->getInteger($sender, $args[0], max: Limits::INT32_MAX);
                if ($xp < 0) {
                    $sender->sendMessage(TextFormat::RED . "Cannot withdraw experience points");
                } else {
                    self::addXpPoints($player, $xp);
                    $sender->sendMessage(TextFormat::GREEN . "Given " . $xp . " experience points to " . $player->getName());
                }
            }

            return true;
        }

        /** Experiencia necesaria para subir del nivel `$level` al siguiente. */
        private static function xpPerLevel(int $level): int
        {
            if ($level <= 15) {
                return 2 * $level + 7;
            }
            if ($level <= 30) {
                return 5 * $level - 38;
            }

            return 9 * $level - 158;
        }

        /** Experiencia total acumulada al alcanzar `$level`. */
        private static function xpToReachLevel(int $level): int
        {
            if ($level <= 16) {
                return $level * $level + 6 * $level;
            }
            if ($level <= 31) {
                return (int) (2.5 * $level * $level - 40.5 * $level + 360);
            }

            return (int) (4.5 * $level * $level - 162.5 * $level + 2220);
        }

        private static function addXpPoints(Player $player, int $points): void
        {
            $level = $player->getXpLevel();
            $total = self::xpToReachLevel($level) + (int) floor($player->getXp() * self::xpPerLevel($level));
            $total = max(0, $total + $points);

            $newLevel = 0;
            while ($newLevel < self::MAX_XP_LEVEL && $total >= self::xpToReachLevel($newLevel + 1)) {
                ++$newLevel;
            }

            $xpInLevel = $total - self::xpToReachLevel($newLevel);
            $player->setXpLevel($newLevel);
            $player->setXp($xpInLevel / self::xpPerLevel($newLevel));
        }
    }
}

namespace pocketmine\command {

    use pocketmine\command\utils\CommandException;
    use pocketmine\Server;
    use pocketmine\utils\TextFormat;

    /**
     * PM5 `SimpleCommandMap`: mapa de comandos con prefijo de reserva, alias,
     * `dispatch()` con mensaje de uso y los comandos vanilla preinstalados
     * (`setDefaultCommands()`).
     *
     * El bridge ya tiene `pocketmine\command\CommandMap` (estado privado y
     * ganchos del host); esta clase la extiende y sobrescribe todo el contrato
     * publico con su propio `knownCommands`, igual que PM5, para no mezclar
     * ambos estados. No sustituye al mapa nativo del servidor.
     */
    class SimpleCommandMap extends CommandMap
    {
        /** @var array<string, Command> */
        protected array $knownCommands = [];

        public function __construct(private Server $server)
        {
            $this->setDefaultCommands();
        }

        /** Registra los comandos vanilla con el prefijo `pocketmine`. */
        protected function setDefaultCommands(): void
        {
            $defaults = [
                new defaults\BanCommand(),
                new defaults\BanIpCommand(),
                new defaults\BanListCommand(),
                new defaults\ClearCommand(),
                new defaults\DefaultGamemodeCommand(),
                new defaults\DeopCommand(),
                new defaults\DifficultyCommand(),
                new defaults\DumpMemoryCommand(),
                new defaults\EffectCommand(),
                new defaults\EnchantCommand(),
                new defaults\GamemodeCommand(),
                new defaults\GarbageCollectorCommand(),
                new defaults\GiveCommand(),
                new defaults\HelpCommand(),
                new defaults\KickCommand(),
                new defaults\KillCommand(),
                new defaults\ListCommand(),
                new defaults\MeCommand(),
                new defaults\OpCommand(),
                new defaults\PardonCommand(),
                new defaults\PardonIpCommand(),
                new defaults\ParticleCommand(),
                new defaults\PluginsCommand(),
                new defaults\SaveCommand(),
                new defaults\SaveOffCommand(),
                new defaults\SaveOnCommand(),
                new defaults\SayCommand(),
                new defaults\SeedCommand(),
                new defaults\SetWorldSpawnCommand(),
                new defaults\SpawnpointCommand(),
                new defaults\StatusCommand(),
                new defaults\StopCommand(),
                new defaults\TeleportCommand(),
                new defaults\TellCommand(),
                new defaults\TimeCommand(),
                new defaults\TimingsCommand(),
                new defaults\TitleCommand(),
                new defaults\TransferServerCommand(),
                new defaults\VersionCommand(),
                new defaults\WhitelistCommand(),
                new defaults\XpCommand(),
            ];

            foreach ($defaults as $command) {
                $this->register("pocketmine", $command);
            }
        }

        public function register(string $fallbackPrefix, Command $command, ?string $label = null): bool
        {
            $fallbackPrefix = strtolower(trim($fallbackPrefix));
            $label = strtolower(trim($label ?? $command->getName()));
            if ($label === "") {
                return false;
            }

            $command->setLabel($label);
            $this->knownCommands[$fallbackPrefix . ":" . $label] = $command;

            if (isset($this->knownCommands[$label]) && $this->knownCommands[$label] !== $command) {
                // El label desnudo ya esta ocupado: el comando queda como
                // `prefijo:label` y se conserva el dueno anterior.
                $command->setLabel($fallbackPrefix . ":" . $label);
            } else {
                $this->knownCommands[$label] = $command;
            }

            foreach ($command->getAliases() as $alias) {
                $key = strtolower($alias);
                if ($key !== "" && (!isset($this->knownCommands[$key]) || $this->knownCommands[$key] === $command)) {
                    $this->knownCommands[$key] = $command;
                }
            }

            $command->register($this);

            return true;
        }

        /**
         * @param Command[] $commands
         */
        public function registerAll(string $fallbackPrefix, array $commands): void
        {
            foreach ($commands as $command) {
                if ($command instanceof Command) {
                    $this->register($fallbackPrefix, $command);
                }
            }
        }

        /**
         * Alias de servidor (`aliases` del config) en PM5, que los resuelve con
         * `FormattedCommandAlias`; esa clase no existe en el bridge, asi que el
         * metodo se mantiene como no-op para no romper a quien lo llame.
         */
        public function registerServerAliases(): void
        {
        }

        public function unregister(Command $command): bool
        {
            $removed = false;
            foreach ($this->knownCommands as $label => $registered) {
                if ($registered === $command) {
                    unset($this->knownCommands[$label]);
                    $removed = true;
                }
            }
            $command->unregister($this);

            return $removed;
        }

        public function getCommand(string $name): ?Command
        {
            $name = strtolower($name);
            if (isset($this->knownCommands[$name])) {
                return $this->knownCommands[$name];
            }

            $bare = ltrim($name, "/");
            if ($bare !== $name && isset($this->knownCommands[$bare])) {
                return $this->knownCommands[$bare];
            }

            return null;
        }

        /** @return array<string, Command> */
        public function getCommands(): array
        {
            return $this->knownCommands;
        }

        public function clearCommands(): void
        {
            foreach ($this->knownCommands as $command) {
                $command->unregister($this);
            }
            $this->knownCommands = [];
        }

        public function dispatch(CommandSender $sender, string $commandLine): bool
        {
            $args = explode(" ", $commandLine);
            if (count($args) === 0) {
                return false;
            }

            $sentCommandLabel = strtolower(array_shift($args));
            $target = $this->getCommand($sentCommandLabel);
            if ($target === null) {
                return false;
            }

            try {
                $target->execute($sender, $sentCommandLabel, $args);
            } catch (CommandException | \pocketmine\command\InvalidCommandSyntaxException | \pocketmine\command\PermissionCommandException $e) {
                // El bridge tiene dos jerarquias de excepcion de comando:
                // `utils\CommandException` (PM5) y las de `command.php`.
                $usage = $target->getUsage();
                $sender->sendMessage(TextFormat::RED . "Usage: " . (is_string($usage) ? $usage : "/" . $target->getName()));
            }

            return true;
        }
    }
}
