<?php

declare(strict_types=1);

/*
 * Inventario y transacciones de PM5 (`pocketmine\inventory\*`) - puerto de
 * paridad para el bridge PHP de pocketmine-rust.
 *
 * 24 tipos portados desde `target/axolotl-pm/src/inventory`:
 * - Listeners y validadores: InventoryListener, CallbackInventoryListener,
 *   SlotValidatedInventory, SlotValidator, CallbackSlotValidator.
 * - Creativo y JSON: CreativeGroup, CreativeInventoryEntry, CreativeGroupData.
 * - Inventarios de jugador: PlayerCraftingInventory, PlayerCursorInventory,
 *   PlayerOffHandInventory.
 * - Transacciones y acciones: TransactionException,
 *   TransactionCancelledException, TransactionValidationException,
 *   InventoryAction, SlotChangeAction, CreateItemAction, DestroyItemAction,
 *   DropItemAction, InventoryTransaction, CraftingTransaction,
 *   EnchantingTransaction, TransactionBuilderInventory, TransactionBuilder.
 *
 * Reglas del puerto:
 * - Solo se declaran los 24 tipos del brief `inventory.md`.
 * - Los padres, interfaces y tipos externos (`Inventory`, `BaseInventory`,
 *   `SimpleInventory`, `TemporaryInventory`, `CraftingGrid`, `Player`, etc.)
 *   se referencian mediante `use` o `\FQCN`.
 * - Las limitaciones del bridge se documentan con `DEGRADACION:`.
 */

namespace pocketmine\inventory\transaction {

    /**
     * Se lanza cuando una transacción de inventario falla por cualquier motivo.
     */
    abstract class TransactionException extends \RuntimeException
    {
    }

    /**
     * Se lanza cuando una transacción es válida pero fue cancelada por un
     * evento o por la pre-ejecución de una de sus acciones.
     */
    final class TransactionCancelledException extends TransactionException
    {
    }

    /**
     * Se lanza cuando una transacción no cumple sus precondiciones (por ejemplo,
     * no balancea o un slot no coincide con el ítem esperado).
     */
    class TransactionValidationException extends TransactionException
    {
    }
}

namespace pocketmine\inventory\transaction\action\validator {

    use pocketmine\inventory\Inventory;
    use pocketmine\inventory\transaction\TransactionValidationException;
    use pocketmine\item\Item;

    /**
     * Valida la colocación de un ítem en un slot concreto de un inventario.
     */
    interface SlotValidator
    {
        /**
         * Devuelve null si la colocación es válida, o TransactionValidationException
         * si no se permite.
         */
        public function validate(Inventory $inventory, Item $item, int $slot): ?TransactionValidationException;
    }

    /**
     * Validador de slot basado en un Closure.
     */
    class CallbackSlotValidator implements SlotValidator
    {
        /**
         * @phpstan-param \Closure(Inventory, Item, int) : ?TransactionValidationException $validate
         */
        public function __construct(
            private \Closure $validate
        ) {
            if (\method_exists(\pocketmine\utils\Utils::class, 'validateCallableSignature')) {
                \pocketmine\utils\Utils::validateCallableSignature(
                    function (Inventory $inventory, Item $item, int $slot): ?TransactionValidationException {
                        return null;
                    },
                    $validate
                );
            } else {
                // DEGRADACION: `Utils::validateCallableSignature()` no está portado en `text.php`;
                // se comprueba al menos la aridad mínima requerida con ReflectionFunction.
                $rf = new \ReflectionFunction($validate);
                if ($rf->getNumberOfRequiredParameters() > 3) {
                    throw new \TypeError('CallbackSlotValidator closure requires more than 3 parameters');
                }
            }
        }

        public function validate(Inventory $inventory, Item $item, int $slot): ?TransactionValidationException
        {
            return ($this->validate)($inventory, $item, $slot);
        }
    }
}

namespace pocketmine\inventory {

    use pocketmine\crafting\CraftingGrid;
    use pocketmine\entity\Human;
    use pocketmine\inventory\transaction\action\validator\SlotValidator;
    use pocketmine\item\Item;
    use pocketmine\item\VanillaItems;
    use pocketmine\lang\Translatable;
    use pocketmine\player\Player;
    use pocketmine\utils\ObjectSet;
    use pocketmine\utils\Utils;

    /**
     * Interfaz para recibir notificaciones cuando cambian los slots o el
     * contenido de un inventario.
     */
    interface InventoryListener
    {
        public function onSlotChange(Inventory $inventory, int $slot, Item $oldItem): void;

        /**
         * @param Item[] $oldContents
         */
        public function onContentChange(Inventory $inventory, array $oldContents): void;
    }

    /**
     * Listener de inventario basado en callbacks Closure.
     */
    class CallbackInventoryListener implements InventoryListener
    {
        /**
         * @phpstan-param (\Closure(Inventory, int, Item) : void)|null $onSlotChange
         * @phpstan-param (\Closure(Inventory, Item[]) : void)|null $onContentChange
         */
        public function __construct(
            private ?\Closure $onSlotChange,
            private ?\Closure $onContentChange
        ) {
            if ($onSlotChange !== null) {
                if (\method_exists(Utils::class, 'validateCallableSignature')) {
                    Utils::validateCallableSignature(function (Inventory $inventory, int $slot, Item $oldItem): void {}, $onSlotChange);
                } else {
                    // DEGRADACION: `Utils::validateCallableSignature()` no existe en el puente; se valida aridad mínima.
                    $rf = new \ReflectionFunction($onSlotChange);
                    if ($rf->getNumberOfRequiredParameters() > 3) {
                        throw new \TypeError('onSlotChange closure requires more than 3 parameters');
                    }
                }
            }
            if ($onContentChange !== null) {
                if (\method_exists(Utils::class, 'validateCallableSignature')) {
                    Utils::validateCallableSignature(function (Inventory $inventory, array $oldContents): void {}, $onContentChange);
                } else {
                    // DEGRADACION: `Utils::validateCallableSignature()` no existe en el puente; se valida aridad mínima.
                    $rf = new \ReflectionFunction($onContentChange);
                    if ($rf->getNumberOfRequiredParameters() > 2) {
                        throw new \TypeError('onContentChange closure requires more than 2 parameters');
                    }
                }
            }
        }

        /**
         * @phpstan-param \Closure(Inventory) : void $onChange
         */
        public static function onAnyChange(\Closure $onChange): self
        {
            return new self(
                static function (Inventory $inventory, int $unused, Item $unusedB) use ($onChange): void {
                    $onChange($inventory);
                },
                static function (Inventory $inventory, array $unused) use ($onChange): void {
                    $onChange($inventory);
                }
            );
        }

        public function onSlotChange(Inventory $inventory, int $slot, Item $oldItem): void
        {
            if ($this->onSlotChange !== null) {
                ($this->onSlotChange)($inventory, $slot, $oldItem);
            }
        }

        /**
         * @param Item[] $oldContents
         */
        public function onContentChange(Inventory $inventory, array $oldContents): void
        {
            if ($this->onContentChange !== null) {
                ($this->onContentChange)($inventory, $oldContents);
            }
        }
    }

    /**
     * Inventario con validadores por slot que restringen qué ítems pueden
     * colocarse durante las transacciones.
     *
     * @phpstan-type SlotValidators ObjectSet<SlotValidator>
     */
    interface SlotValidatedInventory
    {
        /**
         * @phpstan-return SlotValidators
         */
        public function getSlotValidators(): ObjectSet;
    }

    /**
     * Información de un grupo de ítems en el menú de inventario creativo.
     */
    final class CreativeGroup
    {
        /**
         * @param Translatable|string $name Tooltip mostrado al jugador
         * @param Item                $icon Ícono mostrado cuando el grupo está colapsado
         */
        public function __construct(
            private readonly Translatable|string $name,
            private readonly Item $icon
        ) {
            $nameLength = $name instanceof Translatable ? \strlen($name->getText()) : \strlen($name);
            if ($nameLength === 0) {
                throw new \InvalidArgumentException('Creative group name cannot be empty');
            }
        }

        public function getName(): Translatable|string
        {
            return $this->name;
        }

        public function getIcon(): Item
        {
            return clone $this->icon;
        }
    }

    /**
     * Entrada del inventario creativo con categoría y grupo opcional.
     */
    final class CreativeInventoryEntry
    {
        private readonly Item $item;

        /**
         * DEGRADACION: en `player.php`, `CreativeCategory` es una clase final con
         * constantes `int` en lugar de un enum de PM5, por lo que se acepta
         * `CreativeCategory|int` para compatibilidad con ambos usos.
         */
        public function __construct(
            Item $item,
            private readonly CreativeCategory|int $category,
            private readonly ?CreativeGroup $group = null
        ) {
            $this->item = clone $item;
        }

        public function getItem(): Item
        {
            return clone $this->item;
        }

        public function getCategory(): CreativeCategory|int
        {
            return $this->category;
        }

        public function getGroup(): ?CreativeGroup
        {
            return $this->group;
        }

        public function matchesItem(Item $item): bool
        {
            return $item->equals($this->item, checkDamage: true, checkCompound: false);
        }
    }

    /**
     * Cuadrícula de crafteo 2x2 personal del jugador.
     *
     * DEGRADACION: en `crafting.php`, `CraftingGrid` no extiende `SimpleInventory`
     * ni implementa `Inventory`, y no existe host call dedicado en Rust para el
     * crafting grid. Se implementa estado local PHP con métodos de inventario
     * compatibles con la firma de `CraftingGrid`.
     */
    final class PlayerCraftingInventory extends CraftingGrid implements TemporaryInventory
    {
        /** @var ObjectSet<InventoryListener>|null */
        private ?ObjectSet $listeners = null;

