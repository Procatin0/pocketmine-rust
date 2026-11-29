<?php

declare(strict_types=1);

/*
 * `pocketmine\world\sound` — sonidos de mundo de PM5 (`src/world/sound`).
 *
 * 85 tipos: 84 clases + el enum `NoteInstrument`. Las clases base (`Sound`,
 * `SoundBase`, `WireSound`) viven en `world_sound.php` y NO se redeclaran: este
 * archivo se carga después de él, la misma regla que el resto de módulos por
 * partes del runtime.
 *
 * PM5 devuelve `LevelSoundEventPacket` (0x7B) o `LevelEventPacket` (0x19) desde
 * `encode()`; el puente no expone paquetes al PHP, así que `SoundBase::encode()`
 * devuelve `[]` y cada sonido declara su representación de red:
 *
 * - `getSoundName()`: nombre de `LevelSoundEvent`, o `null`.
 * - `getEventId()`: id de `LevelEvent`, o `null`.
 * - `getExtraData()`: `extraData` del packet (state id, pitch, nota...).
 *   Los sonidos `LevelSoundEvent` sin dato explícito en PM5 devuelven `-1`, el
 *   valor por defecto de `LevelSoundEventPacket::nonActorSound()`.
 *
 * `World::addSound()` lee esos tres métodos y emite `world.add_sound`.
 *
 * DEGRADACION (global)
 * - `TypeConverter::internalIdToNetworkId()`: el puente no tiene traductor de
 *   estados y usa `Block::getStateId()` directamente, igual que `world_sound.php`.
 * - Sonidos de entidad: `world.add_sound` solo transporta nombre y `extraData`,
 *   así que el `entityType` y el `actorUniqueId` de
 *   `LevelSoundEventPacket::create()` se pierden y el sonido viaja como no-actor.
 * - `NoteInstrumentIdMap` (`pocketmine\data\bedrock`): no existe en el puente;
 *   `NoteSound` lleva la tabla de ids de PM5.
 * - Grabaciones: no hay `PlaySoundPacket`, `RecordStartedPacket` ni
 *   `ClientboundUpdateSoundDataPacket`; ver `RecordSound` / `RecordStopSound`.
 */

namespace pocketmine\world\sound {

    use pocketmine\block\Block;
    use pocketmine\block\ChiseledBookshelf;
    use pocketmine\block\utils\RecordType;
    use pocketmine\entity\Entity;
    use pocketmine\utils\LegacyEnumShimTrait;

    // ------------------------------------------------------------------
    // Tipos base de PM5. `Sound` y `SoundBase` están en `world_sound.php`.
    // ------------------------------------------------------------------

    /**
     * PM `pocketmine\world\sound\NoteInstrument`: instrumento de `NoteSound`.
     *
     * `LegacyEnumShimTrait` mantiene la compatibilidad PM4 (`::PIANO()`), tal
     * como en PM5.
     *
     * @method static NoteInstrument BANJO()
     * @method static NoteInstrument BASS_DRUM()
     * @method static NoteInstrument BELL()
     * @method static NoteInstrument BIT()
     * @method static NoteInstrument CHIME()
     * @method static NoteInstrument CLICKS_AND_STICKS()
     * @method static NoteInstrument COW_BELL()
     * @method static NoteInstrument DIDGERIDOO()
     * @method static NoteInstrument DOUBLE_BASS()
     * @method static NoteInstrument FLUTE()
     * @method static NoteInstrument GUITAR()
     * @method static NoteInstrument IRON_XYLOPHONE()
     * @method static NoteInstrument PIANO()
     * @method static NoteInstrument PLING()
     * @method static NoteInstrument SNARE()
     * @method static NoteInstrument XYLOPHONE()
     */
    enum NoteInstrument
    {
        use LegacyEnumShimTrait;

        case PIANO;
        case BASS_DRUM;
        case SNARE;
        case CLICKS_AND_STICKS;
        case DOUBLE_BASS;
        case FLUTE;
        case BELL;
        case GUITAR;
        case CHIME;
        case XYLOPHONE;
        case IRON_XYLOPHONE;
        case COW_BELL;
        case DIDGERIDOO;
        case BIT;
        case BANJO;
        case PLING;
    }

