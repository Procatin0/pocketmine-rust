<?php
declare(strict_types=1);

namespace pocketmine\event {
    use pocketmine\player\Player;

    interface Listener
    {
    }

    interface Cancellable
    {
    }

    abstract class Event
    {
        private bool $cancelled = false;

        public function isCancelled(): bool
        {
            return $this->cancelled;
        }

        public function cancel(): void
        {
            $this->cancelled = true;
        }

        public function uncancel(): void
        {
            $this->cancelled = false;
        }

        public function setCancelled(bool $cancelled = true): void
        {
            $this->cancelled = $cancelled;
        }

        public function isCancellable(): bool
        {
            return $this instanceof Cancellable;
        }

        public function getEventName(): string
        {
            $class = static::class;
            $pos = strrpos($class, '\\');
            return $pos === false ? $class : substr($class, $pos + 1);
        }

        /**
         * PM `Event::call(): void`: dispatches this event through the
         * bridge's `PluginManager` — the same machinery the host events
         * use (`PluginManager::dispatchEvent`, priorities/cancellation
         * included). Usado por eventos construidos en PHP (ScoreHud,
         * EconomyLite, etc.): `$ev = new FooEvent(); $ev->call();`.
         */
        public function call(): void
        {
            \pocketmine\plugin\PluginManager::getInstance()->dispatchEvent($this);
        }

        /**
         * Hydrates an event from the JSON payload sent by the Rust core.
         * Concrete events override this method.
         */
        public static function fromArray(array $data): Event
        {
            throw new \BadMethodCallException(static::class . ' does not implement fromArray()');
        }

        public function toArray(): array
        {
            return ['cancelled' => $this->cancelled];
        }

        protected function applyCancelled(array $data): void
        {
            if (array_key_exists('cancelled', $data)) {
                $this->cancelled = (bool)$data['cancelled'];
            }
        }
    }

    final class EventPriority
    {
        public const LOWEST = 0;
        public const LOW = 1;
        public const NORMAL = 2;
        public const HIGH = 3;
        public const HIGHEST = 4;
        public const MONITOR = 5;

        /** @var array<int, string> */
        private const NAMES = [
            self::LOWEST => 'LOWEST',
            self::LOW => 'LOW',
            self::NORMAL => 'NORMAL',
            self::HIGH => 'HIGH',
            self::HIGHEST => 'HIGHEST',
            self::MONITOR => 'MONITOR',
        ];

        public static function getPriority(int $priority): int
        {
            return max(self::LOWEST, min(self::MONITOR, $priority));
        }

        public static function getPriorityName(int $priority): string
        {
            return self::NAMES[self::getPriority($priority)] ?? 'NORMAL';
        }
    }

    class RegisteredListener
    {
        /** @var callable */
        private $callable;

        public function __construct(
            private string $pluginName,
            private string $eventClass,
            private int $priority,
            private bool $ignoreCancelled,
            callable $callable,
            private string $methodName = ''
        ) {
            $this->callable = $callable;
            $this->priority = EventPriority::getPriority($priority);
        }

        public function getPluginName(): string
        {
            return $this->pluginName;
        }

        public function getEventClass(): string
        {
            return $this->eventClass;
        }

        public function getPriority(): int
        {
            return $this->priority;
        }

        public function isIgnoringCancelled(): bool
        {
            return $this->ignoreCancelled;
        }

        public function getCallable(): callable
        {
            return $this->callable;
        }

        public function getMethodName(): string
        {
            return $this->methodName;
        }

        public function callEvent(Event $event): void
        {
            // Runtime contract: cancelled events are skipped unless the listener
            // opted into them (ignoreCancelled = true). MONITOR always runs.
            if ($event->isCancelled() && !$this->ignoreCancelled && $this->priority !== EventPriority::MONITOR) {
                return;
            }
            ($this->callable)($event);
        }
    }

    /**
     * Small serialization helpers shared by the event classes.
     */
    final class EventData
    {
        public static function player(mixed $raw): Player
        {
            if ($raw instanceof Player) {
                return $raw;
            }

            if (is_array($raw)) {
                try {
                    return new Player($raw);
                } catch (\Throwable) {
                    // Fall through to the string constructor / name only shape.
                }
                $name = (string)($raw['name'] ?? $raw['username'] ?? 'Steve');
                try {
                    return new Player($name);
                } catch (\Throwable) {
                    return new Player(['name' => $name]);
                }
            }

            if (is_string($raw) && $raw !== '') {
                try {
                    return new Player($raw);
                } catch (\Throwable) {
                    try {
                        return new Player(['name' => $raw]);
                    } catch (\Throwable) {
                        // Reported below.
                    }
                }
            }

            try {
                return new Player(['name' => 'Steve']);
            } catch (\Throwable $e) {
                throw new \RuntimeException('Unable to build Player: ' . $e->getMessage(), 0, $e);
            }
        }

        public static function playerToArray(Player $player): array
        {
            if (method_exists($player, 'toArray')) {
                try {
                    $data = $player->toArray();
                    if (is_array($data)) {
                        return $data;
                    }
                } catch (\Throwable) {
                    // Fall back to getters.
                }
            }

            $data = ['name' => self::stringify(method_exists($player, 'getName') ? $player->getName() : '')];
            $map = [
                'display_name' => 'getDisplayName',
                'address' => 'getAddress',
                'runtime_id' => 'getRuntimeId',
                'unique_id' => 'getUniqueId',
                'ping' => 'getPing',
                'gamemode' => 'getGamemode',
                'x' => 'getX',
                'y' => 'getY',
                'z' => 'getZ',
                'yaw' => 'getYaw',
                'pitch' => 'getPitch',
            ];
            foreach ($map as $key => $method) {
                if (method_exists($player, $method)) {
                    try {
                        $value = $player->{$method}();
                        if ($value !== null) {
                            $data[$key] = is_object($value) && method_exists($value, 'toString')
                                ? (string)$value->toString()
                                : $value;
                        }
                    } catch (\Throwable) {
                        // Ignore individual getters.
                    }
                }
            }
            if (method_exists($player, 'getWorld')) {
                try {
                    $data['world'] = self::worldName($player->getWorld());
                } catch (\Throwable) {
                    // Ignore.
                }
            }
            return $data;
        }

        /** Snapshot de entidad para eventos: mismo formato que `entity_json()`. */
        public static function entityToArray(\pocketmine\entity\Entity $entity): array
        {
            $location = $entity->getLocation();
            return [
                'unique_id' => $entity->getNativeId() ?? 0,
                'type' => $entity->getInstanceTypeId(),
                'x' => $location->x,
                'y' => $location->y,
                'z' => $location->z,
                'yaw' => $location->getYaw(),
                'pitch' => $location->getPitch(),
                'name_tag' => $entity->getNameTag(),
                'alive' => $entity->isAlive(),
            ];
        }

        /** Hidrata una entidad (o un jugador) desde el snapshot de Rust. */
        public static function entityFromArray(mixed $raw): \pocketmine\entity\Entity
        {
            if ($raw instanceof \pocketmine\entity\Entity) {
                return $raw;
            }
            return \pocketmine\entity\EntityDataHelper::entityFromArray(is_array($raw) ? $raw : []);
        }

        public static function worldName(mixed $world): string
        {
            if (is_string($world)) {
                return $world;
            }
            if (is_object($world)) {
                foreach (['getName', 'getFolderName'] as $method) {
                    if (method_exists($world, $method)) {
                        try {
                            return (string)$world->{$method}();
                        } catch (\Throwable) {
                            // Try the next accessor.
                        }
                    }
                }
                if (property_exists($world, 'name')) {
                    return (string)$world->name;
                }
                if (property_exists($world, 'folderName')) {
                    return (string)$world->folderName;
                }
            }
            return '';
        }

        /**
         * @return array{x:float, y:float, z:float, world?:string}
         */
        public static function vectorToArray(mixed $value, mixed $world = null): array
        {
            if (is_array($value)) {
                if (array_key_exists('x', $value) || array_key_exists('y', $value) || array_key_exists('z', $value)) {
                    $out = [
                        'x' => (float)($value['x'] ?? 0.0),
                        'y' => (float)($value['y'] ?? 0.0),
                        'z' => (float)($value['z'] ?? 0.0),
                    ];
                    $w = $value['world'] ?? $world;
                    if ($w !== null && $w !== '') {
                        $out['world'] = self::worldName($w);
                    }
                    return $out;
                }
                if (array_is_list($value) && count($value) >= 3) {
                    return [
                        'x' => (float)$value[0],
                        'y' => (float)$value[1],
                        'z' => (float)$value[2],
                    ];
                }
            }

            if (is_object($value)) {
                $out = ['x' => 0.0, 'y' => 0.0, 'z' => 0.0];
                foreach (['getX' => 'x', 'getY' => 'y', 'getZ' => 'z'] as $method => $key) {
                    if (method_exists($value, $method)) {
                        try {
                            $out[$key] = (float)$value->{$method}();
                        } catch (\Throwable) {
                            // Keep the default.
                        }
                    }
                }
                if (method_exists($value, 'getWorld')) {
                    try {
                        $w = $value->getWorld();
                        if ($w !== null) {
                            $out['world'] = self::worldName($w);
                        }
                    } catch (\Throwable) {
                        // Ignore.
                    }
                }
                return $out;
            }

            $out = ['x' => 0.0, 'y' => 0.0, 'z' => 0.0];
            $w = $world;
            if ($w !== null && $w !== '') {
                $out['world'] = self::worldName($w);
            }
            return $out;
        }

