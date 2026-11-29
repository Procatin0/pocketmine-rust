<?php

declare(strict_types=1);

/*
 * Capa de compatibilidad PM5 para `pocketmine\entity\*` y `pocketmine\player\*`
 * (38 tipos definidos en `target/agent-briefs/entity-player.md`).
 *
 * Convenciones:
 * - Solo declara los 38 tipos del brief (sin duplicar ni declarar tipos de
 *   otros scopes).
 * - Padres, interfaces y utilidades se declaran antes que sus hijos.
 * - Las degradaciones respecto a PM5 por ausencia de host calls o clases de
 *   protocolo/red en el puente se documentan explícitamente con `DEGRADACION:`.
 */

namespace pocketmine\entity\utils {

    /**
     * Utilidades de cálculo de experiencia de Minecraft (PM5 `ExperienceUtils`).
     */
    abstract class ExperienceUtils
    {
        /**
         * Calcula la cantidad total de XP necesaria para llegar desde nivel 0 hasta `$level`.
         */
        public static function getXpToReachLevel(int $level): int
        {
            if ($level <= 16) {
                return $level ** 2 + $level * 6;
            } elseif ($level <= 31) {
                return (int)($level ** 2 * 2.5 - 40.5 * $level + 360);
            }

            return (int)($level ** 2 * 4.5 - 162.5 * $level + 2220);
        }

        /**
         * Devuelve la cantidad de XP necesaria para completar el nivel `$level` (llegar a `$level + 1`).
         */
        public static function getXpToCompleteLevel(int $level): int
        {
            if ($level <= 15) {
                return 2 * $level + 7;
            } elseif ($level <= 30) {
                return 5 * $level - 38;
            } else {
                return 9 * $level - 158;
            }
        }

        /**
         * Calcula el nivel de XP (parte entera = nivel, parte decimal = progreso) para `$xp` puntos.
         */
        public static function getLevelFromXp(int $xp): float
        {
            if ($xp < 0) {
                throw new \InvalidArgumentException('XP must be at least 0');
            }
            if ($xp <= self::getXpToReachLevel(16)) {
                $a = 1.0;
                $b = 6.0;
                $c = 0.0;
            } elseif ($xp <= self::getXpToReachLevel(31)) {
                $a = 2.5;
                $b = -40.5;
                $c = 360.0;
            } else {
                $a = 4.5;
                $b = -162.5;
                $c = 2220.0;
            }

            // DEGRADACION: `pocketmine\math\Math::solveQuadratic` y `AssumptionFailedError`
            // no existen en el runtime del puente; se resuelve la cuadrática directamente.
            $discriminant = ($b ** 2) - (4.0 * $a * ($c - $xp));
            if ($discriminant < 0.0) {
                throw new \RuntimeException('Expected at least 1 solution');
            }
            if ($discriminant === 0.0) {
                return -$b / (2.0 * $a);
            }
            $sqrt = sqrt($discriminant);
            $x1 = (-$b + $sqrt) / (2.0 * $a);
            $x2 = (-$b - $sqrt) / (2.0 * $a);

            return max($x1, $x2);
        }
    }
}

namespace pocketmine\entity {

    use pocketmine\entity\utils\ExperienceUtils;
    use pocketmine\event\entity\EntityDamageEvent;
    use pocketmine\event\entity\EntityRegainHealthEvent;
    use pocketmine\event\player\PlayerExhaustEvent;
    use pocketmine\event\player\PlayerExperienceChangeEvent;
    use pocketmine\item\Durable;
    use pocketmine\item\enchantment\VanillaEnchantments;
    use pocketmine\utils\Limits;
    use pocketmine\utils\SingletonTrait;
    use pocketmine\world\sound\XpCollectSound;
    use pocketmine\world\sound\XpLevelUpSound;
    use pocketmine\world\World;

    /**
     * Atributo numérico de entidad (vida, hambre, experiencia, velocidad, etc.).
     */
    class Attribute
    {
        public const MC_PREFIX = 'minecraft:';

        public const ABSORPTION = self::MC_PREFIX . 'absorption';
        public const SATURATION = self::MC_PREFIX . 'player.saturation';
        public const EXHAUSTION = self::MC_PREFIX . 'player.exhaustion';
        public const KNOCKBACK_RESISTANCE = self::MC_PREFIX . 'knockback_resistance';
        public const HEALTH = self::MC_PREFIX . 'health';
        public const MOVEMENT_SPEED = self::MC_PREFIX . 'movement';
        public const FOLLOW_RANGE = self::MC_PREFIX . 'follow_range';
        public const HUNGER = self::MC_PREFIX . 'player.hunger';
        public const FOOD = self::HUNGER;
        public const ATTACK_DAMAGE = self::MC_PREFIX . 'attack_damage';
        public const EXPERIENCE_LEVEL = self::MC_PREFIX . 'player.level';
        public const EXPERIENCE = self::MC_PREFIX . 'player.experience';
        public const UNDERWATER_MOVEMENT = self::MC_PREFIX . 'underwater_movement';
        public const LUCK = self::MC_PREFIX . 'luck';
        public const FALL_DAMAGE = self::MC_PREFIX . 'fall_damage';
        public const HORSE_JUMP_STRENGTH = self::MC_PREFIX . 'horse.jump_strength';
        public const ZOMBIE_SPAWN_REINFORCEMENTS = self::MC_PREFIX . 'zombie.spawn_reinforcements';
        public const LAVA_MOVEMENT = self::MC_PREFIX . 'lava_movement';

        protected float $currentValue;
        protected bool $desynchronized = true;

        public function __construct(
            protected string $id,
            protected float $minValue,
            protected float $maxValue,
            protected float $defaultValue,
            protected bool $shouldSend = true
        ) {
            if ($minValue > $maxValue || $defaultValue > $maxValue || $defaultValue < $minValue) {
                throw new \InvalidArgumentException("Invalid ranges: min value: $minValue, max value: $maxValue, $defaultValue: $defaultValue");
            }
            $this->currentValue = $this->defaultValue;
        }

        public function getMinValue(): float
        {
            return $this->minValue;
        }

        /** @return $this */
        public function setMinValue(float $minValue)
        {
            if ($minValue > ($max = $this->getMaxValue())) {
                throw new \InvalidArgumentException("Minimum $minValue is greater than the maximum $max");
            }

            if ($this->minValue !== $minValue) {
                $this->desynchronized = true;
                $this->minValue = $minValue;
            }
            return $this;
        }

        public function getMaxValue(): float
        {
            return $this->maxValue;
        }

        /** @return $this */
        public function setMaxValue(float $maxValue)
        {
            if ($maxValue < ($min = $this->getMinValue())) {
                throw new \InvalidArgumentException("Maximum $maxValue is less than the minimum $min");
            }

            if ($this->maxValue !== $maxValue) {
                $this->desynchronized = true;
                $this->maxValue = $maxValue;
            }
            return $this;
        }

        public function getDefaultValue(): float
        {
            return $this->defaultValue;
        }

        /** @return $this */
        public function setDefaultValue(float $defaultValue)
        {
            if ($defaultValue > $this->getMaxValue() || $defaultValue < $this->getMinValue()) {
                throw new \InvalidArgumentException("Default $defaultValue is outside the range " . $this->getMinValue() . ' - ' . $this->getMaxValue());
            }

            if ($this->defaultValue !== $defaultValue) {
                $this->desynchronized = true;
                $this->defaultValue = $defaultValue;
            }
            return $this;
        }

        public function resetToDefault(): void
        {
            $this->setValue($this->getDefaultValue(), true);
        }

        public function getValue(): float
        {
            return $this->currentValue;
        }

        /** @return $this */
        public function setValue(float $value, bool $fit = false, bool $forceSend = false)
        {
            if ($value > $this->getMaxValue() || $value < $this->getMinValue()) {
                if (!$fit) {
                    throw new \InvalidArgumentException("Value $value is outside the range " . $this->getMinValue() . ' - ' . $this->getMaxValue());
                }
                $value = min(max($value, $this->getMinValue()), $this->getMaxValue());
            }

            if ($this->currentValue !== $value) {
                $this->desynchronized = true;
                $this->currentValue = $value;
            } elseif ($forceSend) {
                $this->desynchronized = true;
            }

            return $this;
        }

        public function getId(): string
        {
            return $this->id;
        }

        public function isSyncable(): bool
        {
            return $this->shouldSend;
        }

        public function isDesynchronized(): bool
        {
            return $this->shouldSend && $this->desynchronized;
        }

        public function markSynchronized(bool $synced = true): void
        {
            $this->desynchronized = !$synced;
        }
    }

    /**
     * Registro singleton de prototipos de atributos vanilla y personalizados.
     */
    final class AttributeFactory
    {
        use SingletonTrait;

        /** @var Attribute[] */
        private array $attributes = [];

        public function __construct()
        {
            $this->register(Attribute::ABSORPTION, 0.00, 340282346638528859811704183484516925440.00, 0.00);
            $this->register(Attribute::SATURATION, 0.00, 20.00, 20.00);
            $this->register(Attribute::EXHAUSTION, 0.00, 5.00, 0.0, false);
            $this->register(Attribute::KNOCKBACK_RESISTANCE, 0.00, 1.00, 0.00);
            $this->register(Attribute::HEALTH, 0.00, 20.00, 20.00);
            $this->register(Attribute::MOVEMENT_SPEED, 0.00, 340282346638528859811704183484516925440.00, 0.10);
            $this->register(Attribute::FOLLOW_RANGE, 0.00, 2048.00, 16.00, false);
            $this->register(Attribute::HUNGER, 0.00, 20.00, 20.00);
            $this->register(Attribute::ATTACK_DAMAGE, 0.00, 340282346638528859811704183484516925440.00, 1.00, false);
            $this->register(Attribute::EXPERIENCE_LEVEL, 0.00, 24791.00, 0.00);
            $this->register(Attribute::EXPERIENCE, 0.00, 1.00, 0.00);
            $this->register(Attribute::UNDERWATER_MOVEMENT, 0.0, 340282346638528859811704183484516925440.0, 0.02);
            $this->register(Attribute::LUCK, -1024.0, 1024.0, 0.0);
            $this->register(Attribute::FALL_DAMAGE, 0.0, 340282346638528859811704183484516925440.0, 1.0);
            $this->register(Attribute::HORSE_JUMP_STRENGTH, 0.0, 2.0, 0.7);
            $this->register(Attribute::ZOMBIE_SPAWN_REINFORCEMENTS, 0.0, 1.0, 0.0);
            $this->register(Attribute::LAVA_MOVEMENT, 0.0, 340282346638528859811704183484516925440.0, 0.02);
        }

