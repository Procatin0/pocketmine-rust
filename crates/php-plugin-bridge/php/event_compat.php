<?php
declare(strict_types=1);

/*
 * Port de PocketMine-MP 5 -> pocketmine-rust: módulo `event/`.
 *
 * Cubre las 98 clases de `target/agent-briefs/event.md` que todavía no
 * existían en el runtime (comprobado con grep antes de escribirlo).
 *
 * Convenciones de este archivo:
 *  - Varias clases por fichero, padres/interfaces/traits antes que sus hijos
 *    (el runtime se carga con `require_once` sin autoloader, así que el orden
 *    de declaración importa).
 *  - La lógica es PHP puro: getters/setters, validaciones de rango, mapas de
 *    prioridad y serialización. No hay despacho desde Rust aquí: son clases
 *    de API para plugins.
 *  - Donde PocketMine usa una clase que otro scope todavía no ha portado
 *    (`NetworkSession`, `QueryInfo`, `PlayerInfo`, `ResourcePack`,
 *    `UpdateChecker`, `NetworkInterface`, `CraftingTransaction`,
 *    `InventoryTransaction`, `EnchantingTransaction`, `BrewingRecipe`,
 *    `AreaEffectCloud`, `TransportIdentityKey`) se conserva el FQCN exacto de
 *    PM5: PHP resuelve los type hints de forma perezosa, así que el fichero
 *    carga hoy y enlaza solo cuando esas clases existan.
 *  - Los eventos cuyo constructor tipa un bloque concreto (`BaseSign`,
 *    `Campfire`, `BrewingStand`, `Furnace`) mantienen la firma de PM5, pero
 *    `VanillaBlocks` del puente devuelve `pocketmine\block\Block` genérico:
 *    solo se podrán construir cuando el scope block/ entregue esas subclases.
 *  - Las degradaciones (host calls inexistentes, padres del puente con firmas
 *    distintas) están marcadas con `DEGRADACIÓN:` en el comentario.
 */

namespace pocketmine\event {

    use pocketmine\math\Vector3;
    use pocketmine\plugin\Plugin;

    /**
     * Utilidades de validación equivalentes a las de `pocketmine\utils\Utils`,
     * que en el puente no están portadas (`parseDocComment`,
     * `checkFloatNotInfOrNaN`, `validateArrayValueType`, `cloneObjectArray`,
     * `testValidInstance`). Se replican aquí en versión mínima y suficiente.
     *
     * @internal
     */
    final class EventGuards
    {
        private function __construct()
        {
        }

        /** Rechaza INF/NAN, igual que `Utils::checkFloatNotInfOrNaN()`. */
        public static function checkFloat(float $value, string $name): void
        {
            if (is_infinite($value) || is_nan($value)) {
                throw new \InvalidArgumentException($name . ' must be a finite number');
            }
        }

        /** Rechaza vectores con coordenadas INF/NAN. */
        public static function checkVector3(Vector3 $vector): void
        {
            self::checkFloat($vector->x, 'x');
            self::checkFloat($vector->y, 'y');
            self::checkFloat($vector->z, 'z');
        }

        /**
         * Valida el tipo de los valores de un array invocando el comprobador:
         * si el `callable` declara `function(Item $_)`, pasar otra cosa lanza
         * `TypeError`, que es justo el contrato de `Utils::validateArrayValueType()`.
         *
         * @param callable(mixed): mixed $check
         */
        public static function validateArrayValueType(array $array, callable $check): void
        {
            foreach ($array as $value) {
                $check($value);
            }
        }

        /** Copia profunda de arrays de objetos (`Utils::cloneObjectArray()`). */
        public static function cloneObjects(array $array): array
        {
            $result = [];
            foreach ($array as $key => $value) {
                $result[$key] = is_object($value) ? clone $value : $value;
            }
            return $result;
        }

        /** Exige que `$className` sea (o herede de) `$baseClass` (`Utils::testValidInstance()`). */
        public static function testValidInstance(string $className, string $baseClass): void
        {
            if (!is_a($className, $baseClass, true)) {
                throw new \InvalidArgumentException($className . ' is not an instance of ' . $baseClass);
            }
        }
    }

    /**
     * Implementación básica de `Cancellable` (equivalente a la de PM5).
     *
     * El `Event` del puente guarda el flag en una propiedad privada distinta
     * (`$cancelled`), así que este trait también reescribe `setCancelled()`,
     * `applyCancelled()` y `toArray()` para que `isCancelled()`, el setter y
     * la serialización hablen siempre del mismo flag.
     */
    trait CancellableTrait
    {
        private bool $isCancelled = false;

        public function isCancelled(): bool
        {
            return $this->isCancelled;
        }

        public function cancel(): void
        {
            $this->isCancelled = true;
        }

        public function uncancel(): void
        {
            $this->isCancelled = false;
        }

        public function setCancelled(bool $cancelled = true): void
        {
            $this->isCancelled = $cancelled;
        }

        protected function applyCancelled(array $data): void
        {
            if (array_key_exists('cancelled', $data)) {
                $this->isCancelled = (bool)$data['cancelled'];
            }
        }

        public function toArray(): array
        {
            $data = parent::toArray();
            $data['cancelled'] = $this->isCancelled;
            return $data;
        }
    }

    /**
     * Constantes de los tags PhpDoc soportados en métodos `Listener`.
     */
    final class ListenerMethodTags
    {
        public const HANDLE_CANCELLED = 'handleCancelled';
        public const NOT_HANDLER = 'notHandler';
        public const PRIORITY = 'priority';
    }

    /**
     * Caché (por evento) de la lista de handlers ya resuelta y ordenada.
     *
     * @internal
     */
    final class RegisteredListenerCache
    {
        /** @var RegisteredListener[]|null */
        public ?array $list = null;
    }

    /**
     * Lista de handlers de un evento concreto, encadenada a la de su padre
     * (para que escuchar `BlockEvent` reciba `BlockBreakEvent`, etc.).
     */
    class HandlerList
    {
        /** @var array<int, array<int, RegisteredListener>> prioridad => [spl_object_id => listener] */
        private array $handlerSlots = [];

        /** @var array<int, RegisteredListenerCache> */
        private array $affectedHandlerCaches = [];

        private string $class;

        private ?HandlerList $parentList;

        private RegisteredListenerCache $handlerCache;

        public function __construct(
            string $class,
            ?HandlerList $parentList,
            ?RegisteredListenerCache $handlerCache = null
        ) {
            $this->class = $class;
            $this->parentList = $parentList;
            $this->handlerCache = $handlerCache ?? new RegisteredListenerCache();
            for ($list = $this; $list !== null; $list = $list->parentList) {
                $list->affectedHandlerCaches[spl_object_id($this->handlerCache)] = $this->handlerCache;
            }
        }

        public function register(RegisteredListener $listener): void
        {
            $id = spl_object_id($listener);
            if (isset($this->handlerSlots[$listener->getPriority()][$id])) {
                throw new \InvalidArgumentException(
                    'This listener is already registered to priority ' . $listener->getPriority()
                    . ' of event ' . $this->class
                );
            }
            $this->handlerSlots[$listener->getPriority()][$id] = $listener;
            $this->invalidateAffectedCaches();
        }

        /** @param RegisteredListener[] $listeners */
        public function registerAll(array $listeners): void
        {
            foreach ($listeners as $listener) {
                $this->register($listener);
            }
            $this->invalidateAffectedCaches();
        }

        /**
         * Desregistra un handler, o todos los de un `Plugin`/`Listener`.
         *
         * DEGRADACIÓN: `RegisteredListener` del puente guarda el *nombre* del
         * plugin (no la instancia) y no expone `getPlugin()`/`getHandler()`,
         * así que la comparación se hace por nombre y el `Listener` se
         * identifica inspeccionando el callable (array [obj, método] o closure
         * ligada al objeto).
         */
        public function unregister(RegisteredListener|Plugin|Listener $object): void
        {
            if ($object instanceof RegisteredListener) {
                unset($this->handlerSlots[$object->getPriority()][spl_object_id($object)]);
            } else {
                foreach ($this->handlerSlots as $priority => $listeners) {
                    foreach ($listeners as $hash => $listener) {
                        if ($this->matchesObject($listener, $object)) {
                            unset($this->handlerSlots[$priority][$hash]);
                        }
                    }
                }
            }
            $this->invalidateAffectedCaches();
        }

        public function clear(): void
        {
            $this->handlerSlots = [];
            $this->invalidateAffectedCaches();
        }

        /** @return RegisteredListener[] */
        public function getListenersByPriority(int $priority): array
        {
            return $this->handlerSlots[$priority] ?? [];
        }

        public function getParent(): ?HandlerList
        {
            return $this->parentList;
        }