        public static function toPosition(mixed $value, mixed $world = null): \pocketmine\math\Position
        {
            if ($value instanceof \pocketmine\math\Position) {
                return $value;
            }

            $vec = self::vectorToArray($value, $world);
            $worldValue = $vec['world'] ?? $world;
            $resolvedWorld = self::resolveWorld($worldValue);

            if (class_exists(\pocketmine\math\Position::class)) {
                try {
                    return new \pocketmine\math\Position($vec['x'], $vec['y'], $vec['z'], $resolvedWorld);
                } catch (\Throwable) {
                    // Try the shorter constructor shape used by some builds.
                }
                try {
                    return new \pocketmine\math\Position($vec['x'], $vec['y'], $vec['z']);
                } catch (\Throwable) {
                    // Reported below.
                }
            }

            throw new \RuntimeException('Position class is not available');
        }

        /**
         * Normalises a position-like value into the PM `Location` object
         * (`pocketmine\world\Location` in the bridge, the class
         * `Player::getLocation()` returns): feet x/y/z + yaw/pitch + world.
         * Accepts a Location/Position/Vector3 instance, an
         * `{"x","y","z","yaw","pitch","world"}` object array, or a legacy
         * `[x, y, z]` list.
         */
        public static function toLocation(mixed $value, mixed $world = null, ?float $yaw = null, ?float $pitch = null): \pocketmine\world\Location
        {
            if ($value instanceof \pocketmine\world\Location) {
                return $value;
            }

            $vec = self::vectorToArray($value, $world);
            $worldName = self::worldName($vec['world'] ?? $world);

            $resolvedYaw = $yaw;
            $resolvedPitch = $pitch;
            if (is_array($value)) {
                $resolvedYaw ??= isset($value['yaw']) ? (float)$value['yaw'] : null;
                $resolvedPitch ??= isset($value['pitch']) ? (float)$value['pitch'] : null;
            } elseif (is_object($value)) {
                if (method_exists($value, 'getYaw')) {
                    try {
                        $resolvedYaw ??= (float)$value->getYaw();
                    } catch (\Throwable) {
                        // Keep the default.
                    }
                }
                if (method_exists($value, 'getPitch')) {
                    try {
                        $resolvedPitch ??= (float)$value->getPitch();
                    } catch (\Throwable) {
                        // Keep the default.
                    }
                }
            }

            return new \pocketmine\world\Location(
                $vec['x'],
                $vec['y'],
                $vec['z'],
                $resolvedYaw ?? 0.0,
                $resolvedPitch ?? 0.0,
                $worldName
            );
        }

        /**
         * @return array{x:float, y:float, z:float, yaw:float, pitch:float, world:string}
         */
        public static function locationToArray(\pocketmine\world\Location $location): array
        {
            return [
                'x' => $location->getX(),
                'y' => $location->getY(),
                'z' => $location->getZ(),
                'yaw' => $location->getYaw(),
                'pitch' => $location->getPitch(),
                'world' => $location->getWorldName(),
            ];
        }

        public static function resolveWorld(mixed $world): mixed
        {
            if (!is_string($world) || $world === '') {
                return $world;
            }

            if (class_exists(\pocketmine\world\WorldManager::class)) {
                try {
                    $manager = \pocketmine\world\WorldManager::getInstance();
                    foreach (['getWorldByName', 'getWorld', 'getWorldByFolderName'] as $method) {
                        if (method_exists($manager, $method)) {
                            $found = $manager->{$method}($world);
                            if ($found !== null) {
                                return $found;
                            }
                        }
                    }
                } catch (\Throwable) {
                    // Fall back to the string.
                }
            }

            if (class_exists(\pocketmine\Server::class)) {
                try {
                    $server = \pocketmine\Server::getInstance();
                    if (method_exists($server, 'getWorldManager')) {
                        $manager = $server->getWorldManager();
                        foreach (['getWorldByName', 'getWorld'] as $method) {
                            if (is_object($manager) && method_exists($manager, $method)) {
                                $found = $manager->{$method}($world);
                                if ($found !== null) {
                                    return $found;
                                }
                            }
                        }
                    }
                } catch (\Throwable) {
                    // Fall back to the string.
                }
            }

            return $world;
        }

        public static function sender(mixed $raw): \pocketmine\command\CommandSender
        {
            if ($raw instanceof \pocketmine\command\CommandSender) {
                return $raw;
            }

            $type = is_array($raw) ? strtolower((string)($raw['type'] ?? '')) : '';
            $looksPlayer = is_array($raw) && (
                $type === 'player'
                || isset($raw['runtime_id'])
                || isset($raw['unique_id'])
                || isset($raw['x'])
            );

            if (is_object($raw)) {
                if ($raw instanceof Player) {
                    return $raw;
                }
            }

            if ($looksPlayer || ($type === '' && is_array($raw) && isset($raw['name']) && !isset($raw['console']))) {
                try {
                    return self::player($raw);
                } catch (\Throwable) {
                    // Fall back to console below.
                }
            }

            if (is_string($raw) && $raw !== '' && strcasecmp($raw, 'console') !== 0) {
                try {
                    return self::player($raw);
                } catch (\Throwable) {
                    // Fall back to console below.
                }
            }

            $class = \pocketmine\command\ConsoleCommandSender::class;
            if (class_exists($class)) {
                try {
                    /** @var \pocketmine\command\CommandSender $sender */
                    $sender = new $class();
                    return $sender;
                } catch (\Throwable) {
                    try {
                        /** @var \pocketmine\command\CommandSender $sender */
                        $sender = new $class(class_exists(\pocketmine\Server::class) ? \pocketmine\Server::getInstance() : null);
                        return $sender;
                    } catch (\Throwable) {
                        // Reported below.
                    }
                }
            }

            throw new \RuntimeException('ConsoleCommandSender class is not available');
        }

        public static function senderToArray(mixed $sender): mixed
        {
            if ($sender instanceof Player) {
                return self::playerToArray($sender);
            }
            if (is_object($sender)) {
                if (method_exists($sender, 'toArray')) {
                    try {
                        $data = $sender->toArray();
                        if (is_array($data)) {
                            return $data;
                        }
                    } catch (\Throwable) {
                        // Fall back to name/type.
                    }
                }
                $out = [];
                if (method_exists($sender, 'getName')) {
                    try {
                        $out['name'] = (string)$sender->getName();
                    } catch (\Throwable) {
                        // Ignore.
                    }
                }
                $out['type'] = 'console';
                return $out;
            }
            if (is_string($sender)) {
                return ['name' => $sender, 'type' => 'console'];
            }
            return $sender;
        }

        private static function stringify(mixed $value): string
        {
            if (is_object($value) && method_exists($value, 'toString')) {
                return (string)$value->toString();
            }
            return is_scalar($value) ? (string)$value : '';
        }
    }