        public function get(string $id): ?Attribute
        {
            return isset($this->attributes[$id]) ? clone $this->attributes[$id] : null;
        }

        public function mustGet(string $id): Attribute
        {
            $result = $this->get($id);
            if ($result === null) {
                throw new \InvalidArgumentException("Attribute $id is not registered");
            }
            return $result;
        }

        public function register(string $id, float $minValue, float $maxValue, float $defaultValue, bool $shouldSend = true): Attribute
        {
            return $this->attributes[$id] = new Attribute($id, $minValue, $maxValue, $defaultValue, $shouldSend);
        }
    }

    /**
     * Colección de atributos activos de una entidad.
     */
    class AttributeMap
    {
        /** @var Attribute[] */
        private array $attributes = [];

        public function add(Attribute $attribute): void
        {
            $this->attributes[$attribute->getId()] = $attribute;
        }

        public function get(string $id): ?Attribute
        {
            return $this->attributes[$id] ?? null;
        }

        /** @return Attribute[] */
        public function getAll(): array
        {
            return $this->attributes;
        }

        /** @return Attribute[] */
        public function needSend(): array
        {
            return array_filter($this->attributes, static function (Attribute $attribute): bool {
                return $attribute->isSyncable() && $attribute->isDesynchronized();
            });
        }
    }

    /**
     * Interfaz marcadora para entidades explosivas.
     */
    interface Explosive
    {
        public function explode(): void;
    }

    /**
     * Excepción lanzada al validar una `Skin` inválida.
     */
    final class InvalidSkinException extends \InvalidArgumentException
    {
    }

    /**
     * Interfaz decoradora para entidades que nunca se guardan en el chunk.
     */
    interface NeverSavedWithChunkEntity
    {
    }

    /**
     * Gestor de experiencia de un `Human` / `Player`.
     */
    class ExperienceManager
    {
        private Attribute $levelAttr;
        private Attribute $progressAttr;

        private int $totalXp = 0;

        private bool $canAttractXpOrbs = true;

        private int $xpCooldown = 0;

        public function __construct(
            private Human $entity
        ) {
            $this->levelAttr = self::fetchAttribute($entity, Attribute::EXPERIENCE_LEVEL);
            $this->progressAttr = self::fetchAttribute($entity, Attribute::EXPERIENCE);
        }

        private static function fetchAttribute(Entity $entity, string $attributeId): Attribute
        {
            $attribute = AttributeFactory::getInstance()->mustGet($attributeId);
            // DEGRADACION: `Entity` del puente no expone `getAttributeMap()` todavía.
            if (method_exists($entity, 'getAttributeMap')) {
                $entity->getAttributeMap()->add($attribute);
            }
            return $attribute;
        }

        public function getXpLevel(): int
        {
            return (int)$this->levelAttr->getValue();
        }

        public function setXpLevel(int $level): bool
        {
            return $this->setXpAndProgress($level, null);
        }

        public function addXpLevels(int $amount, bool $playSound = true): bool
        {
            $oldLevel = $this->getXpLevel();
            if ($this->setXpLevel($oldLevel + $amount)) {
                if ($playSound) {
                    $newLevel = $this->getXpLevel();
                    if ((int)($newLevel / 5) > (int)($oldLevel / 5)) {
                        $sound = new XpLevelUpSound($newLevel);
                        // DEGRADACION: `Entity` del puente no tiene `broadcastSound()`; cae a `World::addSound()`.
                        if (method_exists($this->entity, 'broadcastSound')) {
                            $this->entity->broadcastSound($sound);
                        } else {
                            $this->entity->getWorld()->addSound($this->entity->getLocation(), $sound);
                        }
                    }
                }

                return true;
            }

            return false;
        }

        public function subtractXpLevels(int $amount): bool
        {
            return $this->addXpLevels(-$amount);
        }

        public function getXpProgress(): float
        {
            return $this->progressAttr->getValue();
        }

        public function setXpProgress(float $progress): bool
        {
            return $this->setXpAndProgress(null, $progress);
        }

        public function getRemainderXp(): int
        {
            return (int)(ExperienceUtils::getXpToCompleteLevel($this->getXpLevel()) * $this->getXpProgress());
        }

        public function getCurrentTotalXp(): int
        {
            return ExperienceUtils::getXpToReachLevel($this->getXpLevel()) + $this->getRemainderXp();
        }

        public function setCurrentTotalXp(int $amount): bool
        {
            $newLevel = ExperienceUtils::getLevelFromXp($amount);

            $xpLevel = (int)$newLevel;
            $xpProgress = $newLevel - (int)$newLevel;
            return $this->setXpAndProgress($xpLevel, $xpProgress);
        }

        public function addXp(int $amount, bool $playSound = true): bool
        {
            $amount = min($amount, Limits::INT32_MAX - $this->totalXp);
            $oldLevel = $this->getXpLevel();
            $oldTotal = $this->getCurrentTotalXp();

            if ($this->setCurrentTotalXp($oldTotal + $amount)) {
                if ($amount > 0) {
                    $this->totalXp += $amount;
                }
                if ($playSound) {
                    $newLevel = $this->getXpLevel();
                    $sound = null;
                    if ((int)($newLevel / 5) > (int)($oldLevel / 5)) {
                        $sound = new XpLevelUpSound($newLevel);
                    } elseif ($this->getCurrentTotalXp() > $oldTotal) {
                        $sound = new XpCollectSound();
                    }
                    if ($sound !== null) {
                        if (method_exists($this->entity, 'broadcastSound')) {
                            $this->entity->broadcastSound($sound);
                        } else {
                            $this->entity->getWorld()->addSound($this->entity->getLocation(), $sound);
                        }
                    }
                }

                return true;
            }

            return false;
        }

        public function subtractXp(int $amount): bool
        {
            return $this->addXp(-$amount);
        }

        public function setXpAndProgress(?int $level, ?float $progress): bool
        {
            $ev = new PlayerExperienceChangeEvent($this->entity, $this->getXpLevel(), $this->getXpProgress(), $level, $progress);
            $ev->call();

            if ($ev->isCancelled()) {
                return false;
            }

            $level = $ev->getNewLevel();
            $progress = $ev->getNewProgress();

            if ($level !== null) {
                $this->levelAttr->setValue($level);
                if (method_exists($this->entity, 'setXpLevel')) {
                    $this->entity->setXpLevel((int)$level);
                }
            }

            if ($progress !== null) {
                $this->progressAttr->setValue($progress);
                if (method_exists($this->entity, 'setXp')) {
                    $this->entity->setXp((float)$progress);
                }
            }

            return true;
        }

        /** @internal */
        public function setXpAndProgressNoEvent(int $level, float $progress): void
        {
            $this->levelAttr->setValue($level);
            $this->progressAttr->setValue($progress);
        }

        public function getLifetimeTotalXp(): int
        {
            return $this->totalXp;
        }

        public function setLifetimeTotalXp(int $amount): void
        {
            if ($amount < 0 || $amount > Limits::INT32_MAX) {
                throw new \InvalidArgumentException('XP must be greater than 0 and less than ' . Limits::INT32_MAX);
            }

            $this->totalXp = $amount;
        }

        public function canPickupXp(): bool
        {
            return $this->xpCooldown === 0;
        }

        public function onPickupXp(int $xpValue): void
        {
            $mainHandIndex = -1;
            $offHandIndex = -2;

            $equipment = [];

            // DEGRADACION: `Human` del puente no tiene `getOffHandInventory()` ni `getArmorInventory()`
            // y solo `Player` tiene `getInventory()`; se comprueban antes de invocar.
            if (method_exists($this->entity, 'getInventory')) {
                $item = $this->entity->getInventory()->getItemInHand();
                if ($item instanceof Durable && $item->hasEnchantment(VanillaEnchantments::MENDING())) {
                    $equipment[$mainHandIndex] = $item;
                }
            }
            if (method_exists($this->entity, 'getOffHandInventory')) {
                $item = $this->entity->getOffHandInventory()->getItem(0);
                if ($item instanceof Durable && $item->hasEnchantment(VanillaEnchantments::MENDING())) {
                    $equipment[$offHandIndex] = $item;
                }
            }
            if (method_exists($this->entity, 'getArmorInventory')) {
                foreach ($this->entity->getArmorInventory()->getContents() as $k => $armorItem) {
                    if ($armorItem instanceof Durable && $armorItem->hasEnchantment(VanillaEnchantments::MENDING())) {
                        $equipment[$k] = $armorItem;
                    }
                }
            }

            if (count($equipment) > 0) {
                $k = array_rand($equipment);
                $repairItem = $equipment[$k];
                if ($repairItem->getDamage() > 0) {
                    $repairAmount = min($repairItem->getDamage(), $xpValue * 2);
                    $repairItem->setDamage($repairItem->getDamage() - $repairAmount);
                    $xpValue -= (int)ceil($repairAmount / 2);

                    if ($k === $mainHandIndex && method_exists($this->entity, 'getInventory')) {
                        $this->entity->getInventory()->setItemInHand($repairItem);
                    } elseif ($k === $offHandIndex && method_exists($this->entity, 'getOffHandInventory')) {
                        $this->entity->getOffHandInventory()->setItem(0, $repairItem);
                    } elseif (method_exists($this->entity, 'getArmorInventory')) {
                        $this->entity->getArmorInventory()->setItem($k, $repairItem);
                    }
                }
            }

            $this->addXp($xpValue);
            $this->resetXpCooldown();
        }