        /**
         * Lista completa (esta lista + todas sus ancestras) ordenada por
         * prioridad de ejecución descendente, como PM5.
         *
         * @return RegisteredListener[]
         */
        public function getListenerList(): array
        {
            if ($this->handlerCache->list !== null) {
                return $this->handlerCache->list;
            }

            $handlerLists = [];
            for ($currentList = $this; $currentList !== null; $currentList = $currentList->parentList) {
                $handlerLists[] = $currentList;
            }

            $listenersByPriority = [];
            foreach ($handlerLists as $currentList) {
                foreach ($currentList->handlerSlots as $priority => $listeners) {
                    $listenersByPriority[$priority] = array_merge(
                        $listenersByPriority[$priority] ?? [],
                        $listeners
                    );
                }
            }

            krsort($listenersByPriority, SORT_NUMERIC);

            if ($listenersByPriority === []) {
                return $this->handlerCache->list = [];
            }
            return $this->handlerCache->list = array_merge(...array_values($listenersByPriority));
        }

        /** Invalida todas las cachés que puedan verse afectadas por esta lista. */
        private function invalidateAffectedCaches(): void
        {
            foreach ($this->affectedHandlerCaches as $cache) {
                $cache->list = null;
            }
        }

        private function matchesObject(RegisteredListener $listener, Plugin|Listener $object): bool
        {
            if ($object instanceof Plugin) {
                return strcasecmp($listener->getPluginName(), $object->getName()) === 0;
            }

            $callable = $listener->getCallable();
            if (is_array($callable) && isset($callable[0]) && $callable[0] === $object) {
                return true;
            }
            if ($callable instanceof \Closure) {
                try {
                    return (new \ReflectionFunction($callable))->getClosureThis() === $object;
                } catch (\ReflectionException) {
                    return false;
                }
            }
            return false;
        }
    }

    /**
     * Registro global de `HandlerList` por clase de evento.
     *
     * Es la misma pieza que PM5 usa para despachar; el puente sigue usando su
     * `PluginManager::dispatchEvent()` para los eventos que vienen de Rust, y
     * esta clase queda disponible para el código de plugins que la consulta
     * (`HandlerListManager::global()`).
     */
    class HandlerListManager
    {
        private static ?self $globalInstance = null;

        public static function global(): self
        {
            return self::$globalInstance ?? (self::$globalInstance = new self());
        }

        /** @var HandlerList[] clase => HandlerList */
        private array $allLists = [];

        /** @var RegisteredListenerCache[] clase => caché */
        private array $handlerCaches = [];

        /**
         * Desregistra todos los listeners; con `$object` solo los suyos.
         */
        public function unregisterAll(RegisteredListener|Plugin|Listener|null $object = null): void
        {
            if ($object instanceof Listener || $object instanceof Plugin || $object instanceof RegisteredListener) {
                foreach ($this->allLists as $handlerList) {
                    $handlerList->unregister($object);
                }
            } else {
                foreach ($this->allLists as $handlerList) {
                    $handlerList->clear();
                }
            }
        }

        /**
         * Una clase de evento es registrable si es concreta o si lleva
         * `@allowHandle` en su docblock.
         *
         * DEGRADACIÓN: `Utils::parseDocComment()` no está portado; se busca el
         * tag directamente en el texto del docblock, que para este caso
         * (presencia/ausencia del tag) es equivalente.
         */
        private static function isValidClass(\ReflectionClass $class): bool
        {
            if (!$class->isAbstract()) {
                return true;
            }
            $docComment = $class->getDocComment();
            return is_string($docComment) && preg_match('/@allowHandle\b/', $docComment) === 1;
        }

        /** @return \ReflectionClass|null */
        private static function resolveNearestHandleableParent(\ReflectionClass $class): ?\ReflectionClass
        {
            for ($parent = $class->getParentClass(); $parent !== false; $parent = $parent->getParentClass()) {
                if (self::isValidClass($parent)) {
                    return $parent;
                }
            }
            return null;
        }

        /**
         * Devuelve (creando si hace falta) la `HandlerList` de un evento y
         * enlaza perezosamente la cadena de herencia.
         *
         * @throws \ReflectionException
         * @throws \InvalidArgumentException
         */
        public function getListFor(string $event): HandlerList
        {
            if (isset($this->allLists[$event])) {
                return $this->allLists[$event];
            }

            $class = new \ReflectionClass($event);
            if (!self::isValidClass($class)) {
                throw new \InvalidArgumentException('Event must be non-abstract or have the @allowHandle annotation');
            }

            $parent = self::resolveNearestHandleableParent($class);
            $cache = new RegisteredListenerCache();
            $this->handlerCaches[$event] = $cache;

            $parentList = $parent !== null ? $this->getListFor($parent->getName()) : null;

            $list = new HandlerList($event, $parentList, $cache);
            $this->allLists[$event] = $list;
            return $list;
        }

        /** @return RegisteredListener[] */
        public function getHandlersFor(string $event): array
        {
            $cache = $this->handlerCaches[$event] ?? null;
            return $cache?->list ?? $this->getListFor($event)->getListenerList();
        }

        /** @return HandlerList[] */
        public function getAll(): array
        {
            return $this->allLists;
        }
    }
}

namespace pocketmine\event\block {

    use pocketmine\block\BaseSign;
    use pocketmine\block\Block;
    use pocketmine\block\Campfire;
    use pocketmine\block\Chest;
    use pocketmine\block\Farmland;
    use pocketmine\block\tile\BrewingStand;
    use pocketmine\block\tile\Furnace;
    use pocketmine\block\utils\SignText;
    use pocketmine\crafting\BrewingRecipe;
    use pocketmine\entity\Entity;
    use pocketmine\event\Cancellable;
    use pocketmine\event\CancellableTrait;
    use pocketmine\event\Event;
    use pocketmine\event\EventGuards;
    use pocketmine\inventory\Inventory;
    use pocketmine\item\Item;
    use pocketmine\math\Vector3;
    use pocketmine\player\Player;
    use pocketmine\world\BlockTransaction;
    use pocketmine\world\Explosion;
    use pocketmine\world\Position;

    /**
     * Base de los eventos que sustituyen un bloque por otro estado
     * (`BlockGrowEvent`, `BlockDeathEvent`, `BlockMeltEvent`,
     * `PressurePlateUpdateEvent`).
     */
    abstract class BaseBlockChangeEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        private Block $newState;

        /**
         * El `$player` opcional es una extensión del puente: PM5 no lo pasa y
         * sus subclases lo necesitan para `getPlayer()`, porque el `BlockEvent`
         * del puente exige un `Player` no nulo internamente.
         */
        public function __construct(Block $block, Block $newState, ?Player $player = null)
        {
            $this->newState = $newState;
            parent::__construct($block, $player);
        }