    final class EventFactory
    {
        /** @var array<string, class-string<Event>> */
        private const EVENTS = [
            'PlayerJoinEvent' => \pocketmine\event\player\PlayerJoinEvent::class,
            'PlayerQuitEvent' => \pocketmine\event\player\PlayerQuitEvent::class,
            'PlayerChatEvent' => \pocketmine\event\player\PlayerChatEvent::class,
            'PlayerCommandPreprocessEvent' => \pocketmine\event\player\PlayerCommandPreprocessEvent::class,
            'PlayerMoveEvent' => \pocketmine\event\player\PlayerMoveEvent::class,
            'PlayerDeathEvent' => \pocketmine\event\player\PlayerDeathEvent::class,
            'PlayerRespawnEvent' => \pocketmine\event\player\PlayerRespawnEvent::class,
            'PlayerInteractEvent' => \pocketmine\event\player\PlayerInteractEvent::class,
            'BlockBreakEvent' => \pocketmine\event\block\BlockBreakEvent::class,
            'BlockPlaceEvent' => \pocketmine\event\block\BlockPlaceEvent::class,
            'WorldSaveEvent' => \pocketmine\event\world\WorldSaveEvent::class,
            'WorldInitEvent' => \pocketmine\event\world\WorldInitEvent::class,
            'WorldLoadEvent' => \pocketmine\event\world\WorldLoadEvent::class,
            'WorldUnloadEvent' => \pocketmine\event\world\WorldUnloadEvent::class,
            'SpawnChangeEvent' => \pocketmine\event\world\SpawnChangeEvent::class,
            'WorldDifficultyChangeEvent' => \pocketmine\event\world\WorldDifficultyChangeEvent::class,
            'ChunkLoadEvent' => \pocketmine\event\world\ChunkLoadEvent::class,
            'ChunkPopulateEvent' => \pocketmine\event\world\ChunkPopulateEvent::class,
            'ChunkUnloadEvent' => \pocketmine\event\world\ChunkUnloadEvent::class,
            'WorldSoundEvent' => \pocketmine\event\world\WorldSoundEvent::class,
            'WorldParticleEvent' => \pocketmine\event\world\WorldParticleEvent::class,
            'BlockSpreadEvent' => \pocketmine\event\block\BlockSpreadEvent::class,
            'BlockFormEvent' => \pocketmine\event\block\BlockFormEvent::class,
            'EntityExplodeEvent' => \pocketmine\event\entity\EntityExplodeEvent::class,
            'EntitySpawnEvent' => \pocketmine\event\entity\EntitySpawnEvent::class,
            'EntityDespawnEvent' => \pocketmine\event\entity\EntityDespawnEvent::class,
            'EntityDamageEvent' => \pocketmine\event\entity\EntityDamageEvent::class,
            'EntityDamageByEntityEvent' => \pocketmine\event\entity\EntityDamageByEntityEvent::class,
            'EntityDamageByChildEntityEvent' => \pocketmine\event\entity\EntityDamageByChildEntityEvent::class,
            'EntityDeathEvent' => \pocketmine\event\entity\EntityDeathEvent::class,
            'ServerCommandEvent' => \pocketmine\event\server\ServerCommandEvent::class,
            'CommandEvent' => \pocketmine\event\server\CommandEvent::class,
        ];

        public static function classOf(string $name): ?string
        {
            $name = ltrim($name, '\\');
            if (isset(self::EVENTS[$name])) {
                return self::EVENTS[$name];
            }

            $pos = strrpos($name, '\\');
            $short = $pos === false ? $name : substr($name, $pos + 1);
            if (isset(self::EVENTS[$short])) {
                return self::EVENTS[$short];
            }

            if (class_exists($name) && is_a($name, Event::class, true)) {
                return $name;
            }

            return null;
        }

        public static function create(string $name, array $data = []): ?Event
        {
            $class = self::classOf($name);
            if ($class === null) {
                return null;
            }

            try {
                $event = $class::fromArray($data);
                return $event instanceof Event ? $event : null;
            } catch (\Throwable $e) {
                fwrite(STDERR, '[PHP/RUNTIME] Failed to create event ' . $name . ': ' . $e->getMessage() . PHP_EOL);
                return null;
            }
        }

        public static function nameOf(Event $event): string
        {
            $class = $event::class;
            $pos = strrpos($class, '\\');
            return $pos === false ? $class : substr($class, $pos + 1);
        }
    }
}

namespace pocketmine\event\player {
    use pocketmine\event\Cancellable;
    use pocketmine\event\Event;
    use pocketmine\event\EventData;
    use pocketmine\player\Player;

    abstract class PlayerEvent extends Event
    {
        protected Player $player;

        public function __construct(Player $player)
        {
            $this->player = $player;
        }

        public function getPlayer(): Player
        {
            return $this->player;
        }
    }

    class PlayerJoinEvent extends PlayerEvent
    {
        private string $joinMessage;

        public function __construct(Player $player, string $joinMessage = '')
        {
            parent::__construct($player);
            $this->joinMessage = $joinMessage;
        }

        public function getJoinMessage(): string
        {
            return $this->joinMessage;
        }

        public function setJoinMessage(?string $joinMessage): void
        {
            $this->joinMessage = $joinMessage ?? '';
        }

        public static function fromArray(array $data): Event
        {
            $event = new self(
                EventData::player($data['player'] ?? null),
                (string)($data['join_message'] ?? $data['joinMessage'] ?? '')
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'join_message' => $this->joinMessage,
            ];
        }
    }

    class PlayerQuitEvent extends PlayerEvent
    {
        private string $quitMessage;
        private string $reason;

        public function __construct(Player $player, string $quitMessage = '', string $reason = 'Disconnected')
        {
            parent::__construct($player);
            $this->quitMessage = $quitMessage;
            $this->reason = $reason;
        }

        public function getQuitMessage(): string
        {
            return $this->quitMessage;
        }

        public function setQuitMessage(?string $quitMessage): void
        {
            $this->quitMessage = $quitMessage ?? '';
        }

        public function getReason(): string
        {
            return $this->reason;
        }

        public function setReason(string $reason): void
        {
            $this->reason = $reason;
        }

        public static function fromArray(array $data): Event
        {
            $event = new self(
                EventData::player($data['player'] ?? null),
                (string)($data['quit_message'] ?? $data['quitMessage'] ?? ''),
                (string)($data['reason'] ?? 'Disconnected')
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'quit_message' => $this->quitMessage,
                'reason' => $this->reason,
            ];
        }
    }

    class PlayerChatEvent extends PlayerEvent implements Cancellable
    {
        private string $message;
        private string $format;
        private ?\pocketmine\player\chat\ChatFormatter $formatter = null;

        /** @var Player[] */
        private array $recipients;

        /**
         * @param Player[] $recipients
         */
        public function __construct(
            Player $player,
            string $message,
            string $format = '<{PLAYER}> {MESSAGE}',
            array $recipients = []
        ) {
            parent::__construct($player);
            $this->message = $message;
            $this->format = $format;
            $this->recipients = $recipients;
        }

        public function getMessage(): string
        {
            return $this->message;
        }

        public function setMessage(string $message): void
        {
            $this->message = $message;
        }

        /** Rendered line: formatter takes precedence over the raw format string. */
        public function getFormat(): string
        {
            if ($this->formatter !== null) {
                return $this->formatter->format($this->player->getName(), $this->message);
            }
            return $this->format;
        }

        public function setFormat(string $format): void
        {
            $this->format = $format;
        }

        public function getFormatter(): ?\pocketmine\player\chat\ChatFormatter
        {
            return $this->formatter;
        }

        public function setFormatter(?\pocketmine\player\chat\ChatFormatter $formatter): void
        {
            $this->formatter = $formatter;
        }

        /** @return Player[] */
        public function getRecipients(): array
        {
            return $this->recipients;
        }

        /** @param Player[] $recipients */
        public function setRecipients(array $recipients): void
        {
            $this->recipients = array_values($recipients);
        }