        public function resetXpCooldown(int $value = 2): void
        {
            $this->xpCooldown = $value;
        }

        public function tick(int $tickDiff = 1): void
        {
            if ($this->xpCooldown > 0) {
                $this->xpCooldown = max(0, $this->xpCooldown - $tickDiff);
            }
        }

        public function canAttractXpOrbs(): bool
        {
            return $this->canAttractXpOrbs;
        }

        public function setCanAttractXpOrbs(bool $v = true): void
        {
            $this->canAttractXpOrbs = $v;
        }
    }

    /**
     * Gestor de hambre, saturación y agotamiento de un `Human` / `Player`.
     */
    class HungerManager
    {
        private Attribute $hungerAttr;
        private Attribute $saturationAttr;
        private Attribute $exhaustionAttr;

        private int $foodTickTimer = 0;

        private bool $enabled = true;

        public function __construct(
            private Human $entity
        ) {
            $this->hungerAttr = self::fetchAttribute($entity, Attribute::HUNGER);
            $this->saturationAttr = self::fetchAttribute($entity, Attribute::SATURATION);
            $this->exhaustionAttr = self::fetchAttribute($entity, Attribute::EXHAUSTION);
        }

        private static function fetchAttribute(Entity $entity, string $attributeId): Attribute
        {
            $attribute = AttributeFactory::getInstance()->mustGet($attributeId);
            // DEGRADACION: `Entity` del puente no expone `getAttributeMap()` todavía.
            if (method_exists($entity, 'getAttributeMap')) {
                $entity->getAttributeMap()->add($attribute);
            }
            return $attribute;
        }

        public function getFood(): float
        {
            return $this->hungerAttr->getValue();
        }

        public function setFood(float $new): void
        {
            $old = $this->hungerAttr->getValue();
            $this->hungerAttr->setValue($new);

            foreach ([17, 6, 0] as $bound) {
                if (($old > $bound) !== ($new > $bound)) {
                    $this->foodTickTimer = 0;
                    break;
                }
            }
        }

        public function getMaxFood(): float
        {
            return $this->hungerAttr->getMaxValue();
        }

        public function addFood(float $amount): void
        {
            $amount += $this->hungerAttr->getValue();
            $amount = max(min($amount, $this->hungerAttr->getMaxValue()), $this->hungerAttr->getMinValue());
            $this->setFood($amount);
        }

        public function isHungry(): bool
        {
            return $this->getFood() < $this->getMaxFood();
        }

        public function getSaturation(): float
        {
            return $this->saturationAttr->getValue();
        }

        public function setSaturation(float $saturation): void
        {
            $this->saturationAttr->setValue($saturation);
        }

        public function addSaturation(float $amount): void
        {
            $this->saturationAttr->setValue($this->saturationAttr->getValue() + $amount, true);
        }

        public function getExhaustion(): float
        {
            return $this->exhaustionAttr->getValue();
        }

        public function setExhaustion(float $exhaustion): void
        {
            $this->exhaustionAttr->setValue($exhaustion);
        }

        public function exhaust(float $amount, int $cause = PlayerExhaustEvent::CAUSE_CUSTOM): float
        {
            if (!$this->enabled) {
                return 0;
            }
            $evAmount = $amount;
            // DEGRADACION: `Event::hasHandlers()` no existe en el puente; se despacha el evento si no está disponible ese filtro.
            $shouldCall = !method_exists(PlayerExhaustEvent::class, 'hasHandlers') || PlayerExhaustEvent::hasHandlers();
            if ($shouldCall) {
                $ev = new PlayerExhaustEvent($this->entity, $amount, $cause);
                $ev->call();
                if ($ev->isCancelled()) {
                    return 0.0;
                }
                $evAmount = $ev->getAmount();
            }

            $exhaustion = $this->getExhaustion();
            $exhaustion += $evAmount;

            while ($exhaustion >= 4.0) {
                $exhaustion -= 4.0;

                $saturation = $this->getSaturation();
                if ($saturation > 0) {
                    $saturation = max(0, $saturation - 1.0);
                    $this->setSaturation($saturation);
                } else {
                    $food = $this->getFood();
                    if ($food > 0) {
                        $food--;
                        $this->setFood(max($food, 0));
                    }
                }
            }
            $this->setExhaustion($exhaustion);

            return $evAmount;
        }

        public function getFoodTickTimer(): int
        {
            return $this->foodTickTimer;
        }

        public function setFoodTickTimer(int $foodTickTimer): void
        {
            if ($foodTickTimer < 0) {
                throw new \InvalidArgumentException('Expected a non-negative value');
            }
            $this->foodTickTimer = $foodTickTimer;
        }

        public function tick(int $tickDiff = 1): void
        {
            if (!$this->entity->isAlive() || !$this->enabled) {
                return;
            }
            $food = $this->getFood();
            $health = $this->entity->getHealth();
            $difficulty = $this->entity->getWorld()->getDifficulty();

            $this->foodTickTimer += $tickDiff;
            if ($this->foodTickTimer >= 80) {
                $this->foodTickTimer = 0;
            }

            if ($difficulty === World::DIFFICULTY_PEACEFUL && $this->foodTickTimer % 10 === 0) {
                if ($food < $this->getMaxFood()) {
                    $this->addFood(1.0);
                    $food = $this->getFood();
                }
                if ($this->foodTickTimer % 20 === 0 && $health < $this->entity->getMaxHealth()) {
                    $this->applyRegainHealth(new EntityRegainHealthEvent($this->entity, 1, EntityRegainHealthEvent::CAUSE_SATURATION));
                }
            }

            if ($this->foodTickTimer === 0) {
                if ($food >= 18) {
                    if ($health < $this->entity->getMaxHealth()) {
                        $this->applyRegainHealth(new EntityRegainHealthEvent($this->entity, 1, EntityRegainHealthEvent::CAUSE_SATURATION));
                        $this->exhaust(6.0, PlayerExhaustEvent::CAUSE_HEALTH_REGEN);
                    }
                } elseif ($food <= 0) {
                    if (
                        ($difficulty === World::DIFFICULTY_EASY && $health > 10)
                        || ($difficulty === World::DIFFICULTY_NORMAL && $health > 1)
                        || $difficulty === World::DIFFICULTY_HARD
                    ) {
                        $this->entity->attack(new EntityDamageEvent($this->entity, EntityDamageEvent::CAUSE_STARVATION, 1));
                    }
                }
            }

            if ($food <= 6) {
                // DEGRADACION: `Human` del puente no tiene `setSprinting()`, `Player` usa `toggleSprint()`.
                if (method_exists($this->entity, 'setSprinting')) {
                    $this->entity->setSprinting(false);
                } elseif (method_exists($this->entity, 'toggleSprint')) {
                    $this->entity->toggleSprint(false);
                }
            }
        }

        private function applyRegainHealth(EntityRegainHealthEvent $ev): void
        {
            // DEGRADACION: `Living::heal()` no existe en el puente; se ejecuta el evento y se suma salud si no se canceló.
            if (method_exists($this->entity, 'heal')) {
                $this->entity->heal($ev);
                return;
            }
            $ev->call();
            if (!$ev->isCancelled()) {
                $this->entity->setHealth($this->entity->getHealth() + $ev->getAmount());
            }
        }

        public function isEnabled(): bool
        {
            return $this->enabled;
        }

        public function setEnabled(bool $enabled): void
        {
            $this->enabled = $enabled;
        }
    }
}

namespace pocketmine\entity\animation {

    use pocketmine\entity\Human;
    use pocketmine\entity\Living;
    use pocketmine\entity\object\FireworkRocket;
    use pocketmine\entity\object\ItemEntity;
    use pocketmine\entity\projectile\Arrow;
    use pocketmine\entity\Squid;
    use pocketmine\item\Item;
    use pocketmine\network\mcpe\convert\TypeConverter;
    use pocketmine\network\mcpe\protocol\ActorEventPacket;
    use pocketmine\network\mcpe\protocol\AnimatePacket;
    use pocketmine\network\mcpe\protocol\ClientboundPacket;
    use pocketmine\network\mcpe\protocol\types\ActorEvent;

    /**
     * Representa una animación codificable en paquetes de cliente (PM5 `Animation`).
     */
    interface Animation
    {
        /**
         * @return ClientboundPacket[]
         */
        public function encode(): array;
    }