        public function __construct(private Player $holder)
        {
            parent::__construct(CraftingGrid::SIZE_SMALL);
            if (\class_exists(ObjectSet::class)) {
                $this->listeners = new ObjectSet();
            }
        }

        public function getHolder(): Player
        {
            return $this->holder;
        }

        public function getMaxStackSize(): int
        {
            return 64;
        }

        public function slotExists(int $slot): bool
        {
            return $slot >= 0 && $slot < $this->getSize();
        }

        public function setItem(int $index, Item $item): void
        {
            if (!$this->slotExists($index)) {
                return;
            }
            $normalized = $item->isNull() ? VanillaItems::AIR() : clone $item;
            parent::setItem($index, $normalized);
        }

        /** @return Item[] */
        public function getContents(bool $includeEmpty = false): array
        {
            $result = [];
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $item = $this->getItem($i);
                if ($includeEmpty || !$item->isNull()) {
                    $result[$i] = clone $item;
                }
            }
            return $result;
        }

        /** @param Item[] $items */
        public function setContents(array $items): void
        {
            $size = $this->getSize();
            for ($i = 0; $i < $size; ++$i) {
                if (isset($items[$i]) && $items[$i] instanceof Item) {
                    $this->setItem($i, $items[$i]);
                } else {
                    $this->clear($i);
                }
            }
        }

        public function clear(int $index): void
        {
            $this->setItem($index, VanillaItems::AIR());
        }

        public function isSlotEmpty(int $index): bool
        {
            return !$this->slotExists($index) || $this->getItem($index)->isNull();
        }