    // ---- LevelSoundEvent: sonidos sin datos extra ----

    /**
     * PM `pocketmine\world\sound\AmethystBlockChimeSound`.
     *
     * `LevelSoundEvent::CHIME_AMETHYST_BLOCK` = `'chime.amethyst_block'`.
     */
    class AmethystBlockChimeSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'chime.amethyst_block';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BarrelCloseSound`.
     *
     * `LevelSoundEvent::BLOCK_BARREL_CLOSE` = `'block.barrel.close'`.
     */
    class BarrelCloseSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.barrel.close';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BarrelOpenSound`.
     *
     * `LevelSoundEvent::BLOCK_BARREL_OPEN` = `'block.barrel.open'`.
     */
    class BarrelOpenSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.barrel.open';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BellRingSound`.
     *
     * `LevelSoundEvent::BLOCK_BELL_HIT` = `'block.bell.hit'`.
     */
    final class BellRingSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.bell.hit';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BlastFurnaceSound`.
     *
     * `LevelSoundEvent::BLOCK_BLASTFURNACE_FIRE_CRACKLE` = `'block.blastfurnace.fire_crackle'`.
     */
    final class BlastFurnaceSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.blastfurnace.fire_crackle';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BucketEmptyLavaSound`.
     *
     * `LevelSoundEvent::BUCKET_EMPTY_LAVA` = `'bucket.empty.lava'`.
     */
    class BucketEmptyLavaSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'bucket.empty.lava';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BucketEmptyWaterSound`.
     *
     * `LevelSoundEvent::BUCKET_EMPTY_WATER` = `'bucket.empty.water'`.
     */
    class BucketEmptyWaterSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'bucket.empty.water';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BucketFillLavaSound`.
     *
     * `LevelSoundEvent::BUCKET_FILL_LAVA` = `'bucket.fill.lava'`.
     */
    class BucketFillLavaSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'bucket.fill.lava';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\BucketFillWaterSound`.
     *
     * `LevelSoundEvent::BUCKET_FILL_WATER` = `'bucket.fill.water'`.
     */
    class BucketFillWaterSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'bucket.fill.water';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\CampfireSound`.
     *
     * `LevelSoundEvent::BLOCK_CAMPFIRE_CRACKLE` = `'block.campfire.crackle'`.
     */
    final class CampfireSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.campfire.crackle';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\ChorusFlowerDieSound`.
     *
     * `LevelSoundEvent::CHORUSDEATH` = `'chorusdeath'`.
     */
    final class ChorusFlowerDieSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'chorusdeath';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\ChorusFlowerGrowSound`.
     *
     * `LevelSoundEvent::CHORUSGROW` = `'chorusgrow'`.
     */
    final class ChorusFlowerGrowSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'chorusgrow';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\CopperWaxApplySound`.
     *
     * `LevelSoundEvent::COPPER_WAX_ON` = `'copper.wax.on'`.
     */
    final class CopperWaxApplySound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'copper.wax.on';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\CopperWaxRemoveSound`.
     *
     * `LevelSoundEvent::COPPER_WAX_OFF` = `'copper.wax.off'`.
     */
    final class CopperWaxRemoveSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'copper.wax.off';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\DripleafTiltDownSound`.
     *
     * `LevelSoundEvent::TILT_DOWN_BIG_DRIPLEAF` = `'tilt_down.big_dripleaf'`.
     */
    class DripleafTiltDownSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'tilt_down.big_dripleaf';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\DripleafTiltUpSound`.
     *
     * `LevelSoundEvent::TILT_UP_BIG_DRIPLEAF` = `'tilt_up.big_dripleaf'`.
     */
    class DripleafTiltUpSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'tilt_up.big_dripleaf';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\EnderChestCloseSound`.
     *
     * `LevelSoundEvent::ENDERCHEST_CLOSED` = `'enderchest.closed'`.
     */
    class EnderChestCloseSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'enderchest.closed';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\EnderChestOpenSound`.
     *
     * `LevelSoundEvent::ENDERCHEST_OPEN` = `'enderchest.open'`.
     */
    class EnderChestOpenSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'enderchest.open';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\FireExtinguishSound`.
     *
     * `LevelSoundEvent::EXTINGUISH_FIRE` = `'extinguish.fire'`.
     */
    final class FireExtinguishSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'extinguish.fire';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\FireworkCrackleSound`.
     *
     * `LevelSoundEvent::TWINKLE` = `'twinkle'`.
     */
    class FireworkCrackleSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'twinkle';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\FireworkLaunchSound`.
     *
     * `LevelSoundEvent::LAUNCH` = `'launch'`.
     */
    class FireworkLaunchSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'launch';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\FlintSteelSound`.
     *
     * `LevelSoundEvent::IGNITE` = `'ignite'`.
     */
    class FlintSteelSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'ignite';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\FurnaceSound`.
     *
     * `LevelSoundEvent::BLOCK_FURNACE_LIT` = `'block.furnace.lit'`.
     */
    final class FurnaceSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.furnace.lit';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\GeyserContinuousEruptionBurstSound`.
     *
     * `LevelSoundEvent::GEYSER_CONTINUOUS_ERUPTION_ACTIVE` = `'geyser_continuous_eruption_active'`.
     *
     * PM fija `extraData` = -1 en `nonActorSound()`.
     */
    final class GeyserContinuousEruptionBurstSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'geyser_continuous_eruption_active';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\GeyserContinuousEruptionStartSound`.
     *
     * `LevelSoundEvent::GEYSER_CONTINUOUS_ERUPTION_START` = `'geyser_continuous_eruption_start'`.
     *
     * PM fija `extraData` = -1 en `nonActorSound()`.
     */
    final class GeyserContinuousEruptionStartSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'geyser_continuous_eruption_start';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\GeyserEruptionBurstSound`.
     *
     * `LevelSoundEvent::GEYSER_ERUPTION_ACTIVE` = `'geyser_eruption_active'`.
     */
    final class GeyserEruptionBurstSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'geyser_eruption_active';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\GeyserEruptionStartSound`.
     *
     * `LevelSoundEvent::GEYSER_ERUPTION_START` = `'geyser_eruption_start'`.
     */
    final class GeyserEruptionStartSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'geyser_eruption_start';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\GlowBerriesPickSound`.
     *
     * `LevelSoundEvent::PICK_BERRIES_CAVE_VINES` = `'pick_berries.cave_vines'`.
     */
    class GlowBerriesPickSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'pick_berries.cave_vines';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\IceBombHitSound`.
     *
     * `LevelSoundEvent::ICEBOMB_HIT` = `'icebomb.hit'`.
     */
    final class IceBombHitSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'icebomb.hit';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\ItemBreakSound`.
     *
     * `LevelSoundEvent::BREAK` = `'break'`.
     */
    class ItemBreakSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'break';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\LecternPlaceBookSound`.
     *
     * `LevelSoundEvent::ITEM_BOOK_PUT` = `'item.book.put'`.
     */
    final class LecternPlaceBookSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'item.book.put';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\PotionFinishBrewingSound`.
     *
     * `LevelSoundEvent::POTION_BREWED` = `'potion.brewed'`.
     */
    final class PotionFinishBrewingSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'potion.brewed';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\PotionSplashSound`.
     *
     * `LevelSoundEvent::GLASS` = `'glass'`.
     */
    class PotionSplashSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'glass';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\RedstonePowerOffSound`.
     *
     * `LevelSoundEvent::POWER_OFF` = `'power.off'`.
     */
    class RedstonePowerOffSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'power.off';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\RedstonePowerOnSound`.
     *
     * `LevelSoundEvent::POWER_ON` = `'power.on'`.
     */
    class RedstonePowerOnSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'power.on';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\RespawnAnchorChargeSound`.
     *
     * `LevelSoundEvent::RESPAWN_ANCHOR_CHARGE` = `'respawn_anchor.charge'`.
     */
    class RespawnAnchorChargeSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'respawn_anchor.charge';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\RespawnAnchorDepleteSound`.
     *
     * `LevelSoundEvent::RESPAWN_ANCHOR_DEPLETE` = `'respawn_anchor.deplete'`.
     */
    class RespawnAnchorDepleteSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'respawn_anchor.deplete';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\RespawnAnchorSetSpawnSound`.
     *
     * `LevelSoundEvent::RESPAWN_ANCHOR_SET_SPAWN` = `'respawn_anchor.set_spawn'`.
     */
    class RespawnAnchorSetSpawnSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'respawn_anchor.set_spawn';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\ScrapeSound`.
     *
     * `LevelSoundEvent::SCRAPE` = `'scrape'`.
     */
    final class ScrapeSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'scrape';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\ShulkerBoxCloseSound`.
     *
     * `LevelSoundEvent::SHULKERBOX_CLOSED` = `'shulkerbox.closed'`.
     */
    class ShulkerBoxCloseSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'shulkerbox.closed';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\ShulkerBoxOpenSound`.
     *
     * `LevelSoundEvent::SHULKERBOX_OPEN` = `'shulkerbox.open'`.
     */
    class ShulkerBoxOpenSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'shulkerbox.open';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\SmokerSound`.
     *
     * `LevelSoundEvent::BLOCK_SMOKER_SMOKE` = `'block.smoker.smoke'`.
     */
    final class SmokerSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.smoker.smoke';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\SweetBerriesPickSound`.
     *
     * `LevelSoundEvent::BLOCK_SWEET_BERRY_BUSH_PICK` = `'block.sweet_berry_bush.pick'`.
     */
    class SweetBerriesPickSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'block.sweet_berry_bush.pick';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\TridentHitBlockSound`.
     *
     * `LevelSoundEvent::ITEM_TRIDENT_HIT_GROUND` = `'item.trident.hit_ground'`.
     */
    class TridentHitBlockSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'item.trident.hit_ground';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\TridentHitEntitySound`.
     *
     * `LevelSoundEvent::ITEM_TRIDENT_HIT` = `'item.trident.hit'`.
     */
    class TridentHitEntitySound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'item.trident.hit';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\TridentThrowSound`.
     *
     * `LevelSoundEvent::ITEM_TRIDENT_THROW` = `'item.trident.throw'`.
     */
    class TridentThrowSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'item.trident.throw';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    // ---- LevelSoundEvent: con `extraData` de bloque ----

    /**
     * PM `pocketmine\world\sound\ChiseledBookshelfInsertSound`.
     *
     * `LevelSoundEvent::INSERT_ENCHANTED` o `::INSERT` (`'insert_enchanted'` /
     * `'insert'`).
     *
     * DEGRADACION: `extraData` usa el state id interno del bloque tal como lo hace
     * `world_sound.php`; PM5 lo traduce antes con `TypeConverter`
     * (`internalIdToNetworkId`).
     */
    final class ChiseledBookshelfInsertSound extends SoundBase
    {
        public function __construct(
            private readonly ChiseledBookshelf $bookshelf,
            private readonly bool $enchanted
        ) {}

        public function getSoundName(): ?string
        {
            return $this->enchanted ? 'insert_enchanted' : 'insert';
        }

        public function getExtraData(): int
        {
            return $this->bookshelf->getStateId();
        }
    }

    /**
     * PM `pocketmine\world\sound\ChiseledBookshelfPickupSound`.
     *
     * `LevelSoundEvent::PICKUP_ENCHANTED` o `::PICKUP` (`'pickup_enchanted'` /
     * `'pickup'`).
     *
     * DEGRADACION: `extraData` usa el state id interno del bloque tal como lo hace
     * `world_sound.php`; PM5 lo traduce antes con `TypeConverter`
     * (`internalIdToNetworkId`).
     */
    final class ChiseledBookshelfPickupSound extends SoundBase
    {
        public function __construct(
            private readonly ChiseledBookshelf $bookshelf,
            private readonly bool $enchanted
        ) {}

        public function getSoundName(): ?string
        {
            return $this->enchanted ? 'pickup_enchanted' : 'pickup';
        }

        public function getExtraData(): int
        {
            return $this->bookshelf->getStateId();
        }
    }

    /**
     * PM `pocketmine\world\sound\ItemUseOnBlockSound`.
     *
     * `LevelSoundEvent::ITEM_USE_ON` = `'item.use.on'`.
     *
     * DEGRADACION: `extraData` usa el state id interno del bloque tal como lo hace
     * `world_sound.php`; PM5 lo traduce antes con `TypeConverter`
     * (`internalIdToNetworkId`).
     */
    final class ItemUseOnBlockSound extends SoundBase
    {
        public function __construct(private Block $block) {}

        public function getBlock(): Block
        {
            return $this->block;
        }

        public function getExtraData(): int
        {
            return $this->block->getStateId();
        }

        public function getSoundName(): ?string
        {
            return 'item.use.on';
        }
    }

    /**
     * PM `pocketmine\world\sound\PressurePlateActivateSound`.
     *
     * `LevelSoundEvent::PRESSURE_PLATE_CLICK_ON` = `'pressure_plate.click_on'`.
     *
     * DEGRADACION: `extraData` usa el state id interno del bloque tal como lo hace
     * `world_sound.php`; PM5 lo traduce antes con `TypeConverter`
     * (`internalIdToNetworkId`).
     */
    final class PressurePlateActivateSound extends SoundBase
    {
        public function __construct(
            private readonly Block $block
        ) {}

        public function getExtraData(): int
        {
            return $this->block->getStateId();
        }

        public function getSoundName(): ?string
        {
            return 'pressure_plate.click_on';
        }
    }

    /**
     * PM `pocketmine\world\sound\PressurePlateDeactivateSound`.
     *
     * `LevelSoundEvent::PRESSURE_PLATE_CLICK_OFF` = `'pressure_plate.click_off'`.
     *
     * DEGRADACION: `extraData` usa el state id interno del bloque tal como lo hace
     * `world_sound.php`; PM5 lo traduce antes con `TypeConverter`
     * (`internalIdToNetworkId`).
     */
    final class PressurePlateDeactivateSound extends SoundBase
    {
        public function __construct(
            private readonly Block $block
        ) {}

        public function getExtraData(): int
        {
            return $this->block->getStateId();
        }

        public function getSoundName(): ?string
        {
            return 'pressure_plate.click_off';
        }
    }

    // ---- LevelSoundEvent: con volumen, nivel o nota ----

    /**
     * PM `pocketmine\world\sound\WaterSplashSound`.
     *
     * `LevelSoundEvent::SPLASH` = `'splash'`.
     *
     * DEGRADACION: PM usa `LevelSoundEventPacket::create()` con `entityType` `":"` y
     * este mismo `extraData`; el puente emite el sonido como no-actor.
     */
    final class WaterSplashSound extends SoundBase
    {
        public function __construct(private float $volume)
        {
            if ($volume < 0 || $volume > 1) {
                throw new \InvalidArgumentException("Volume must be between 0 and 1");
            }
        }

        public function getExtraData(): int
        {
            return (int) ($this->volume * 16777215);
        }

        public function getSoundName(): ?string
        {
            return 'splash';
        }
    }

    /**
     * PM `pocketmine\world\sound\XpLevelUpSound`.
     *
     * `LevelSoundEvent::LEVELUP` = `'levelup'`.
     */
    class XpLevelUpSound extends SoundBase
    {
        public function __construct(private int $xpLevel) {}

        public function getXpLevel(): int
        {
            return $this->xpLevel;
        }

        public function getExtraData(): int
        {
            // Misma fórmula que PM5: 0x10000000 * intdiv(min(30, nivel), 5).
            return 0x10000000 * intdiv(min(30, $this->xpLevel), 5);
        }

        public function getSoundName(): ?string
        {
            return 'levelup';
        }
    }

    /**
     * PM `pocketmine\world\sound\NoteSound`.
     *
     * `LevelSoundEvent::NOTE` = `'note'`.
     */
    class NoteSound extends SoundBase
    {
        public function __construct(
            private NoteInstrument $instrument,
            private int $note
        ) {
            if ($this->note < 0 || $this->note > 255) {
                throw new \InvalidArgumentException("Note $note is outside accepted range");
            }
        }

        public function getExtraData(): int
        {
            // `Instrument << 8 | note`, el `extraData` de `LevelSoundEvent::NOTE`.
            return (self::instrumentId($this->instrument) << 8) | $this->note;
        }

        /**
         * DEGRADACION: `pocketmine\data\bedrock\NoteInstrumentIdMap` no existe en
         * el puente; la tabla replica exactamente la numeración de PM5.
         */
        private static function instrumentId(NoteInstrument $instrument): int
        {
            return match ($instrument) {
                NoteInstrument::PIANO => 0,
                NoteInstrument::BASS_DRUM => 1,
                NoteInstrument::SNARE => 2,
                NoteInstrument::CLICKS_AND_STICKS => 3,
                NoteInstrument::DOUBLE_BASS => 4,
                NoteInstrument::FLUTE => 5,
                NoteInstrument::BELL => 6,
                NoteInstrument::GUITAR => 7,
                NoteInstrument::CHIME => 8,
                NoteInstrument::XYLOPHONE => 9,
                NoteInstrument::IRON_XYLOPHONE => 10,
                NoteInstrument::COW_BELL => 11,
                NoteInstrument::DIDGERIDOO => 12,
                NoteInstrument::BIT => 13,
                NoteInstrument::BANJO => 14,
                NoteInstrument::PLING => 15,
            };
        }

        public function getSoundName(): ?string
        {
            return 'note';
        }
    }

    // ---- LevelSoundEvent: sonidos de entidad (degradados a no-actor) ----

    /**
     * PM `pocketmine\world\sound\EntityAttackSound`.
     *
     * `LevelSoundEvent::ATTACK_STRONG` = `'attack.strong'`.
     *
     * DEGRADACION: PM envía `LevelSoundEventPacket::create()` con el tipo de red de la
     * entidad y su `actorUniqueId`; `world.add_sound` solo transporta nombre y
     * `extraData`, así que el sonido se degrada a no-actor (`entity_type` `":"`,
     * `actorUniqueId` -1).
     */
    class EntityAttackSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'attack.strong';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\EntityAttackNoDamageSound`.
     *
     * `LevelSoundEvent::ATTACK_NODAMAGE` = `'attack.nodamage'`.
     *
     * DEGRADACION: PM envía `LevelSoundEventPacket::create()` con el tipo de red de la
     * entidad y su `actorUniqueId`; `world.add_sound` solo transporta nombre y
     * `extraData`, así que el sonido se degrada a no-actor (`entity_type` `":"`,
     * `actorUniqueId` -1).
     */
    class EntityAttackNoDamageSound extends SoundBase
    {
        public function getSoundName(): ?string
        {
            return 'attack.nodamage';
        }