    final class ArmSwingAnimation implements Animation
    {
        public function __construct(private Living $entity)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: `ActorEventPacket` / `ActorEvent` no están en el runtime por defecto;
            // si no existen las clases de protocolo se devuelve `[]`.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->entity->getId(), ActorEvent::ARM_SWING, 0, null),
            ];
        }
    }

    class ArrowShakeAnimation implements Animation
    {
        public function __construct(
            private Arrow $arrow,
            private int $durationInTicks
        ) {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->arrow->getId(), ActorEvent::ARROW_SHAKE, $this->durationInTicks, null),
            ];
        }
    }

    final class ConsumingItemAnimation implements Animation
    {
        public function __construct(
            private Living $entity,
            private Item $item
        ) {
        }

        public function encode(): array
        {
            // DEGRADACION: requiere `ActorEventPacket` y `ItemTranslator::toNetworkId()`, ausentes en el runtime del puente.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            $translator = TypeConverter::getInstance()->getItemTranslator();
            if (!method_exists($translator, 'toNetworkId')) {
                return [];
            }
            [$netId, $netData] = $translator->toNetworkId($this->item);
            return [
                ActorEventPacket::create($this->entity->getId(), ActorEvent::EATING_ITEM, ($netId << 16) | $netData, null),
            ];
        }
    }

    final class CriticalHitAnimation implements Animation
    {
        public function __construct(private Living $entity, private int $particleCount = 55)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `AnimatePacket` no está disponible en el runtime.
            if (!class_exists(AnimatePacket::class)) {
                return [];
            }
            return [
                AnimatePacket::create($this->entity->getId(), AnimatePacket::ACTION_CRITICAL_HIT, $this->particleCount),
            ];
        }
    }

    final class DeathAnimation implements Animation
    {
        public function __construct(private Living $entity)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->entity->getId(), ActorEvent::DEATH_ANIMATION, 0, null),
            ];
        }
    }

    final class FireworkParticlesAnimation implements Animation
    {
        public function __construct(
            private FireworkRocket $entity
        ) {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->entity->getId(), ActorEvent::FIREWORK_PARTICLES, 0, null),
            ];
        }
    }

    final class HurtAnimation implements Animation
    {
        public function __construct(private Living $entity)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->entity->getId(), ActorEvent::HURT_ANIMATION, 0, null),
            ];
        }
    }

    final class ItemEntityStackSizeChangeAnimation implements Animation
    {
        public function __construct(
            private ItemEntity $itemEntity,
            private int $newStackSize
        ) {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->itemEntity->getId(), ActorEvent::ITEM_ENTITY_MERGE, $this->newStackSize, null),
            ];
        }
    }

    class MagicHitAnimation implements Animation
    {
        public function __construct(private Living $entity, private int $particleCount = 15)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `AnimatePacket` no está disponible en el runtime.
            if (!class_exists(AnimatePacket::class)) {
                return [];
            }
            return [
                AnimatePacket::create($this->entity->getId(), AnimatePacket::ACTION_MAGICAL_CRITICAL_HIT, $this->particleCount),
            ];
        }
    }

    final class RespawnAnimation implements Animation
    {
        public function __construct(private Living $entity)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->entity->getId(), ActorEvent::RESPAWN, 0, null),
            ];
        }
    }

    final class SquidInkCloudAnimation implements Animation
    {
        public function __construct(private Squid $squid)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->squid->getId(), ActorEvent::SQUID_INK_CLOUD, 0, null),
            ];
        }
    }

    final class TotemUseAnimation implements Animation
    {
        public function __construct(private Human $human)
        {
        }

        public function encode(): array
        {
            // DEGRADACION: devuelve `[]` si `ActorEventPacket` no está disponible en el runtime.
            if (!class_exists(ActorEventPacket::class) || !class_exists(ActorEvent::class)) {
                return [];
            }
            return [
                ActorEventPacket::create($this->human->getId(), ActorEvent::CONSUME_TOTEM, 0, null),
            ];
        }
    }
}

namespace pocketmine\entity\effect {

    use pocketmine\color\Color;
    use pocketmine\lang\KnownTranslationFactory;
    use pocketmine\utils\RegistrySource;

    /**
     * Fuente de definición de efectos vanilla de PM5 (`VanillaEffectsInputs`).
     *
     * @internal
     * @phpstan-extends RegistrySource<Effect>
     */
    final class VanillaEffectsInputs extends RegistrySource
    {
        public function getTargetClassName(): string
        {
            return 'VanillaEffects';
        }

        public function getTargetClassDocComment(): array
        {
            return ['Allows getting any vanilla entity effect implemented by PocketMine-MP'];
        }

        protected function setup(): void
        {
            $this->register('absorption', new AbsorptionEffect(KnownTranslationFactory::potion_absorption(), new Color(0x25, 0x52, 0xa5)));
            $this->register('blindness', new Effect(KnownTranslationFactory::potion_blindness(), new Color(0x1f, 0x1f, 0x23), true));
            $this->register('conduit_power', new Effect(KnownTranslationFactory::potion_conduitPower(), new Color(0x1d, 0xc2, 0xd1)));
            $this->register('darkness', new Effect(KnownTranslationFactory::effect_darkness(), new Color(0x29, 0x27, 0x21), true, 600, false));
            $this->register('fatal_poison', new PoisonEffect(KnownTranslationFactory::potion_poison(), new Color(0x4e, 0x93, 0x31), true, 600, true, true));
            $this->register('fire_resistance', new Effect(KnownTranslationFactory::potion_fireResistance(), new Color(0xe4, 0x9a, 0x3a)));
            $this->register('haste', new Effect(KnownTranslationFactory::potion_digSpeed(), new Color(0xd9, 0xc0, 0x43)));
            $this->register('health_boost', new HealthBoostEffect(KnownTranslationFactory::potion_healthBoost(), new Color(0xf8, 0x7d, 0x23)));
            $this->register('hunger', new HungerEffect(KnownTranslationFactory::potion_hunger(), new Color(0x58, 0x76, 0x53), true));
            $this->register('instant_damage', new InstantDamageEffect(KnownTranslationFactory::potion_harm(), new Color(0x43, 0x0a, 0x09), true, false));
            $this->register('instant_health', new InstantHealthEffect(KnownTranslationFactory::potion_heal(), new Color(0xf8, 0x24, 0x23), false, false));
            $this->register('invisibility', new InvisibilityEffect(KnownTranslationFactory::potion_invisibility(), new Color(0x7f, 0x83, 0x92)));
            $this->register('jump_boost', new Effect(KnownTranslationFactory::potion_jump(), new Color(0x22, 0xff, 0x4c)));
            $this->register('levitation', new LevitationEffect(KnownTranslationFactory::potion_levitation(), new Color(0xce, 0xff, 0xff)));
            $this->register('mining_fatigue', new Effect(KnownTranslationFactory::potion_digSlowDown(), new Color(0x4a, 0x42, 0x17), true));
            $this->register('nausea', new Effect(KnownTranslationFactory::potion_confusion(), new Color(0x55, 0x1d, 0x4a), true));
            $this->register('night_vision', new Effect(KnownTranslationFactory::potion_nightVision(), new Color(0x1f, 0x1f, 0xa1)));
            $this->register('poison', new PoisonEffect(KnownTranslationFactory::potion_poison(), new Color(0x4e, 0x93, 0x31), true));
            $this->register('regeneration', new RegenerationEffect(KnownTranslationFactory::potion_regeneration(), new Color(0xcd, 0x5c, 0xab)));
            $this->register('resistance', new Effect(KnownTranslationFactory::potion_resistance(), new Color(0x99, 0x45, 0x3a)));
            $this->register('saturation', new SaturationEffect(KnownTranslationFactory::potion_saturation(), new Color(0xf8, 0x24, 0x23)));
            $this->register('slowness', new SlownessEffect(KnownTranslationFactory::potion_moveSlowdown(), new Color(0x5a, 0x6c, 0x81), true));
            $this->register('speed', new SpeedEffect(KnownTranslationFactory::potion_moveSpeed(), new Color(0x7c, 0xaf, 0xc6)));
            $this->register('strength', new Effect(KnownTranslationFactory::potion_damageBoost(), new Color(0x93, 0x24, 0x23)));
            $this->register('water_breathing', new Effect(KnownTranslationFactory::potion_waterBreathing(), new Color(0x2e, 0x52, 0x99)));
            $this->register('weakness', new Effect(KnownTranslationFactory::potion_weakness(), new Color(0x48, 0x4d, 0x48), true));
            $this->register('wither', new WitherEffect(KnownTranslationFactory::potion_wither(), new Color(0x35, 0x2a, 0x27), true));
        }

        private function register(string $name, Effect $effect): void
        {
            $this->registerValue($name, $effect);
        }
    }
}

namespace pocketmine\entity\object {

    use pocketmine\data\bedrock\EffectIdMap;
    use pocketmine\data\bedrock\PotionTypeIds;
    use pocketmine\entity\effect\EffectCollection;
    use pocketmine\entity\effect\EffectInstance;
    use pocketmine\entity\effect\InstantEffect;
    use pocketmine\entity\Entity;
    use pocketmine\entity\EntitySizeInfo;
    use pocketmine\entity\Living;
    use pocketmine\event\entity\AreaEffectCloudApplyEvent;
    use pocketmine\math\Vector3;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\tag\ListTag;
    use pocketmine\network\mcpe\protocol\types\entity\EntityIds;
    use pocketmine\network\mcpe\protocol\types\entity\EntityMetadataCollection;
    use pocketmine\network\mcpe\protocol\types\entity\EntityMetadataProperties;
    use pocketmine\utils\Binary;
    use pocketmine\world\Location;
    use pocketmine\world\particle\PotionSplashParticle;

    /**
     * Nube de efecto de área (`AreaEffectCloud`).
     */
    class AreaEffectCloud extends Entity
    {
        public const NETWORK_TYPE_ID = 'minecraft:area_effect_cloud';

        public const DEFAULT_DURATION = 600;
        public const DEFAULT_DURATION_CHANGE_ON_USE = 0;

        public const UPDATE_DELAY = 10;
        public const REAPPLICATION_DELAY = 40;

        public const DEFAULT_RADIUS = 3.0;
        public const DEFAULT_RADIUS_CHANGE_ON_PICKUP = -0.5;
        public const DEFAULT_RADIUS_CHANGE_ON_USE = -0.5;
        public const DEFAULT_RADIUS_CHANGE_PER_TICK = -(self::DEFAULT_RADIUS / self::DEFAULT_DURATION);

        protected const TAG_POTION_ID = 'PotionId';
        protected const TAG_SPAWN_TICK = 'SpawnTick';
        protected const TAG_DURATION = 'Duration';
        protected const TAG_PICKUP_COUNT = 'PickupCount';
        protected const TAG_DURATION_ON_USE = 'DurationOnUse';
        protected const TAG_REAPPLICATION_DELAY = 'ReapplicationDelay';
        protected const TAG_INITIAL_RADIUS = 'InitialRadius';
        protected const TAG_RADIUS = 'Radius';
        protected const TAG_RADIUS_CHANGE_ON_PICKUP = 'RadiusChangeOnPickup';
        protected const TAG_RADIUS_ON_USE = 'RadiusOnUse';
        protected const TAG_RADIUS_PER_TICK = 'RadiusPerTick';
        protected const TAG_EFFECTS = 'mobEffects';