        public function getNewState(): Block
        {
            return $this->newState;
        }
    }

    /** Un bloque se quema. */
    class BlockBurnEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Block $block, private Block $causingBlock)
        {
            parent::__construct($block);
        }

        public function getCausingBlock(): Block
        {
            return $this->causingBlock;
        }
    }

    /** Un bloque "muere" (por ejemplo una planta que se rompe). */
    class BlockDeathEvent extends BaseBlockChangeEvent
    {
    }

    /**
     * Explosión ya calculada: permite editar los bloques afectados, el
     * rendimiento (yield) y los bloques que se encenderán.
     */
    class BlockExplodeEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        /**
         * @param Block[] $blocks
         * @param Block[] $ignitions
         */
        public function __construct(
            Block $block,
            private Position $position,
            private array $blocks,
            private float $yield,
            private array $ignitions
        ) {
            parent::__construct($block);

            EventGuards::checkFloat($yield, 'yield');
            if ($yield < 0.0 || $yield > 100.0) {
                throw new \InvalidArgumentException('Yield must be in range 0.0 - 100.0');
            }
        }

        public function getPosition(): Position
        {
            return $this->position;
        }

        public function getYield(): float
        {
            return $this->yield;
        }

        public function setYield(float $yield): void
        {
            EventGuards::checkFloat($yield, 'yield');
            if ($yield < 0.0 || $yield > 100.0) {
                throw new \InvalidArgumentException('Yield must be in range 0.0 - 100.0');
            }
            $this->yield = $yield;
        }

        /** @return Block[] */
        public function getAffectedBlocks(): array
        {
            return $this->blocks;
        }

        /** @param Block[] $blocks */
        public function setAffectedBlocks(array $blocks): void
        {
            EventGuards::validateArrayValueType($blocks, static function (Block $block): void {
            });
            $this->blocks = $blocks;
        }

        /** @return Block[] */
        public function getIgnitions(): array
        {
            return $this->ignitions;
        }

        /** @param Block[] $ignitions */
        public function setIgnitions(array $ignitions): void
        {
            EventGuards::validateArrayValueType($ignitions, static function (Block $block): void {
            });
            $this->ignitions = $ignitions;
        }
    }

    /**
     * Un bloque crece (cultivo, caña, cactus...).
     *
     * DEGRADACIÓN: PM5 declara `getPlayer(): ?Player`; el `BlockEvent` del
     * puente ya publica `getPlayer(): Player` y PHP rechaza ensanchar el tipo
     * de retorno. `getPlayer()` devuelve el jugador real si lo hay o el
     * marcador que crea `EventData::player(null)`; la ausencia se consulta con
     * `hasPlayer()` / `getPlayerOrNull()`.
     */
    class BlockGrowEvent extends BaseBlockChangeEvent
    {
        private ?Player $growPlayer;

        public function __construct(Block $block, Block $newState, ?Player $player = null)
        {
            $this->growPlayer = $player;
            parent::__construct($block, $newState, $player);
        }

        public function getPlayer(): Player
        {
            return $this->growPlayer ?? parent::getPlayer();
        }

        public function hasPlayer(): bool
        {
            return $this->growPlayer !== null;
        }

        public function getPlayerOrNull(): ?Player
        {
            return $this->growPlayer;
        }
    }

    /** Alguien (jugador u otra entidad) recoge un item de un bloque contenedor. */
    class BlockItemPickupEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        private ?Inventory $inventory;

        public function __construct(
            Block $collector,
            private Entity $origin,
            private Item $item,
            ?Inventory $inventory
        ) {
            $this->inventory = $inventory;
            parent::__construct($collector);
        }

        public function getOrigin(): Entity
        {
            return $this->origin;
        }

        public function getItem(): Item
        {
            return clone $this->item;
        }

        public function setItem(Item $item): void
        {
            $this->item = clone $item;
        }

        public function getInventory(): ?Inventory
        {
            return $this->inventory;
        }

        public function setInventory(?Inventory $inventory): void
        {
            $this->inventory = $inventory;
        }
    }

    /** Un bloque se derrite (nieve, hielo...). */
    class BlockMeltEvent extends BaseBlockChangeEvent
    {
    }

    /**
     * Explosión *antes* de calcular el impacto: fuerza, fuego y si rompe
     * bloques.
     *
     * DEGRADACIÓN: mismo caso que `BlockGrowEvent` con `getPlayer(): ?Player`.
     */
    class BlockPreExplodeEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        private bool $blockBreaking = true;

        private readonly ?Player $explodePlayer;

        public function __construct(
            Block $block,
            private float $radius,
            ?Player $player = null,
            private float $fireChance = 0.0
        ) {
            EventGuards::checkFloat($radius, 'radius');
            if ($radius <= 0) {
                throw new \InvalidArgumentException('Explosion radius must be positive');
            }
            EventGuards::checkFloat($fireChance, 'fireChance');
            if ($fireChance < 0.0 || $fireChance > 1.0) {
                throw new \InvalidArgumentException('Fire chance must be a number between 0 and 1.');
            }
            $this->explodePlayer = $player;
            parent::__construct($block, $player);
        }

        public function getRadius(): float
        {
            return $this->radius;
        }

        public function setRadius(float $radius): void
        {
            EventGuards::checkFloat($radius, 'radius');
            if ($radius <= 0) {
                throw new \InvalidArgumentException('Explosion radius must be positive');
            }
            $this->radius = $radius;
        }

        public function isBlockBreaking(): bool
        {
            return $this->blockBreaking;
        }

        public function setBlockBreaking(bool $affectsBlocks): void
        {
            $this->blockBreaking = $affectsBlocks;
        }

        /** ¿La explosión creará fuego? */
        public function isIncendiary(): bool
        {
            return $this->fireChance > 0;
        }

        /**
         * Activa/desactiva el fuego usando la probabilidad por defecto: al
         * activarlo solo se rellena si no había ninguna probabilidad fijada.
         */
        public function setIncendiary(bool $incendiary): void
        {
            if (!$incendiary) {
                $this->fireChance = 0;
            } elseif ($this->fireChance <= 0) {
                $this->fireChance = Explosion::DEFAULT_FIRE_CHANCE;
            }
        }

        public function getFireChance(): float
        {
            return $this->fireChance;
        }

        /** @param float $fireChance 0 ... 1 */
        public function setFireChance(float $fireChance): void
        {
            EventGuards::checkFloat($fireChance, 'fireChance');
            if ($fireChance < 0.0 || $fireChance > 1.0) {
                throw new \InvalidArgumentException('Fire chance must be a number between 0 and 1.');
            }
            $this->fireChance = $fireChance;
        }

        public function getPlayer(): Player
        {
            return $this->explodePlayer ?? parent::getPlayer();
        }

        public function hasPlayer(): bool
        {
            return $this->explodePlayer !== null;
        }

        public function getPlayerOrNull(): ?Player
        {
            return $this->explodePlayer;
        }
    }

    /** Un bloque se teletransporta (shulker, enderman con bloque...). */
    class BlockTeleportEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Block $block, private Vector3 $to)
        {
            parent::__construct($block);
        }

        public function getTo(): Vector3
        {
            return $this->to;
        }

        public function setTo(Vector3 $to): void
        {
            EventGuards::checkVector3($to);
            $this->to = $to;
        }
    }

    /** Un bloque recibe un block update de un vecino. */
    class BlockUpdateEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;
    }

    /** Un `BrewingStand` termina de destilar un item. */
    class BrewItemEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            private BrewingStand $brewingStand,
            private int $slot,
            private Item $input,
            private Item $result,
            private BrewingRecipe $recipe
        ) {
            parent::__construct($brewingStand->getBlock());
        }

        public function getBrewingStand(): BrewingStand
        {
            return $this->brewingStand;
        }

        public function getSlot(): int
        {
            return $this->slot;
        }

        public function getInput(): Item
        {
            return clone $this->input;
        }

        public function getResult(): Item
        {
            return clone $this->result;
        }

        public function setResult(Item $result): void
        {
            $this->result = clone $result;
        }

        public function getRecipe(): BrewingRecipe
        {
            return $this->recipe;
        }
    }

    /** Se va a consumir combustible de un `BrewingStand`. */
    class BrewingFuelUseEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        private int $fuelTime = 20;

        public function __construct(private BrewingStand $brewingStand)
        {
            parent::__construct($brewingStand->getBlock());
        }

        public function getBrewingStand(): BrewingStand
        {
            return $this->brewingStand;
        }

        public function getFuelTime(): int
        {
            return $this->fuelTime;
        }

        public function setFuelTime(int $fuelTime): void
        {
            if ($fuelTime <= 0) {
                throw new \InvalidArgumentException('Fuel time must be positive');
            }
            $this->fuelTime = $fuelTime;
        }
    }

    /** Una hoguera (campfire) cocina un item. */
    class CampfireCookEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            private Campfire $campfire,
            private int $slot,
            private Item $input,
            private Item $result
        ) {
            parent::__construct($campfire);
            $this->input = clone $input;
        }

        public function getCampfire(): Campfire
        {
            return $this->campfire;
        }

        public function getSlot(): int
        {
            return $this->slot;
        }

        public function getInput(): Item
        {
            return $this->input;
        }

        public function getResult(): Item
        {
            return $this->result;
        }

        public function setResult(Item $result): void
        {
            $this->result = $result;
        }
    }

    /** Dos cofres se emparejan formando un cofre doble. */
    final class ChestPairEvent extends Event implements Cancellable
    {
        use CancellableTrait;

        public function __construct(private Chest $left, private Chest $right)
        {
        }

        public function getLeft(): Chest
        {
            return $this->left;
        }

        public function getRight(): Chest
        {
            return $this->right;
        }
    }

    /** Cambio de hidratación de una tierra de cultivo. */
    class FarmlandHydrationChangeEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Block $block,
            private int $oldHydration,
            private int $newHydration
        ) {
            parent::__construct($block);
        }

        public function getOldHydration(): int
        {
            return $this->oldHydration;
        }

        public function getNewHydration(): int
        {
            return $this->newHydration;
        }

        public function setNewHydration(int $hydration): void
        {
            if ($hydration < 0 || $hydration > Farmland::MAX_WETNESS) {
                throw new \InvalidArgumentException('Hydration must be in range 0 ... ' . Farmland::MAX_WETNESS);
            }
            $this->newHydration = $hydration;
        }
    }

    /** Pulso de erupción de un géiser (potent sulfur). */
    class GeyserEruptionPulseEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Block $block, private Block $outlet)
        {
            parent::__construct($block);
        }

        public function getOutlet(): Block
        {
            return $this->outlet;
        }
    }

    /** Una hoja de árbol se descompone. */
    class LeavesDecayEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;
    }

    /** Una placa de presión cambia de estado por entidades encima. */
    final class PressurePlateUpdateEvent extends BaseBlockChangeEvent
    {
        /** @var Entity[] */
        private array $activatingEntities;

        /** @param Entity[] $activatingEntities */
        public function __construct(Block $block, Block $newState, array $activatingEntities)
        {
            $this->activatingEntities = $activatingEntities;
            parent::__construct($block, $newState);
        }

        /** @return Entity[] */
        public function getActivatingEntities(): array
        {
            return $this->activatingEntities;
        }
    }

    /** Un cartel cambia de texto. */
    class SignChangeEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        private SignText $oldText;

        public function __construct(
            private BaseSign $sign,
            Player $player,
            private SignText $text,
            private bool $frontFace = true
        ) {
            $this->oldText = $this->sign->getFaceText($this->frontFace);
            parent::__construct($sign, $player);
        }

        public function getSign(): BaseSign
        {
            return $this->sign;
        }

        public function getPlayer(): Player
        {
            return $this->player;
        }

        public function getOldText(): SignText
        {
            return $this->oldText;
        }

        public function getNewText(): SignText
        {
            return $this->text;
        }

        public function setNewText(SignText $text): void
        {
            $this->text = $text;
        }

        public function isFrontFace(): bool
        {
            return $this->frontFace;
        }
    }

    /**
     * Una estructura crece en el mundo (árbol, hongo gigante...).
     *
     * DEGRADACIÓN: mismo caso que `BlockGrowEvent` con `getPlayer(): ?Player`.
     */
    class StructureGrowEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        private readonly ?Player $growPlayer;

        public function __construct(Block $block, private BlockTransaction $transaction, ?Player $player)
        {
            $this->growPlayer = $player;
            parent::__construct($block, $player);
        }

        public function getTransaction(): BlockTransaction
        {
            return $this->transaction;
        }

        public function getPlayer(): Player
        {
            return $this->growPlayer ?? parent::getPlayer();
        }

        public function hasPlayer(): bool
        {
            return $this->growPlayer !== null;
        }

        public function getPlayerOrNull(): ?Player
        {
            return $this->growPlayer;
        }
    }
}