        public function contains(Item $item): bool
        {
            $count = \max(1, $item->getCount());
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $count -= $slotItem->getCount();
                    if ($count <= 0) {
                        return true;
                    }
                }
            }
            return false;
        }

        /** @return Item[] */
        public function all(Item $item): array
        {
            $slots = [];
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slots[$i] = clone $slotItem;
                }
            }
            return $slots;
        }

        public function first(Item $item, bool $exact = false): int
        {
            $count = $exact ? $item->getCount() : \max(1, $item->getCount());
            $checkTags = $exact || $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slotCount = $slotItem->getCount();
                    if ($slotCount === $count || (!$exact && $slotCount > $count)) {
                        return $i;
                    }
                }
            }
            return -1;
        }

        public function firstEmpty(): int
        {
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    return $i;
                }
            }
            return -1;
        }

        public function canAddItem(Item $item): bool
        {
            return $this->getAddableItemQuantity($item) === $item->getCount();
        }

        public function getAddableItemQuantity(Item $item): int
        {
            $count = $item->getCount();
            $maxStack = \min($this->getMaxStackSize(), $item->getMaxStackSize());
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    $count -= $maxStack;
                } else {
                    $slotItem = $this->getItem($i);
                    if ($slotItem->equals($item, true, true)) {
                        $diff = $maxStack - $slotItem->getCount();
                        if ($diff > 0) {
                            $count -= $diff;
                        }
                    }
                }
                if ($count <= 0) {
                    return $item->getCount();
                }
            }
            return $item->getCount() - $count;
        }

        /** @return Item[] */
        public function addItem(Item ...$slots): array
        {
            $leftover = [];
            foreach ($slots as $slot) {
                if ($slot->isNull()) {
                    continue;
                }
                $newItem = clone $slot;
                $maxStack = \min($this->getMaxStackSize(), $newItem->getMaxStackSize());
                $emptySlots = [];
                for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                    if ($this->isSlotEmpty($i)) {
                        $emptySlots[] = $i;
                        continue;
                    }
                    $existing = $this->getItem($i);
                    if (!$existing->equals($newItem, true, true)) {
                        continue;
                    }
                    if ($existing->getCount() < $maxStack) {
                        $amount = \min($maxStack - $existing->getCount(), $newItem->getCount());
                        if ($amount > 0) {
                            $newItem->setCount($newItem->getCount() - $amount);
                            $updated = clone $existing;
                            $updated->setCount($existing->getCount() + $amount);
                            $this->setItem($i, $updated);
                            if ($newItem->getCount() <= 0) {
                                break;
                            }
                        }
                    }
                }
                if ($newItem->getCount() > 0) {
                    foreach ($emptySlots as $slotIndex) {
                        $amount = \min($maxStack, $newItem->getCount());
                        $newItem->setCount($newItem->getCount() - $amount);
                        $placed = clone $newItem;
                        $placed->setCount($amount);
                        $this->setItem($slotIndex, $placed);
                        if ($newItem->getCount() <= 0) {
                            break;
                        }
                    }
                }
                if (!$newItem->isNull() && $newItem->getCount() > 0) {
                    $leftover[] = $newItem;
                }
            }
            return $leftover;
        }

        public function remove(Item $item): void
        {
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->getItem($i)->equals($item, true, $checkTags)) {
                    $this->clear($i);
                }
            }
        }

        /** @return Item[] */
        public function removeItem(Item ...$slots): array
        {
            $searchItems = [];
            foreach ($slots as $slot) {
                if (!$slot->isNull()) {
                    $searchItems[] = clone $slot;
                }
            }
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    continue;
                }
                foreach ($searchItems as $index => $search) {
                    $existing = $this->getItem($i);
                    if ($existing->equals($search, true, $search->hasNamedTag())) {
                        $amount = \min($existing->getCount(), $search->getCount());
                        $search->setCount($search->getCount() - $amount);
                        $updated = clone $existing;
                        $updated->setCount($existing->getCount() - $amount);
                        $this->setItem($i, $updated);
                        if ($search->getCount() <= 0) {
                            unset($searchItems[$index]);
                        }
                    }
                }
                if ($searchItems === []) {
                    break;
                }
            }
            return \array_values($searchItems);
        }

        public function swap(int $slot1, int $slot2): void
        {
            $i1 = $this->getItem($slot1);
            $i2 = $this->getItem($slot2);
            $this->setItem($slot1, $i2);
            $this->setItem($slot2, $i1);
        }

        /** @return Player[] */
        public function getViewers(): array
        {
            return [$this->holder];
        }

        /** @phpstan-return ObjectSet<InventoryListener> */
        public function getListeners(): ObjectSet
        {
            if ($this->listeners === null) {
                if (\class_exists(ObjectSet::class)) {
                    $this->listeners = new ObjectSet();
                } else {
                    throw new \RuntimeException('DEGRADACION: ObjectSet no está cargado en el runtime');
                }
            }
            return $this->listeners;
        }
    }

    /**
     * Inventario temporal de 1 slot que representa el ítem en el cursor del jugador.
     *
     * DEGRADACION: no hay host call en Rust para cursor (`player.php`:
     * `#cursor` sin host call), así que el slot se almacena en PHP puro con
     * lógica completa de `Inventory`.
     */
    class PlayerCursorInventory extends SimpleInventory implements TemporaryInventory
    {
        /** @var array<int, Player> */
        protected array $viewers = [];
        /** @var ObjectSet<InventoryListener>|null */
        private ?ObjectSet $listeners = null;

        public function __construct(
            protected Player $holder
        ) {
            parent::__construct(1);
            if (\class_exists(ObjectSet::class)) {
                $this->listeners = new ObjectSet();
            }
        }

        public function getHolder(): Player
        {
            return $this->holder;
        }

        public function slotExists(int $slot): bool
        {
            return $slot >= 0 && $slot < $this->getSize();
        }

        public function getItem(int $index): Item
        {
            if (!$this->slotExists($index)) {
                return VanillaItems::AIR();
            }
            $item = $this->slots[$index] ?? null;
            return $item instanceof Item && !$item->isNull() ? clone $item : VanillaItems::AIR();
        }

        public function setItem(int $index, mixed $item): void
        {
            if (!$this->slotExists($index)) {
                return;
            }
            if ($item === null) {
                $item = VanillaItems::AIR();
            } elseif (!$item instanceof Item) {
                throw new \TypeError('Expected Item or null, got ' . \get_debug_type($item));
            }
            $before = $this->getItem($index);
            if ($item->isNull()) {
                unset($this->slots[$index]);
            } else {
                $this->slots[$index] = clone $item;
            }
            if ($this->listeners !== null) {
                foreach ($this->listeners as $listener) {
                    $listener->onSlotChange($this, $index, $before);
                }
            }
        }

        /** @return Item[] */
        public function getContents(bool $includeEmpty = false): array
        {
            $result = [];
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $item = $this->getItem($i);
                if ($includeEmpty || !$item->isNull()) {
                    $result[$i] = $item;
                }
            }
            return $result;
        }

        /** @param Item[] $items */
        public function setContents(array $items): void
        {
            $oldContents = $this->getContents(true);
            $this->slots = [];
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if (isset($items[$i]) && $items[$i] instanceof Item && !$items[$i]->isNull()) {
                    $this->slots[$i] = clone $items[$i];
                }
            }
            if ($this->listeners !== null) {
                foreach ($this->listeners as $listener) {
                    $listener->onContentChange($this, $oldContents);
                }
            }
        }

        public function clear(int $index): void
        {
            $this->setItem($index, VanillaItems::AIR());
        }

        public function clearAll(): void
        {
            $this->setContents([]);
        }

        public function isSlotEmpty(int $index): bool
        {
            return $this->getItem($index)->isNull();
        }

        public function contains(Item $item): bool
        {
            $count = \max(1, $item->getCount());
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $count -= $slotItem->getCount();
                    if ($count <= 0) {
                        return true;
                    }
                }
            }
            return false;
        }

        /** @return Item[] */
        public function all(Item $item): array
        {
            $slots = [];
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slots[$i] = $slotItem;
                }
            }
            return $slots;
        }

        public function first(Item $item, bool $exact = false): int
        {
            $count = $exact ? $item->getCount() : \max(1, $item->getCount());
            $checkTags = $exact || $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slotCount = $slotItem->getCount();
                    if ($slotCount === $count || (!$exact && $slotCount > $count)) {
                        return $i;
                    }
                }
            }
            return -1;
        }

        public function firstEmpty(): int
        {
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    return $i;
                }
            }
            return -1;
        }

        public function canAddItem(Item $item): bool
        {
            return $this->getAddableItemQuantity($item) === $item->getCount();
        }

        public function getAddableItemQuantity(Item $item): int
        {
            $count = $item->getCount();
            $maxStack = \min($this->getMaxStackSize(), $item->getMaxStackSize());
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    $count -= $maxStack;
                } else {
                    $slotItem = $this->getItem($i);
                    if ($slotItem->equals($item, true, true)) {
                        $diff = $maxStack - $slotItem->getCount();
                        if ($diff > 0) {
                            $count -= $diff;
                        }
                    }
                }
                if ($count <= 0) {
                    return $item->getCount();
                }
            }
            return $item->getCount() - $count;
        }

        /** @return Item[] */
        public function addItem(Item ...$slots): array
        {
            $leftover = [];
            foreach ($slots as $slot) {
                if ($slot->isNull()) {
                    continue;
                }
                $newItem = clone $slot;
                $maxStack = \min($this->getMaxStackSize(), $newItem->getMaxStackSize());
                $emptySlots = [];
                for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                    if ($this->isSlotEmpty($i)) {
                        $emptySlots[] = $i;
                        continue;
                    }
                    $existing = $this->getItem($i);
                    if (!$existing->equals($newItem, true, true)) {
                        continue;
                    }
                    if ($existing->getCount() < $maxStack) {
                        $amount = \min($maxStack - $existing->getCount(), $newItem->getCount());
                        if ($amount > 0) {
                            $newItem->setCount($newItem->getCount() - $amount);
                            $existing->setCount($existing->getCount() + $amount);
                            $this->setItem($i, $existing);
                            if ($newItem->getCount() <= 0) {
                                break;
                            }
                        }
                    }
                }
                if ($newItem->getCount() > 0) {
                    foreach ($emptySlots as $slotIndex) {
                        $amount = \min($maxStack, $newItem->getCount());
                        $newItem->setCount($newItem->getCount() - $amount);
                        $placed = clone $newItem;
                        $placed->setCount($amount);
                        $this->setItem($slotIndex, $placed);
                        if ($newItem->getCount() <= 0) {
                            break;
                        }
                    }
                }
                if (!$newItem->isNull() && $newItem->getCount() > 0) {
                    $leftover[] = $newItem;
                }
            }
            return $leftover;
        }

        public function remove(Item $item): void
        {
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->getItem($i)->equals($item, true, $checkTags)) {
                    $this->clear($i);
                }
            }
        }

        /** @return Item[] */
        public function removeItem(Item ...$slots): array
        {
            $searchItems = [];
            foreach ($slots as $slot) {
                if (!$slot->isNull()) {
                    $searchItems[] = clone $slot;
                }
            }
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    continue;
                }
                foreach ($searchItems as $index => $search) {
                    $existing = $this->getItem($i);
                    if ($existing->equals($search, true, $search->hasNamedTag())) {
                        $amount = \min($existing->getCount(), $search->getCount());
                        $search->setCount($search->getCount() - $amount);
                        $existing->setCount($existing->getCount() - $amount);
                        $this->setItem($i, $existing);
                        if ($search->getCount() <= 0) {
                            unset($searchItems[$index]);
                        }
                    }
                }
                if ($searchItems === []) {
                    break;
                }
            }
            return \array_values($searchItems);
        }

        public function swap(int $slot1, int $slot2): void
        {
            $i1 = $this->getItem($slot1);
            $i2 = $this->getItem($slot2);
            $this->setItem($slot1, $i2);
            $this->setItem($slot2, $i1);
        }

        /** @return Player[] */
        public function getViewers(): array
        {
            return $this->viewers;
        }

        public function onOpen(Player $who): void
        {
            $this->viewers[\spl_object_id($who)] = $who;
        }

        public function onClose(Player $who): void
        {
            unset($this->viewers[\spl_object_id($who)]);
        }

        /** @phpstan-return ObjectSet<InventoryListener> */
        public function getListeners(): ObjectSet
        {
            if ($this->listeners === null) {
                if (\class_exists(ObjectSet::class)) {
                    $this->listeners = new ObjectSet();
                } else {
                    throw new \RuntimeException('DEGRADACION: ObjectSet no está cargado en el runtime');
                }
            }
            return $this->listeners;
        }
    }

    /**
     * Inventario de 1 slot para la mano secundaria (off-hand) de un Human.
     *
     * DEGRADACION: sin host call específico para ventana off-hand en Rust;
     * mantiene estado real PHP de 1 slot y listeners locales.
     */
    final class PlayerOffHandInventory extends SimpleInventory
    {
        private Human $holder;
        /** @var array<int, Player> */
        protected array $viewers = [];
        /** @var ObjectSet<InventoryListener>|null */
        private ?ObjectSet $listeners = null;

        public function __construct(Human $player)
        {
            $this->holder = $player;
            parent::__construct(1);
            if (\class_exists(ObjectSet::class)) {
                $this->listeners = new ObjectSet();
            }
        }

        public function getHolder(): Human
        {
            return $this->holder;
        }

        public function slotExists(int $slot): bool
        {
            return $slot >= 0 && $slot < $this->getSize();
        }

        public function getItem(int $index): Item
        {
            if (!$this->slotExists($index)) {
                return VanillaItems::AIR();
            }
            $item = $this->slots[$index] ?? null;
            return $item instanceof Item && !$item->isNull() ? clone $item : VanillaItems::AIR();
        }

        public function setItem(int $index, mixed $item): void
        {
            if (!$this->slotExists($index)) {
                return;
            }
            if ($item === null) {
                $item = VanillaItems::AIR();
            } elseif (!$item instanceof Item) {
                throw new \TypeError('Expected Item or null, got ' . \get_debug_type($item));
            }
            $before = $this->getItem($index);
            if ($item->isNull()) {
                unset($this->slots[$index]);
            } else {
                $this->slots[$index] = clone $item;
            }
            if ($this->listeners !== null) {
                foreach ($this->listeners as $listener) {
                    $listener->onSlotChange($this, $index, $before);
                }
            }
        }

        /** @return Item[] */
        public function getContents(bool $includeEmpty = false): array
        {
            $result = [];
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $item = $this->getItem($i);
                if ($includeEmpty || !$item->isNull()) {
                    $result[$i] = $item;
                }
            }
            return $result;
        }

        /** @param Item[] $items */
        public function setContents(array $items): void
        {
            $oldContents = $this->getContents(true);
            $this->slots = [];
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if (isset($items[$i]) && $items[$i] instanceof Item && !$items[$i]->isNull()) {
                    $this->slots[$i] = clone $items[$i];
                }
            }
            if ($this->listeners !== null) {
                foreach ($this->listeners as $listener) {
                    $listener->onContentChange($this, $oldContents);
                }
            }
        }

        public function clear(int $index): void
        {
            $this->setItem($index, VanillaItems::AIR());
        }

        public function clearAll(): void
        {
            $this->setContents([]);
        }

        public function isSlotEmpty(int $index): bool
        {
            return $this->getItem($index)->isNull();
        }

        public function contains(Item $item): bool
        {
            $count = \max(1, $item->getCount());
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $count -= $slotItem->getCount();
                    if ($count <= 0) {
                        return true;
                    }
                }
            }
            return false;
        }

        /** @return Item[] */
        public function all(Item $item): array
        {
            $slots = [];
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slots[$i] = $slotItem;
                }
            }
            return $slots;
        }

        public function first(Item $item, bool $exact = false): int
        {
            $count = $exact ? $item->getCount() : \max(1, $item->getCount());
            $checkTags = $exact || $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slotCount = $slotItem->getCount();
                    if ($slotCount === $count || (!$exact && $slotCount > $count)) {
                        return $i;
                    }
                }
            }
            return -1;
        }

        public function firstEmpty(): int
        {
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    return $i;
                }
            }
            return -1;
        }

        public function canAddItem(Item $item): bool
        {
            return $this->getAddableItemQuantity($item) === $item->getCount();
        }

        public function getAddableItemQuantity(Item $item): int
        {
            $count = $item->getCount();
            $maxStack = \min($this->getMaxStackSize(), $item->getMaxStackSize());
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    $count -= $maxStack;
                } else {
                    $slotItem = $this->getItem($i);
                    if ($slotItem->equals($item, true, true)) {
                        $diff = $maxStack - $slotItem->getCount();
                        if ($diff > 0) {
                            $count -= $diff;
                        }
                    }
                }
                if ($count <= 0) {
                    return $item->getCount();
                }
            }
            return $item->getCount() - $count;
        }

        /** @return Item[] */
        public function addItem(Item ...$slots): array
        {
            $leftover = [];
            foreach ($slots as $slot) {
                if ($slot->isNull()) {
                    continue;
                }
                $newItem = clone $slot;
                $maxStack = \min($this->getMaxStackSize(), $newItem->getMaxStackSize());
                $emptySlots = [];
                for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                    if ($this->isSlotEmpty($i)) {
                        $emptySlots[] = $i;
                        continue;
                    }
                    $existing = $this->getItem($i);
                    if (!$existing->equals($newItem, true, true)) {
                        continue;
                    }
                    if ($existing->getCount() < $maxStack) {
                        $amount = \min($maxStack - $existing->getCount(), $newItem->getCount());
                        if ($amount > 0) {
                            $newItem->setCount($newItem->getCount() - $amount);
                            $existing->setCount($existing->getCount() + $amount);
                            $this->setItem($i, $existing);
                            if ($newItem->getCount() <= 0) {
                                break;
                            }
                        }
                    }
                }
                if ($newItem->getCount() > 0) {
                    foreach ($emptySlots as $slotIndex) {
                        $amount = \min($maxStack, $newItem->getCount());
                        $newItem->setCount($newItem->getCount() - $amount);
                        $placed = clone $newItem;
                        $placed->setCount($amount);
                        $this->setItem($slotIndex, $placed);
                        if ($newItem->getCount() <= 0) {
                            break;
                        }
                    }
                }
                if (!$newItem->isNull() && $newItem->getCount() > 0) {
                    $leftover[] = $newItem;
                }
            }
            return $leftover;
        }

        public function remove(Item $item): void
        {
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->getItem($i)->equals($item, true, $checkTags)) {
                    $this->clear($i);
                }
            }
        }

        /** @return Item[] */
        public function removeItem(Item ...$slots): array
        {
            $searchItems = [];
            foreach ($slots as $slot) {
                if (!$slot->isNull()) {
                    $searchItems[] = clone $slot;
                }
            }
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    continue;
                }
                foreach ($searchItems as $index => $search) {
                    $existing = $this->getItem($i);
                    if ($existing->equals($search, true, $search->hasNamedTag())) {
                        $amount = \min($existing->getCount(), $search->getCount());
                        $search->setCount($search->getCount() - $amount);
                        $existing->setCount($existing->getCount() - $amount);
                        $this->setItem($i, $existing);
                        if ($search->getCount() <= 0) {
                            unset($searchItems[$index]);
                        }
                    }
                }
                if ($searchItems === []) {
                    break;
                }
            }
            return \array_values($searchItems);
        }

        public function swap(int $slot1, int $slot2): void
        {
            $i1 = $this->getItem($slot1);
            $i2 = $this->getItem($slot2);
            $this->setItem($slot1, $i2);
            $this->setItem($slot2, $i1);
        }

        /** @return Player[] */
        public function getViewers(): array
        {
            return $this->viewers;
        }

        public function onOpen(Player $who): void
        {
            $this->viewers[\spl_object_id($who)] = $who;
        }

        public function onClose(Player $who): void
        {
            unset($this->viewers[\spl_object_id($who)]);
        }

        /** @phpstan-return ObjectSet<InventoryListener> */
        public function getListeners(): ObjectSet
        {
            if ($this->listeners === null) {
                if (\class_exists(ObjectSet::class)) {
                    $this->listeners = new ObjectSet();
                } else {
                    throw new \RuntimeException('DEGRADACION: ObjectSet no está cargado en el runtime');
                }
            }
            return $this->listeners;
        }
    }
}