        public static function getNetworkTypeId(): string
        {
            return class_exists(EntityIds::class) ? EntityIds::AREA_EFFECT_CLOUD : self::NETWORK_TYPE_ID;
        }

        protected int $age = 0;

        protected EffectCollection $effectCollection;

        /** @var array<int|string, int> entity ID => expiración */
        protected array $victims = [];

        protected int $maxAge = self::DEFAULT_DURATION;
        protected int $maxAgeChangeOnUse = self::DEFAULT_DURATION_CHANGE_ON_USE;

        protected int $reapplicationDelay = self::REAPPLICATION_DELAY;

        protected int $pickupCount = 0;
        protected float $radiusChangeOnPickup = self::DEFAULT_RADIUS_CHANGE_ON_PICKUP;

        protected float $initialRadius = self::DEFAULT_RADIUS;
        protected float $radius = self::DEFAULT_RADIUS;
        protected float $radiusChangeOnUse = self::DEFAULT_RADIUS_CHANGE_ON_USE;
        protected float $radiusChangePerTick = self::DEFAULT_RADIUS_CHANGE_PER_TICK;

        protected bool $networkPropertiesDirty = false;

        /**
         * DEGRADACION: acepta `\pocketmine\world\Location` (padre de `\pocketmine\entity\Location`)
         * porque `Entity::getLocation()` / `Player::getLocation()` devuelven `world\Location`.
         */
        public function __construct(
            Location $location,
            ?CompoundTag $nbt = null
        ) {
            $this->location = $location;
            $this->world = $location->getWorld();
            $this->motion = new Vector3(0.0, 0.0, 0.0);
            $this->initEntity($nbt ?? CompoundTag::create());
        }

        protected function getInitialSizeInfo(): EntitySizeInfo
        {
            return new EntitySizeInfo(0.5, $this->radius * 2);
        }

        protected function getInitialDragMultiplier(): float
        {
            return 0.0;
        }

        protected function getInitialGravity(): float
        {
            return 0.0;
        }

        protected function initEntity(CompoundTag $nbt): void
        {
            if (method_exists(Entity::class, 'initEntity')) {
                parent::initEntity($nbt);
            }

            $this->effectCollection = new EffectCollection();
            // DEGRADACION: `EffectCollection` del puente no tiene `getEffectAddHooks()` / `setEffectFilterForBubbles()`.
            if (method_exists($this->effectCollection, 'getEffectAddHooks')) {
                $this->effectCollection->getEffectAddHooks()->add(function (): void {
                    $this->networkPropertiesDirty = true;
                });
            }
            if (method_exists($this->effectCollection, 'getEffectRemoveHooks')) {
                $this->effectCollection->getEffectRemoveHooks()->add(function (): void {
                    $this->networkPropertiesDirty = true;
                });
            }
            if (method_exists($this->effectCollection, 'setEffectFilterForBubbles')) {
                $this->effectCollection->setEffectFilterForBubbles(static fn (EffectInstance $e): bool => $e->isVisible());
            }

            $worldTime = $this->getWorld()->getTime();
            $spawnTick = $nbt->hasTag(self::TAG_SPAWN_TICK) ? $nbt->getLong(self::TAG_SPAWN_TICK) : $worldTime;
            $this->age = max($worldTime - $spawnTick, 0);
            $this->maxAge = $nbt->hasTag(self::TAG_DURATION) ? $nbt->getInt(self::TAG_DURATION) : self::DEFAULT_DURATION;
            $this->maxAgeChangeOnUse = $nbt->hasTag(self::TAG_DURATION_ON_USE) ? $nbt->getInt(self::TAG_DURATION_ON_USE) : self::DEFAULT_DURATION_CHANGE_ON_USE;
            $this->pickupCount = $nbt->hasTag(self::TAG_PICKUP_COUNT) ? $nbt->getInt(self::TAG_PICKUP_COUNT) : 0;
            $this->reapplicationDelay = $nbt->hasTag(self::TAG_REAPPLICATION_DELAY) ? $nbt->getInt(self::TAG_REAPPLICATION_DELAY) : self::REAPPLICATION_DELAY;

            $this->initialRadius = $nbt->hasTag(self::TAG_INITIAL_RADIUS) ? $nbt->getFloat(self::TAG_INITIAL_RADIUS) : self::DEFAULT_RADIUS;
            $this->setRadius($nbt->hasTag(self::TAG_RADIUS) ? $nbt->getFloat(self::TAG_RADIUS) : $this->initialRadius);
            $this->radiusChangeOnPickup = $nbt->hasTag(self::TAG_RADIUS_CHANGE_ON_PICKUP) ? $nbt->getFloat(self::TAG_RADIUS_CHANGE_ON_PICKUP) : self::DEFAULT_RADIUS_CHANGE_ON_PICKUP;
            $this->radiusChangeOnUse = $nbt->hasTag(self::TAG_RADIUS_ON_USE) ? $nbt->getFloat(self::TAG_RADIUS_ON_USE) : self::DEFAULT_RADIUS_CHANGE_ON_USE;
            $this->radiusChangePerTick = $nbt->hasTag(self::TAG_RADIUS_PER_TICK) ? $nbt->getFloat(self::TAG_RADIUS_PER_TICK) : self::DEFAULT_RADIUS_CHANGE_PER_TICK;

            $effectsTag = $nbt->getTag(self::TAG_EFFECTS);
            if ($effectsTag instanceof ListTag) {
                foreach ($effectsTag as $e) {
                    if (!$e instanceof CompoundTag || !$e->hasTag('Id')) {
                        continue;
                    }
                    $effect = EffectIdMap::getInstance()->fromId($e->getByte('Id'));
                    if ($effect === null) {
                        continue;
                    }

                    $this->effectCollection->add(new EffectInstance(
                        $effect,
                        $e->hasTag('Duration') ? $e->getInt('Duration') : null,
                        $e->hasTag('Amplifier') ? Binary::unsignByte($e->getByte('Amplifier')) : 0,
                        ($e->hasTag('ShowParticles') ? $e->getByte('ShowParticles') : 1) !== 0,
                        ($e->hasTag('Ambient') ? $e->getByte('Ambient') : 0) !== 0
                    ));
                }
            }
        }

        public function saveNBT(): CompoundTag
        {
            $nbt = method_exists(Entity::class, 'saveNBT') ? parent::saveNBT() : CompoundTag::create();

            $nbt->setLong(self::TAG_SPAWN_TICK, $this->getWorld()->getTime() - $this->age);
            $nbt->setShort(self::TAG_POTION_ID, PotionTypeIds::WATER);
            $nbt->setInt(self::TAG_DURATION, $this->maxAge);
            $nbt->setInt(self::TAG_DURATION_ON_USE, $this->maxAgeChangeOnUse);
            $nbt->setInt(self::TAG_PICKUP_COUNT, $this->pickupCount);
            $nbt->setInt(self::TAG_REAPPLICATION_DELAY, $this->reapplicationDelay);
            $nbt->setFloat(self::TAG_INITIAL_RADIUS, $this->initialRadius);
            $nbt->setFloat(self::TAG_RADIUS, $this->radius);
            $nbt->setFloat(self::TAG_RADIUS_CHANGE_ON_PICKUP, $this->radiusChangeOnPickup);
            $nbt->setFloat(self::TAG_RADIUS_ON_USE, $this->radiusChangeOnUse);
            $nbt->setFloat(self::TAG_RADIUS_PER_TICK, $this->radiusChangePerTick);

            if (count($this->effectCollection->all()) > 0) {
                $effects = [];
                foreach ($this->effectCollection->all() as $effect) {
                    $id = EffectIdMap::getInstance()->toId($effect->getType());
                    if ($id === null) {
                        continue;
                    }
                    $effects[] = CompoundTag::create()
                        ->setByte('Id', $id)
                        ->setByte('Amplifier', Binary::signByte($effect->getAmplifier()))
                        ->setInt('Duration', $effect->isInfinite() ? -1 : $effect->getDuration())
                        ->setByte('Ambient', $effect->isAmbient() ? 1 : 0)
                        ->setByte('ShowParticles', $effect->isVisible() ? 1 : 0);
                }
                if (count($effects) > 0) {
                    $nbt->setTag(self::TAG_EFFECTS, new ListTag($effects));
                }
            }

            return $nbt;
        }

        public function isFireProof(): bool
        {
            return true;
        }

        public function canBeCollidedWith(): bool
        {
            return false;
        }

        public function getAge(): int
        {
            return $this->age;
        }

        public function getEffects(): EffectCollection
        {
            return $this->effectCollection;
        }

        public function getInitialRadius(): float
        {
            return $this->initialRadius;
        }

        public function getRadius(): float
        {
            return $this->radius;
        }

        public function setRadius(float $radius): void
        {
            $this->radius = $radius;
            $this->size = $this->getInitialSizeInfo();
            $this->networkPropertiesDirty = true;
        }

        public function getRadiusChangeOnPickup(): float
        {
            return $this->radiusChangeOnPickup;
        }

        public function setRadiusChangeOnPickup(float $radiusChangeOnPickup): void
        {
            $this->radiusChangeOnPickup = $radiusChangeOnPickup;
        }

        public function getRadiusChangeOnUse(): float
        {
            return $this->radiusChangeOnUse;
        }

        public function setRadiusChangeOnUse(float $radiusChangeOnUse): void
        {
            $this->radiusChangeOnUse = $radiusChangeOnUse;
        }

        public function getRadiusChangePerTick(): float
        {
            return $this->radiusChangePerTick;
        }

        public function setRadiusChangePerTick(float $radiusChangePerTick): void
        {
            $this->radiusChangePerTick = $radiusChangePerTick;
        }

        public function getMaxAge(): int
        {
            return $this->maxAge;
        }

        public function setMaxAge(int $maxAge): void
        {
            $this->maxAge = $maxAge;
        }