namespace pocketmine\event\entity {

    use pocketmine\block\Block;
    use pocketmine\block\Liquid;
    use pocketmine\entity\effect\EffectInstance;
    use pocketmine\entity\Entity;
    use pocketmine\entity\object\ItemEntity;
    use pocketmine\entity\Living;
    use pocketmine\entity\object\AreaEffectCloud;
    use pocketmine\entity\projectile\Projectile;
    use pocketmine\event\Cancellable;
    use pocketmine\event\CancellableTrait;
    use pocketmine\event\EventGuards;
    use pocketmine\inventory\Inventory;
    use pocketmine\item\Item;
    use pocketmine\math\RayTraceResult;
    use pocketmine\math\Vector3;

    /**
     * Una nube de efectos aplica sus efectos a las entidades de su área.
     *
     * `AreaEffectCloud` todavía no está portado (scope entity/object): el
     * type hint se conserva porque PHP lo resuelve de forma perezosa, y el
     * retorno se deja como `Entity` para no forzar la carga de la clase.
     */
    class AreaEffectCloudApplyEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        /** @var Entity[] */
        protected array $affectedEntities;

        /** @param Entity[] $affectedEntities */
        public function __construct(AreaEffectCloud $entity, array $affectedEntities)
        {
            $this->affectedEntities = $affectedEntities;
            parent::__construct($entity);
        }

        public function getAffectedEntities(): array
        {
            return $this->affectedEntities;
        }
    }

    /** Una entidad cambia un bloque (enderman, aldeano...). */
    class EntityBlockChangeEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Entity $entity, private Block $from, private Block $to)
        {
            parent::__construct($entity);
        }

        public function getBlock(): Block
        {
            return $this->from;
        }

        public function getTo(): Block
        {
            return $this->to;
        }
    }

    /** Una entidad se prende fuego. */
    class EntityCombustEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        protected int $duration;

        public function __construct(Entity $combustee, int $duration)
        {
            parent::__construct($combustee);
            $this->duration = $duration;
        }

        public function getDuration(): int
        {
            return $this->duration;
        }

        public function setDuration(int $duration): void
        {
            $this->duration = $duration;
        }
    }

    /** El fuego lo provoca un bloque (lava, fuego...). */
    class EntityCombustByBlockEvent extends EntityCombustEvent
    {
        protected Block $combuster;

        public function __construct(Block $combuster, Entity $combustee, int $duration)
        {
            parent::__construct($combustee, $duration);
            $this->combuster = $combuster;
        }

        public function getCombuster(): Block
        {
            return $this->combuster;
        }
    }

    /** El fuego lo provoca otra entidad. */
    class EntityCombustByEntityEvent extends EntityCombustEvent
    {
        protected Entity $combuster;

        public function __construct(Entity $combuster, Entity $combustee, int $duration)
        {
            parent::__construct($combustee, $duration);
            $this->combuster = $combuster;
        }

        public function getCombuster(): Entity
        {
            return $this->combuster;
        }
    }

    /**
     * Daño causado por un bloque (cactus, magma...).
     *
     * DEGRADACIÓN: el `EntityDamageEvent` del puente no acepta `$modifiers`;
     * se guardan aquí y se exponen con `getModifiers()`/`getModifier()` para
     * que el código de PM5 que los consulta siga funcionando.
     */
    class EntityDamageByBlockEvent extends EntityDamageEvent
    {
        /** @var array<int, float> */
        private array $damageModifiers;

        /** @param array<int, float> $modifiers */
        public function __construct(
            private Block $damager,
            Entity $entity,
            int $cause,
            float $damage,
            array $modifiers = []
        ) {
            $this->damageModifiers = $modifiers;
            parent::__construct($entity, $cause, $damage);
        }

        public function getDamager(): Block
        {
            return $this->damager;
        }

        /** @return array<int, float> */
        public function getModifiers(): array
        {
            return $this->damageModifiers;
        }

        public function getModifier(int $type): float
        {
            return $this->damageModifiers[$type] ?? 0.0;
        }
    }

    /** Base de los eventos de añadir/quitar efectos. */
    abstract class EntityEffectEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Entity $entity, private EffectInstance $effect)
        {
            parent::__construct($entity);
        }

        public function getEffect(): EffectInstance
        {
            return $this->effect;
        }
    }

    /** Se va a aplicar un efecto. */
    class EntityEffectAddEvent extends EntityEffectEvent
    {
        public function __construct(Entity $entity, EffectInstance $effect, private ?EffectInstance $oldEffect = null)
        {
            parent::__construct($entity, $effect);
        }

        /** ¿El efecto sustituirá a uno existente? */
        public function willModify(): bool
        {
            return $this->hasOldEffect();
        }

        public function hasOldEffect(): bool
        {
            return $this->oldEffect instanceof EffectInstance;
        }

        public function getOldEffect(): ?EffectInstance
        {
            return $this->oldEffect;
        }
    }

    /** Se va a quitar un efecto. */
    class EntityEffectRemoveEvent extends EntityEffectEvent
    {
        public function cancel(): void
        {
            if ($this->getEffect()->getDuration() <= 0) {
                throw new \LogicException('Removal of expired effects cannot be cancelled');
            }
            parent::cancel();
        }
    }

    /** Una entidad se apaga (agua, lluvia, respawn...). */
    class EntityExtinguishEvent extends EntityEvent
    {
        public const CAUSE_CUSTOM = 0;
        public const CAUSE_WATER = 1;
        public const CAUSE_WATER_CAULDRON = 2;
        public const CAUSE_RESPAWN = 3;
        public const CAUSE_FIRE_PROOF = 4;
        public const CAUSE_TICKING = 5;
        public const CAUSE_RAIN = 6;
        public const CAUSE_POWDER_SNOW = 7;

        public function __construct(Entity $entity, private int $cause)
        {
            parent::__construct($entity);
        }

        public function getCause(): int
        {
            return $this->cause;
        }
    }

    /** Frost Walker va a congelar agua alrededor de la entidad. */
    class EntityFrostWalkerEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Living $entity,
            private int $radius,
            private Liquid $liquid,
            private Block $targetBlock
        ) {
            parent::__construct($entity);
        }

        public function getRadius(): int
        {
            return $this->radius;
        }

        public function setRadius(int $radius): void
        {
            $this->radius = $radius;
        }

        public function getLiquid(): Liquid
        {
            return $this->liquid;
        }

        public function setLiquid(Liquid $liquid): void
        {
            $this->liquid = $liquid;
        }

        public function getTargetBlock(): Block
        {
            return $this->targetBlock;
        }

        public function setTargetBlock(Block $targetBlock): void
        {
            $this->targetBlock = $targetBlock;
        }
    }

    /** Una entidad recoge un item. */
    class EntityItemPickupEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Entity $collector,
            private Entity $origin,
            private Item $item,
            private ?Inventory $inventory
        ) {
            parent::__construct($collector);
        }

        public function getOrigin(): Entity
        {
            return $this->origin;
        }

        public function getItem(): Item
        {
            return clone $this->item;
        }

        public function setItem(Item $item): void
        {
            $this->item = clone $item;
        }

        public function getInventory(): ?Inventory
        {
            return $this->inventory;
        }

        public function setInventory(?Inventory $inventory): void
        {
            $this->inventory = $inventory;
        }
    }

    /** Cambio de movimiento (velocidad) de una entidad. */
    class EntityMotionEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Entity $entity, private Vector3 $mot)
        {
            parent::__construct($entity);
        }

        public function getVector(): Vector3
        {
            return $this->mot;
        }
    }

    /** Una entidad recupera salud. */
    class EntityRegainHealthEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public const CAUSE_REGEN = 0;
        public const CAUSE_EATING = 1;
        public const CAUSE_MAGIC = 2;
        public const CAUSE_CUSTOM = 3;
        public const CAUSE_SATURATION = 4;

        public function __construct(
            Entity $entity,
            private float $amount,
            private int $regainReason
        ) {
            parent::__construct($entity);
        }

        public function getAmount(): float
        {
            return $this->amount;
        }

        public function setAmount(float $amount): void
        {
            $this->amount = $amount;
        }

        public function getRegainReason(): int
        {
            return $this->regainReason;
        }
    }

    /** Una entidad dispara un arco/ballesta. */
    class EntityShootBowEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        private Entity $projectile;

        public function __construct(
            Living $shooter,
            private Item $bow,
            Projectile $projectile,
            private float $force
        ) {
            $this->projectile = $projectile;
            parent::__construct($shooter);
        }

        public function getBow(): Item
        {
            return $this->bow;
        }

        public function getProjectile(): Entity
        {
            return $this->projectile;
        }

        /**
         * Sustituye el proyectil lanzado.
         *
         * DEGRADACIÓN: PM5 cierra el proyectil anterior si no tiene viewers
         * (`getViewers()`/`close()`); esas llamadas se hacen solo si la entidad
         * las expone, porque el `Entity` del puente es más reducido.
         */
        public function setProjectile(Entity $projectile): void
        {
            if ($projectile !== $this->projectile) {
                if (method_exists($this->projectile, 'getViewers') && method_exists($this->projectile, 'close')) {
                    try {
                        if (count($this->projectile->getViewers()) === 0) {
                            $this->projectile->close();
                        }
                    } catch (\Throwable) {
                        // El antiguo proyectil no se puede cerrar en el puente.
                    }
                }
                $this->projectile = $projectile;
            }
        }

        public function getForce(): float
        {
            return $this->force;
        }

        public function setForce(float $force): void
        {
            $this->force = $force;
        }
    }

    /** Una entidad pisa tierra de cultivo y la convierte en tierra. */
    class EntityTrampleFarmlandEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Living $entity, private Block $block)
        {
            parent::__construct($entity);
        }

        public function getBlock(): Block
        {
            return $this->block;
        }
    }

    /** Un item del suelo desaparece por tiempo. */
    class ItemDespawnEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(ItemEntity $item)
        {
            parent::__construct($item);
        }
    }

    /** Dos items del suelo se fusionan. */
    class ItemMergeEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(ItemEntity $entity, protected ItemEntity $target)
        {
            parent::__construct($entity);
        }

        public function getTarget(): ItemEntity
        {
            return $this->target;
        }
    }

    /** Aparece un item en el mundo. */
    class ItemSpawnEvent extends EntityEvent
    {
        public function __construct(ItemEntity $item)
        {
            parent::__construct($item);
        }
    }

    /** Un proyectil impacta en un bloque. */
    class ProjectileHitBlockEvent extends ProjectileHitEvent
    {
        public function __construct(
            Projectile $entity,
            RayTraceResult $rayTraceResult,
            private Block $blockHit
        ) {
            parent::__construct($entity, $rayTraceResult);
        }

        public function getBlockHit(): Block
        {
            return $this->blockHit;
        }
    }
}