        public function getExtraData(): int
        {
            return -1;
        }
    }

    /**
     * PM `pocketmine\world\sound\EntityLongFallSound`.
     *
     * `LevelSoundEvent::FALL_BIG` = `'fall.big'`.
     *
     * DEGRADACION: PM envía `LevelSoundEventPacket::create()` con el tipo de red de la
     * entidad y su `actorUniqueId`; `world.add_sound` solo transporta nombre y
     * `extraData`, así que el sonido se degrada a no-actor (`entity_type` `":"`,
     * `actorUniqueId` -1).
     */
    class EntityLongFallSound extends SoundBase
    {
        public function __construct(private Entity $entity) {}

        public function getExtraData(): int
        {
            return -1;
        }

        public function getSoundName(): ?string
        {
            return 'fall.big';
        }
    }

    /**
     * PM `pocketmine\world\sound\EntityShortFallSound`.
     *
     * `LevelSoundEvent::FALL_SMALL` = `'fall.small'`.
     *
     * DEGRADACION: PM envía `LevelSoundEventPacket::create()` con el tipo de red de la
     * entidad y su `actorUniqueId`; `world.add_sound` solo transporta nombre y
     * `extraData`, así que el sonido se degrada a no-actor (`entity_type` `":"`,
     * `actorUniqueId` -1).
     */
    class EntityShortFallSound extends SoundBase
    {
        public function __construct(private Entity $entity) {}