        public function getMaxAgeChangeOnUse(): int
        {
            return $this->maxAgeChangeOnUse;
        }

        public function setMaxAgeChangeOnUse(int $maxAgeChangeOnUse): void
        {
            $this->maxAgeChangeOnUse = $maxAgeChangeOnUse;
        }

        public function getReapplicationDelay(): int
        {
            return $this->reapplicationDelay;
        }

        public function setReapplicationDelay(int $delay): void
        {
            $this->reapplicationDelay = $delay;
        }

        protected function entityBaseTick(int $tickDiff = 1): bool
        {
            $hasUpdate = method_exists(Entity::class, 'entityBaseTick') ? parent::entityBaseTick($tickDiff) : false;

            $this->age += $tickDiff;
            $radius = $this->radius + ($this->radiusChangePerTick * $tickDiff);
            if ($radius < 0.5) {
                $this->despawnCloud();
                return true;
            }
            $this->setRadius($radius);
            if ($this->age >= self::UPDATE_DELAY && ($this->age % self::UPDATE_DELAY) === 0) {
                if ($this->age > $this->maxAge) {
                    $this->despawnCloud();
                    return true;
                }

                foreach ($this->victims as $entityId => $expiration) {
                    if ($this->age >= $expiration) {
                        unset($this->victims[$entityId]);
                    }
                }

                $entities = [];
                $radiusChange = 0.0;
                $maxAgeChange = 0;
                $loc = $this->getLocation();
                foreach ($this->getWorld()->getCollidingEntities($this->getBoundingBox(), $this) as $entity) {
                    if (!$entity instanceof Living || isset($this->victims[$entity->getId()])) {
                        continue;
                    }
                    $entityPosition = $entity->getPosition();
                    $xDiff = $entityPosition->getX() - $loc->getX();
                    $zDiff = $entityPosition->getZ() - $loc->getZ();
                    if (($xDiff ** 2 + $zDiff ** 2) > $this->radius ** 2) {
                        continue;
                    }
                    $entities[] = $entity;
                    if ($this->radiusChangeOnUse !== 0.0) {
                        $radiusChange += $this->radiusChangeOnUse;
                        if ($this->radius + $radiusChange <= 0) {
                            break;
                        }
                    }
                    if ($this->maxAgeChangeOnUse !== 0) {
                        $maxAgeChange += $this->maxAgeChangeOnUse;
                        if ($this->maxAge + $maxAgeChange <= 0) {
                            break;
                        }
                    }
                }
                if (count($entities) === 0) {
                    return $hasUpdate;
                }

                $ev = new AreaEffectCloudApplyEvent($this, $entities);
                $ev->call();
                if ($ev->isCancelled()) {
                    return $hasUpdate;
                }

                foreach ($ev->getAffectedEntities() as $entity) {
                    foreach ($this->effectCollection->all() as $effect) {
                        $effect = clone $effect;
                        if ($effect->getType() instanceof InstantEffect) {
                            $effect->getType()->applyEffect($entity, $effect, 0.5, $this);
                        } else {
                            $entity->getEffects()->add($effect->setDuration((int)round($effect->getDuration() / 4)));
                        }
                    }
                    if ($this->reapplicationDelay !== 0) {
                        $this->victims[$entity->getId()] = $this->age + $this->reapplicationDelay;
                    }
                }

                $radius = $this->radius + $radiusChange;
                $maxAge = $this->maxAge + $maxAgeChange;
                if ($radius <= 0 || $maxAge <= 0) {
                    $this->despawnCloud();
                    return true;
                }
                $this->setRadius($radius);
                $this->setMaxAge($maxAge);
                $hasUpdate = true;
            }

            return $hasUpdate;
        }

        private function despawnCloud(): void
        {
            if (method_exists($this, 'flagForDespawn')) {
                $this->flagForDespawn();
            } else {
                $this->kill();
            }
        }

        protected function syncNetworkData(EntityMetadataCollection $properties): void
        {
            if (method_exists(Entity::class, 'syncNetworkData')) {
                parent::syncNetworkData($properties);
            }

            $properties->setFloat(EntityMetadataProperties::AREA_EFFECT_CLOUD_RADIUS, $this->radius);
            $color = count($this->effectCollection->all()) === 0
                ? PotionSplashParticle::DEFAULT_COLOR()
                : (method_exists($this->effectCollection, 'getBubbleColor')
                    ? $this->effectCollection->getBubbleColor()
                    : $this->effectCollection->all()[0]->getColor());
            $properties->setInt(EntityMetadataProperties::POTION_COLOR, Binary::signInt($color->toARGB()));

            $properties->setByte(EntityMetadataProperties::POTION_AMBIENT, 0);
            $properties->setInt(EntityMetadataProperties::AREA_EFFECT_CLOUD_DURATION, -1);
            $properties->setFloat(EntityMetadataProperties::AREA_EFFECT_CLOUD_RADIUS_CHANGE_ON_PICKUP, 0);
            $properties->setFloat(EntityMetadataProperties::AREA_EFFECT_CLOUD_RADIUS_PER_TICK, 0);
            $properties->setInt(EntityMetadataProperties::AREA_EFFECT_CLOUD_SPAWN_TIME, 0);
            $properties->setFloat(EntityMetadataProperties::AREA_EFFECT_CLOUD_PICKUP_COUNT, 0);
            $properties->setInt(EntityMetadataProperties::AREA_EFFECT_CLOUD_WAITING, 0);
        }

        protected function destroyCycles(): void
        {
            $this->effectCollection = new EffectCollection();
            if (method_exists(Entity::class, 'destroyCycles')) {
                parent::destroyCycles();
            }
        }
    }
}

namespace pocketmine\entity\projectile {

    use pocketmine\block\Block;
    use pocketmine\entity\Entity;
    use pocketmine\entity\EntitySizeInfo;
    use pocketmine\entity\Living;
    use pocketmine\event\entity\EntityItemPickupEvent;
    use pocketmine\inventory\Inventory;
    use pocketmine\item\Item;
    use pocketmine\math\RayTraceResult;
    use pocketmine\math\Vector3;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\network\mcpe\EntityEventBroadcaster;
    use pocketmine\network\mcpe\NetworkBroadcastUtils;
    use pocketmine\network\mcpe\protocol\types\entity\EntityIds;
    use pocketmine\network\mcpe\protocol\types\entity\EntityMetadataCollection;
    use pocketmine\network\mcpe\protocol\types\entity\EntityMetadataFlags;
    use pocketmine\player\Player;
    use pocketmine\world\Location;
    use pocketmine\world\sound\TridentHitBlockSound;
    use pocketmine\world\sound\TridentHitEntitySound;

    /**
     * Interfaz marcadora para entidades capaces de lanzar proyectiles.
     */
    interface ProjectileSource
    {
    }

    /**
     * Proyectil de tridente lanzado (`pocketmine\entity\projectile\Trident`).
     */
    class Trident extends Projectile
    {
        public const NETWORK_TYPE_ID = 'minecraft:thrown_trident';

        public const TAG_ITEM = 'Trident';
        protected const TAG_SPAWNED_IN_CREATIVE = 'isCreative';

        public static function getNetworkTypeId(): string
        {
            return class_exists(EntityIds::class) ? EntityIds::THROWN_TRIDENT : self::NETWORK_TYPE_ID;
        }

        protected Item $item;

        protected float $damage = 8.0;

        protected bool $canCollide = true;

        protected bool $spawnedInCreative = false;

        protected int|string|null $ownerId = null;

        protected ?Block $blockHit = null;

        protected bool $networkPropertiesDirty = false;

        /**
         * DEGRADACION: acepta `\pocketmine\world\Location` (padre de `\pocketmine\entity\Location`)
         * y delega a `Projectile::__construct` pasando `$shootingEntity` solo si es `Living`.
         */
        public function __construct(
            Location $location,
            Item $item,
            ?Entity $shootingEntity,
            ?CompoundTag $nbt = null
        ) {
            if ($item->isNull()) {
                throw new \InvalidArgumentException('Trident must have a count of at least 1');
            }
            $this->item = clone $item;
            $this->ownerId = $shootingEntity?->getId();
            parent::__construct($location, $shootingEntity instanceof Living ? $shootingEntity : null);
            $this->world = $location->getWorld();
            if ($nbt !== null) {
                $this->initEntity($nbt);
            }
        }

        public function getResultDamage(): float
        {
            return $this->damage;
        }

        protected function getInitialSizeInfo(): EntitySizeInfo
        {
            return new EntitySizeInfo(0.35, 0.25);
        }

        protected function getInitialDragMultiplier(): float
        {
            return 0.01;
        }

        protected function getInitialGravity(): float
        {
            return 0.1;
        }

        protected function initEntity(CompoundTag $nbt): void
        {
            if (method_exists(Projectile::class, 'initEntity')) {
                parent::initEntity($nbt);
            }

            $this->spawnedInCreative = ($nbt->hasTag(self::TAG_SPAWNED_IN_CREATIVE) ? $nbt->getByte(self::TAG_SPAWNED_IN_CREATIVE) : 0) === 1;
        }

        public function saveNBT(): CompoundTag
        {
            $nbt = method_exists(Projectile::class, 'saveNBT') ? parent::saveNBT() : CompoundTag::create();
            $nbt->setTag(self::TAG_ITEM, $this->item->nbtSerialize());
            $nbt->setByte(self::TAG_SPAWNED_IN_CREATIVE, $this->spawnedInCreative ? 1 : 0);
            return $nbt;
        }

        protected function onFirstUpdate(int $currentTick): void
        {
            $owner = method_exists($this, 'getOwningEntity') ? $this->getOwningEntity() : null;
            $this->spawnedInCreative = $owner instanceof Player && $owner->isCreative();

            if (method_exists(Projectile::class, 'onFirstUpdate')) {
                parent::onFirstUpdate($currentTick);
            }
        }