namespace pocketmine\event\inventory {

    use pocketmine\block\Block;
    use pocketmine\block\tile\Furnace;
    use pocketmine\crafting\CraftingRecipe;
    use pocketmine\event\block\BlockEvent;
    use pocketmine\event\Cancellable;
    use pocketmine\event\CancellableTrait;
    use pocketmine\event\Event;
    use pocketmine\event\EventGuards;
    use pocketmine\inventory\Inventory;
    use pocketmine\inventory\transaction\CraftingTransaction;
    use pocketmine\inventory\transaction\InventoryTransaction;
    use pocketmine\item\Item;
    use pocketmine\player\Player;

    /** Base de los eventos con un inventario involucrado. */
    abstract class InventoryEvent extends Event
    {
        public function __construct(protected Inventory $inventory)
        {
        }

        public function getInventory(): Inventory
        {
            return $this->inventory;
        }

        /** @return Player[] */
        public function getViewers(): array
        {
            return $this->inventory->getViewers();
        }
    }

    /** Un jugador cierra un inventario. */
    class InventoryCloseEvent extends InventoryEvent
    {
        public function __construct(Inventory $inventory, private Player $who)
        {
            parent::__construct($inventory);
        }

        public function getPlayer(): Player
        {
            return $this->who;
        }
    }

    /** Un jugador abre un inventario. */
    class InventoryOpenEvent extends InventoryEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Inventory $inventory, private Player $who)
        {
            parent::__construct($inventory);
        }

        public function getPlayer(): Player
        {
            return $this->who;
        }
    }

    /**
     * Se ha fabricado un item con la mesa de crafteo.
     *
     * `CraftingTransaction` todavía no está portado (scope inventory/): el
     * type hint se conserva y solo se resuelve al instanciar el evento.
     */
    class CraftItemEvent extends Event implements Cancellable
    {
        use CancellableTrait;

        /**
         * @param Item[] $inputs
         * @param Item[] $outputs
         */
        public function __construct(
            private CraftingTransaction $transaction,
            private CraftingRecipe $recipe,
            private int $repetitions,
            private array $inputs,
            private array $outputs
        ) {
        }

        public function getTransaction(): CraftingTransaction
        {
            return $this->transaction;
        }

        public function getRecipe(): CraftingRecipe
        {
            return $this->recipe;
        }

        public function getRepetitions(): int
        {
            return $this->repetitions;
        }

        /** @return Item[] */
        public function getInputs(): array
        {
            return EventGuards::cloneObjects($this->inputs);
        }

        /** @return Item[] */
        public function getOutputs(): array
        {
            return EventGuards::cloneObjects($this->outputs);
        }

        public function getPlayer(): Player
        {
            return $this->transaction->getSource();
        }
    }

    /** Se va a consumir combustible en un horno. */
    class FurnaceBurnEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        private bool $burning = true;

        public function __construct(
            private Furnace $furnace,
            private Item $fuel,
            private int $burnTime
        ) {
            parent::__construct($furnace->getBlock());
        }

        public function getFurnace(): Furnace
        {
            return $this->furnace;
        }

        public function getFuel(): Item
        {
            return $this->fuel;
        }

        public function getBurnTime(): int
        {
            return $this->burnTime;
        }

        public function setBurnTime(int $burnTime): void
        {
            $this->burnTime = $burnTime;
        }

        public function isBurning(): bool
        {
            return $this->burning;
        }

        public function setBurning(bool $burning): void
        {
            $this->burning = $burning;
        }
    }

    /** Se ha fundido un item en un horno. */
    class FurnaceSmeltEvent extends BlockEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            private Furnace $furnace,
            private Item $source,
            private Item $result
        ) {
            parent::__construct($furnace->getBlock());
            $this->source = clone $source;
            $this->source->setCount(1);
        }

        public function getFurnace(): Furnace
        {
            return $this->furnace;
        }

        public function getSource(): Item
        {
            return $this->source;
        }

        public function getResult(): Item
        {
            return $this->result;
        }

        public function setResult(Item $result): void
        {
            $this->result = $result;
        }
    }

    /**
     * Transacción de inventario (mover, soltar, craftear...).
     *
     * `InventoryTransaction` todavía no está portado (scope inventory/).
     */
    class InventoryTransactionEvent extends Event implements Cancellable
    {
        use CancellableTrait;

        public function __construct(private InventoryTransaction $transaction)
        {
        }

        public function getTransaction(): InventoryTransaction
        {
            return $this->transaction;
        }
    }
}

namespace pocketmine\event\server {

    use pocketmine\event\Cancellable;
    use pocketmine\event\CancellableTrait;
    use pocketmine\event\Event;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\network\NetworkInterface;
    use pocketmine\network\query\QueryInfo;
    use pocketmine\updater\UpdateChecker;

    /** Base de los eventos del servidor (sin mundo ni entidad implicados). */
    abstract class ServerEvent extends Event
    {
    }