        public static function fromArray(array $data): Event
        {
            $player = EventData::player($data['player'] ?? null);
            $message = (string)($data['message'] ?? '');
            $format = $data['format'] ?? ('<' . $player->getName() . '> ' . $message);
            $recipients = [];
            $rawRecipients = $data['recipients'] ?? [];
            if (is_array($rawRecipients)) {
                foreach ($rawRecipients as $raw) {
                    try {
                        $recipients[] = EventData::player($raw);
                    } catch (\Throwable) {
                        // Ignore malformed recipients.
                    }
                }
            }

            $event = new self($player, $message, (string)$format, $recipients);
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            $recipients = [];
            foreach ($this->recipients as $recipient) {
                // The IPC contract transports recipient names, not player blobs.
                $recipients[] = $recipient->getName();
            }
            return [
                'player' => EventData::playerToArray($this->player),
                'message' => $this->message,
                'format' => $this->getFormat(),
                'recipients' => $recipients,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    class PlayerCommandPreprocessEvent extends PlayerEvent implements Cancellable
    {
        private string $message;

        public function __construct(Player $player, string $message)
        {
            parent::__construct($player);
            $this->message = $message;
        }

        public function getMessage(): string
        {
            return $this->message;
        }

        public function setMessage(string $message): void
        {
            $this->message = $message;
        }

        public static function fromArray(array $data): Event
        {
            $event = new self(
                EventData::player($data['player'] ?? null),
                (string)($data['message'] ?? '')
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'message' => $this->message,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /**
     * PM `PlayerMoveEvent(Player $player, Location $from, Location $to)`:
     * `from` is the last location, `to` the new one (both feet-based
     * `Location` objects, like `Player::getLocation()`); plugins may
     * rewrite the destination with `setTo()` (the core then teleports
     * there), and `cancel()` reverts the movement.
     */
    class PlayerMoveEvent extends PlayerEvent implements Cancellable
    {
        private \pocketmine\world\Location $from;
        private \pocketmine\world\Location $to;

        public function __construct(Player $player, mixed $from = null, mixed $to = null)
        {
            parent::__construct($player);
            $this->from = EventData::toLocation($from ?? $player->getLocation());
            $this->to = EventData::toLocation($to ?? $player->getLocation());
        }

        public function getFrom(): \pocketmine\world\Location
        {
            return $this->from;
        }

        public function getTo(): \pocketmine\world\Location
        {
            return $this->to;
        }

        public function setTo(\pocketmine\world\Location $to): void
        {
            $this->to = $to;
        }

        public function hasChangedPosition(): bool
        {
            return $this->from->x !== $this->to->x
                || $this->from->y !== $this->to->y
                || $this->from->z !== $this->to->z;
        }

        public function hasChangedRotation(): bool
        {
            return $this->from->getYaw() !== $this->to->getYaw()
                || $this->from->getPitch() !== $this->to->getPitch();
        }

        public static function fromArray(array $data): Event
        {
            $player = EventData::player($data['player'] ?? null);
            $event = new self(
                $player,
                $data['from'] ?? $player->getLocation(),
                $data['to'] ?? $player->getLocation()
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'from' => EventData::locationToArray($this->from),
                'to' => EventData::locationToArray($this->to),
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    class PlayerDeathEvent extends PlayerEvent
    {
        private string $deathMessage;

        public function __construct(Player $player, string $deathMessage = '')
        {
            parent::__construct($player);
            $this->deathMessage = $deathMessage;
        }

        public function getDeathMessage(): string
        {
            return $this->deathMessage;
        }

        public function setDeathMessage(?string $deathMessage): void
        {
            $this->deathMessage = $deathMessage ?? '';
        }

        public static function fromArray(array $data): Event
        {
            $event = new self(
                EventData::player($data['player'] ?? null),
                (string)($data['death_message'] ?? $data['deathMessage'] ?? '')
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'death_message' => $this->deathMessage,
            ];
        }
    }

    class PlayerRespawnEvent extends PlayerEvent implements Cancellable
    {
        private mixed $position;
        private bool $respawnAnchor;

        public function __construct(Player $player, mixed $position = [], bool $isRespawnAnchor = false)
        {
            parent::__construct($player);
            $this->respawnAnchor = $isRespawnAnchor;
            if ($position instanceof \pocketmine\math\Position) {
                $this->position = $position;
            } else {
                try {
                    $this->position = EventData::toPosition($position);
                } catch (\Throwable) {
                    $this->position = $position;
                }
            }
        }

        public function getRespawnPosition(): \pocketmine\math\Position
        {
            if ($this->position instanceof \pocketmine\math\Position) {
                return $this->position;
            }
            $this->position = EventData::toPosition($this->position);
            return $this->position;
        }

        public function setRespawnPosition(mixed $position): void
        {
            $this->position = $position instanceof \pocketmine\math\Position
                ? $position
                : EventData::toPosition($position);
        }

        public function isRespawnAnchor(): bool
        {
            return $this->respawnAnchor;
        }

        public static function fromArray(array $data): Event
        {
            $event = new self(
                EventData::player($data['player'] ?? null),
                $data['position'] ?? [],
                (bool)($data['respawn_anchor'] ?? $data['respawnAnchor'] ?? false)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'position' => EventData::vectorToArray($this->position),
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    class PlayerInteractEvent extends PlayerEvent implements Cancellable
    {
        public const ACTION_LEFT_CLICK = 0;
        public const ACTION_RIGHT_CLICK = 1;

        private mixed $world;
        private int $x;
        private int $y;
        private int $z;
        private int $action;
        private mixed $block = null;

        public function __construct(
            Player $player,
            mixed $world = '',
            int $x = 0,
            int $y = 0,
            int $z = 0,
            int $action = self::ACTION_RIGHT_CLICK
        ) {
            parent::__construct($player);

            if ($world instanceof \pocketmine\world\Block) {
                $this->block = $world;
                $this->world = method_exists($world, 'getWorld') ? $world->getWorld() : '';
                $this->x = method_exists($world, 'getX') ? (int)$world->getX() : 0;
                $this->y = method_exists($world, 'getY') ? (int)$world->getY() : 0;
                $this->z = method_exists($world, 'getZ') ? (int)$world->getZ() : 0;
                // In the PocketMine constructor the third argument is the action.
                $this->action = $x;
                return;
            }

            $this->world = $world;
            $this->x = $x;
            $this->y = $y;
            $this->z = $z;
            $this->action = $action;
        }

        public function getAction(): int
        {
            return $this->action;
        }

        public function getWorld(): mixed
        {
            return $this->world;
        }

        public function getBlock(): \pocketmine\world\Block
        {
            if ($this->block instanceof \pocketmine\world\Block) {
                return $this->block;
            }

            if (!class_exists(\pocketmine\world\Block::class)) {
                throw new \RuntimeException('Block class is not available');
            }

            $world = EventData::resolveWorld($this->world);
            foreach ([
                [$world, $this->x, $this->y, $this->z],
                [$this->x, $this->y, $this->z],
            ] as $args) {
                try {
                    /** @var \pocketmine\world\Block $block */
                    $block = new \pocketmine\world\Block(...$args);
                    $this->block = $block;
                    return $block;
                } catch (\Throwable) {
                    // Try the next constructor shape.
                }
            }

            throw new \RuntimeException('Unable to construct Block');
        }

        public function getPosition(): \pocketmine\math\Position
        {
            return EventData::toPosition(
                ['x' => $this->x, 'y' => $this->y, 'z' => $this->z, 'world' => EventData::worldName($this->world)],
                $this->world
            );
        }

        public function getFace(): int
        {
            return 0;
        }

        public function getItem(): mixed
        {
            return null;
        }

        public static function fromArray(array $data): Event
        {
            $event = new self(
                EventData::player($data['player'] ?? null),
                $data['world'] ?? '',
                (int)($data['x'] ?? 0),
                (int)($data['y'] ?? 0),
                (int)($data['z'] ?? 0),
                (int)($data['action'] ?? self::ACTION_RIGHT_CLICK)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'world' => EventData::worldName($this->world),
                'x' => $this->x,
                'y' => $this->y,
                'z' => $this->z,
                'action' => $this->action,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    class PlayerEntityInteractEvent extends PlayerEvent implements Cancellable
    {
        protected \pocketmine\entity\Entity $entity;

        public function __construct(Player $player, \pocketmine\entity\Entity $entity)
        {
            parent::__construct($player);
            $this->entity = $entity;
        }

        public function getEntity(): \pocketmine\entity\Entity
        {
            return $this->entity;
        }
    }

    class PlayerPostChunkSendEvent extends PlayerEvent
    {
        protected int $chunkX;
        protected int $chunkZ;

        public function __construct(Player $player, int $chunkX, int $chunkZ)
        {
            parent::__construct($player);
            $this->chunkX = $chunkX;
            $this->chunkZ = $chunkZ;
        }

        public function getChunkX(): int
        {
            return $this->chunkX;
        }

        public function getChunkZ(): int
        {
            return $this->chunkZ;
        }
    }

    class PlayerToggleSneakEvent extends PlayerEvent implements Cancellable
    {
        protected bool $isSneaking;

        public function __construct(Player $player, bool $isSneaking)
        {
            parent::__construct($player);
            $this->isSneaking = $isSneaking;
        }

        public function isSneaking(): bool
        {
            return $this->isSneaking;
        }
    }
}

namespace pocketmine\event\block {
    use pocketmine\event\Cancellable;
    use pocketmine\event\Event;
    use pocketmine\event\EventData;
    use pocketmine\player\Player;

    abstract class BlockEvent extends Event
    {
        protected Player $player;
        protected mixed $world;
        protected int $x;
        protected int $y;
        protected int $z;
        protected int $blockId;
        protected mixed $block = null;

        public function __construct(
            mixed $playerOrBlock,
            mixed $worldOrPlayer = null,
            ?int $x = null,
            ?int $y = null,
            ?int $z = null,
            ?int $blockId = null
        ) {
            if ($playerOrBlock instanceof Player) {
                $this->player = $playerOrBlock;
                $this->world = $worldOrPlayer ?? '';
                $this->x = $x ?? 0;
                $this->y = $y ?? 0;
                $this->z = $z ?? 0;
                $this->blockId = $blockId ?? 0;
                return;
            }

            if ($playerOrBlock instanceof \pocketmine\world\Block) {
                $block = $playerOrBlock;
                $this->block = $block;
                $this->player = $worldOrPlayer instanceof Player
                    ? $worldOrPlayer
                    : EventData::player($worldOrPlayer);
                $this->world = method_exists($block, 'getWorld') ? $block->getWorld() : '';
                $this->x = method_exists($block, 'getX') ? (int)$block->getX() : 0;
                $this->y = method_exists($block, 'getY') ? (int)$block->getY() : 0;
                $this->z = method_exists($block, 'getZ') ? (int)$block->getZ() : 0;
                $this->blockId = method_exists($block, 'getId') ? (int)$block->getId() : 0;
                return;
            }

            throw new \InvalidArgumentException('BlockEvent expects a Player or Block as first argument');
        }

        public function getPlayer(): Player
        {
            return $this->player;
        }

        public function getWorld(): mixed
        {
            return $this->world;
        }

        public function getBlockId(): int
        {
            return $this->blockId;
        }

        public function getBlock(): \pocketmine\world\Block
        {
            if ($this->block instanceof \pocketmine\world\Block) {
                return $this->block;
            }

            if (!class_exists(\pocketmine\world\Block::class)) {
                throw new \RuntimeException('Block class is not available');
            }

            $world = EventData::resolveWorld($this->world);
            $attempts = [
                [$world, $this->x, $this->y, $this->z, $this->blockId],
                [$world, $this->x, $this->y, $this->z],
                [$this->x, $this->y, $this->z, $this->blockId],
                [$this->x, $this->y, $this->z],
            ];
            foreach ($attempts as $args) {
                try {
                    /** @var \pocketmine\world\Block $block */
                    $block = new \pocketmine\world\Block(...$args);
                    $this->block = $block;
                    return $block;
                } catch (\Throwable) {
                    // Try the next constructor shape.
                }
            }

            throw new \RuntimeException('Unable to construct Block');
        }

        public function getPosition(): \pocketmine\math\Position
        {
            return EventData::toPosition(
                ['x' => $this->x, 'y' => $this->y, 'z' => $this->z, 'world' => EventData::worldName($this->world)],
                $this->world
            );
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                EventData::player($data['player'] ?? null),
                $data['world'] ?? '',
                (int)($data['x'] ?? 0),
                (int)($data['y'] ?? 0),
                (int)($data['z'] ?? 0),
                (int)($data['block_id'] ?? $data['blockId'] ?? 0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'player' => EventData::playerToArray($this->player),
                'world' => EventData::worldName($this->world),
                'x' => $this->x,
                'y' => $this->y,
                'z' => $this->z,
                'block_id' => $this->blockId,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    class BlockBreakEvent extends BlockEvent implements Cancellable
    {
    }

    class BlockPlaceEvent extends BlockEvent implements Cancellable
    {
    }
}

namespace pocketmine\event\server {
    use pocketmine\event\Cancellable;
    use pocketmine\event\Event;
    use pocketmine\event\EventData;

    class CommandEvent extends Event implements Cancellable
    {
        protected \pocketmine\command\CommandSender $sender;
        protected string $command;

        public function __construct(\pocketmine\command\CommandSender $sender, string $command)
        {
            $this->sender = $sender;
            $this->command = $command;
        }

        public function getSender(): \pocketmine\command\CommandSender
        {
            return $this->sender;
        }

        public function getCommand(): string
        {
            return $this->command;
        }

        public function setCommand(string $command): void
        {
            $this->command = $command;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                EventData::sender($data['sender'] ?? null),
                (string)($data['command'] ?? '')
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'sender' => EventData::senderToArray($this->sender),
                'command' => $this->command,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    class ServerCommandEvent extends CommandEvent
    {
    }

    class DataPacketReceiveEvent extends Event implements Cancellable
    {
        protected mixed $origin;
        protected mixed $packet;

        public function __construct(mixed $origin, mixed $packet)
        {
            $this->origin = $origin;
            $this->packet = $packet;
        }

        public function getOrigin(): mixed
        {
            return $this->origin;
        }

        public function getPacket(): mixed
        {
            return $this->packet;
        }
    }

    class DataPacketSendEvent extends Event implements Cancellable
    {
        protected array $targets;
        protected array $packets;

        public function __construct(array $targets, array $packets)
        {
            $this->targets = $targets;
            $this->packets = $packets;
        }

        public function getTargets(): array
        {
            return $this->targets;
        }

        public function getPackets(): array
        {
            return $this->packets;
        }
    }
}

namespace pocketmine\event\entity {
    use pocketmine\entity\Entity;
    use pocketmine\event\Cancellable;
    use pocketmine\event\Event;

    abstract class EntityEvent extends Event
    {
        protected Entity $entity;

        public function __construct(Entity $entity)
        {
            $this->entity = $entity;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(\pocketmine\event\EventData::entityFromArray($data['entity'] ?? []));
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'entity' => \pocketmine\event\EventData::entityToArray($this->entity),
                'cancelled' => $this->isCancelled(),
            ];
        }

        public function getEntity(): Entity
        {
            return $this->entity;
        }
    }

    class EntityDeathEvent extends EntityEvent
    {
        /** @var \pocketmine\item\Item[] */
        protected array $drops = [];
        protected int $xp = 0;

        public function __construct(Entity $entity, array $drops = [], int $xp = 0)
        {
            parent::__construct($entity);
            $this->drops = $drops;
            $this->xp = $xp;
        }

        /** @return \pocketmine\item\Item[] */
        public function getDrops(): array
        {
            return $this->drops;
        }

        public function setDrops(array $drops): void
        {
            $this->drops = $drops;
        }

        public function getXpDropAmount(): int
        {
            return $this->xp;
        }

        public static function fromArray(array $data): Event
        {
            $drops = [];
            foreach (($data['drops'] ?? []) as $drop) {
                if ($drop instanceof \pocketmine\item\Item) {
                    $drops[] = $drop;
                } elseif (is_array($drop)) {
                    $drops[] = \pocketmine\item\ItemFactory::get(
                        (int)($drop['id'] ?? 0),
                        0,
                        (int)($drop['count'] ?? 1)
                    );
                }
            }
            $event = new static(
                \pocketmine\event\EventData::entityFromArray($data['entity'] ?? []),
                $drops,
                (int)($data['xp'] ?? 0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            $drops = [];
            foreach ($this->drops as $item) {
                $drops[] = ['id' => $item->getId(), 'count' => $item->getCount()];
            }
            return [
                'entity' => \pocketmine\event\EventData::entityToArray($this->entity),
                'drops' => $drops,
                'xp' => $this->xp,
                'cancelled' => $this->isCancelled(),
            ];
        }

        public function setXpDropAmount(int $xp): void
        {
            $this->xp = $xp;
        }
    }

    class EntityDamageEvent extends EntityEvent implements Cancellable
    {
        public const CAUSE_CONTACT = 0;
        public const CAUSE_ENTITY_ATTACK = 1;
        public const CAUSE_PROJECTILE = 2;
        public const CAUSE_SUFFOCATION = 3;
        public const CAUSE_FALL = 4;
        public const CAUSE_FIRE = 5;
        public const CAUSE_FIRE_TICK = 6;
        public const CAUSE_LAVA = 7;
        public const CAUSE_DROWNING = 8;
        public const CAUSE_BLOCK_EXPLOSION = 9;
        public const CAUSE_ENTITY_EXPLOSION = 10;
        public const CAUSE_VOID = 11;
        public const CAUSE_SUICIDE = 12;
        public const CAUSE_MAGIC = 13;
        public const CAUSE_CUSTOM = 14;
        public const CAUSE_STARVATION = 15;

        protected float $baseDamage = 0.0;
        protected int $cause = 0;

        public function __construct(Entity $entity, int $cause, float $baseDamage)
        {
            parent::__construct($entity);
            $this->cause = $cause;
            $this->baseDamage = $baseDamage;
        }

        public function getCause(): int
        {
            return $this->cause;
        }

        public function getBaseDamage(): float
        {
            return $this->baseDamage;
        }

        public function setBaseDamage(float $damage): void
        {
            $this->baseDamage = $damage;
        }

        public static function fromArray(array $data): Event
        {
            // `final_damage` gana cuando viene: es el daño ya ajustado por los
            // modificadores, y el puente no modela modificadores aparte.
            $event = new static(
                \pocketmine\event\EventData::entityFromArray($data['entity'] ?? []),
                (int)($data['cause'] ?? self::CAUSE_CUSTOM),
                (float)($data['final_damage'] ?? $data['base_damage'] ?? 0.0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'entity' => \pocketmine\event\EventData::entityToArray($this->entity),
                'cause' => $this->cause,
                'base_damage' => $this->baseDamage,
                'final_damage' => $this->getFinalDamage(),
                'cancelled' => $this->isCancelled(),
            ];
        }

        public function getFinalDamage(): float
        {
            return $this->baseDamage;
        }
    }

    class EntityDamageByEntityEvent extends EntityDamageEvent
    {
        protected Entity $damager;

        public function __construct(Entity $damager, Entity $entity, int $cause, float $baseDamage)
        {
            parent::__construct($entity, $cause, $baseDamage);
            $this->damager = $damager;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                \pocketmine\event\EventData::entityFromArray($data['damager'] ?? []),
                \pocketmine\event\EventData::entityFromArray($data['entity'] ?? []),
                (int)($data['cause'] ?? self::CAUSE_ENTITY_ATTACK),
                (float)($data['final_damage'] ?? $data['base_damage'] ?? 0.0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'entity' => \pocketmine\event\EventData::entityToArray($this->entity),
                'damager' => \pocketmine\event\EventData::entityToArray($this->damager),
                'cause' => $this->cause,
                'base_damage' => $this->baseDamage,
                'final_damage' => $this->getFinalDamage(),
                'cancelled' => $this->isCancelled(),
            ];
        }

        public function getDamager(): Entity
        {
            return $this->damager;
        }
    }

    class EntityDamageByChildEntityEvent extends EntityDamageByEntityEvent
    {
        protected Entity $child;

        public function __construct(Entity $damager, Entity $child, Entity $entity, int $cause, float $baseDamage)
        {
            parent::__construct($damager, $entity, $cause, $baseDamage);
            $this->child = $child;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                \pocketmine\event\EventData::entityFromArray($data['damager'] ?? []),
                \pocketmine\event\EventData::entityFromArray($data['child'] ?? []),
                \pocketmine\event\EventData::entityFromArray($data['entity'] ?? []),
                (int)($data['cause'] ?? self::CAUSE_PROJECTILE),
                (float)($data['final_damage'] ?? $data['base_damage'] ?? 0.0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return parent::toArray() + [
                'child' => \pocketmine\event\EventData::entityToArray($this->child),
            ];
        }

        public function getChild(): Entity
        {
            return $this->child;
        }
    }

    class EntitySpawnEvent extends EntityEvent
    {
    }

    class EntityDespawnEvent extends EntityEvent
    {
    }

    class EntityTeleportEvent extends EntityEvent implements Cancellable
    {
        protected \pocketmine\world\Location $from;
        protected \pocketmine\world\Location $to;

        public function __construct(Entity $entity, \pocketmine\world\Location $from, \pocketmine\world\Location $to)
        {
            parent::__construct($entity);
            $this->from = $from;
            $this->to = $to;
        }

        public function getFrom(): \pocketmine\world\Location
        {
            return $this->from;
        }

        public function getTo(): \pocketmine\world\Location
        {
            return $this->to;
        }

        public function setTo(\pocketmine\world\Location $to): void
        {
            $this->to = $to;
        }
    }

    class EntityPreExplodeEvent extends EntityEvent implements Cancellable
    {
        protected float $radius;
        protected array $blockBreakList = [];

        public function __construct(Entity $entity, float $radius)
        {
            parent::__construct($entity);
            $this->radius = $radius;
        }

        public function getRadius(): float
        {
            return $this->radius;
        }

        public function setRadius(float $radius): void
        {
            $this->radius = $radius;
        }

        public function getBlockList(): array
        {
            return $this->blockBreakList;
        }

        public function setBlockList(array $list): void
        {
            $this->blockBreakList = $list;
        }
    }

    class ProjectileLaunchEvent extends EntityEvent implements Cancellable
    {
    }

    class ProjectileHitEvent extends EntityEvent
    {
        protected mixed $rayTraceResult = null;

        public function __construct(Entity $entity, mixed $rayTraceResult = null)
        {
            parent::__construct($entity);
            $this->rayTraceResult = $rayTraceResult;
        }

        public function getRayTraceResult(): mixed
        {
            return $this->rayTraceResult;
        }
    }

    class ProjectileHitEntityEvent extends ProjectileHitEvent
    {
        protected Entity $entityHit;

        public function __construct(Entity $projectile, Entity $entityHit, mixed $rayTraceResult = null)
        {
            parent::__construct($projectile, $rayTraceResult);
            $this->entityHit = $entityHit;
        }

        public function getEntityHit(): Entity
        {
            return $this->entityHit;
        }
    }
}

namespace pocketmine\event\world {
    use pocketmine\event\Cancellable;
    use pocketmine\event\Event;
    use pocketmine\math\Vector3;
    use pocketmine\player\Player;
    use pocketmine\world\particle\Particle;
    use pocketmine\world\particle\ParticleBase;
    use pocketmine\world\particle\WireParticle;
    use pocketmine\world\Position;
    use pocketmine\world\sound\Sound;
    use pocketmine\world\sound\SoundBase;
    use pocketmine\world\sound\WireSound;
    use pocketmine\world\World;

    /**
     * PM `WorldEvent`: todo evento de mundo lleva su `World`.
     *
     * PM los dispara dentro de `World`; aquí los encola el mundo nativo
     * (`world_state.rs`) y los despacha `SessionManager` en el tick siguiente,
     * porque el `WorldState` no conoce el gestor de plugins.
     */
    abstract class WorldEvent extends Event
    {
        protected World $world;

        public function __construct(World $world)
        {
            $this->world = $world;
        }

        public function getWorld(): World
        {
            return $this->world;
        }

        /**
         * `World` por nombre, sin exigir un `Server` inicializado (pruebas de
         * arranque): si no hay servidor utilizable se usa un `World` local con
         * ese nombre.
         */
        protected static function worldFromArray(array $data): World
        {
            $name = (string)($data['world'] ?? '');
            if ($name === '') {
                $name = 'world';
            }
            if (class_exists(\pocketmine\Server::class, false)) {
                try {
                    $world = \pocketmine\Server::getInstance()->getWorldManager()->getWorldByName($name);
                    if ($world instanceof World) {
                        return $world;
                    }
                } catch (\Throwable) {
                    // Sin servidor: se hidrata con un `World` local.
                }
            }
            return new World($name);
        }

        public function toArray(): array
        {
            return [
                'world' => $this->world->getName(),
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /** PM `WorldSaveEvent`: `World::save()` (manual o autoguardado). */
    class WorldSaveEvent extends WorldEvent
    {
        public static function fromArray(array $data): Event
        {
            return new static(self::worldFromArray($data));
        }
    }

    /** PM `WorldInitEvent`: fired when a world is initialized. */
    class WorldInitEvent extends WorldEvent
    {
        public static function fromArray(array $data): Event
        {
            return new static(self::worldFromArray($data));
        }
    }

    /** PM `WorldLoadEvent`: fired when a world is loaded. */
    class WorldLoadEvent extends WorldEvent
    {
        public static function fromArray(array $data): Event
        {
            return new static(self::worldFromArray($data));
        }
    }

    /** PM `WorldUnloadEvent`: fired before a world is unloaded. Cancellable. */
    class WorldUnloadEvent extends WorldEvent implements Cancellable
    {
        public static function fromArray(array $data): Event
        {
            $event = new static(self::worldFromArray($data));
            $event->applyCancelled($data);
            return $event;
        }
    }

    /**
     * PM `SpawnChangeEvent`: el spawn del mundo cambió; lleva el anterior.
     */
    class SpawnChangeEvent extends WorldEvent
    {
        private Position $previousSpawn;

        public function __construct(World $world, Position $previousSpawn)
        {
            parent::__construct($world);
            $this->previousSpawn = $previousSpawn;
        }

        public function getPreviousSpawn(): Position
        {
            return $this->previousSpawn;
        }

        public static function fromArray(array $data): Event
        {
            $world = self::worldFromArray($data);
            return new static($world, new Position(
                (float)($data['previous_x'] ?? 0.0),
                (float)($data['previous_y'] ?? 0.0),
                (float)($data['previous_z'] ?? 0.0),
                $world->getName()
            ));
        }

        public function toArray(): array
        {
            return [
                'world' => $this->world->getName(),
                'previous_x' => $this->previousSpawn->x,
                'previous_y' => $this->previousSpawn->y,
                'previous_z' => $this->previousSpawn->z,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /** PM `WorldDifficultyChangeEvent`: dificultad anterior y nueva. */
    final class WorldDifficultyChangeEvent extends WorldEvent
    {
        public function __construct(
            World $world,
            private int $oldDifficulty,
            private int $newDifficulty
        ) {
            parent::__construct($world);
        }

        public function getOldDifficulty(): int
        {
            return $this->oldDifficulty;
        }

        public function getNewDifficulty(): int
        {
            return $this->newDifficulty;
        }

        public static function fromArray(array $data): Event
        {
            return new static(
                self::worldFromArray($data),
                (int)($data['old_difficulty'] ?? 0),
                (int)($data['new_difficulty'] ?? 0)
            );
        }

        public function toArray(): array
        {
            return [
                'world' => $this->world->getName(),
                'old_difficulty' => $this->oldDifficulty,
                'new_difficulty' => $this->newDifficulty,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /**
     * PM `ChunkEvent`: eventos de columna. `getChunk()` devuelve la columna real
     * (`World::getChunk()`); sin host (pruebas) cae a una columna vacía.
     */
    abstract class ChunkEvent extends WorldEvent
    {
        private ?\pocketmine\world\Chunk $chunk = null;

        public function __construct(
            World $world,
            protected int $chunkX,
            protected int $chunkZ,
            ?\pocketmine\world\Chunk $chunk = null
        ) {
            parent::__construct($world);
            $this->chunk = $chunk;
        }

        public function getChunkX(): int
        {
            return $this->chunkX;
        }

        public function getChunkZ(): int
        {
            return $this->chunkZ;
        }

        public function getChunk(): \pocketmine\world\format\Chunk
        {
            return $this->chunk ??= $this->world->getChunk($this->chunkX, $this->chunkZ)
                ?? new \pocketmine\world\format\Chunk();
        }
    }

    /**
     * PM `ChunkLoadEvent`: la columna entró en memoria (o la generó el generador).
     * No cancelable.
     */
    class ChunkLoadEvent extends ChunkEvent
    {
        public function __construct(
            World $world,
            int $chunkX,
            int $chunkZ,
            ?\pocketmine\world\Chunk $chunk = null,
            private bool $newChunk = true
        ) {
            parent::__construct($world, $chunkX, $chunkZ, $chunk);
        }

        /** ¿La generó el generador (en vez de cargarla del disco)? */
        public function isNewChunk(): bool
        {
            return $this->newChunk;
        }

        public static function fromArray(array $data): Event
        {
            return new static(
                self::worldFromArray($data),
                (int)($data['chunk_x'] ?? 0),
                (int)($data['chunk_z'] ?? 0),
                null,
                (bool)($data['new_chunk'] ?? true)
            );
        }

        public function toArray(): array
        {
            return [
                'world' => $this->world->getName(),
                'chunk_x' => $this->chunkX,
                'chunk_z' => $this->chunkZ,
                'new_chunk' => $this->newChunk,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /**
     * PM `ChunkPopulateEvent`: fired after a chunk finishes population.
     * Non-cancellable.
     */
    class ChunkPopulateEvent extends ChunkEvent
    {
        public function __construct(
            World $world,
            int $chunkX,
            int $chunkZ,
            ?\pocketmine\world\Chunk $chunk = null
        ) {
            parent::__construct($world, $chunkX, $chunkZ, $chunk);
        }

        public static function fromArray(array $data): Event
        {
            return new static(
                self::worldFromArray($data),
                (int)($data['chunk_x'] ?? 0),
                (int)($data['chunk_z'] ?? 0),
                null
            );
        }

        public function toArray(): array
        {
            return [
                'world' => $this->world->getName(),
                'chunk_x' => $this->chunkX,
                'chunk_z' => $this->chunkZ,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /**
     * PM `ChunkUnloadEvent`: fired before a chunk is unloaded from memory.
     * Cancellable.
     */
    class ChunkUnloadEvent extends ChunkEvent implements Cancellable
    {
        public function __construct(
            World $world,
            int $chunkX,
            int $chunkZ,
            ?\pocketmine\world\Chunk $chunk = null,
            private bool $saveChunks = true
        ) {
            parent::__construct($world, $chunkX, $chunkZ, $chunk);
        }

        public function isSaveChunks(): bool
        {
            return $this->saveChunks;
        }

        public function setSaveChunks(bool $saveChunks): void
        {
            $this->saveChunks = $saveChunks;
        }

        public function willSaveChunks(): bool
        {
            return $this->saveChunks;
        }

        public static function fromArray(array $data): Event
        {
            $save = array_key_exists('save', $data)
                ? (bool)$data['save']
                : (bool)($data['save_chunks'] ?? true);
            $event = new static(
                self::worldFromArray($data),
                (int)($data['chunk_x'] ?? 0),
                (int)($data['chunk_z'] ?? 0),
                null,
                $save
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return [
                'world' => $this->world->getName(),
                'chunk_x' => $this->chunkX,
                'chunk_z' => $this->chunkZ,
                'save' => $this->saveChunks,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /**
     * PM `WorldSoundEvent`: un sonido está por reproducirse en el mundo.
     *
     * Igual que los eventos de bloque, el PHP no puede despacharlo desde
     * `World::addSound()` (ya está dentro de una host call): el efecto se
     * encola en Rust y `SessionManager` dispara el evento en el tick siguiente.
     * Cancelarlo evita el packet; `setSound()`/`setRecipients()` cambian lo que
     * se envía. El `Sound` es un `WireSound` (nombre de `LevelSoundEvent` o id
     * de `LevelEvent`) porque el objeto original no cruza el IPC.
     */
    class WorldSoundEvent extends WorldEvent implements Cancellable
    {
        private Sound $sound;
        private Vector3 $position;

        /** @var string[] nombres en minúsculas */
        private array $recipientNames;

        /**
         * @param Player[] $recipients
         */
        public function __construct(
            World $world,
            Sound $sound,
            Vector3 $position,
            array $recipients = []
        ) {
            parent::__construct($world);
            $this->sound = $sound;
            $this->position = $position;
            $this->recipientNames = self::namesOf($recipients);
        }

        public function getSound(): Sound
        {
            return $this->sound;
        }

        public function setSound(Sound $sound): void
        {
            $this->sound = $sound;
        }

        public function getPosition(): Vector3
        {
            return $this->position;
        }

        /**
         * PM devuelve `Player[]`; aquí se resuelven los nombres guardados. Un
         * jugador que ya no está conectado se omite (documentado en §4.18).
         *
         * @return Player[]
         */
        public function getRecipients(): array
        {
            $players = [];
            if (class_exists(\pocketmine\Server::class, false)) {
                try {
                    $server = \pocketmine\Server::getInstance();
                    foreach ($this->recipientNames as $name) {
                        $player = $server->getPlayerExact($name);
                        if ($player instanceof Player) {
                            $players[] = $player;
                        }
                    }
                } catch (\Throwable) {
                    // Sin servidor inicializado no hay jugadores que resolver.
                }
            }
            return $players;
        }

        /**
         * @param Player[] $recipients
         */
        public function setRecipients(array $recipients): void
        {
            $this->recipientNames = self::namesOf($recipients);
        }

        /** @param array<int, mixed> $recipients */
        private static function namesOf(array $recipients): array
        {
            $names = [];
            foreach ($recipients as $recipient) {
                if ($recipient instanceof Player) {
                    $names[] = strtolower($recipient->getName());
                } elseif (is_string($recipient) && $recipient !== '') {
                    $names[] = strtolower($recipient);
                }
            }
            return $names;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                self::worldFromArray($data),
                new WireSound(
                    isset($data['sound']) && is_string($data['sound']) ? $data['sound'] : null,
                    isset($data['event_id']) ? (int)$data['event_id'] : null,
                    (int)($data['extra_data'] ?? 0)
                ),
                new Vector3(
                    (float)($data['x'] ?? 0.0),
                    (float)($data['y'] ?? 0.0),
                    (float)($data['z'] ?? 0.0)
                ),
                is_array($data['recipients'] ?? null) ? $data['recipients'] : []
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            $data = parent::toArray();
            $data['x'] = $this->position->getX();
            $data['y'] = $this->position->getY();
            $data['z'] = $this->position->getZ();
            if ($this->sound instanceof SoundBase) {
                $data['sound'] = $this->sound->getSoundName();
                $data['event_id'] = $this->sound->getEventId();
                $data['extra_data'] = $this->sound->getExtraData();
            }
            $data['recipients'] = $this->recipientNames;
            $data['cancelled'] = $this->isCancelled();
            return $data;
        }
    }

    /**
     * PM `WorldParticleEvent`: partículas a punto de aparecer.
     *
     * Mismo diferido que `WorldSoundEvent`: el efecto se encola en Rust y el
     * evento se dispara en el tick siguiente. Cancelarlo evita el
     * `LevelEventPacket`; `setParticle()` acepta cualquier `ParticleBase` del
     * bridge. `event_id = 0` significa "no emitir".
     */
    class WorldParticleEvent extends WorldEvent implements Cancellable
    {
        private Particle $particle;
        private Vector3 $position;

        /** @var string[] nombres en minúsculas */
        private array $recipientNames;

        /**
         * @param Player[] $recipients
         */
        public function __construct(
            World $world,
            Particle $particle,
            Vector3 $position,
            array $recipients = []
        ) {
            parent::__construct($world);
            $this->particle = $particle;
            $this->position = $position;
            $this->recipientNames = self::namesOf($recipients);
        }

        public function getParticle(): Particle
        {
            return $this->particle;
        }

        public function setParticle(Particle $particle): void
        {
            $this->particle = $particle;
        }

        public function getPosition(): Vector3
        {
            return $this->position;
        }

        /** @return Player[] */
        public function getRecipients(): array
        {
            $players = [];
            if (class_exists(\pocketmine\Server::class, false)) {
                try {
                    $server = \pocketmine\Server::getInstance();
                    foreach ($this->recipientNames as $name) {
                        $player = $server->getPlayerExact($name);
                        if ($player instanceof Player) {
                            $players[] = $player;
                        }
                    }
                } catch (\Throwable) {
                    // Sin servidor inicializado no hay jugadores que resolver.
                }
            }
            return $players;
        }

        /** @param Player[] $recipients */
        public function setRecipients(array $recipients): void
        {
            $this->recipientNames = self::namesOf($recipients);
        }

        /** @param array<int, mixed> $recipients */
        private static function namesOf(array $recipients): array
        {
            $names = [];
            foreach ($recipients as $recipient) {
                if ($recipient instanceof Player) {
                    $names[] = strtolower($recipient->getName());
                } elseif (is_string($recipient) && $recipient !== '') {
                    $names[] = strtolower($recipient);
                }
            }
            return $names;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                self::worldFromArray($data),
                new WireParticle(
                    (int)($data['event_id'] ?? 0),
                    (int)($data['event_data'] ?? 0)
                ),
                new Vector3(
                    (float)($data['x'] ?? 0.0),
                    (float)($data['y'] ?? 0.0),
                    (float)($data['z'] ?? 0.0)
                ),
                is_array($data['recipients'] ?? null) ? $data['recipients'] : []
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            $data = parent::toArray();
            $data['x'] = $this->position->getX();
            $data['y'] = $this->position->getY();
            $data['z'] = $this->position->getZ();
            if ($this->particle instanceof ParticleBase) {
                $data['event_id'] = $this->particle->getPacketEvent();
                $data['event_data'] = $this->particle->encodeData();
            }
            $data['recipients'] = $this->recipientNames;
            $data['cancelled'] = $this->isCancelled();
            return $data;
        }
    }
}

namespace pocketmine\event\block {
    use pocketmine\block\Block;
    use pocketmine\event\Cancellable;
    use pocketmine\event\Event;
    use pocketmine\world\World;

    /**
     * Base de los eventos de cambio de bloque sin jugador.
     *
     * Divergencia documentada: el puente no tiene un `Player` real en el tick
     * del mundo, así que estos eventos extienden `Event` con coordenadas en vez
     * de `BlockEvent(Player|Block)`; los getters reconstruyen los `Block`.
     */
    abstract class WorldBlockChangeEvent extends Event implements Cancellable
    {
        protected function __construct(
            protected string $worldName,
            protected int $x,
            protected int $y,
            protected int $z,
            protected int $blockId,
            protected int $newStateId
        ) {
        }

        public function getWorld(): World
        {
            $name = $this->worldName === '' ? 'world' : $this->worldName;
            if (class_exists(\pocketmine\Server::class, false)) {
                try {
                    $world = \pocketmine\Server::getInstance()->getWorldManager()->getWorldByName($name);
                    if ($world instanceof World) {
                        return $world;
                    }
                } catch (\Throwable) {
                    // Sin servidor: `World` local.
                }
            }
            return new World($name);
        }

        public function getX(): int
        {
            return $this->x;
        }

        public function getY(): int
        {
            return $this->y;
        }

        public function getZ(): int
        {
            return $this->z;
        }

        /** Id de estado del bloque reemplazado (`getBlockId()`). */
        public function getBlockId(): int
        {
            return $this->blockId;
        }

        public function getBlock(): Block
        {
            return Block::fromStateId($this->blockId, $this->worldName, $this->x, $this->y, $this->z);
        }

        /** Estado destino (`BaseBlockChangeEvent::getNewState()`). */
        public function getNewState(): Block
        {
            return Block::fromStateId($this->newStateId, $this->worldName, $this->x, $this->y, $this->z);
        }

        public function toArray(): array
        {
            return [
                'world' => $this->worldName,
                'x' => $this->x,
                'y' => $this->y,
                'z' => $this->z,
                'block_id' => $this->blockId,
                'new_id' => $this->newStateId,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }

    /**
     * PM `BlockSpreadEvent`: un bloque se propaga a otra celda (agua/lava que
     * fluyen, hierba sobre tierra). Cancelable.
     */
    class BlockSpreadEvent extends WorldBlockChangeEvent
    {
        public function __construct(
            string $worldName,
            int $x,
            int $y,
            int $z,
            int $blockId,
            private int $sourceId,
            int $newStateId
        ) {
            parent::__construct($worldName, $x, $y, $z, $blockId, $newStateId);
        }

        /** Bloque que origina la propagación (`getSource()`). */
        public function getSource(): Block
        {
            return Block::fromStateId($this->sourceId, $this->worldName, $this->x, $this->y, $this->z);
        }

        public function getSourceId(): int
        {
            return $this->sourceId;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                (string)($data['world'] ?? 'world'),
                (int)($data['x'] ?? 0),
                (int)($data['y'] ?? 0),
                (int)($data['z'] ?? 0),
                (int)($data['block_id'] ?? 0),
                (int)($data['source_id'] ?? 0),
                (int)($data['new_id'] ?? 0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return ['source_id' => $this->sourceId] + parent::toArray();
        }
    }

    /**
     * PM `BlockFormEvent`: un bloque nuevo se forma (lava que endurece al tocar
     * agua: piedra, cobblestone, obsidiana). Cancelable.
     */
    class BlockFormEvent extends WorldBlockChangeEvent
    {
        public function __construct(
            string $worldName,
            int $x,
            int $y,
            int $z,
            int $blockId,
            private int $causingId,
            int $newStateId
        ) {
            parent::__construct($worldName, $x, $y, $z, $blockId, $newStateId);
        }

        /** Bloque que provocó el cambio (`getCausingBlock()`). */
        public function getCausingBlock(): Block
        {
            return Block::fromStateId($this->causingId, $this->worldName, $this->x, $this->y, $this->z);
        }

        public function getCausingBlockId(): int
        {
            return $this->causingId;
        }

        public static function fromArray(array $data): Event
        {
            $event = new static(
                (string)($data['world'] ?? 'world'),
                (int)($data['x'] ?? 0),
                (int)($data['y'] ?? 0),
                (int)($data['z'] ?? 0),
                (int)($data['block_id'] ?? 0),
                (int)($data['causing_id'] ?? 0),
                (int)($data['new_id'] ?? 0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            return ['causing_id' => $this->causingId] + parent::toArray();
        }
    }
}

namespace pocketmine\event\entity {
    use pocketmine\block\Block;
    use pocketmine\event\Cancellable;
    use pocketmine\event\Event;
    use pocketmine\event\EventData;
    use pocketmine\world\Position;

    /**
     * PM `EntityExplodeEvent`: el impacto ya se calculó y los bloques todavía
     * no se destruyeron, así que cancelar evita el daño y la destrucción.
     */
    class EntityExplodeEvent extends EntityEvent implements Cancellable
    {
        /** @var Block[] */
        private array $blockList;
        /** @var Block[] */
        private array $ignitions;

        public function __construct(
            \pocketmine\entity\Entity $entity,
            private Position $position,
            array $blockList,
            private float $yield,
            array $ignitions = []
        ) {
            parent::__construct($entity);
            $this->blockList = $blockList;
            $this->yield = $yield;
            $this->ignitions = $ignitions;
        }

        public function getPosition(): Position
        {
            return $this->position;
        }

        /** @return Block[] */
        public function getBlockList(): array
        {
            return $this->blockList;
        }

        /** @param Block[] $blockList */
        public function setBlockList(array $blockList): void
        {
            $this->blockList = $blockList;
        }

        /** Probabilidad de drop por bloque, 0-100. */
        public function getYield(): float
        {
            return $this->yield;
        }

        public function setYield(float $yield): void
        {
            if ($yield < 0.0 || $yield > 100.0) {
                throw new \InvalidArgumentException('Yield must be in range 0.0 - 100.0');
            }
            $this->yield = $yield;
        }

        /** @return Block[] */
        public function getIgnitions(): array
        {
            return $this->ignitions;
        }

        /** @param Block[] $ignitions */
        public function setIgnitions(array $ignitions): void
        {
            $this->ignitions = $ignitions;
        }

        public static function fromArray(array $data): Event
        {
            $worldName = (string)($data['world'] ?? 'world');
            $blocks = [];
            foreach (($data['blocks'] ?? []) as $block) {
                if (!is_array($block)) {
                    continue;
                }
                $blocks[] = Block::fromStateId(
                    (int)($block['block_id'] ?? 0),
                    $worldName,
                    (int)($block['x'] ?? 0),
                    (int)($block['y'] ?? 0),
                    (int)($block['z'] ?? 0)
                );
            }
            $event = new static(
                EventData::entityFromArray($data['entity'] ?? []),
                new Position(
                    (float)($data['x'] ?? 0.0),
                    (float)($data['y'] ?? 0.0),
                    (float)($data['z'] ?? 0.0),
                    $worldName
                ),
                $blocks,
                (float)($data['yield'] ?? 100.0)
            );
            $event->applyCancelled($data);
            return $event;
        }

        public function toArray(): array
        {
            $blocks = [];
            foreach ($this->blockList as $block) {
                $blocks[] = [
                    'x' => $block->getX(),
                    'y' => $block->getY(),
                    'z' => $block->getZ(),
                    'block_id' => $block->getStateId(),
                ];
            }
            return [
                'entity' => EventData::entityToArray($this->entity),
                'world' => $this->position->getWorldName(),
                'x' => $this->position->x,
                'y' => $this->position->y,
                'z' => $this->position->z,
                'yield' => $this->yield,
                'blocks' => $blocks,
                'cancelled' => $this->isCancelled(),
            ];
        }
    }
}