namespace pocketmine\inventory\json {

    use pocketmine\crafting\json\ItemStackData;

    /**
     * Modelo JSON de un grupo del inventario creativo en Bedrock.
     */
    final class CreativeGroupData
    {
        /** @required */
        public string $group_name;
        /** @required */
        public ?ItemStackData $group_icon;
        /**
         * @var \pocketmine\crafting\json\ItemStackData[]
         * @required
         */
        public array $items;
    }
}

namespace pocketmine\inventory\transaction\action {

    use pocketmine\event\player\PlayerDropItemEvent;
    use pocketmine\inventory\Inventory;
    use pocketmine\inventory\SlotValidatedInventory;
    use pocketmine\inventory\transaction\InventoryTransaction;
    use pocketmine\inventory\transaction\TransactionValidationException;
    use pocketmine\item\Item;
    use pocketmine\item\VanillaItems;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\tag\ListTag;
    use pocketmine\nbt\tag\Tag;
    use pocketmine\player\Player;

    /**
     * Acción atómica de cambio sobre un inventario o fuente de ítems.
     */
    abstract class InventoryAction
    {
        public function __construct(
            protected Item $sourceItem,
            protected Item $targetItem
        ) {
        }

        public function getSourceItem(): Item
        {
            return clone $this->sourceItem;
        }

        public function getTargetItem(): Item
        {
            return clone $this->targetItem;
        }

        /**
         * @throws TransactionValidationException
         */
        abstract public function validate(Player $source): void;

        /**
         * @deprecated
         */
        public function onAddToTransaction(InventoryTransaction $transaction): void
        {
        }

        public function onPreExecute(Player $source): bool
        {
            return true;
        }

        abstract public function execute(Player $source): void;

        /**
         * Comparación NBT recursiva para suplir `ListTag::equals()` en `nbt.php`.
         *
         * DEGRADACION: `ListTag` en `nbt.php` hereda `Tag::equals()` que compara
         * arrays de objetos con `===` por identidad en lugar de contenido.
         */
        protected static function tagsEqual(Tag $a, Tag $b): bool
        {
            if ($a::class !== $b::class) {
                return false;
            }
            if ($a instanceof ListTag && $b instanceof ListTag) {
                $va = $a->getValue();
                $vb = $b->getValue();
                if (\count($va) !== \count($vb) || $a->getTagType() !== $b->getTagType()) {
                    return false;
                }
                foreach ($va as $i => $subA) {
                    if (!isset($vb[$i]) || !self::tagsEqual($subA, $vb[$i])) {
                        return false;
                    }
                }
                return true;
            }
            if ($a instanceof CompoundTag && $b instanceof CompoundTag) {
                $va = $a->getValue();
                $vb = $b->getValue();
                if (\count($va) !== \count($vb)) {
                    return false;
                }
                foreach ($va as $k => $subA) {
                    $subB = $b->getTag((string) $k);
                    if ($subB === null || !self::tagsEqual($subA, $subB)) {
                        return false;
                    }
                }
                return true;
            }
            return $a->equals($b);
        }

        protected static function itemsEqualExact(Item $a, Item $b): bool
        {
            if ($a->equalsExact($b)) {
                return true;
            }
            return $a->getCount() === $b->getCount()
                && $a->getStateId() === $b->getStateId()
                && self::tagsEqual($a->getNamedTag(), $b->getNamedTag());
        }
    }

    /**
     * Acción que modifica un slot específico en un `Inventory`.
     */
    class SlotChangeAction extends InventoryAction
    {
        public function __construct(
            protected Inventory $inventory,
            private int $inventorySlot,
            Item $sourceItem,
            Item $targetItem
        ) {
            parent::__construct($sourceItem, $targetItem);
        }

        public function getInventory(): Inventory
        {
            return $this->inventory;
        }

        public function getSlot(): int
        {
            return $this->inventorySlot;
        }

        /**
         * @throws TransactionValidationException
         */
        public function validate(Player $source): void
        {
            $slotExists = \method_exists($this->inventory, 'slotExists')
                ? $this->inventory->slotExists($this->inventorySlot)
                : ($this->inventorySlot >= 0 && $this->inventorySlot < $this->inventory->getSize());
            if (!$slotExists) {
                throw new TransactionValidationException('Slot does not exist');
            }

            $currentItem = $this->inventory->getItem($this->inventorySlot);
            if (!$currentItem instanceof Item) {
                // DEGRADACION: `BaseInventory::getItem()` en `block_inventory.php` devuelve null en slots vacíos.
                $currentItem = VanillaItems::AIR();
            }
            if (!self::itemsEqualExact($currentItem, $this->sourceItem)) {
                throw new TransactionValidationException('Slot does not contain expected original item');
            }
            if ($this->targetItem->getCount() > $this->targetItem->getMaxStackSize()) {
                throw new TransactionValidationException('Target item exceeds item type max stack size');
            }
            if ($this->targetItem->getCount() > $this->inventory->getMaxStackSize()) {
                throw new TransactionValidationException('Target item exceeds inventory max stack size');
            }
            if ($this->inventory instanceof SlotValidatedInventory && !$this->targetItem->isNull()) {
                foreach ($this->inventory->getSlotValidators() as $validator) {
                    $ret = $validator->validate($this->inventory, $this->targetItem, $this->inventorySlot);
                    if ($ret !== null) {
                        throw new TransactionValidationException(
                            'Target item is not accepted by the inventory at slot #' . $this->inventorySlot . ': ' . $ret->getMessage(),
                            0,
                            $ret
                        );
                    }
                }
            }
        }

        public function execute(Player $source): void
        {
            $this->inventory->setItem($this->inventorySlot, $this->targetItem);
        }
    }

    /**
     * Acción usada por jugadores en creativo para crear ítems del menú creativo.
     */
    class CreateItemAction extends InventoryAction
    {
        public function __construct(Item $sourceItem)
        {
            parent::__construct($sourceItem, VanillaItems::AIR());
        }