    /**
     * Un paquete de red no se ha podido decodificar.
     *
     * `NetworkSession` todavía no está portado (scope network/mcpe).
     */
    class DataPacketDecodeEvent extends ServerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            private NetworkSession $origin,
            private int $packetId,
            private string $packetBuffer
        ) {
        }

        public function getOrigin(): NetworkSession
        {
            return $this->origin;
        }

        public function getPacketId(): int
        {
            return $this->packetId;
        }

        public function getPacketBuffer(): string
        {
            return $this->packetBuffer;
        }
    }

    /** El servidor se queda sin memoria. */
    class LowMemoryEvent extends ServerEvent
    {
        public function __construct(
            private int $memory,
            private int $memoryLimit,
            private bool $isGlobal = false,
            private int $triggerCount = 0
        ) {
        }

        public function getMemory(): int
        {
            return $this->memory;
        }

        public function getMemoryLimit(): int
        {
            return $this->memoryLimit;
        }

        public function getTriggerCount(): int
        {
            return $this->triggerCount;
        }

        public function isGlobal(): bool
        {
            return $this->isGlobal;
        }

        /**
         * Memoria liberada desde que se disparó el evento.
         *
         * DEGRADACIÓN: `pocketmine\utils\Process::getAdvancedMemoryUsage()`
         * no está portado; se usa la memoria real/actual del proceso PHP como
         * aproximación (real para el chequeo global, actual para el por-hilo).
         */
        public function getMemoryFreed(): int
        {
            $usage = $this->isGlobal ? memory_get_usage(true) : memory_get_usage();
            return $this->memory - $usage;
        }
    }

    /**
     * Base de los eventos de interfaces de red.
     *
     * `NetworkInterface` todavía no está portado (scope network/core).
     */
    class NetworkInterfaceEvent extends ServerEvent
    {
        public function __construct(protected NetworkInterface $interface)
        {
        }

        public function getInterface(): NetworkInterface
        {
            return $this->interface;
        }
    }

    /** Se registra una interfaz de red (puede cancelarse para no hacerlo). */
    class NetworkInterfaceRegisterEvent extends NetworkInterfaceEvent implements Cancellable
    {
        use CancellableTrait;
    }

    /** Se desregistra una interfaz de red. */
    class NetworkInterfaceUnregisterEvent extends NetworkInterfaceEvent
    {
    }

    /** Se van a regenerar los datos de la consulta (query). */
    class QueryRegenerateEvent extends ServerEvent
    {
        public function __construct(private QueryInfo $queryInfo)
        {
        }

        public function getQueryInfo(): QueryInfo
        {
            return $this->queryInfo;
        }
    }

    /** Hay una actualización disponible. */
    class UpdateNotifyEvent extends ServerEvent
    {
        public function __construct(private UpdateChecker $updater)
        {
        }

        public function getUpdater(): UpdateChecker
        {
            return $this->updater;
        }
    }
}

namespace pocketmine\event\world {

    use pocketmine\world\World;

    /** Cambia el nombre visible de un mundo. */
    final class WorldDisplayNameChangeEvent extends WorldEvent
    {
        public function __construct(
            World $world,
            private string $oldName,
            private string $newName
        ) {
            parent::__construct($world);
        }

        public function getOldName(): string
        {
            return $this->oldName;
        }

        public function getNewName(): string
        {
            return $this->newName;
        }
    }
}

namespace pocketmine\event\player {

    use pocketmine\block\Block;
    use pocketmine\block\inventory\EnchantInventory;
    use pocketmine\entity\Entity;
    use pocketmine\entity\Human;
    use pocketmine\entity\Skin;
    use pocketmine\event\Cancellable;
    use pocketmine\event\CancellableTrait;
    use pocketmine\event\entity\EntityEvent;
    use pocketmine\event\Event;
    use pocketmine\event\EventGuards;
    use pocketmine\inventory\transaction\EnchantingTransaction;
    use pocketmine\item\enchantment\EnchantingOption;
    use pocketmine\item\Item;
    use pocketmine\item\WritableBookBase;
    use pocketmine\lang\Translatable;
    use pocketmine\math\Vector3;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\network\TransportIdentityKey;
    use pocketmine\player\GameMode;
    use pocketmine\player\Player;
    use pocketmine\player\PlayerInfo;
    use pocketmine\resourcepacks\ResourcePack;

    /**
     * Mensajes que se muestran al expulsar a un jugador. Las clases que lo
     * usan declaran `$disconnectReason` y `$disconnectScreenMessage`.
     */
    trait PlayerDisconnectEventTrait
    {
        public function setDisconnectReason(Translatable|string $disconnectReason): void
        {
            $this->disconnectReason = $disconnectReason;
        }

        public function getDisconnectReason(): Translatable|string
        {
            return $this->disconnectReason;
        }

        public function setDisconnectScreenMessage(Translatable|string|null $disconnectScreenMessage): void
        {
            $this->disconnectScreenMessage = $disconnectScreenMessage;
        }

        public function getDisconnectScreenMessage(): Translatable|string|null
        {
            return $this->disconnectScreenMessage ?? $this->disconnectReason;
        }
    }