        public function getExtraData(): int
        {
            return -1;
        }

        public function getSoundName(): ?string
        {
            return 'fall.small';
        }
    }

    /**
     * PM `pocketmine\world\sound\EntityLandSound`.
     *
     * `LevelSoundEvent::LAND` = `'land'`.
     *
     * DEGRADACION: PM envía `LevelSoundEventPacket::create()` con el tipo de red de la
     * entidad y su `actorUniqueId`; `world.add_sound` solo transporta nombre y
     * `extraData`, así que el sonido se degrada a no-actor (`entity_type` `":"`,
     * `actorUniqueId` -1).
     *
     * DEGRADACION: `extraData` usa el state id interno del bloque tal como lo hace
     * `world_sound.php`; PM5 lo traduce antes con `TypeConverter`
     * (`internalIdToNetworkId`).
     */
    class EntityLandSound extends SoundBase
    {
        public function __construct(
            private Entity $entity,
            private Block $blockLandedOn
        ) {}

        public function getExtraData(): int
        {
            return $this->blockLandedOn->getStateId();
        }

        public function getSoundName(): ?string
        {
            return 'land';
        }
    }

    // ---- LevelEvent: sin datos extra (id del packet 0x19) ----

    /**
     * PM `pocketmine\world\sound\CauldronAddDyeSound`.
     *
     * `LevelEvent::CAULDRON_ADD_DYE` = `3508`.
     */
    final class CauldronAddDyeSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3508;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronCleanItemSound`.
     *
     * `LevelEvent::CAULDRON_CLEAN_ARMOR` = `3503`.
     */
    final class CauldronCleanItemSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3503;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronDyeItemSound`.
     *
     * `LevelEvent::CAULDRON_DYE_ARMOR` = `3502`.
     */
    final class CauldronDyeItemSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3502;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronEmptyLavaSound`.
     *
     * `LevelEvent::SOUND_CAULDRON_TAKE_LAVA` = `3513`.
     */
    final class CauldronEmptyLavaSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3513;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronEmptyPotionSound`.
     *
     * `LevelEvent::CAULDRON_TAKE_POTION` = `3505`.
     */
    final class CauldronEmptyPotionSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3505;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronEmptyPowderSnowSound`.
     *
     * `LevelEvent::SOUND_CAULDRON_TAKE_POWDER_SNOW` = `3515`.
     */
    final class CauldronEmptyPowderSnowSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3515;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronEmptyWaterSound`.
     *
     * `LevelEvent::CAULDRON_TAKE_WATER` = `3507`.
     */
    final class CauldronEmptyWaterSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3507;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronFillLavaSound`.
     *
     * `LevelEvent::SOUND_CAULDRON_FILL_LAVA` = `3512`.
     */
    final class CauldronFillLavaSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3512;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronFillPotionSound`.
     *
     * `LevelEvent::CAULDRON_FILL_POTION` = `3504`.
     */
    final class CauldronFillPotionSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3504;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronFillPowderSnowSound`.
     *
     * `LevelEvent::SOUND_CAULDRON_FILL_POWDER_SNOW` = `3514`.
     */
    final class CauldronFillPowderSnowSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3514;
        }
    }

    /**
     * PM `pocketmine\world\sound\CauldronFillWaterSound`.
     *
     * `LevelEvent::CAULDRON_FILL_WATER` = `3506`.
     */
    final class CauldronFillWaterSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 3506;
        }
    }

    /**
     * PM `pocketmine\world\sound\DoorBumpSound`.
     *
     * `LevelEvent::SOUND_DOOR_BUMP` = `1010`.
     */
    class DoorBumpSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1010;
        }
    }

    /**
     * PM `pocketmine\world\sound\DoorCrashSound`.
     *
     * `LevelEvent::SOUND_DOOR_CRASH` = `1012`.
     */
    class DoorCrashSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1012;
        }
    }

    /**
     * PM `pocketmine\world\sound\DyeUseSound`.
     *
     * `LevelEvent::SOUND_DYE_USED` = `1065`.
     */
    final class DyeUseSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1065;
        }
    }

    /**
     * PM `pocketmine\world\sound\GhastSound`.
     *
     * `LevelEvent::SOUND_GHAST` = `1007`.
     */
    class GhastSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1007;
        }
    }

    /**
     * PM `pocketmine\world\sound\IgniteSound`.
     *
     * `LevelEvent::SOUND_IGNITE` = `1005`.
     */
    class IgniteSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1005;
        }
    }

    /**
     * PM `pocketmine\world\sound\InkSacUseSound`.
     *
     * `LevelEvent::SOUND_INK_SAC_USED` = `1066`.
     */
    final class InkSacUseSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1066;
        }
    }

    /**
     * PM `pocketmine\world\sound\ItemFrameAddItemSound`.
     *
     * `LevelEvent::SOUND_ITEMFRAME_ADD_ITEM` = `1040`.
     */
    class ItemFrameAddItemSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1040;
        }
    }

    /**
     * PM `pocketmine\world\sound\ItemFrameRemoveItemSound`.
     *
     * `LevelEvent::SOUND_ITEMFRAME_REMOVE_ITEM` = `1043`.
     */
    class ItemFrameRemoveItemSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1043;
        }
    }

    /**
     * PM `pocketmine\world\sound\ItemFrameRotateItemSound`.
     *
     * `LevelEvent::SOUND_ITEMFRAME_ROTATE_ITEM` = `1044`.
     */
    class ItemFrameRotateItemSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1044;
        }
    }

    /**
     * PM `pocketmine\world\sound\LaunchSound`.
     *
     * `LevelEvent::SOUND_SHOOT` = `1002`.
     */
    class LaunchSound extends SoundBase
    {
        public function __construct(private float $pitch = 0) {}

        public function getPitch(): float
        {
            return $this->pitch;
        }

        public function getExtraData(): int
        {
            return (int) ($this->pitch * 1000);
        }

        public function getEventId(): ?int
        {
            return 1002;
        }
    }

    /**
     * PM `pocketmine\world\sound\TotemUseSound`.
     *
     * `LevelEvent::SOUND_TOTEM` = `1052`.
     */
    class TotemUseSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1052;
        }
    }

    /**
     * PM `pocketmine\world\sound\XpCollectSound`.
     *
     * `LevelEvent::SOUND_ORB` = `1051`.
     */
    class XpCollectSound extends SoundBase
    {
        public function getEventId(): ?int
        {
            return 1051;
        }
    }

    // ---- Grabaciones (`PlaySoundPacket` en PM5) ----

    /**
     * PM `pocketmine\world\sound\RecordSound`: disco de música en un
     * tocadiscos.
     *
     * DEGRADACION: PM5 envía `PlaySoundPacket` (volumen 1, tono 1, relativo)
     * más `RecordStartedPacket` con `serverSoundHandleId`. El puente no expone
     * paquetes y solo puede emitir un `LevelSoundEventPacket`, así que publica
     * el id `record.*` equivalente. El handle se conserva en la firma pero no
     * viaja al cliente.
     */
    class RecordSound extends SoundBase
    {
        public function __construct(
            private RecordType $recordType,
            private int $serverSoundHandleId = 0
        ) {}

        public function getSoundName(): ?string
        {
            return match ($this->recordType) {
                RecordType::DISK_13 => 'record.13',
                RecordType::DISK_5 => 'record.5',
                RecordType::DISK_CAT => 'record.cat',
                RecordType::DISK_BLOCKS => 'record.blocks',
                RecordType::DISK_CHIRP => 'record.chirp',
                RecordType::DISK_CREATOR => 'record.creator',
                RecordType::DISK_CREATOR_MUSIC_BOX => 'record.creator_music_box',
                RecordType::DISK_FAR => 'record.far',
                RecordType::DISK_LAVA_CHICKEN => 'record.lava_chicken',
                RecordType::DISK_MALL => 'record.mall',
                RecordType::DISK_MELLOHI => 'record.mellohi',
                RecordType::DISK_OTHERSIDE => 'record.otherside',
                RecordType::DISK_PIGSTEP => 'record.pigstep',
                RecordType::DISK_PRECIPICE => 'record.precipice',
                RecordType::DISK_RELIC => 'record.relic',
                RecordType::DISK_STAL => 'record.stal',
                RecordType::DISK_STRAD => 'record.strad',
                RecordType::DISK_WARD => 'record.ward',
                RecordType::DISK_11 => 'record.11',
                RecordType::DISK_WAIT => 'record.wait',
            };
        }
    }

    /**
     * PM `pocketmine\world\sound\RecordStopSound`: para el disco sonando.
     *
     * DEGRADACION: PM5 envía `ClientboundUpdateSoundDataPacket` con
     * `SoundDataEvent::stop()`. El puente no tiene handles de sonido ni ese
     * packet, así que el sonido no emite nada (`getSoundName()` y
     * `getEventId()` heredan `null` de `SoundBase` y `World::addSound()` hace
     * no-op). El handle se conserva en la firma.
     */
    class RecordStopSound extends SoundBase
    {
        public function __construct(private int $serverSoundHandleId = 0) {}
    }

}