        public function validate(Player $source): void
        {
            // DEGRADACION: `Player::hasFiniteResources()` no existe en `player.php`; se deriva de `!$source->isCreative()`.
            $hasFiniteResources = \method_exists($source, 'hasFiniteResources')
                ? $source->hasFiniteResources()
                : !$source->isCreative();
            if ($hasFiniteResources) {
                throw new TransactionValidationException('Player has finite resources, cannot create items');
            }

            $creativeInventory = $source->getCreativeInventory();
            if (\method_exists($creativeInventory, 'contains')) {
                $contains = $creativeInventory->contains($this->sourceItem);
            } else {
                // DEGRADACION: `Player::getCreativeInventory()` en `player.php` es un stub `PlayerInventory` sin `contains()`;
                // se consulta `CreativeInventory::getInstance()`.
                $contains = \pocketmine\inventory\CreativeInventory::getInstance()->contains($this->sourceItem);
            }
            if (!$contains) {
                throw new TransactionValidationException('Creative inventory does not contain requested item');
            }
        }

        public function execute(Player $source): void
        {
            // NOOP
        }
    }

    /**
     * Acción usada por jugadores en creativo al destruir un ítem en el menú creativo.
     */
    class DestroyItemAction extends InventoryAction
    {
        public function __construct(Item $targetItem)
        {
            parent::__construct(VanillaItems::AIR(), $targetItem);
        }

        public function validate(Player $source): void
        {
            // DEGRADACION: `Player::hasFiniteResources()` no existe en `player.php`; se deriva de `!$source->isCreative()`.
            $hasFiniteResources = \method_exists($source, 'hasFiniteResources')
                ? $source->hasFiniteResources()
                : !$source->isCreative();
            if ($hasFiniteResources) {
                throw new TransactionValidationException('Player has finite resources, cannot destroy items');
            }
        }

        public function execute(Player $source): void
        {
            // NOOP
        }
    }

    /**
     * Acción que representa soltar un ítem al mundo.
     */
    class DropItemAction extends InventoryAction
    {
        public function __construct(Item $targetItem)
        {
            parent::__construct(VanillaItems::AIR(), $targetItem);
        }

        public function validate(Player $source): void
        {
            if ($this->targetItem->isNull()) {
                throw new TransactionValidationException('Cannot drop an empty itemstack');
            }
            if ($this->targetItem->getCount() > $this->targetItem->getMaxStackSize()) {
                throw new TransactionValidationException('Target item exceeds item type max stack size');
            }
        }

        public function onPreExecute(Player $source): bool
        {
            $ev = new PlayerDropItemEvent($source, $this->targetItem);
            if ($source->isSpectator()) {
                $ev->cancel();
            }
            $ev->call();
            return !$ev->isCancelled();
        }

        public function execute(Player $source): void
        {
            if (\method_exists($source, 'dropItem')) {
                $source->dropItem($this->targetItem);
                return;
            }
            // DEGRADACION: `Player::dropItem()` no está portado en `player.php`; se delega a `World::dropItem()`.
            $world = $source->getWorld();
            if ($world !== null) {
                $world->dropItem($source->getPosition(), $this->targetItem);
            }
        }
    }
}

namespace pocketmine\inventory\transaction {

    use pocketmine\crafting\CraftingGrid;
    use pocketmine\crafting\CraftingManager;
    use pocketmine\crafting\CraftingRecipe;
    use pocketmine\crafting\RecipeIngredient;
    use pocketmine\crafting\ShapedRecipe;
    use pocketmine\event\inventory\CraftItemEvent;
    use pocketmine\event\inventory\InventoryTransactionEvent;
    use pocketmine\event\player\PlayerItemEnchantEvent;
    use pocketmine\inventory\BaseInventory;
    use pocketmine\inventory\Inventory;
    use pocketmine\inventory\transaction\action\InventoryAction;
    use pocketmine\inventory\transaction\action\SlotChangeAction;
    use pocketmine\item\enchantment\EnchantingHelper;
    use pocketmine\item\enchantment\EnchantingOption;
    use pocketmine\item\Item;
    use pocketmine\item\ItemTypeIds;
    use pocketmine\item\VanillaItems;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\tag\ListTag;
    use pocketmine\nbt\tag\Tag;
    use pocketmine\player\Player;
    use pocketmine\utils\AssumptionFailedError;
    use pocketmine\utils\Utils;

    /**
     * Transacción básica de inventario basada en balance de ítems (entradas = salidas).
     */
    class InventoryTransaction
    {
        protected bool $hasExecuted = false;

        /**
         * @var Inventory[]
         * @phpstan-var array<int, Inventory>
         */
        protected array $inventories = [];

        /**
         * @var InventoryAction[]
         * @phpstan-var array<int, InventoryAction>
         */
        protected array $actions = [];

        /**
         * @param InventoryAction[] $actions
         */
        public function __construct(
            protected Player $source,
            array $actions = []
        ) {
            foreach ($actions as $action) {
                $this->addAction($action);
            }
        }

        public function getSource(): Player
        {
            return $this->source;
        }

        /**
         * @return Inventory[]
         * @phpstan-return array<int, Inventory>
         */
        public function getInventories(): array
        {
            return $this->inventories;
        }

        /**
         * @return InventoryAction[]
         * @phpstan-return array<int, InventoryAction>
         */
        public function getActions(): array
        {
            return $this->actions;
        }

        public function addAction(InventoryAction $action): void
        {
            if (!isset($this->actions[$hash = \spl_object_id($action)])) {
                $this->actions[$hash] = $action;
                $action->onAddToTransaction($this);
                if ($action instanceof SlotChangeAction && !isset($this->inventories[$inventoryId = \spl_object_id($action->getInventory())])) {
                    $this->inventories[$inventoryId] = $action->getInventory();
                }
            } else {
                throw new \InvalidArgumentException('Tried to add the same action to a transaction twice');
            }
        }

        protected static function txTagsEqual(Tag $a, Tag $b): bool
        {
            if ($a::class !== $b::class) {
                return false;
            }
            if ($a instanceof ListTag && $b instanceof ListTag) {
                $va = $a->getValue();
                $vb = $b->getValue();
                if (\count($va) !== \count($vb) || $a->getTagType() !== $b->getTagType()) {
                    return false;
                }
                foreach ($va as $i => $subA) {
                    if (!isset($vb[$i]) || !self::txTagsEqual($subA, $vb[$i])) {
                        return false;
                    }
                }
                return true;
            }
            if ($a instanceof CompoundTag && $b instanceof CompoundTag) {
                $va = $a->getValue();
                $vb = $b->getValue();
                if (\count($va) !== \count($vb)) {
                    return false;
                }
                foreach ($va as $k => $subA) {
                    $subB = $b->getTag((string) $k);
                    if ($subB === null || !self::txTagsEqual($subA, $subB)) {
                        return false;
                    }
                }
                return true;
            }
            return $a->equals($b);
        }

        protected static function txItemsCanStack(Item $a, Item $b): bool
        {
            return $a->canStackWith($b)
                || ($a->getStateId() === $b->getStateId() && self::txTagsEqual($a->getNamedTag(), $b->getNamedTag()));
        }

        protected static function txItemsEqualExact(Item $a, Item $b): bool
        {
            return $a->equalsExact($b)
                || ($a->getCount() === $b->getCount() && self::txItemsCanStack($a, $b));
        }

        /**
         * @param Item[] $needItems
         * @param Item[] $haveItems
         * @phpstan-param-out list<Item> $needItems
         * @phpstan-param-out list<Item> $haveItems
         *
         * @throws TransactionValidationException
         */
        protected function matchItems(array &$needItems, array &$haveItems): void
        {
            $needItems = [];
            $haveItems = [];
            foreach ($this->actions as $action) {
                $targetItem = $action->getTargetItem();
                if (!$targetItem->isNull()) {
                    $needItems[] = $targetItem;
                }

                try {
                    $action->validate($this->source);
                } catch (TransactionValidationException $e) {
                    throw new TransactionValidationException(\get_class($action) . '#' . \spl_object_id($action) . ': ' . $e->getMessage(), 0, $e);
                }

                $sourceItem = $action->getSourceItem();
                if (!$sourceItem->isNull()) {
                    $haveItems[] = $sourceItem;
                }
            }

            foreach ($needItems as $i => $needItem) {
                foreach ($haveItems as $j => $haveItem) {
                    if (self::txItemsCanStack($needItem, $haveItem)) {
                        $amount = \min($needItem->getCount(), $haveItem->getCount());
                        $needItem->setCount($needItem->getCount() - $amount);
                        $haveItem->setCount($haveItem->getCount() - $amount);
                        if ($haveItem->getCount() === 0) {
                            unset($haveItems[$j]);
                        }
                        if ($needItem->getCount() === 0) {
                            unset($needItems[$i]);
                            break;
                        }
                    }
                }
            }
            $needItems = \array_values($needItems);
            $haveItems = \array_values($haveItems);
        }

        /**
         * Compacta múltiples `SlotChangeAction` que apuntan al mismo slot del mismo inventario.
         */
        protected function squashDuplicateSlotChanges(): void
        {
            $slotChanges = [];
            $inventories = [];
            $slots = [];

            foreach ($this->actions as $action) {
                if ($action instanceof SlotChangeAction) {
                    $slotChanges[$h = (\spl_object_hash($action->getInventory()) . '@' . $action->getSlot())][] = $action;
                    $inventories[$h] = $action->getInventory();
                    $slots[$h] = $action->getSlot();
                }
            }

            if (\method_exists(Utils::class, 'stringifyKeys')) {
                $stringified = Utils::stringifyKeys($slotChanges);
            } else {
                $stringified = [];
                foreach ($slotChanges as $k => $v) {
                    $stringified[(string) $k] = $v;
                }
            }

            foreach ($stringified as $hash => $list) {
                if (\count($list) === 1) {
                    continue;
                }

                $inventory = $inventories[$hash];
                $slot = $slots[$hash];
                $slotExists = \method_exists($inventory, 'slotExists')
                    ? $inventory->slotExists($slot)
                    : ($slot >= 0 && $slot < $inventory->getSize());
                if (!$slotExists) {
                    throw new TransactionValidationException("Slot $slot does not exist in inventory " . \get_class($inventory));
                }
                $sourceItem = $inventory->getItem($slot);
                if (!$sourceItem instanceof Item) {
                    $sourceItem = VanillaItems::AIR();
                }

                $targetItem = $this->findResultItem($sourceItem, $list);
                if ($targetItem === null) {
                    throw new TransactionValidationException('Failed to compact ' . \count($list) . ' duplicate actions');
                }

                foreach ($list as $action) {
                    unset($this->actions[\spl_object_id($action)]);
                }

                if (!self::txItemsEqualExact($targetItem, $sourceItem)) {
                    $this->addAction(new SlotChangeAction($inventory, $slot, $sourceItem, $targetItem));
                }
            }
        }