        protected function entityBaseTick(int $tickDiff = 1): bool
        {
            if ($this->closed) {
                return false;
            }
            return method_exists(Projectile::class, 'entityBaseTick') ? parent::entityBaseTick($tickDiff) : false;
        }

        protected function despawnsOnEntityHit(): bool
        {
            return false;
        }

        protected function onHitEntity(Entity $entityHit, RayTraceResult $hitResult): void
        {
            if (method_exists(Projectile::class, 'onHitEntity')) {
                parent::onHitEntity($entityHit, $hitResult);
            }

            $this->canCollide = false;
            $sound = new TridentHitEntitySound();
            if (method_exists($this, 'broadcastSound')) {
                $this->broadcastSound($sound);
            } else {
                $this->getWorld()->addSound($this->getLocation(), $sound);
            }
            $motion = $this->getMotion();
            $this->setMotion(new Vector3($motion->x * -0.01, $motion->y * -0.1, $motion->z * -0.01));
        }

        protected function onHitBlock(Block $blockHit, RayTraceResult $hitResult): void
        {
            if (method_exists(Projectile::class, 'onHitBlock')) {
                parent::onHitBlock($blockHit, $hitResult);
            }
            $this->blockHit = $blockHit;
            $this->canCollide = true;
            $sound = new TridentHitBlockSound();
            if (method_exists($this, 'broadcastSound')) {
                $this->broadcastSound($sound);
            } else {
                $this->getWorld()->addSound($this->getLocation(), $sound);
            }
        }

        public function getItem(): Item
        {
            return clone $this->item;
        }

        public function setItem(Item $item): void
        {
            if ($item->isNull()) {
                throw new \InvalidArgumentException('Trident must have a count of at least 1');
            }
            if ($this->item->hasEnchantments() !== $item->hasEnchantments()) {
                $this->networkPropertiesDirty = true;
            }
            $this->item = clone $item;
        }

        public function canCollideWith(Entity $entity): bool
        {
            return $this->canCollide
                && $entity->getId() !== $this->ownerId
                && (!method_exists(Projectile::class, 'canCollideWith') || parent::canCollideWith($entity));
        }

        public function onCollideWithPlayer(Player $player): void
        {
            if ($this->blockHit !== null) {
                $this->pickup($player);
            }
        }

        private function pickup(Player $player): void
        {
            $shouldDespawn = false;

            $playerInventory = $player->getInventory();
            $item = $this->getItem();
            // DEGRADACION: `PlayerInventory` del puente no implementa `Inventory`; si no la implementa se pasa `null` al evento.
            $eventInventory = $playerInventory instanceof Inventory ? $playerInventory : null;
            $ev = new EntityItemPickupEvent($player, $this, $item, $eventInventory);

            $hasFiniteResources = method_exists($player, 'hasFiniteResources')
                ? $player->hasFiniteResources()
                : (!$player->isCreative() && !$player->isSpectator());
            $canAdd = method_exists($playerInventory, 'canAddItem')
                ? $playerInventory->canAddItem($ev->getItem())
                : ($playerInventory->firstEmpty() !== -1);
            if ($hasFiniteResources && !$canAdd) {
                $ev->cancel();
            }
            if ($this->spawnedInCreative) {
                $ev->cancel();
                $shouldDespawn = true;
            }

            $ev->call();
            if (!$ev->isCancelled()) {
                if ($ev->getInventory() !== null) {
                    $ev->getInventory()->addItem($ev->getItem());
                } else {
                    $playerInventory->addItem($ev->getItem());
                }
                $shouldDespawn = true;
            }

            if ($shouldDespawn) {
                if (class_exists(NetworkBroadcastUtils::class) && method_exists($this, 'getViewers')) {
                    NetworkBroadcastUtils::broadcastEntityEvent(
                        $this->getViewers(),
                        fn (EntityEventBroadcaster $broadcaster, array $recipients) => $broadcaster->onPickUpItem($recipients, $player, $this)
                    );
                }
                if (method_exists($this, 'flagForDespawn')) {
                    $this->flagForDespawn();
                } else {
                    $this->kill();
                }
            }
        }

        protected function syncNetworkData(EntityMetadataCollection $properties): void
        {
            if (method_exists(Projectile::class, 'syncNetworkData')) {
                parent::syncNetworkData($properties);
            }

            $properties->setGenericFlag(EntityMetadataFlags::ENCHANTED, $this->item->hasEnchantments());
        }
    }
}

namespace pocketmine\player {

    use pocketmine\block\Block;
    use pocketmine\entity\animation\ArmSwingAnimation;
    use pocketmine\entity\effect\VanillaEffects;
    use pocketmine\entity\Skin;
    use pocketmine\item\enchantment\VanillaEnchantments;
    use pocketmine\math\Facing;
    use pocketmine\math\Vector3;
    use pocketmine\nbt\BigEndianNbtSerializer;
    use pocketmine\nbt\NbtDataException;
    use pocketmine\nbt\tag\CompoundTag;
    use pocketmine\nbt\TreeRoot;
    use pocketmine\network\mcpe\protocol\LevelEventPacket;
    use pocketmine\network\mcpe\protocol\types\LevelEvent;
    use pocketmine\utils\LegacyEnumShimTrait;
    use pocketmine\utils\TextFormat;
    use pocketmine\uuid\Uuid;
    use pocketmine\world\particle\BlockPunchParticle;
    use pocketmine\world\sound\BlockPunchSound;
    use pocketmine\world\World;
    use Ramsey\Uuid\UuidInterface;

    /**
     * Selector espiral de chunks alrededor de una posición central (PM5 `ChunkSelector`).
     */
    final class ChunkSelector
    {
        /**
         * @return \Generator|int[]
         * @phpstan-return \Generator<int, int, void, void>
         */
        public function selectChunks(int $radius, int $centerX, int $centerZ): \Generator
        {
            for ($subRadius = 0; $subRadius < $radius; $subRadius++) {
                $subRadiusSquared = $subRadius ** 2;
                $nextSubRadiusSquared = ($subRadius + 1) ** 2;
                $minX = (int)($subRadius / M_SQRT2);

                $lastZ = 0;

                for ($x = $subRadius; $x >= $minX; --$x) {
                    for ($z = $lastZ; $z <= $x; ++$z) {
                        $distanceSquared = ($x ** 2 + $z ** 2);
                        if ($distanceSquared < $subRadiusSquared) {
                            continue;
                        } elseif ($distanceSquared >= $nextSubRadiusSquared) {
                            break;
                        }

                        $lastZ = $z;

                        yield $subRadius => World::chunkHash($centerX + $x, $centerZ + $z);
                        yield $subRadius => World::chunkHash($centerX - $x - 1, $centerZ + $z);
                        yield $subRadius => World::chunkHash($centerX + $x, $centerZ - $z - 1);
                        yield $subRadius => World::chunkHash($centerX - $x - 1, $centerZ - $z - 1);

                        if ($x !== $z) {
                            yield $subRadius => World::chunkHash($centerX + $z, $centerZ + $x);
                            yield $subRadius => World::chunkHash($centerX - $z - 1, $centerZ + $x);
                            yield $subRadius => World::chunkHash($centerX + $z, $centerZ - $x - 1);
                            yield $subRadius => World::chunkHash($centerX - $z - 1, $centerZ - $x - 1);
                        }
                    }
                }
            }
        }
    }

    /**
     * Excepción lanzada al fallar la carga de datos de un jugador.
     */
    final class PlayerDataLoadException extends \RuntimeException
    {
    }

    /**
     * Excepción lanzada al fallar el guardado de datos de un jugador.
     */
    final class PlayerDataSaveException extends \RuntimeException
    {
    }

    /**
     * Proveedor de almacenamiento persistente de datos de jugador (PM5 `PlayerDataProvider`).
     */
    interface PlayerDataProvider
    {
        public function hasData(string $name): bool;

        /**
         * @throws PlayerDataLoadException
         */
        public function loadData(string $name): ?CompoundTag;

        /**
         * @throws PlayerDataSaveException
         */
        public function saveData(string $name, CompoundTag $data): void;
    }

    /**
     * Almacena los datos de cada jugador en un fichero `.dat` comprimido con gzip (NBT big-endian).
     */
    final class DatFilePlayerDataProvider implements PlayerDataProvider
    {
        public function __construct(
            private string $path
        ) {
        }

        private function getPlayerDataPath(string $username): string
        {
            // DEGRADACION: `Symfony\Component\Filesystem\Path` no está en el runtime; se une con `DIRECTORY_SEPARATOR`.
            return rtrim($this->path, "/\\") . DIRECTORY_SEPARATOR . strtolower($username) . '.dat';
        }

        private function handleCorruptedPlayerData(string $name): void
        {
            $path = $this->getPlayerDataPath($name);
            @rename($path, $path . '.bak');
        }

        public function hasData(string $name): bool
        {
            return file_exists($this->getPlayerDataPath($name));
        }

        public function loadData(string $name): ?CompoundTag
        {
            $name = strtolower($name);
            $path = $this->getPlayerDataPath($name);

            if (!file_exists($path)) {
                return null;
            }

            // DEGRADACION: `Filesystem::fileGetContents` y `ErrorToExceptionHandler` no existen en el runtime.
            $contents = @file_get_contents($path);
            if ($contents === false) {
                $err = error_get_last()['message'] ?? 'unknown error';
                throw new PlayerDataLoadException("Failed to read player data file \"$path\": " . $err);
            }

            $decompressed = @zlib_decode($contents);
            if ($decompressed === false) {
                $err = error_get_last()['message'] ?? 'zlib_decode failed';
                $this->handleCorruptedPlayerData($name);
                throw new PlayerDataLoadException("Failed to decompress raw player data for \"$name\": " . $err);
            }

            try {
                $tag = (new BigEndianNbtSerializer())->read($decompressed)->getTag();
                if (!$tag instanceof CompoundTag) {
                    throw new NbtDataException('Expected TAG_Compound root tag');
                }
                return $tag;
            } catch (NbtDataException $e) {
                $this->handleCorruptedPlayerData($name);
                throw new PlayerDataLoadException("Failed to decode NBT data for \"$name\": " . $e->getMessage(), 0, $e);
            }
        }