    /** Un jugador se mete en la cama. */
    class PlayerBedEnterEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, private Block $bed)
        {
            $this->player = $player;
        }

        public function getBed(): Block
        {
            return $this->bed;
        }
    }

    /** Un jugador se levanta de la cama. */
    class PlayerBedLeaveEvent extends PlayerEvent
    {
        public function __construct(Player $player, private Block $bed)
        {
            $this->player = $player;
        }

        public function getBed(): Block
        {
            return $this->bed;
        }
    }

    /** Un jugador elige un bloque (pick block). */
    class PlayerBlockPickEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Player $player,
            private Block $blockClicked,
            private Item $resultItem
        ) {
            $this->player = $player;
        }

        public function getBlock(): Block
        {
            return $this->blockClicked;
        }

        public function getResultItem(): Item
        {
            return $this->resultItem;
        }
    }

    /** Base de los eventos de cubo (llenar/vaciar). */
    abstract class PlayerBucketEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Player $who,
            private Block $blockClicked,
            private int $blockFace,
            private Item $bucket,
            private Item $itemInHand
        ) {
            $this->player = $who;
        }

        public function getBucket(): Item
        {
            return $this->bucket;
        }

        public function getItem(): Item
        {
            return $this->itemInHand;
        }

        public function setItem(Item $item): void
        {
            $this->itemInHand = $item;
        }

        public function getBlockClicked(): Block
        {
            return $this->blockClicked;
        }

        public function getBlockFace(): int
        {
            return $this->blockFace;
        }
    }

    /** Un jugador vacía un cubo. */
    class PlayerBucketEmptyEvent extends PlayerBucketEvent
    {
    }

    /** Un jugador llena un cubo. */
    class PlayerBucketFillEvent extends PlayerBucketEvent
    {
    }

    /** Un jugador cambia de skin. */
    class PlayerChangeSkinEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, private Skin $oldSkin, private Skin $newSkin)
        {
            $this->player = $player;
        }

        public function getOldSkin(): Skin
        {
            return $this->oldSkin;
        }

        public function getNewSkin(): Skin
        {
            return $this->newSkin;
        }

        public function setNewSkin(Skin $skin): void
        {
            $this->newSkin = $skin;
        }
    }

    /**
     * Se va a crear un `Player` para una sesión que entra.
     *
     * Permite a los plugins sustituir la clase base y la clase final del
     * jugador. `NetworkSession` todavía no está portado (scope network/mcpe).
     */
    class PlayerCreationEvent extends Event
    {
        private string $baseClass = Player::class;

        private string $playerClass = Player::class;

        public function __construct(private NetworkSession $session)
        {
        }

        public function getNetworkSession(): NetworkSession
        {
            return $this->session;
        }

        public function getAddress(): string
        {
            return $this->session->getIp();
        }

        public function getPort(): int
        {
            return $this->session->getPort();
        }

        public function getBaseClass(): string
        {
            return $this->baseClass;
        }

        public function setBaseClass(string $class): void
        {
            if (!is_a($class, $this->baseClass, true)) {
                throw new \RuntimeException('Base class ' . $class . ' must extend ' . $this->baseClass);
            }
            $this->baseClass = $class;
        }

        public function getPlayerClass(): string
        {
            return $this->playerClass;
        }

        public function setPlayerClass(string $class): void
        {
            EventGuards::testValidInstance($class, $this->baseClass);
            $this->playerClass = $class;
        }
    }

    /** Cambia el nombre visible de un jugador. */
    class PlayerDisplayNameChangeEvent extends PlayerEvent
    {
        public function __construct(Player $player, private string $oldName, private string $newName)
        {
            $this->player = $player;
        }

        public function getOldName(): string
        {
            return $this->oldName;
        }

        public function getNewName(): string
        {
            return $this->newName;
        }
    }

    /** Un jugador suelta un item. */
    class PlayerDropItemEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, private Item $drop)
        {
            $this->player = $player;
        }

        public function getItem(): Item
        {
            return $this->drop;
        }
    }

    /**
     * Otra sesión intenta entrar con el mismo jugador.
     *
     * `NetworkSession` todavía no está portado (scope network/mcpe).
     */
    class PlayerDuplicateLoginEvent extends Event implements Cancellable
    {
        use CancellableTrait;
        use PlayerDisconnectEventTrait;

        public function __construct(
            private NetworkSession $connectingSession,
            private NetworkSession $existingSession,
            private Translatable|string $disconnectReason,
            private Translatable|string|null $disconnectScreenMessage
        ) {
        }

        public function getConnectingSession(): NetworkSession
        {
            return $this->connectingSession;
        }

        public function getExistingSession(): NetworkSession
        {
            return $this->existingSession;
        }
    }

    /** Un jugador edita un libro. */
    class PlayerEditBookEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public const ACTION_REPLACE_PAGE = 0;
        public const ACTION_ADD_PAGE = 1;
        public const ACTION_DELETE_PAGE = 2;
        public const ACTION_SWAP_PAGES = 3;
        public const ACTION_SIGN_BOOK = 4;

        public function __construct(
            Player $player,
            private WritableBookBase $oldBook,
            private WritableBookBase $newBook,
            private int $action,
            private array $modifiedPages
        ) {
            $this->player = $player;
        }

        public function getAction(): int
        {
            return $this->action;
        }

        public function getOldBook(): WritableBookBase
        {
            return $this->oldBook;
        }

        public function getNewBook(): WritableBookBase
        {
            return $this->newBook;
        }

        public function setNewBook(WritableBookBase $book): void
        {
            $this->newBook = $book;
        }

        public function getModifiedPages(): array
        {
            return $this->modifiedPages;
        }
    }

    /** Un jugador hace un emote. */
    class PlayerEmoteEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, private string $emoteId)
        {
            $this->player = $player;
        }

        public function getEmoteId(): string
        {
            return $this->emoteId;
        }

        public function setEmoteId(string $emoteId): void
        {
            $this->emoteId = $emoteId;
        }
    }

    /** Se han pedido las opciones de la mesa de encantamientos. */
    class PlayerEnchantingOptionsRequestEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        /** @param EnchantingOption[] $options */
        public function __construct(
            Player $player,
            private readonly EnchantInventory $inventory,
            private array $options
        ) {
            $this->player = $player;
        }

        public function getInventory(): EnchantInventory
        {
            return $this->inventory;
        }

        /** @return EnchantingOption[] */
        public function getOptions(): array
        {
            return $this->options;
        }

        /** @param EnchantingOption[] $options */
        public function setOptions(array $options): void
        {
            EventGuards::validateArrayValueType($options, static function (EnchantingOption $option): void {
            });
            if (($optionCount = count($options)) > 3) {
                throw new \LogicException('The maximum number of options for an enchanting table is 3, but ' . $optionCount . ' have been passed');
            }
            $this->options = $options;
        }
    }

    /** Un jugador elige una entidad (pick entity). */
    class PlayerEntityPickEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Player $player,
            private Entity $entityClicked,
            private Item $resultItem
        ) {
            $this->player = $player;
        }

        public function getEntity(): Entity
        {
            return $this->entityClicked;
        }

        public function getResultItem(): Item
        {
            return $this->resultItem;
        }
    }

    /**
     * Un humano (jugador) se cansa.
     *
     * `getPlayer()` devuelve `Human` como en PM5; el valor real suele ser un
     * `Player`.
     */
    class PlayerExhaustEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public const CAUSE_ATTACK = 1;
        public const CAUSE_DAMAGE = 2;
        public const CAUSE_MINING = 3;
        public const CAUSE_HEALTH_REGEN = 4;
        public const CAUSE_POTION = 5;
        public const CAUSE_WALKING = 6;
        public const CAUSE_SPRINTING = 7;
        public const CAUSE_SWIMMING = 8;
        public const CAUSE_JUMPING = 9;
        public const CAUSE_SPRINT_JUMPING = 10;
        public const CAUSE_CUSTOM = 11;

        public function __construct(
            protected Human $human,
            private float $amount,
            private int $cause
        ) {
            parent::__construct($human);
        }

        public function getPlayer(): Human
        {
            return $this->human;
        }

        public function getAmount(): float
        {
            return $this->amount;
        }

        public function setAmount(float $amount): void
        {
            $this->amount = $amount;
        }

        public function getCause(): int
        {
            return $this->cause;
        }
    }

    /** Cambio de nivel/progreso de experiencia. */
    class PlayerExperienceChangeEvent extends EntityEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Human $player,
            private int $oldLevel,
            private float $oldProgress,
            private ?int $newLevel,
            private ?float $newProgress
        ) {
            parent::__construct($player);
        }

        public function getOldLevel(): int
        {
            return $this->oldLevel;
        }

        public function getOldProgress(): float
        {
            return $this->oldProgress;
        }

        public function getNewLevel(): ?int
        {
            return $this->newLevel;
        }

        public function getNewProgress(): ?float
        {
            return $this->newProgress;
        }

        public function setNewLevel(?int $newLevel): void
        {
            $this->newLevel = $newLevel;
        }

        public function setNewProgress(?float $newProgress): void
        {
            // PM5 compara directamente contra 0.0/1.0; con null la comparación
            // coerciona a 0 y no lanza, así que se replica ese comportamiento
            // de forma explícita.
            if ($newProgress !== null && ($newProgress < 0.0 || $newProgress > 1.0)) {
                throw new \InvalidArgumentException('XP progress must be in range 0-1');
            }
            $this->newProgress = $newProgress;
        }
    }

    /** Un jugador cambia de modo de juego. */
    class PlayerGameModeChangeEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, protected GameMode $newGamemode)
        {
            $this->player = $player;
        }

        public function getNewGamemode(): GameMode
        {
            return $this->newGamemode;
        }
    }

    /**
     * Verificación de identidad de un cliente.
     *
     * `NetworkSession`, `PlayerInfo` y `TransportIdentityKey` todavía no están
     * portados (scopes network/mcpe, player y network/core).
     */
    class PlayerIdentityVerifyEvent extends Event implements Cancellable
    {
        use CancellableTrait;
        use PlayerDisconnectEventTrait;

        public function __construct(
            private NetworkSession $session,
            private PlayerInfo $playerInfo,
            private bool $authenticated,
            private bool $authRequired,
            private string $clientPublicKey,
            private ?TransportIdentityKey $transportIdentityKey,
            private Translatable|string $disconnectReason,
            private Translatable|string|null $disconnectScreenMessage
        ) {
        }

        public function getSession(): NetworkSession
        {
            return $this->session;
        }

        public function getPlayerInfo(): PlayerInfo
        {
            return $this->playerInfo;
        }

        public function isAuthenticated(): bool
        {
            return $this->authenticated;
        }

        public function isAuthRequired(): bool
        {
            return $this->authRequired;
        }

        public function getClientPublicKey(): string
        {
            return $this->clientPublicKey;
        }

        public function getTransportIdentityKey(): ?TransportIdentityKey
        {
            return $this->transportIdentityKey;
        }
    }

    /** Un jugador consume un item. */
    class PlayerItemConsumeEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        /** @param Item[] $residue */
        public function __construct(Player $player, private Item $item, private array $residue = [])
        {
            $this->player = $player;
        }

        public function getItem(): Item
        {
            return clone $this->item;
        }

        /** @return Item[] */
        public function getResidue(): array
        {
            return EventGuards::cloneObjects($this->residue);
        }

        /** @param Item[] $items */
        public function setResidue(array $items): void
        {
            EventGuards::validateArrayValueType($items, static function (Item $item): void {
            });
            $this->residue = EventGuards::cloneObjects($items);
        }
    }

    /**
     * Se va a encantar un item.
     *
     * `EnchantingTransaction` todavía no está portado (scope inventory/).
     */
    class PlayerItemEnchantEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Player $player,
            private readonly EnchantingTransaction $transaction,
            private readonly EnchantingOption $option,
            private readonly Item $inputItem,
            private readonly Item $outputItem,
            private readonly int $cost
        ) {
            $this->player = $player;
        }

        public function getTransaction(): EnchantingTransaction
        {
            return $this->transaction;
        }

        public function getOption(): EnchantingOption
        {
            return $this->option;
        }

        public function getInputItem(): Item
        {
            return clone $this->inputItem;
        }

        public function getOutputItem(): Item
        {
            return clone $this->outputItem;
        }

        public function getCost(): int
        {
            return $this->cost;
        }
    }

    /** Un jugador cambia el item de la mano. */
    class PlayerItemHeldEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, private Item $item, private int $hotbarSlot)
        {
            $this->player = $player;
        }

        public function getSlot(): int
        {
            return $this->hotbarSlot;
        }

        public function getItem(): Item
        {
            return clone $this->item;
        }
    }

    /** Un jugador usa un item. */
    class PlayerItemUseEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, private Item $item, private Vector3 $directionVector)
        {
            $this->player = $player;
        }

        public function getItem(): Item
        {
            return clone $this->item;
        }

        public function getDirectionVector(): Vector3
        {
            return $this->directionVector;
        }
    }
}

namespace pocketmine\event\player {

    use pocketmine\block\Block;
    use pocketmine\event\Cancellable;
    use pocketmine\event\CancellableTrait;
    use pocketmine\event\Event;
    use pocketmine\lang\Translatable;
    use pocketmine\network\mcpe\NetworkSession;
    use pocketmine\player\Player;
    use pocketmine\player\PlayerInfo;
    use pocketmine\resourcepacks\ResourcePack;