        /**
         * @param SlotChangeAction[] $possibleActions
         * @phpstan-param array<int, SlotChangeAction> $possibleActions
         */
        protected function findResultItem(Item $needOrigin, array $possibleActions): ?Item
        {
            \assert(\count($possibleActions) > 0);

            $candidate = null;
            $newList = $possibleActions;
            foreach ($possibleActions as $i => $action) {
                if (self::txItemsEqualExact($action->getSourceItem(), $needOrigin)) {
                    if ($candidate !== null) {
                        return null;
                    }
                    $candidate = $action;
                    unset($newList[$i]);
                }
            }
            if ($candidate === null) {
                return null;
            }

            if (\count($newList) === 0) {
                return $candidate->getTargetItem();
            }
            return $this->findResultItem($candidate->getTargetItem(), $newList);
        }

        /**
         * @throws TransactionValidationException
         */
        public function validate(): void
        {
            $this->squashDuplicateSlotChanges();

            $haveItems = [];
            $needItems = [];
            $this->matchItems($needItems, $haveItems);
            if (\count($this->actions) === 0) {
                throw new TransactionValidationException('Inventory transaction must have at least one action to be executable');
            }

            if (\count($haveItems) > 0) {
                throw new TransactionValidationException('Transaction does not balance (tried to destroy some items)');
            }
            if (\count($needItems) > 0) {
                throw new TransactionValidationException('Transaction does not balance (tried to create some items)');
            }
        }

        protected function callExecuteEvent(): bool
        {
            $ev = new InventoryTransactionEvent($this);
            $ev->call();
            return !$ev->isCancelled();
        }

        /**
         * @throws TransactionException
         */
        public function execute(): void
        {
            if ($this->hasExecuted()) {
                throw new TransactionValidationException('Transaction has already been executed');
            }

            $this->validate();

            if (!$this->callExecuteEvent()) {
                throw new TransactionCancelledException('Transaction event cancelled');
            }

            foreach ($this->actions as $action) {
                if (!$action->onPreExecute($this->source)) {
                    throw new TransactionCancelledException('One of the actions in this transaction was cancelled');
                }
            }

            foreach ($this->actions as $action) {
                $action->execute($this->source);
            }

            $this->hasExecuted = true;
        }

        public function hasExecuted(): bool
        {
            return $this->hasExecuted;
        }
    }

    /**
     * Transacción especializada para validar y ejecutar recetas de crafteo.
     */
    class CraftingTransaction extends InventoryTransaction
    {
        protected ?CraftingRecipe $recipe = null;
        protected ?int $repetitions = null;

        /**
         * @var Item[]
         * @phpstan-var list<Item>
         */
        protected array $inputs = [];

        /**
         * @var Item[]
         * @phpstan-var list<Item>
         */
        protected array $outputs = [];

        private CraftingManager $craftingManager;

        /**
         * @param InventoryAction[] $actions
         */
        public function __construct(
            Player $source,
            CraftingManager $craftingManager,
            array $actions = [],
            ?CraftingRecipe $recipe = null,
            ?int $repetitions = null
        ) {
            parent::__construct($source, $actions);
            $this->craftingManager = $craftingManager;
            $this->recipe = $recipe;
            $this->repetitions = $repetitions;
        }

        /**
         * @param Item[] $providedItems
         * @return Item[]
         *
         * @phpstan-param list<Item> $providedItems
         * @phpstan-return list<Item>
         */
        private static function packItems(array $providedItems): array
        {
            $packedProvidedItems = [];
            while (\count($providedItems) > 0) {
                $item = \array_pop($providedItems);
                foreach ($providedItems as $k => $otherItem) {
                    if (self::txItemsCanStack($item, $otherItem)) {
                        $item->setCount($item->getCount() + $otherItem->getCount());
                        unset($providedItems[$k]);
                    }
                }
                $packedProvidedItems[] = $item;
            }

            return $packedProvidedItems;
        }

        /**
         * @param Item[]             $providedItems
         * @param RecipeIngredient[] $recipeIngredients
         *
         * @phpstan-param list<Item> $providedItems
         * @phpstan-param list<RecipeIngredient> $recipeIngredients
         */
        public static function matchIngredients(array $providedItems, array $recipeIngredients, int $expectedIterations): void
        {
            if (\count($recipeIngredients) === 0) {
                throw new TransactionValidationException('No recipe ingredients given');
            }
            if (\count($providedItems) === 0) {
                throw new TransactionValidationException('No transaction items given');
            }

            $clonedProvided = \method_exists(Utils::class, 'cloneObjectArray')
                ? Utils::cloneObjectArray($providedItems)
                : \array_map(static fn(object $obj): object => clone $obj, $providedItems);

            $packedProvidedItems = self::packItems($clonedProvided);
            $packedProvidedItemMatches = \array_fill_keys(\array_keys($packedProvidedItems), 0);

            $recipeIngredientMatches = [];

            foreach ($recipeIngredients as $ingredientIndex => $recipeIngredient) {
                $acceptedItems = [];
                foreach ($packedProvidedItems as $itemIndex => $packedItem) {
                    if ($recipeIngredient->accepts($packedItem)) {
                        $packedProvidedItemMatches[$itemIndex]++;
                        $acceptedItems[$itemIndex] = $itemIndex;
                    }
                }

                if (\count($acceptedItems) === 0) {
                    throw new TransactionValidationException("No provided items satisfy ingredient requirement $recipeIngredient");
                }

                $recipeIngredientMatches[$ingredientIndex] = $acceptedItems;
            }

            foreach ($packedProvidedItemMatches as $itemIndex => $itemMatchCount) {
                if ($itemMatchCount === 0) {
                    $item = $packedProvidedItems[$itemIndex];
                    throw new TransactionValidationException("Provided item $item is not accepted by any recipe ingredient");
                }
            }

            \uasort($recipeIngredientMatches, static fn(array $a, array $b): int => \count($a) <=> \count($b));

            foreach ($recipeIngredientMatches as $ingredientIndex => $acceptedItems) {
                $needed = $expectedIterations;

                foreach ($packedProvidedItems as $itemIndex => $item) {
                    if (!isset($acceptedItems[$itemIndex])) {
                        continue;
                    }

                    $taken = \min($needed, $item->getCount());
                    $needed -= $taken;
                    $item->setCount($item->getCount() - $taken);

                    if ($item->getCount() === 0) {
                        unset($packedProvidedItems[$itemIndex]);
                    }

                    if ($needed === 0) {
                        continue 2;
                    }
                }

                $recipeIngredient = $recipeIngredients[$ingredientIndex];
                $actualIterations = $expectedIterations - $needed;
                throw new TransactionValidationException("Not enough items to satisfy recipe ingredient $recipeIngredient for $expectedIterations (only have enough items for $actualIterations iterations)");
            }

            if (\count($packedProvidedItems) > 0) {
                throw new TransactionValidationException('Not all provided items were used');
            }
        }

        /**
         * @param Item[] $txItems
         * @param Item[] $recipeItems
         *
         * @phpstan-param list<Item> $txItems
         * @phpstan-param list<Item> $recipeItems
         *
         * @throws TransactionValidationException
         */
        protected function matchOutputs(array $txItems, array $recipeItems): int
        {
            if (\count($recipeItems) === 0) {
                throw new TransactionValidationException('No recipe items given');
            }
            if (\count($txItems) === 0) {
                throw new TransactionValidationException('No transaction items given');
            }

            $iterations = 0;
            while (\count($recipeItems) > 0) {
                /** @var Item $recipeItem */
                $recipeItem = \array_pop($recipeItems);
                $needCount = $recipeItem->getCount();
                foreach ($recipeItems as $i => $otherRecipeItem) {
                    if (self::txItemsCanStack($otherRecipeItem, $recipeItem)) {
                        $needCount += $otherRecipeItem->getCount();
                        unset($recipeItems[$i]);
                    }
                }

                $haveCount = 0;
                foreach ($txItems as $j => $txItem) {
                    if (self::txItemsCanStack($txItem, $recipeItem)) {
                        $haveCount += $txItem->getCount();
                        unset($txItems[$j]);
                    }
                }

                if ($haveCount % $needCount !== 0) {
                    throw new TransactionValidationException("Expected an exact multiple of required $recipeItem (given: $haveCount, needed: $needCount)");
                }

                $multiplier = \intdiv($haveCount, $needCount);
                if ($multiplier < 1) {
                    throw new TransactionValidationException("Expected more than zero items matching $recipeItem (given: $haveCount, needed: $needCount)");
                }
                if ($iterations === 0) {
                    $iterations = $multiplier;
                } elseif ($multiplier !== $iterations) {
                    throw new TransactionValidationException("Expected $recipeItem x$iterations, but found x$multiplier");
                }
            }

            if (\count($txItems) > 0) {
                throw new TransactionValidationException('Expected 0 items left over, have ' . \count($txItems));
            }

            return $iterations;
        }