        public function saveData(string $name, CompoundTag $data): void
        {
            $nbt = new BigEndianNbtSerializer();
            $encoded = @zlib_encode($nbt->write(new TreeRoot($data)), ZLIB_ENCODING_GZIP);
            if ($encoded === false) {
                throw new \RuntimeException('zlib_encode() failed unexpectedly');
            }
            $path = $this->getPlayerDataPath($name);
            // DEGRADACION: `Filesystem::safeFilePutContents` no existe en el runtime; se escribe con `LOCK_EX`.
            if (@file_put_contents($path, $encoded, LOCK_EX) === false) {
                $err = error_get_last()['message'] ?? 'unknown error';
                throw new PlayerDataSaveException('Failed to write player data file: ' . $err);
            }
        }
    }

    /**
     * Interfaz común para jugadores en línea y fuera de línea (PM5 `IPlayer`).
     */
    interface IPlayer
    {
        public function getName(): string;

        public function getFirstPlayed(): ?int;

        public function getLastPlayed(): ?int;

        public function hasPlayedBefore(): bool;
    }

    /**
     * Encapsula los datos necesarios para crear un jugador (PM5 `PlayerInfo`).
     */
    class PlayerInfo
    {
        /**
         * DEGRADACION: `Ramsey\Uuid\UuidInterface` no existe en el runtime; se acepta también `pocketmine\uuid\Uuid`.
         *
         * @param mixed[] $extraData
         * @phpstan-param array<string, mixed> $extraData
         */
        public function __construct(
            private string $username,
            private UuidInterface|Uuid $uuid,
            private Skin $skin,
            private string $locale,
            private array $extraData = []
        ) {
            $this->username = TextFormat::clean($username);
        }

        public function getUsername(): string
        {
            return $this->username;
        }

        public function getUuid(): UuidInterface|Uuid
        {
            return $this->uuid;
        }

        public function getSkin(): Skin
        {
            return $this->skin;
        }

        public function getLocale(): string
        {
            return $this->locale;
        }

        /**
         * @return mixed[]
         * @phpstan-return array<string, mixed>
         */
        public function getExtraData(): array
        {
            return $this->extraData;
        }
    }

    /**
     * Información de jugador autenticado con Xbox Live (PM5 `XboxLivePlayerInfo`).
     */
    final class XboxLivePlayerInfo extends PlayerInfo
    {
        private string $xuid;

        /**
         * @param mixed[] $extraData
         * @phpstan-param array<string, mixed> $extraData
         */
        public function __construct(
            string $xuid,
            string $username,
            UuidInterface|Uuid $uuid,
            Skin $skin,
            string $locale,
            array $extraData = []
        ) {
            parent::__construct($username, $uuid, $skin, $locale, $extraData);
            $this->xuid = $xuid;
        }

        public function getXuid(): string
        {
            return $this->xuid;
        }

        public function withoutXboxData(): PlayerInfo
        {
            return new PlayerInfo(
                $this->getUsername(),
                $this->getUuid(),
                $this->getSkin(),
                $this->getLocale(),
                $this->getExtraData()
            );
        }
    }

    /**
     * Controlador de progreso de minado en modo supervivencia (PM5 `SurvivalBlockBreakHandler`).
     */
    final class SurvivalBlockBreakHandler
    {
        public const DEFAULT_FX_INTERVAL_TICKS = 5;

        private int $fxTicker = 0;
        private float $breakSpeed;
        private float $breakProgress = 0;

        public function __construct(
            private Player $player,
            private Vector3 $blockPos,
            private Block $block,
            private int $targetedFace,
            private int $maxPlayerDistance,
            private int $fxTickInterval = self::DEFAULT_FX_INTERVAL_TICKS
        ) {
            $this->breakSpeed = $this->calculateBreakProgressPerTick();
            if ($this->breakSpeed > 0) {
                $this->broadcastBreakEvent(true);
            }
        }

        private function calculateBreakProgressPerTick(): float
        {
            if (!$this->block->getBreakInfo()->isBreakable()) {
                return 0.0;
            }
            $breakTimePerTick = $this->block->getBreakInfo()->getBreakTime($this->player->getInventory()->getItemInHand()) * 20;
            // DEGRADACION: `Player::isOnGround()`, `isUnderwater()` y `getArmorInventory()` no existen aún en el puente.
            $onGround = method_exists($this->player, 'isOnGround') ? $this->player->isOnGround() : true;
            if (!$onGround && !$this->player->isFlying()) {
                $breakTimePerTick *= 5;
            }
            $underwater = method_exists($this->player, 'isUnderwater') ? $this->player->isUnderwater() : false;
            $hasAquaAffinity = method_exists($this->player, 'getArmorInventory')
                && $this->player->getArmorInventory()->getHelmet()->hasEnchantment(VanillaEnchantments::AQUA_AFFINITY());
            if ($underwater && !$hasAquaAffinity) {
                $breakTimePerTick *= 5;
            }
            if ($breakTimePerTick > 0) {
                $progressPerTick = 1 / $breakTimePerTick;

                $haste = $this->player->getEffects()->get(VanillaEffects::HASTE());
                if ($haste !== null) {
                    $hasteLevel = $haste->getEffectLevel();
                    $progressPerTick *= (1 + 0.2 * $hasteLevel) * (1.2 ** $hasteLevel);
                }

                $miningFatigue = $this->player->getEffects()->get(VanillaEffects::MINING_FATIGUE());
                if ($miningFatigue !== null) {
                    $miningFatigueLevel = $miningFatigue->getEffectLevel();
                    $progressPerTick *= 0.21 ** $miningFatigueLevel;
                }

                return $progressPerTick;
            }
            return 1;
        }

        public function update(): bool
        {
            if ($this->player->getPosition()->distanceSquared($this->blockPos->add(0.5, 0.5, 0.5)) > $this->maxPlayerDistance ** 2) {
                return false;
            }

            $newBreakSpeed = $this->calculateBreakProgressPerTick();
            if (abs($newBreakSpeed - $this->breakSpeed) > 0.0001) {
                $this->breakSpeed = $newBreakSpeed;
                $this->broadcastBreakEvent(true);
            }

            $this->breakProgress += $this->breakSpeed;

            if (($this->fxTicker++ % $this->fxTickInterval) === 0 && $this->breakProgress < 1) {
                $world = $this->player->getWorld();
                $world->addParticle($this->blockPos, new BlockPunchParticle($this->block, $this->targetedFace));
                $world->addSound($this->blockPos, new BlockPunchSound($this->block));
                // DEGRADACION: `Player::broadcastAnimation()` y `getViewers()` no existen aún en el puente.
                if (method_exists($this->player, 'broadcastAnimation') && method_exists($this->player, 'getViewers')) {
                    $this->player->broadcastAnimation(new ArmSwingAnimation($this->player), $this->player->getViewers());
                }
            }

            return $this->breakProgress < 1;
        }

        public function getBlockPos(): Vector3
        {
            return $this->blockPos;
        }

        public function getTargetedFace(): int
        {
            return $this->targetedFace;
        }

        public function setTargetedFace(int $face): void
        {
            Facing::validate($face);
            $this->targetedFace = $face;
        }

        public function getBreakSpeed(): float
        {
            return $this->breakSpeed;
        }

        public function getBreakProgress(): float
        {
            return $this->breakProgress;
        }

        public function __destruct()
        {
            if ($this->player->getWorld()->isInLoadedTerrain($this->blockPos)) {
                $this->broadcastBreakEvent(false);
            }
        }

        private function broadcastBreakEvent(bool $start): void
        {
            // DEGRADACION: `World::broadcastPacketToViewers()` y `LevelEventPacket` no existen en el runtime del puente.
            $world = $this->player->getWorld();
            if (!method_exists($world, 'broadcastPacketToViewers')
                || !class_exists(LevelEventPacket::class)
                || !class_exists(LevelEvent::class)
            ) {
                return;
            }
            $eventId = $start ? LevelEvent::BLOCK_START_BREAK : LevelEvent::BLOCK_STOP_BREAK;
            $data = $start ? (int)(65535 * $this->breakSpeed) : 0;
            $world->broadcastPacketToViewers($this->blockPos, LevelEventPacket::create($eventId, $data, $this->blockPos));
        }
    }

    /**
     * Estado de uso de un chunk enviado al jugador (PM5 `UsedChunkStatus`).
     *
     * @method static UsedChunkStatus NEEDED()
     * @method static UsedChunkStatus REQUESTED_GENERATION()
     * @method static UsedChunkStatus REQUESTED_SENDING()
     * @method static UsedChunkStatus SENT()
     */
    enum UsedChunkStatus
    {
        use LegacyEnumShimTrait;

        case NEEDED;
        case REQUESTED_GENERATION;
        case REQUESTED_SENDING;
        case SENT;
    }
}

namespace pocketmine\player\chat {

    /**
     * Formateador legado de chat usando marcadores `{%0}` y `{%1}` (PM5 `LegacyRawChatFormatter`).
     */
    final class LegacyRawChatFormatter implements ChatFormatter
    {
        public function __construct(
            private string $format
        ) {
        }

        public function format(string $username, string $message): string
        {
            return str_replace(['{%0}', '{%1}'], [$username, $message], $this->format);
        }
    }

    /**
     * Formateador estándar de chat de Minecraft (PM5 `StandardChatFormatter`).
     */
    final class StandardChatFormatter implements ChatFormatter
    {
        public function format(string $username, string $message): string
        {
            // DEGRADACION: `ChatFormatter::format()` en `chat.php` exige retorno `string` (no `Translatable`)
            // y `KnownTranslationFactory` del puente devuelve claves con prefijo `enchantment.`;
            // se formatea directamente con el patrón estándar `<usuario> mensaje`.
            return '<' . $username . '> ' . $message;
        }
    }
}