    /** Un jugador salta. */
    class PlayerJumpEvent extends PlayerEvent
    {
        public function __construct(Player $player)
        {
            $this->player = $player;
        }
    }

    /** Un jugador es expulsado del servidor. */
    class PlayerKickEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;
        use PlayerDisconnectEventTrait;

        public function __construct(
            Player $player,
            protected Translatable|string $disconnectReason,
            protected Translatable|string $quitMessage,
            protected Translatable|string|null $disconnectScreenMessage
        ) {
            $this->player = $player;
        }

        public function setQuitMessage(Translatable|string $quitMessage): void
        {
            $this->quitMessage = $quitMessage;
        }

        public function getQuitMessage(): Translatable|string
        {
            return $this->quitMessage;
        }
    }

    /** Un jugador entra al servidor (o es rechazado). */
    class PlayerLoginEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, protected Translatable|string $kickMessage)
        {
            $this->player = $player;
        }

        public function setKickMessage(Translatable|string $kickMessage): void
        {
            $this->kickMessage = $kickMessage;
        }

        public function getKickMessage(): Translatable|string
        {
            return $this->kickMessage;
        }
    }

    /** Un jugador golpea al aire. */
    class PlayerMissSwingEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player)
        {
            $this->player = $player;
        }
    }

    /**
     * Un jugador se está conectando, antes de crear el `Player`.
     *
     * Los flags de expulsión se acumulan y el motivo final se elige por
     * prioridad (`KICK_FLAG_PRIORITY`), igual que en PM5. `PlayerInfo`
     * todavía no está portado (scope player/).
     */
    class PlayerPreLoginEvent extends Event
    {
        public const KICK_FLAG_PLUGIN = 0;
        public const KICK_FLAG_SERVER_FULL = 1;
        public const KICK_FLAG_SERVER_WHITELISTED = 2;
        public const KICK_FLAG_BANNED = 3;
        public const KICK_FLAG_PRIORITY = [
            self::KICK_FLAG_PLUGIN,
            self::KICK_FLAG_SERVER_FULL,
            self::KICK_FLAG_SERVER_WHITELISTED,
            self::KICK_FLAG_BANNED
        ];

        /** @var array<int, Translatable|string> */
        protected array $disconnectReasons = [];

        /** @var array<int, Translatable|string> */
        protected array $disconnectScreenMessages = [];

        public function __construct(
            private PlayerInfo $playerInfo,
            private string $ip,
            private int $port,
            protected bool $authRequired
        ) {
        }

        public function getPlayerInfo(): PlayerInfo
        {
            return $this->playerInfo;
        }

        public function getIp(): string
        {
            return $this->ip;
        }

        public function getPort(): int
        {
            return $this->port;
        }

        public function isAuthRequired(): bool
        {
            return $this->authRequired;
        }

        public function setAuthRequired(bool $v): void
        {
            $this->authRequired = $v;
        }

        /** @return int[] */
        public function getKickFlags(): array
        {
            return array_keys($this->disconnectReasons);
        }

        public function isKickFlagSet(int $flag): bool
        {
            return isset($this->disconnectReasons[$flag]);
        }

        public function setKickFlag(
            int $flag,
            Translatable|string $disconnectReason,
            Translatable|string|null $disconnectScreenMessage = null
        ): void {
            $this->disconnectReasons[$flag] = $disconnectReason;
            $this->disconnectScreenMessages[$flag] = $disconnectScreenMessage ?? $disconnectReason;
        }

        public function clearKickFlag(int $flag): void
        {
            unset($this->disconnectReasons[$flag], $this->disconnectScreenMessages[$flag]);
        }

        public function clearAllKickFlags(): void
        {
            $this->disconnectReasons = [];
            $this->disconnectScreenMessages = [];
        }

        public function isAllowed(): bool
        {
            return count($this->disconnectReasons) === 0;
        }

        public function getDisconnectReason(int $flag): Translatable|string|null
        {
            return $this->disconnectReasons[$flag] ?? null;
        }

        public function getDisconnectScreenMessage(int $flag): Translatable|string|null
        {
            return $this->disconnectScreenMessages[$flag] ?? null;
        }

        public function getFinalDisconnectReason(): Translatable|string
        {
            foreach (self::KICK_FLAG_PRIORITY as $p) {
                if (isset($this->disconnectReasons[$p])) {
                    return $this->disconnectReasons[$p];
                }
            }
            return '';
        }

        public function getFinalDisconnectScreenMessage(): Translatable|string
        {
            foreach (self::KICK_FLAG_PRIORITY as $p) {
                if (isset($this->disconnectScreenMessages[$p])) {
                    return $this->disconnectScreenMessages[$p];
                }
            }
            return '';
        }
    }

    /**
     * Se van a ofrecer resource packs a un jugador.
     *
     * `PlayerInfo` y `ResourcePack` todavía no están portados (scopes player/
     * e infra/).
     */
    class PlayerResourcePackOfferEvent extends Event
    {
        /**
         * @param ResourcePack[] $resourcePacks
         * @param array<string, string> $encryptionKeys
         */
        public function __construct(
            private readonly PlayerInfo $playerInfo,
            private array $resourcePacks,
            private array $encryptionKeys,
            private bool $mustAccept
        ) {
        }

        public function getPlayerInfo(): PlayerInfo
        {
            return $this->playerInfo;
        }

        public function addResourcePack(ResourcePack $entry, ?string $encryptionKey = null): void
        {
            array_unshift($this->resourcePacks, $entry);
            if ($encryptionKey !== null) {
                $this->encryptionKeys[$entry->getPackId()] = $encryptionKey;
            }
        }

        /**
         * @param ResourcePack[] $resourcePacks
         * @param array<string, string> $encryptionKeys
         */
        public function setResourcePacks(array $resourcePacks, array $encryptionKeys): void
        {
            $this->resourcePacks = $resourcePacks;
            $this->encryptionKeys = $encryptionKeys;
        }

        /** @return ResourcePack[] */
        public function getResourcePacks(): array
        {
            return $this->resourcePacks;
        }

        /** @return array<string, string> */
        public function getEncryptionKeys(): array
        {
            return $this->encryptionKeys;
        }

        public function setMustAccept(bool $mustAccept): void
        {
            $this->mustAccept = $mustAccept;
        }

        public function mustAccept(): bool
        {
            return $this->mustAccept;
        }
    }

    /** Un jugador usa (o rompe) un ancla de respawn. */
    class PlayerRespawnAnchorUseEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public const ACTION_EXPLODE = 0;
        public const ACTION_SET_SPAWN = 1;

        public function __construct(
            Player $player,
            protected Block $block,
            private int $action = self::ACTION_EXPLODE
        ) {
            $this->player = $player;
        }

        public function getBlock(): Block
        {
            return $this->block;
        }

        public function getAction(): int
        {
            return $this->action;
        }

        public function setAction(int $action): void
        {
            $this->action = $action;
        }
    }

    /** Un jugador empieza/deja de volar. */
    class PlayerToggleFlightEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, protected bool $isFlying)
        {
            $this->player = $player;
        }

        public function isFlying(): bool
        {
            return $this->isFlying;
        }
    }

    /** Un jugador empieza/deja de planear con elytra. */
    class PlayerToggleGlideEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, protected bool $isGliding)
        {
            $this->player = $player;
        }

        public function isGliding(): bool
        {
            return $this->isGliding;
        }
    }

    /** Un jugador empieza/deja de esprintar. */
    class PlayerToggleSprintEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, protected bool $isSprinting)
        {
            $this->player = $player;
        }

        public function isSprinting(): bool
        {
            return $this->isSprinting;
        }
    }

    /** Un jugador empieza/deja de nadar. */
    class PlayerToggleSwimEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(Player $player, protected bool $isSwimming)
        {
            $this->player = $player;
        }

        public function isSwimming(): bool
        {
            return $this->isSwimming;
        }
    }

    /** Un jugador es transferido a otro servidor. */
    class PlayerTransferEvent extends PlayerEvent implements Cancellable
    {
        use CancellableTrait;

        public function __construct(
            Player $player,
            protected string $address,
            protected int $port,
            protected Translatable|string $message
        ) {
            $this->player = $player;
        }

        public function getAddress(): string
        {
            return $this->address;
        }

        public function setAddress(string $address): void
        {
            $this->address = $address;
        }

        public function getPort(): int
        {
            return $this->port;
        }

        public function setPort(int $port): void
        {
            $this->port = $port;
        }

        public function getMessage(): Translatable|string
        {
            return $this->message;
        }

        public function setMessage(Translatable|string $message): void
        {
            $this->message = $message;
        }
    }

    /** Cambia la distancia de visión de un jugador. */
    class PlayerViewDistanceChangeEvent extends PlayerEvent
    {
        public function __construct(
            Player $player,
            protected int $oldDistance,
            protected int $newDistance
        ) {
            $this->player = $player;
        }

        public function getNewDistance(): int
        {
            return $this->newDistance;
        }

        public function getOldDistance(): int
        {
            return $this->oldDistance;
        }
    }
}