        /**
         * Expande los ingredientes de la receta teniendo en cuenta que `ShapedRecipe::getIngredientList()`
         * en `crafting.php` devuelve `array<string, RecipeIngredient>` (mapa de símbolo a ingrediente).
         *
         * @return list<RecipeIngredient>
         */
        private static function resolveRecipeIngredients(CraftingRecipe $recipe): array
        {
            if ($recipe instanceof ShapedRecipe) {
                $map = $recipe->getIngredientList();
                $expanded = [];
                foreach ($recipe->getShape() as $row) {
                    foreach (\str_split($row) as $char) {
                        if ($char !== ' ' && isset($map[$char])) {
                            $expanded[] = $map[$char];
                        }
                    }
                }
                if ($expanded !== []) {
                    return $expanded;
                }
            }
            if (\method_exists($recipe, 'getIngredientList')) {
                return \array_values($recipe->getIngredientList());
            }
            throw new TransactionValidationException('Recipe does not expose an ingredient list');
        }

        /**
         * @return Item[]
         */
        private function resolveRecipeResults(CraftingRecipe $recipe): array
        {
            $grid = $this->source->getCraftingGrid();
            if ($grid instanceof CraftingGrid) {
                return $recipe->getResultsFor($grid);
            }
            // DEGRADACION: `Player::getCraftingGrid()` en `player.php` devuelve un stub `PlayerInventory`
            // que no extiende `CraftingGrid`. Si tiene contenido se copia a un `CraftingGrid` temporal;
            // si está vacío se usan los resultados declarados por la receta.
            $contents = $grid->getContents();
            if ($contents !== []) {
                $tempGrid = new CraftingGrid(CraftingGrid::SIZE_SMALL);
                foreach ($contents as $slot => $item) {
                    if ($item instanceof Item) {
                        $tempGrid->setItem((int) $slot, $item);
                    }
                }
                $results = $recipe->getResultsFor($tempGrid);
                if ($results !== []) {
                    return $results;
                }
            }
            return $recipe->getResults();
        }

        private function validateRecipe(CraftingRecipe $recipe, ?int $expectedRepetitions): int
        {
            $repetitions = $this->matchOutputs($this->outputs, $this->resolveRecipeResults($recipe));
            if ($expectedRepetitions !== null && $repetitions !== $expectedRepetitions) {
                throw new TransactionValidationException("Expected $expectedRepetitions repetitions, got $repetitions");
            }
            self::matchIngredients($this->inputs, self::resolveRecipeIngredients($recipe), $repetitions);

            return $repetitions;
        }

        public function validate(): void
        {
            $this->squashDuplicateSlotChanges();
            if (\count($this->actions) < 1) {
                throw new TransactionValidationException('Transaction must have at least one action to be executable');
            }

            $this->matchItems($this->outputs, $this->inputs);

            if ($this->recipe === null) {
                $failed = 0;
                if (\method_exists($this->craftingManager, 'matchRecipeByOutputs')) {
                    $candidates = $this->craftingManager->matchRecipeByOutputs($this->outputs);
                } else {
                    // DEGRADACION: `CraftingManager` en `crafting.php` no expone `matchRecipeByOutputs()`;
                    // se filtran las recetas registradas en el índice cuyo resultado coincide.
                    $candidates = $this->craftingManager->getCraftingRecipeIndex();
                }

                foreach ($candidates as $recipe) {
                    try {
                        $this->repetitions = $this->matchOutputs($this->outputs, $this->resolveRecipeResults($recipe));
                        self::matchIngredients($this->inputs, self::resolveRecipeIngredients($recipe), $this->repetitions);

                        $this->recipe = $recipe;
                        break;
                    } catch (TransactionValidationException) {
                        ++$failed;
                    }
                }

                if ($this->recipe === null) {
                    throw new TransactionValidationException("Unable to match a recipe to transaction (tried to match against $failed recipes)");
                }
            } else {
                $this->repetitions = $this->validateRecipe($this->recipe, $this->repetitions);
            }
        }

        protected function callExecuteEvent(): bool
        {
            $ev = new CraftItemEvent($this, $this->recipe, $this->repetitions, $this->inputs, $this->outputs);
            $ev->call();
            return !$ev->isCancelled();
        }
    }

    /**
     * Transacción de encantamiento en mesa de encantamientos.
     */
    class EnchantingTransaction extends InventoryTransaction
    {
        private ?Item $inputItem = null;
        private ?Item $outputItem = null;

        public function __construct(
            Player $source,
            private readonly EnchantingOption $option,
            private readonly int $cost
        ) {
            parent::__construct($source);
        }

        private function validateOutput(): void
        {
            if ($this->inputItem === null || $this->outputItem === null) {
                $msg = 'Expected that inputItem and outputItem are not null before validating output';
                if (\class_exists(AssumptionFailedError::class)) {
                    throw new AssumptionFailedError($msg);
                }
                throw new \Error($msg);
            }

            $enchantedInput = EnchantingHelper::enchantItem($this->inputItem, $this->option->getEnchantments());
            // DEGRADACION: `ListTag` en `nbt.php` no implementa `equals()`, por lo que `Item::equalsExact()`
            // devuelve false entre dos ítems encantados distintos con el mismo NBT; `txItemsEqualExact()`
            // compara el NBT recursivamente.
            if (!self::txItemsEqualExact($this->outputItem, $enchantedInput)) {
                throw new TransactionValidationException('Invalid output item');
            }
        }

        private function validateFiniteResources(int $lapisSpent): void
        {
            if ($lapisSpent !== $this->cost) {
                throw new TransactionValidationException("Expected the amount of lapis lazuli spent to be $this->cost, but received $lapisSpent");
            }

            $xpLevel = $this->source->getXpManager()->getXpLevel();
            $requiredXpLevel = $this->option->getRequiredXpLevel();

            if ($xpLevel < $requiredXpLevel) {
                throw new TransactionValidationException("Player's XP level $xpLevel is less than the required XP level $requiredXpLevel");
            }
        }

        public function validate(): void
        {
            if (\count($this->actions) < 1) {
                throw new TransactionValidationException('Transaction must have at least one action to be executable');
            }

            /** @var Item[] $inputs */
            $inputs = [];
            /** @var Item[] $outputs */
            $outputs = [];
            $this->matchItems($outputs, $inputs);

            $lapisSpent = 0;
            foreach ($inputs as $input) {
                if ($input->getTypeId() === ItemTypeIds::LAPIS_LAZULI) {
                    $lapisSpent = $input->getCount();
                } else {
                    if ($this->inputItem !== null) {
                        throw new TransactionValidationException('Received more than 1 items to enchant');
                    }
                    $this->inputItem = $input;
                }
            }

            if ($this->inputItem === null) {
                throw new TransactionValidationException('No item to enchant received');
            }

            if (($outputCount = \count($outputs)) !== 1) {
                throw new TransactionValidationException("Expected 1 output item, but received $outputCount");
            }
            $this->outputItem = $outputs[0];

            $this->validateOutput();

            // DEGRADACION: `Player::hasFiniteResources()` no existe en `player.php`; se deriva de `!$source->isCreative()`.
            $hasFiniteResources = \method_exists($this->source, 'hasFiniteResources')
                ? $this->source->hasFiniteResources()
                : !$this->source->isCreative();
            if ($hasFiniteResources) {
                $this->validateFiniteResources($lapisSpent);
            }
        }

        public function execute(): void
        {
            parent::execute();

            $hasFiniteResources = \method_exists($this->source, 'hasFiniteResources')
                ? $this->source->hasFiniteResources()
                : !$this->source->isCreative();
            if ($hasFiniteResources) {
                $xpManager = $this->source->getXpManager();
                if (\method_exists($xpManager, 'subtractXpLevels')) {
                    $xpManager->subtractXpLevels(\min($this->cost, $xpManager->getXpLevel()));
                }
                // DEGRADACION: `XpManager` en `player.php` es de solo lectura y no tiene `subtractXpLevels()`.
            }
            if (\method_exists($this->source, 'regenerateEnchantmentSeed')) {
                $this->source->regenerateEnchantmentSeed();
            }
            // DEGRADACION: `Player::regenerateEnchantmentSeed()` no está portado en `player.php`.
        }

        protected function callExecuteEvent(): bool
        {
            if ($this->inputItem === null || $this->outputItem === null) {
                $msg = 'Expected that inputItem and outputItem are not null before executing the event';
                if (\class_exists(AssumptionFailedError::class)) {
                    throw new AssumptionFailedError($msg);
                }
                throw new \Error($msg);
            }

            $event = new PlayerItemEnchantEvent($this->source, $this, $this->option, $this->inputItem, $this->outputItem, $this->cost);
            $event->call();
            return !$event->isCancelled();
        }
    }

    /**
     * Envoltorio sobre un `Inventory` que registra cambios en slots sin mutar el
     * inventario original, generando `SlotChangeAction[]` al finalizar.
     *
     * DEGRADACION: `BaseInventory` en `block_inventory.php` es mínimo; este
     * envoltorio implementa directamente las operaciones (`addItem`, `removeItem`,
     * `setItem`, `clear`, `setContents`, etc.) redirigiendo mutaciones a
     * `internalSetItem` / `internalSetContents`.
     */
    final class TransactionBuilderInventory extends BaseInventory
    {
        /**
         * @var \SplFixedArray|(Item|null)[]
         * @phpstan-var \SplFixedArray<Item|null>
         */
        private \SplFixedArray $changedSlots;

        public function __construct(
            private Inventory $actualInventory
        ) {
            parent::__construct($this->actualInventory->getSize());
            $this->changedSlots = new \SplFixedArray($this->actualInventory->getSize());
        }

        public function getActualInventory(): Inventory
        {
            return $this->actualInventory;
        }

        protected function internalSetContents(array $items): void
        {
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if (!isset($items[$i])) {
                    $this->clear($i);
                } else {
                    $this->setItem($i, $items[$i]);
                }
            }
        }

        protected function internalSetItem(int $index, Item $item): void
        {
            if (!$this->slotExists($index)) {
                return;
            }
            $actualItem = $this->actualInventory->getItem($index);
            if (!$actualItem instanceof Item) {
                $actualItem = VanillaItems::AIR();
            }
            if (!$item->equalsExact($actualItem)) {
                $this->changedSlots[$index] = $item->isNull() ? VanillaItems::AIR() : clone $item;
            } else {
                $this->changedSlots[$index] = null;
            }
        }

        public function getSize(): int
        {
            return $this->actualInventory->getSize();
        }

        public function getMaxStackSize(): int
        {
            return $this->actualInventory->getMaxStackSize();
        }

        public function slotExists(int $slot): bool
        {
            return $slot >= 0 && $slot < $this->getSize();
        }

        public function getItem(int $index): Item
        {
            if (!$this->slotExists($index)) {
                return VanillaItems::AIR();
            }
            if ($this->changedSlots[$index] !== null) {
                return clone $this->changedSlots[$index];
            }
            $actual = $this->actualInventory->getItem($index);
            return $actual instanceof Item ? clone $actual : VanillaItems::AIR();
        }

        public function setItem(int $index, mixed $item): void
        {
            if ($item === null) {
                $item = VanillaItems::AIR();
            } elseif (!$item instanceof Item) {
                throw new \TypeError('Expected Item or null, got ' . \get_debug_type($item));
            }
            $this->internalSetItem($index, $item);
        }

        /** @return Item[] */
        public function getContents(bool $includeEmpty = false): array
        {
            $contents = [];
            foreach ($this->actualInventory->getContents($includeEmpty) as $index => $item) {
                if ($item instanceof Item && ($includeEmpty || !$item->isNull())) {
                    $contents[(int) $index] = clone $item;
                } elseif ($includeEmpty) {
                    $contents[(int) $index] = VanillaItems::AIR();
                }
            }
            if ($includeEmpty) {
                for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                    if (!isset($contents[$i])) {
                        $contents[$i] = VanillaItems::AIR();
                    }
                }
            }
            foreach ($this->changedSlots as $index => $item) {
                if ($item !== null) {
                    if ($includeEmpty || !$item->isNull()) {
                        $contents[$index] = clone $item;
                    } else {
                        unset($contents[$index]);
                    }
                }
            }
            return $contents;
        }

        /** @param Item[] $items */
        public function setContents(array $items): void
        {
            $this->internalSetContents($items);
        }

        public function clear(int $index): void
        {
            $this->setItem($index, VanillaItems::AIR());
        }

        public function clearAll(): void
        {
            $this->setContents([]);
        }

        public function isSlotEmpty(int $index): bool
        {
            return $this->getItem($index)->isNull();
        }

        public function contains(Item $item): bool
        {
            $count = \max(1, $item->getCount());
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $count -= $slotItem->getCount();
                    if ($count <= 0) {
                        return true;
                    }
                }
            }
            return false;
        }

        /** @return Item[] */
        public function all(Item $item): array
        {
            $slots = [];
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slots[$i] = $slotItem;
                }
            }
            return $slots;
        }

        public function first(Item $item, bool $exact = false): int
        {
            $count = $exact ? $item->getCount() : \max(1, $item->getCount());
            $checkTags = $exact || $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                $slotItem = $this->getItem($i);
                if ($slotItem->equals($item, true, $checkTags)) {
                    $slotCount = $slotItem->getCount();
                    if ($slotCount === $count || (!$exact && $slotCount > $count)) {
                        return $i;
                    }
                }
            }
            return -1;
        }

        public function firstEmpty(): int
        {
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    return $i;
                }
            }
            return -1;
        }

        public function canAddItem(Item $item): bool
        {
            return $this->getAddableItemQuantity($item) === $item->getCount();
        }

        public function getAddableItemQuantity(Item $item): int
        {
            $count = $item->getCount();
            $maxStack = \min($this->getMaxStackSize(), $item->getMaxStackSize());
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    $count -= $maxStack;
                } else {
                    $slotItem = $this->getItem($i);
                    if ($slotItem->equals($item, true, true)) {
                        $diff = $maxStack - $slotItem->getCount();
                        if ($diff > 0) {
                            $count -= $diff;
                        }
                    }
                }
                if ($count <= 0) {
                    return $item->getCount();
                }
            }
            return $item->getCount() - $count;
        }

        /** @return Item[] */
        public function addItem(Item ...$slots): array
        {
            $leftover = [];
            foreach ($slots as $slot) {
                if ($slot->isNull()) {
                    continue;
                }
                $newItem = clone $slot;
                $maxStack = \min($this->getMaxStackSize(), $newItem->getMaxStackSize());
                $emptySlots = [];
                for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                    if ($this->isSlotEmpty($i)) {
                        $emptySlots[] = $i;
                        continue;
                    }
                    $existing = $this->getItem($i);
                    if (!$existing->equals($newItem, true, true)) {
                        continue;
                    }
                    if ($existing->getCount() < $maxStack) {
                        $amount = \min($maxStack - $existing->getCount(), $newItem->getCount());
                        if ($amount > 0) {
                            $newItem->setCount($newItem->getCount() - $amount);
                            $existing->setCount($existing->getCount() + $amount);
                            $this->setItem($i, $existing);
                            if ($newItem->getCount() <= 0) {
                                break;
                            }
                        }
                    }
                }
                if ($newItem->getCount() > 0) {
                    foreach ($emptySlots as $slotIndex) {
                        $amount = \min($maxStack, $newItem->getCount());
                        $newItem->setCount($newItem->getCount() - $amount);
                        $placed = clone $newItem;
                        $placed->setCount($amount);
                        $this->setItem($slotIndex, $placed);
                        if ($newItem->getCount() <= 0) {
                            break;
                        }
                    }
                }
                if (!$newItem->isNull() && $newItem->getCount() > 0) {
                    $leftover[] = $newItem;
                }
            }
            return $leftover;
        }

        public function remove(Item $item): void
        {
            $checkTags = $item->hasNamedTag();
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->getItem($i)->equals($item, true, $checkTags)) {
                    $this->clear($i);
                }
            }
        }

        /** @return Item[] */
        public function removeItem(Item ...$slots): array
        {
            $searchItems = [];
            foreach ($slots as $slot) {
                if (!$slot->isNull()) {
                    $searchItems[] = clone $slot;
                }
            }
            for ($i = 0, $size = $this->getSize(); $i < $size; ++$i) {
                if ($this->isSlotEmpty($i)) {
                    continue;
                }
                foreach ($searchItems as $index => $search) {
                    $existing = $this->getItem($i);
                    if ($existing->equals($search, true, $search->hasNamedTag())) {
                        $amount = \min($existing->getCount(), $search->getCount());
                        $search->setCount($search->getCount() - $amount);
                        $existing->setCount($existing->getCount() - $amount);
                        $this->setItem($i, $existing);
                        if ($search->getCount() <= 0) {
                            unset($searchItems[$index]);
                        }
                    }
                }
                if ($searchItems === []) {
                    break;
                }
            }
            return \array_values($searchItems);
        }

        public function swap(int $slot1, int $slot2): void
        {
            $i1 = $this->getItem($slot1);
            $i2 = $this->getItem($slot2);
            $this->setItem($slot1, $i2);
            $this->setItem($slot2, $i1);
        }

        /**
         * @return SlotChangeAction[]
         */
        public function generateActions(): array
        {
            $result = [];
            foreach ($this->changedSlots as $index => $newItem) {
                if ($newItem !== null) {
                    $oldItem = $this->actualInventory->getItem($index);
                    if (!$oldItem instanceof Item) {
                        $oldItem = VanillaItems::AIR();
                    }
                    if (!$newItem->equalsExact($oldItem)) {
                        $result[] = new SlotChangeAction($this->actualInventory, $index, $oldItem, $newItem);
                    }
                }
            }
            return $result;
        }
    }

    /**
     * Constructor de transacciones de inventario mediante acciones explícitas y
     * envoltorios `TransactionBuilderInventory`.
     */
    final class TransactionBuilder
    {
        /** @var TransactionBuilderInventory[] */
        private array $inventories = [];

        /** @var InventoryAction[] */
        private array $extraActions = [];

        public function addAction(InventoryAction $action): void
        {
            $this->extraActions[\spl_object_id($action)] = $action;
        }

        public function getInventory(Inventory $inventory): TransactionBuilderInventory
        {
            $id = \spl_object_id($inventory);
            return $this->inventories[$id] ??= new TransactionBuilderInventory($inventory);
        }

        /**
         * @return InventoryAction[]
         */
        public function generateActions(): array
        {
            $actions = $this->extraActions;

            foreach ($this->inventories as $inventory) {
                foreach ($inventory->generateActions() as $action) {
                    $actions[\spl_object_id($action)] = $action;
                }
            }

            return $actions;
        }
    }
}
