<?php
declare(strict_types=1);

/* Compatibilidad de datos Bedrock/Java portada desde PocketMine-MP 5. */

namespace pocketmine\data {

function compat_stringify_keys(array $array) : array{
	$result = [];
	foreach($array as $k => $v){ $result[(string) $k] = $v; }
	return $result;
}

function compat_promote_keys(array $array) : array{
	// PM5 Utils::promoteKeys() no transforma nada; solo ayuda a PHPStan.
	return $array;
}

function compat_path_join(string ...$parts) : string{
	return implode(DIRECTORY_SEPARATOR, array_filter($parts, fn(string $p) => $p !== ""));
}

function compat_file_get_contents(string $path) : string{
	if(!is_file($path)){ return "[]"; }
	$contents = file_get_contents($path);
	return $contents === false ? "[]" : $contents;
}

}

namespace pocketmine\data\bedrock\block {

/** Puerto PM5 de BlockStateDeserializer (interface). */
interface BlockStateDeserializer{
	

	public function deserialize(BlockStateData $stateData) : int;
}

}

namespace pocketmine\data\bedrock\block {

/** Puerto PM5 de BlockStateSerializer (interface). */
interface BlockStateSerializer{

	

	public function serialize(int $stateId) : BlockStateData;
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de Property (interface). */
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;



interface Property{
	public function getName() : string;

	

	public function deserialize(object $block, BlockStateReader $in) : void;

	

	public function serialize(object $block, BlockStateWriter $out) : void;
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de StateMap (interface). */
interface StateMap{

	

	public function getRawToValueMap() : array;

	

	public function valueToRaw(mixed $value) : int|string;

	

	public function rawToValue(int|string $raw) : mixed;

	

	public function printableValue(mixed $value) : string;
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de StringProperty (interface). */
interface StringProperty extends Property{
	

	public function getPossibleValues() : array;

	

	public function deserializePlain(object $block, string $raw) : void;

	

	public function serializePlain(object $block) : string;
}

}

namespace pocketmine\data\runtime {

/** Puerto PM5 de LegacyRuntimeEnumDescriberTrait (trait). */
trait LegacyRuntimeEnumDescriberTrait{
	abstract protected function enum(mixed &$case) : void;

	public function bellAttachmentType(\pocketmine\block\utils\BellAttachmentType &$value) : void{
		$this->enum($value);
	}

	public function copperOxidation(\pocketmine\block\utils\CopperOxidation &$value) : void{
		$this->enum($value);
	}

	public function coralType(\pocketmine\block\utils\CoralType &$value) : void{
		$this->enum($value);
	}

	public function dirtType(\pocketmine\block\utils\DirtType &$value) : void{
		$this->enum($value);
	}

	public function dripleafState(\pocketmine\block\utils\DripleafState &$value) : void{
		$this->enum($value);
	}

	public function dyeColor(\pocketmine\block\utils\DyeColor &$value) : void{
		$this->enum($value);
	}

	public function froglightType(\pocketmine\block\utils\FroglightType &$value) : void{
		$this->enum($value);
	}

	public function leverFacing(\pocketmine\block\utils\LeverFacing &$value) : void{
		$this->enum($value);
	}

	public function medicineType(\pocketmine\item\MedicineType &$value) : void{
		$this->enum($value);
	}

	public function mobHeadType(\pocketmine\block\utils\MobHeadType &$value) : void{
		$this->enum($value);
	}

	public function mushroomBlockType(\pocketmine\block\utils\MushroomBlockType &$value) : void{
		$this->enum($value);
	}

	public function potionType(\pocketmine\item\PotionType &$value) : void{
		$this->enum($value);
	}

	public function slabType(\pocketmine\block\utils\SlabType &$value) : void{
		$this->enum($value);
	}

	public function suspiciousStewType(\pocketmine\item\SuspiciousStewType &$value) : void{
		$this->enum($value);
	}
}

}

namespace pocketmine\data\runtime {

/** Puerto PM5 de RuntimeEnumDescriber (interface). */
interface RuntimeEnumDescriber{

	public function bellAttachmentType(\pocketmine\block\utils\BellAttachmentType &$value) : void;

	public function copperOxidation(\pocketmine\block\utils\CopperOxidation &$value) : void;

	public function coralType(\pocketmine\block\utils\CoralType &$value) : void;

	public function dirtType(\pocketmine\block\utils\DirtType &$value) : void;

	public function dripleafState(\pocketmine\block\utils\DripleafState &$value) : void;

	public function dyeColor(\pocketmine\block\utils\DyeColor &$value) : void;

	public function froglightType(\pocketmine\block\utils\FroglightType &$value) : void;

	public function leverFacing(\pocketmine\block\utils\LeverFacing &$value) : void;

	public function medicineType(\pocketmine\item\MedicineType &$value) : void;

	public function mobHeadType(\pocketmine\block\utils\MobHeadType &$value) : void;

	public function mushroomBlockType(\pocketmine\block\utils\MushroomBlockType &$value) : void;

	public function potionType(\pocketmine\item\PotionType &$value) : void;

	public function slabType(\pocketmine\block\utils\SlabType &$value) : void;

	public function suspiciousStewType(\pocketmine\item\SuspiciousStewType &$value) : void;

}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de CompoundTypeIds (class). */
final class CompoundTypeIds{
	public const SALT = 0;
	public const SODIUM_OXIDE = 1;
	public const SODIUM_HYDROXIDE = 2;
	public const MAGNESIUM_NITRATE = 3;
	public const IRON_SULPHIDE = 4;
	public const LITHIUM_HYDRIDE = 5;
	public const SODIUM_HYDRIDE = 6;
	public const CALCIUM_BROMIDE = 7;
	public const MAGNESIUM_OXIDE = 8;
	public const SODIUM_ACETATE = 9;
	public const LUMINOL = 10;
	public const CHARCOAL = 11;
	public const SUGAR = 12;
	public const ALUMINIUM_OXIDE = 13;
	public const BORON_TRIOXIDE = 14;
	public const SOAP = 15;
	public const POLYETHYLENE = 16;
	public const RUBBISH = 17;
	public const MAGNESIUM_SALTS = 18;
	public const SULPHATE = 19;
	public const BARIUM_SULPHATE = 20;
	public const POTASSIUM_CHLORIDE = 21;
	public const MERCURIC_CHLORIDE = 22;
	public const CERIUM_CHLORIDE = 23;
	public const TUNGSTEN_CHLORIDE = 24;
	public const CALCIUM_CHLORIDE = 25;
	public const WATER = 26;
	public const GLUE = 27;
	public const HYPOCHLORITE = 28;
	public const CRUDE_OIL = 29;
	public const LATEX = 30;
	public const POTASSIUM_IODIDE = 31;
	public const SODIUM_FLUORIDE = 32;
	public const BENZENE = 33;
	public const INK = 34;
	public const HYDROGEN_PEROXIDE = 35;
	public const AMMONIA = 36;
	public const SODIUM_HYPOCHLORITE = 37;
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de EffectIdMap (class). */
use pocketmine\entity\effect\Effect;
use pocketmine\entity\effect\VanillaEffects;
use pocketmine\utils\SingletonTrait;

final class EffectIdMap{
	use SingletonTrait;
	
	use IntSaveIdMapTrait;

	private function __construct(){
		$this->register(EffectIds::SPEED, VanillaEffects::SPEED());
		$this->register(EffectIds::SLOWNESS, VanillaEffects::SLOWNESS());
		$this->register(EffectIds::HASTE, VanillaEffects::HASTE());
		$this->register(EffectIds::MINING_FATIGUE, VanillaEffects::MINING_FATIGUE());
		$this->register(EffectIds::STRENGTH, VanillaEffects::STRENGTH());
		$this->register(EffectIds::INSTANT_HEALTH, VanillaEffects::INSTANT_HEALTH());
		$this->register(EffectIds::INSTANT_DAMAGE, VanillaEffects::INSTANT_DAMAGE());
		$this->register(EffectIds::JUMP_BOOST, VanillaEffects::JUMP_BOOST());
		$this->register(EffectIds::NAUSEA, VanillaEffects::NAUSEA());
		$this->register(EffectIds::REGENERATION, VanillaEffects::REGENERATION());
		$this->register(EffectIds::RESISTANCE, VanillaEffects::RESISTANCE());
		$this->register(EffectIds::FIRE_RESISTANCE, VanillaEffects::FIRE_RESISTANCE());
		$this->register(EffectIds::WATER_BREATHING, VanillaEffects::WATER_BREATHING());
		$this->register(EffectIds::INVISIBILITY, VanillaEffects::INVISIBILITY());
		$this->register(EffectIds::BLINDNESS, VanillaEffects::BLINDNESS());
		$this->register(EffectIds::NIGHT_VISION, VanillaEffects::NIGHT_VISION());
		$this->register(EffectIds::HUNGER, VanillaEffects::HUNGER());
		$this->register(EffectIds::WEAKNESS, VanillaEffects::WEAKNESS());
		$this->register(EffectIds::POISON, VanillaEffects::POISON());
		$this->register(EffectIds::WITHER, VanillaEffects::WITHER());
		$this->register(EffectIds::HEALTH_BOOST, VanillaEffects::HEALTH_BOOST());
		$this->register(EffectIds::ABSORPTION, VanillaEffects::ABSORPTION());
		$this->register(EffectIds::SATURATION, VanillaEffects::SATURATION());
		$this->register(EffectIds::LEVITATION, VanillaEffects::LEVITATION());
		$this->register(EffectIds::FATAL_POISON, VanillaEffects::FATAL_POISON());
		$this->register(EffectIds::CONDUIT_POWER, VanillaEffects::CONDUIT_POWER());
		
		
		
		$this->register(EffectIds::DARKNESS, VanillaEffects::DARKNESS());
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de EffectIds (class). */
final class EffectIds{

	private function __construct(){
		
	}

	public const SPEED = 1;
	public const SLOWNESS = 2;
	public const HASTE = 3;
	public const MINING_FATIGUE = 4;
	public const STRENGTH = 5;
	public const INSTANT_HEALTH = 6;
	public const INSTANT_DAMAGE = 7;
	public const JUMP_BOOST = 8;
	public const NAUSEA = 9;
	public const REGENERATION = 10;
	public const RESISTANCE = 11;
	public const FIRE_RESISTANCE = 12;
	public const WATER_BREATHING = 13;
	public const INVISIBILITY = 14;
	public const BLINDNESS = 15;
	public const NIGHT_VISION = 16;
	public const HUNGER = 17;
	public const WEAKNESS = 18;
	public const POISON = 19;
	public const WITHER = 20;
	public const HEALTH_BOOST = 21;
	public const ABSORPTION = 22;
	public const SATURATION = 23;
	public const LEVITATION = 24;
	public const FATAL_POISON = 25;
	public const CONDUIT_POWER = 26;
	public const SLOW_FALLING = 27;
	public const BAD_OMEN = 28;
	public const VILLAGE_HERO = 29;
	public const DARKNESS = 30;
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de GoatHornTypeIdMap (class). */
use pocketmine\item\GoatHornType;
use pocketmine\utils\SingletonTrait;

final class GoatHornTypeIdMap{
	use SingletonTrait;
	
	use IntSaveIdMapTrait;

	private function __construct(){
		foreach(GoatHornType::cases() as $case){
			$this->register(match($case){
				GoatHornType::PONDER => GoatHornTypeIds::PONDER,
				GoatHornType::SING => GoatHornTypeIds::SING,
				GoatHornType::SEEK => GoatHornTypeIds::SEEK,
				GoatHornType::FEEL => GoatHornTypeIds::FEEL,
				GoatHornType::ADMIRE => GoatHornTypeIds::ADMIRE,
				GoatHornType::CALL => GoatHornTypeIds::CALL,
				GoatHornType::YEARN => GoatHornTypeIds::YEARN,
				GoatHornType::DREAM => GoatHornTypeIds::DREAM
			}, $case);
		}
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de GoatHornTypeIds (class). */
final class GoatHornTypeIds{
	public const PONDER = 0;
	public const SING = 1;
	public const SEEK = 2;
	public const FEEL = 3;
	public const ADMIRE = 4;
	public const CALL = 5;
	public const YEARN = 6;
	public const DREAM = 7;
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de ItemTagToIdMap (class). */
use pocketmine\utils\Filesystem;
use pocketmine\utils\SingletonTrait;
use pocketmine\utils\Utils;
use function array_keys;
use function gettype;
use function is_array;
use function is_string;
use function json_decode;
use const JSON_THROW_ON_ERROR;



final class ItemTagToIdMap{
	private static ?self $instance = null;

	public static function getInstance() : self{
		return self::$instance ??= self::make();
	}

	public static function setInstance(?self $instance) : void{
		self::$instance = $instance;
	}

	public static function reset() : void{
		self::$instance = null;
	}

	public function __clone(){
		throw new \LogicException("No se puede clonar un singleton");
	}

	public function __wakeup(){
		throw new \LogicException("No se puede deserializar un singleton");
	}

	private static function make() : self{
		$map = json_decode(\pocketmine\data\compat_file_get_contents('item_tags.json'), true, flags: JSON_THROW_ON_ERROR);
		if(!is_array($map)){
			throw new \Error("Invalid item tag map, expected array");
		}
		$cleanMap = [];
		foreach(\pocketmine\data\compat_promote_keys($map) as $tagName => $ids){
			if(!is_string($tagName)){
				throw new \Error("Invalid item tag name $tagName, expected string as key");
			}
			if(!is_array($ids)){
				throw new \Error("Invalid item tag $tagName, expected array of IDs as value");
			}
			$cleanIds = [];
			foreach($ids as $id){
				if(!is_string($id)){
					throw new \Error("Invalid item tag $tagName, expected string as ID, got " . gettype($id));
				}
				$cleanIds[] = $id;
			}
			$cleanMap[$tagName] = $cleanIds;
		}

		return new self($cleanMap);
	}

	

	private array $tagToIdsMap = [];

	

	public function __construct(
		array $tagToIds
	){
		foreach(\pocketmine\data\compat_stringify_keys($tagToIds) as $tag => $ids){
			foreach($ids as $id){
				$this->tagToIdsMap[$tag][$id] = true;
			}
		}
	}

	

	public function getIdsForTag(string $tag) : array{
		return array_keys($this->tagToIdsMap[$tag] ?? []);
	}

	public function tagContainsId(string $tag, string $id) : bool{
		return isset($this->tagToIdsMap[$tag][$id]);
	}

	public function addIdToTag(string $tag, string $id) : void{
		$this->tagToIdsMap[$tag][$id] = true;
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de LegacyBiomeIdToStringIdMap (class). */
use pocketmine\utils\SingletonTrait;

final class LegacyBiomeIdToStringIdMap extends LegacyToStringIdMap{
	use SingletonTrait;

	public function __construct(){
		parent::__construct('biome_id_map.json');
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de LegacyToStringIdMap (abstract class). */
use pocketmine\utils\Filesystem;
use pocketmine\utils\Utils;
use function is_array;
use function is_int;
use function is_string;
use function json_decode;

abstract class LegacyToStringIdMap{

	

	private array $legacyToString = [];

	public function __construct(string $file){
		$stringToLegacyId = json_decode(\pocketmine\data\compat_file_get_contents($file), true);
		if(!is_array($stringToLegacyId)){
			throw new \Error("Invalid format of ID map");
		}
		foreach(\pocketmine\data\compat_promote_keys($stringToLegacyId) as $stringId => $legacyId){
			if(!is_string($stringId) || !is_int($legacyId)){
				throw new \Error("ID map should have string keys and int values");
			}
			$this->legacyToString[$legacyId] = $stringId;
		}
	}

	public function legacyToString(int $legacy) : ?string{
		return $this->legacyToString[$legacy] ?? null;
	}

	

	public function getLegacyToStringMap() : array{
		return $this->legacyToString;
	}

	public function add(string $string, int $legacy) : void{
		if(isset($this->legacyToString[$legacy])){
			if($this->legacyToString[$legacy] === $string){
				return;
			}
			throw new \InvalidArgumentException("Legacy ID $legacy is already mapped to string " . $this->legacyToString[$legacy]);
		}
		$this->legacyToString[$legacy] = $string;
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de MedicineTypeIdMap (class). */
use pocketmine\item\MedicineType;
use pocketmine\utils\SingletonTrait;

final class MedicineTypeIdMap{
	use SingletonTrait;
	
	use IntSaveIdMapTrait;

	private function __construct(){
		foreach(MedicineType::cases() as $case){
			$this->register(match($case){
				MedicineType::ANTIDOTE => MedicineTypeIds::ANTIDOTE,
				MedicineType::ELIXIR => MedicineTypeIds::ELIXIR,
				MedicineType::EYE_DROPS => MedicineTypeIds::EYE_DROPS,
				MedicineType::TONIC => MedicineTypeIds::TONIC,
			}, $case);
		}
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de MedicineTypeIds (class). */
final class MedicineTypeIds{
	public const EYE_DROPS = 0;
	public const TONIC = 1;
	public const ANTIDOTE = 2;
	public const ELIXIR = 3;
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de MushroomBlockTypeIdMap (class). */
use pocketmine\block\utils\MushroomBlockType;
use pocketmine\data\bedrock\block\convert\property\ValueMappings;
use pocketmine\utils\SingletonTrait;



final class MushroomBlockTypeIdMap{
	use SingletonTrait;
	
	use IntSaveIdMapTrait;

	public function __construct(){
		$newMapping = ValueMappings::getInstance()->mushroomBlockType;
		foreach(MushroomBlockType::cases() as $case){
			$this->register($newMapping->valueToRaw($case), $case);
		}
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de NoteInstrumentIdMap (class). */
use pocketmine\utils\SingletonTrait;
use pocketmine\world\sound\NoteInstrument;

final class NoteInstrumentIdMap{
	use SingletonTrait;
	
	use IntSaveIdMapTrait;

	private function __construct(){
		foreach(NoteInstrument::cases() as $case){
			$this->register(match($case){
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
			}, $case);
		}
	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de PotionTypeIds (class). */
final class PotionTypeIds{
	public const WATER = 0;
	public const MUNDANE = 1;
	public const LONG_MUNDANE = 2;
	public const THICK = 3;
	public const AWKWARD = 4;
	public const NIGHT_VISION = 5;
	public const LONG_NIGHT_VISION = 6;
	public const INVISIBILITY = 7;
	public const LONG_INVISIBILITY = 8;
	public const LEAPING = 9;
	public const LONG_LEAPING = 10;
	public const STRONG_LEAPING = 11;
	public const FIRE_RESISTANCE = 12;
	public const LONG_FIRE_RESISTANCE = 13;
	public const SWIFTNESS = 14;
	public const LONG_SWIFTNESS = 15;
	public const STRONG_SWIFTNESS = 16;
	public const SLOWNESS = 17;
	public const LONG_SLOWNESS = 18;
	public const WATER_BREATHING = 19;
	public const LONG_WATER_BREATHING = 20;
	public const HEALING = 21;
	public const STRONG_HEALING = 22;
	public const HARMING = 23;
	public const STRONG_HARMING = 24;
	public const POISON = 25;
	public const LONG_POISON = 26;
	public const STRONG_POISON = 27;
	public const REGENERATION = 28;
	public const LONG_REGENERATION = 29;
	public const STRONG_REGENERATION = 30;
	public const STRENGTH = 31;
	public const LONG_STRENGTH = 32;
	public const STRONG_STRENGTH = 33;
	public const WEAKNESS = 34;
	public const LONG_WEAKNESS = 35;
	public const WITHER = 36;
	public const TURTLE_MASTER = 37;
	public const LONG_TURTLE_MASTER = 38;
	public const STRONG_TURTLE_MASTER = 39;
	public const SLOW_FALLING = 40;
	public const LONG_SLOW_FALLING = 41;
	public const STRONG_SLOWNESS = 42;
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de SuspiciousStewTypeIdMap (class). */
use pocketmine\item\SuspiciousStewType;
use pocketmine\utils\SingletonTrait;

final class SuspiciousStewTypeIdMap{
	use SingletonTrait;
	
	use IntSaveIdMapTrait;

	private function __construct(){
		foreach(SuspiciousStewType::cases() as $case){
			$this->register(match($case){
				SuspiciousStewType::POPPY => SuspiciousStewTypeIds::POPPY,
				SuspiciousStewType::CORNFLOWER => SuspiciousStewTypeIds::CORNFLOWER,
				SuspiciousStewType::TULIP => SuspiciousStewTypeIds::TULIP,
				SuspiciousStewType::AZURE_BLUET => SuspiciousStewTypeIds::AZURE_BLUET,
				SuspiciousStewType::LILY_OF_THE_VALLEY => SuspiciousStewTypeIds::LILY_OF_THE_VALLEY,
				SuspiciousStewType::DANDELION => SuspiciousStewTypeIds::DANDELION,
				SuspiciousStewType::BLUE_ORCHID => SuspiciousStewTypeIds::BLUE_ORCHID,
				SuspiciousStewType::ALLIUM => SuspiciousStewTypeIds::ALLIUM,
				SuspiciousStewType::OXEYE_DAISY => SuspiciousStewTypeIds::OXEYE_DAISY,
				SuspiciousStewType::WITHER_ROSE => SuspiciousStewTypeIds::WITHER_ROSE,
			}, $case);
		}

	}
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de SuspiciousStewTypeIds (class). */
final class SuspiciousStewTypeIds{
	public const POPPY = 0;
	public const CORNFLOWER = 1;
	public const TULIP = 2;
	public const AZURE_BLUET = 3;
	public const LILY_OF_THE_VALLEY = 4;
	public const DANDELION = 5;
	public const BLUE_ORCHID = 6;
	public const ALLIUM = 7;
	public const OXEYE_DAISY = 8;
	public const WITHER_ROSE = 9;
}

}

namespace pocketmine\data\bedrock {

/** Puerto PM5 de WorldDataVersions (class). */
use pocketmine\world\format\io\leveldb\ChunkVersion;
use pocketmine\world\format\io\leveldb\SubChunkVersion;



final class WorldDataVersions{
	

	public const BLOCK_STATES =
		(1 << 24) | 
		(21 << 16) | 
		(60 << 8) | 
		(33); 

	public const CHUNK = ChunkVersion::v1_21_120;
	public const SUBCHUNK = SubChunkVersion::PALETTED_MULTI;

	public const STORAGE = 10;

	

	public const NETWORK = 2168;

	public const LAST_OPENED_IN = [
		1, 
		26, 
		44, 
		3, 
		0 
	];
}

}

namespace pocketmine\data\bedrock\block {

/** Puerto PM5 de BlockLegacyMetadata (class). */
final class BlockLegacyMetadata{

	private function __construct(){
		
	}

	public const CORAL_VARIANT_TUBE = 0;
	public const CORAL_VARIANT_BRAIN = 1;
	public const CORAL_VARIANT_BUBBLE = 2;
	public const CORAL_VARIANT_FIRE = 3;
	public const CORAL_VARIANT_HORN = 4;

	public const LIQUID_FALLING_FLAG = 0x08;

	public const MULTI_FACE_DIRECTION_FLAG_DOWN = 0x01;
	public const MULTI_FACE_DIRECTION_FLAG_UP = 0x02;
	public const MULTI_FACE_DIRECTION_FLAG_SOUTH = 0x04;
	public const MULTI_FACE_DIRECTION_FLAG_WEST = 0x08;
	public const MULTI_FACE_DIRECTION_FLAG_NORTH = 0x10;
	public const MULTI_FACE_DIRECTION_FLAG_EAST = 0x20;

	public const MUSHROOM_BLOCK_ALL_PORES = 0;
	public const MUSHROOM_BLOCK_CAP_NORTHWEST_CORNER = 1;
	public const MUSHROOM_BLOCK_CAP_NORTH_SIDE = 2;
	public const MUSHROOM_BLOCK_CAP_NORTHEAST_CORNER = 3;
	public const MUSHROOM_BLOCK_CAP_WEST_SIDE = 4;
	public const MUSHROOM_BLOCK_CAP_TOP_ONLY = 5;
	public const MUSHROOM_BLOCK_CAP_EAST_SIDE = 6;
	public const MUSHROOM_BLOCK_CAP_SOUTHWEST_CORNER = 7;
	public const MUSHROOM_BLOCK_CAP_SOUTH_SIDE = 8;
	public const MUSHROOM_BLOCK_CAP_SOUTHEAST_CORNER = 9;
	public const MUSHROOM_BLOCK_STEM = 10;
	
	public const MUSHROOM_BLOCK_ALL_CAP = 14;
	public const MUSHROOM_BLOCK_ALL_STEM = 15;

	public const RAIL_STRAIGHT_NORTH_SOUTH = 0;
	public const RAIL_STRAIGHT_EAST_WEST = 1;
	public const RAIL_ASCENDING_EAST = 2;
	public const RAIL_ASCENDING_WEST = 3;
	public const RAIL_ASCENDING_NORTH = 4;
	public const RAIL_ASCENDING_SOUTH = 5;
	public const RAIL_CURVE_SOUTHEAST = 6;
	public const RAIL_CURVE_SOUTHWEST = 7;
	public const RAIL_CURVE_NORTHWEST = 8;
	public const RAIL_CURVE_NORTHEAST = 9;

	public const VINE_FLAG_SOUTH = 0x01;
	public const VINE_FLAG_WEST = 0x02;
	public const VINE_FLAG_NORTH = 0x04;
	public const VINE_FLAG_EAST = 0x08;
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de BlockObjectToStateSerializer (class). */
use pocketmine\block\Block;
use pocketmine\block\RuntimeBlockStateRegistry;
use pocketmine\block\Slab;
use pocketmine\block\Stair;
use pocketmine\block\Wood;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\data\bedrock\block\BlockStateSerializeException;
use pocketmine\data\bedrock\block\BlockStateSerializer;
use pocketmine\data\bedrock\block\BlockTypeNames as Ids;
use pocketmine\data\bedrock\block\convert\BlockStateSerializerHelper as Helper;
use pocketmine\data\bedrock\block\convert\BlockStateWriter as Writer;
use function get_class;

final class BlockObjectToStateSerializer implements BlockStateSerializer{
	

	private array $serializers = [];

	

	private array $cache = [];

	public function serialize(int $stateId) : BlockStateData{
		// El registro del puente puede estar vacio: reconstruimos desde el host como fallback.
		$block = RuntimeBlockStateRegistry::getInstance()->fromStateId($stateId) ?? Block::fromStateId($stateId);
		return $this->cache[$stateId] ??= $this->serializeBlock($block);
	}

	public function isRegistered(Block $block) : bool{
		return isset($this->serializers[$block->getTypeId()]);
	}

	

	public function map(Block $block, \Closure|Writer|BlockStateData $serializer) : void{
		if(isset($this->serializers[$block->getTypeId()])){
			throw new \InvalidArgumentException("Block type ID " . $block->getTypeId() . " (" . $block->getName() . ") already has a serializer registered");
		}
		
		$this->serializers[$block->getTypeId()] = $serializer instanceof Writer ? $serializer->getBlockStateData() : $serializer;
	}

	

	public function mapSimple(Block $block, string $id) : void{
		$this->map($block, BlockStateData::current($id, []));
	}

	

	public function mapSlab(Slab $block, string $singleId, string $doubleId) : void{
		$this->map($block, fn(Slab $block) => Helper::encodeSlab($block, $singleId, $doubleId));
	}

	

	public function mapStairs(Stair $block, string $id) : void{
		$this->map($block, fn(Stair $block) => Helper::encodeStairs($block, Writer::create($id)));
	}

	

	public function mapLog(Wood $block, string $unstrippedId, string $strippedId) : void{
		$this->map($block, fn(Wood $block) => Helper::encodeLog($block, $unstrippedId, $strippedId));
	}

	

	public function serializeBlock(Block $blockState) : BlockStateData{
		$typeId = $blockState->getTypeId();

		$locatedSerializer = $this->serializers[$typeId] ?? null;
		if($locatedSerializer === null){
			throw new BlockStateSerializeException("No serializer registered for " . get_class($blockState) . " with type ID $typeId");
		}

		if($locatedSerializer instanceof BlockStateData){ 
			return $locatedSerializer;
		}

		

		$result = $locatedSerializer($blockState);

		return $result instanceof Writer ? $result->getBlockStateData() : $result;
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de BlockSerializerDeserializerRegistrar (class). */
use pocketmine\block\Block;
use pocketmine\block\Slab;
use pocketmine\block\Stair;
use pocketmine\block\utils\Colored;
use pocketmine\block\utils\HorizontalConnectable;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\data\bedrock\block\convert\BlockStateReader as Reader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter as Writer;
use pocketmine\data\bedrock\block\convert\property\CommonProperties;
use pocketmine\data\bedrock\block\convert\property\StringProperty;
use function array_map;
use function count;
use function implode;
use function is_string;



final class BlockSerializerDeserializerRegistrar{

	public function __construct(
		public readonly BlockStateToObjectDeserializer $deserializer,
		public readonly BlockObjectToStateSerializer $serializer
	){}

	

	private static function compileFlattenedIdPartMatrix(array $components) : array{
		$result = [];
		foreach($components as $component){
			$column = is_string($component) ? [$component] : $component->getPossibleValues();

			if(count($result) === 0){
				$result = array_map(fn($value) => [$value], $column);
			}else{
				$stepResult = [];
				foreach($result as $parts){
					foreach($column as $value){
						$stepPart = $parts;
						$stepPart[] = $value;
						$stepResult[] = $stepPart;
					}
				}

				$result = $stepResult;
			}
		}

		return $result;
	}

	

	private static function serializeFlattenedId(Block $block, array $idComponents) : string{
		$id = "";
		foreach($idComponents as $infix){
			$id .= is_string($infix) ? $infix : $infix->serializePlain($block);
		}
		return $id;
	}

	

	private static function deserializeFlattenedId(Block $baseBlock, array $idComponents, array $idPropertyValues) : Block{
		$preparedBlock = clone $baseBlock;
		foreach($idComponents as $k => $component){
			if($component instanceof StringProperty){
				$fakeValue = $idPropertyValues[$k];
				$component->deserializePlain($preparedBlock, $fakeValue);
			}
		}

		return $preparedBlock;
	}

	public function mapSimple(Block $block, string $id) : void{
		$this->deserializer->mapSimple($id, fn() => clone $block);
		$this->serializer->mapSimple($block, $id);
	}

	

	public function mapFlattenedId(FlattenedIdModel $model) : void{
		$block = $model->getBlock();

		$idComponents = $model->getIdComponents();
		if(count($idComponents) === 0){
			throw new \InvalidArgumentException("No ID components provided");
		}
		$properties = $model->getProperties();

		
		
		

		if(count($properties) > 0){
			$this->serializer->map($block, function(Block $block) use ($idComponents, $properties) : Writer{
				$id = self::serializeFlattenedId($block, $idComponents);

				$writer = Writer::create($id);
				foreach($properties as $property){
					$property->serialize($block, $writer);
				}

				return $writer;
			});
		}else{
			$this->serializer->map($block, function(Block $block) use ($idComponents) : BlockStateData{
				
				$id = self::serializeFlattenedId($block, $idComponents);
				return BlockStateData::current($id, []);
			});
		}

		$idPermutations = self::compileFlattenedIdPartMatrix($idComponents);
		foreach($idPermutations as $idParts){
			
			
			$preparedBlock = self::deserializeFlattenedId($block, $idComponents, $idParts);
			$id = implode("", $idParts);

			if(count($properties) > 0){
				$this->deserializer->map($id, function(Reader $reader) use ($preparedBlock, $properties) : Block{
					$block = clone $preparedBlock;

					foreach($properties as $property){
						$property->deserialize($block, $reader);
					}
					return $block;
				});
			}else{
				
				$this->deserializer->map($id, fn() => clone $preparedBlock);
			}
		}
	}

	

	public function mapColored(Block $block, string $idPrefix, string $idSuffix) : void{
		$this->mapFlattenedId(FlattenedIdModel::create($block)
			->idComponents([
				$idPrefix,
				CommonProperties::getInstance()->dyeColorIdInfix,
				$idSuffix
			])
		);
	}

	

	public function mapHorizontalConnections(Block $block, string $id) : void{
		$this->mapModel(Model::create($block, $id)->properties(CommonProperties::getInstance()->horizontalConnectionProperties));
	}

	

	public function mapColoredHorizontalConnections(Block $block, string $idPrefix, string $idSuffix) : void{
		$this->mapFlattenedId(FlattenedIdModel::create($block)
			->idComponents([
				$idPrefix,
				CommonProperties::getInstance()->dyeColorIdInfix,
				$idSuffix
			])
			->properties(CommonProperties::getInstance()->horizontalConnectionProperties)
		);
	}

	public function mapSlab(Slab $block, string $type) : void{
		$commonProperties = CommonProperties::getInstance();
		$this->mapFlattenedId(FlattenedIdModel::create($block)
			->idComponents(["minecraft:", $type, "_", $commonProperties->slabIdInfix, "slab"])
			->properties([$commonProperties->slabPositionProperty])
		);
	}

	public function mapStairs(Stair $block, string $id) : void{
		$this->mapModel(Model::create($block, $id)->properties(CommonProperties::getInstance()->stairProperties));
	}

	

	public function mapModel(Model $model) : void{
		$id = $model->getId();
		$block = $model->getBlock();
		$propertyDescriptors = $model->getProperties();

		$this->deserializer->map($id, static function(Reader $in) use ($block, $propertyDescriptors) : Block{
			$newBlock = clone $block;
			foreach($propertyDescriptors as $descriptor){
				$descriptor->deserialize($newBlock, $in);
			}
			return $newBlock;
		});
		$this->serializer->map($block, static function(Block $block) use ($id, $propertyDescriptors) : Writer{
			$writer = Writer::create($id);
			foreach($propertyDescriptors as $descriptor){
				$descriptor->serialize($block, $writer);
			}
			return $writer;
		});
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de BlockStateDeserializerHelper (class). */
use pocketmine\block\Block;
use pocketmine\block\Button;
use pocketmine\block\Candle;
use pocketmine\block\Crops;
use pocketmine\block\DaylightSensor;
use pocketmine\block\Door;
use pocketmine\block\DoublePlant;
use pocketmine\block\FenceGate;
use pocketmine\block\FloorCoralFan;
use pocketmine\block\FloorSign;
use pocketmine\block\ItemFrame;
use pocketmine\block\Leaves;
use pocketmine\block\Liquid;
use pocketmine\block\RedMushroomBlock;
use pocketmine\block\RedstoneComparator;
use pocketmine\block\RedstoneRepeater;
use pocketmine\block\Sapling;
use pocketmine\block\SimplePressurePlate;
use pocketmine\block\Slab;
use pocketmine\block\Stair;
use pocketmine\block\Stem;
use pocketmine\block\Trapdoor;
use pocketmine\block\utils\CopperMaterial;
use pocketmine\block\utils\CopperOxidation;
use pocketmine\block\utils\SlabType;
use pocketmine\block\Wall;
use pocketmine\block\WallSign;
use pocketmine\block\WeightedPressurePlate;
use pocketmine\block\Wood;
use pocketmine\data\bedrock\block\BlockLegacyMetadata;
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\data\bedrock\block\BlockStateNames;
use pocketmine\data\bedrock\block\BlockStateNames as StateNames;
use pocketmine\data\bedrock\block\convert\property\ValueMappings;
use pocketmine\data\bedrock\MushroomBlockTypeIdMap;
use pocketmine\math\Facing;



final class BlockStateDeserializerHelper{

	
	public static function decodeButton(Button $block, BlockStateReader $in) : Button{
		return $block
			->setFacing($in->readFacingDirection())
			->setPressed($in->readBool(BlockStateNames::BUTTON_PRESSED_BIT));
	}

	

	public static function decodeCandle(Candle $block, BlockStateReader $in) : Candle{
		return $block
			->setCount($in->readBoundedInt(StateNames::CANDLES, 0, 3) + 1)
			->setLit($in->readBool(StateNames::LIT));
	}

	

	public static function decodeCrops(Crops $block, BlockStateReader $in) : Crops{
		return $block->setAge($in->readBoundedInt(BlockStateNames::GROWTH, 0, 7));
	}

	
	public static function decodeComparator(RedstoneComparator $block, BlockStateReader $in) : RedstoneComparator{
		return $block
			->setFacing($in->readCardinalHorizontalFacing())
			->setPowered($in->readBool(BlockStateNames::OUTPUT_LIT_BIT))
			->setSubtractMode($in->readBool(BlockStateNames::OUTPUT_SUBTRACT_BIT));
	}

	

	public static function decodeCopper(CopperMaterial $block, CopperOxidation $oxidation) : CopperMaterial{
		$block->setOxidation($oxidation);
		$block->setWaxed(false);
		return $block;
	}

	

	public static function decodeWaxedCopper(CopperMaterial $block, CopperOxidation $oxidation) : CopperMaterial{
		$block->setOxidation($oxidation);
		$block->setWaxed(true);
		return $block;
	}

	
	public static function decodeDaylightSensor(DaylightSensor $block, BlockStateReader $in) : DaylightSensor{
		return $block
			->setOutputSignalStrength($in->readBoundedInt(BlockStateNames::REDSTONE_SIGNAL, 0, 15));
	}

	

	public static function decodeDoor(Door $block, BlockStateReader $in) : Door{
		
		return $block
			->setTop($in->readBool(BlockStateNames::UPPER_BLOCK_BIT))
			
			->setFacing(Facing::rotateY($in->readCardinalHorizontalFacing(), clockwise: false))
			->setHingeRight($in->readBool(BlockStateNames::DOOR_HINGE_BIT))
			->setOpen($in->readBool(BlockStateNames::OPEN_BIT));
	}

	
	public static function decodeDoublePlant(DoublePlant $block, BlockStateReader $in) : DoublePlant{
		return $block
			->setTop($in->readBool(BlockStateNames::UPPER_BLOCK_BIT));
	}

	

	public static function decodeFenceGate(FenceGate $block, BlockStateReader $in) : FenceGate{
		return $block
			->setFacing($in->readCardinalHorizontalFacing())
			->setInWall($in->readBool(BlockStateNames::IN_WALL_BIT))
			->setOpen($in->readBool(BlockStateNames::OPEN_BIT));
	}

	

	public static function decodeFloorCoralFan(FloorCoralFan $block, BlockStateReader $in) : FloorCoralFan{
		return $block
			->setAxis($in->mapIntFromInt(BlockStateNames::CORAL_FAN_DIRECTION, ValueMappings::getInstance()->coralAxis));
	}

	

	public static function decodeFloorSign(FloorSign $block, BlockStateReader $in) : FloorSign{
		return $block
			->setRotation($in->readBoundedInt(BlockStateNames::GROUND_SIGN_DIRECTION, 0, 15));
	}

	public static function decodeItemFrame(ItemFrame $block, BlockStateReader $in) : ItemFrame{
		$in->todo(StateNames::ITEM_FRAME_PHOTO_BIT); 
		return $block
			->setFacing($in->readFacingDirection())
			->setHasMap($in->readBool(StateNames::ITEM_FRAME_MAP_BIT));
	}

	

	public static function decodeLeaves(Leaves $block, BlockStateReader $in) : Leaves{
		return $block
			->setNoDecay($in->readBool(StateNames::PERSISTENT_BIT))
			->setCheckDecay($in->readBool(StateNames::UPDATE_BIT));
	}

	
	public static function decodeLiquid(Liquid $block, BlockStateReader $in, bool $still) : Liquid{
		$fluidHeightState = $in->readBoundedInt(BlockStateNames::LIQUID_DEPTH, 0, 15);
		return $block
			->setDecay($fluidHeightState & 0x7)
			->setFalling(($fluidHeightState & 0x8) !== 0)
			->setStill($still);
	}

	public static function decodeFlowingLiquid(Liquid $block, BlockStateReader $in) : Liquid{
		return self::decodeLiquid($block, $in, false);
	}

	public static function decodeStillLiquid(Liquid $block, BlockStateReader $in) : Liquid{
		return self::decodeLiquid($block, $in, true);
	}

	
	public static function decodeLog(Wood $block, bool $stripped, BlockStateReader $in) : Wood{
		return $block
			->setAxis($in->readPillarAxis())
			->setStripped($stripped);
	}

	
	public static function decodeMushroomBlock(RedMushroomBlock $block, BlockStateReader $in) : Block{
		switch($type = $in->readBoundedInt(BlockStateNames::HUGE_MUSHROOM_BITS, 0, 15)){
			case BlockLegacyMetadata::MUSHROOM_BLOCK_ALL_STEM:
			case BlockLegacyMetadata::MUSHROOM_BLOCK_STEM: throw new BlockStateDeserializeException("This state does not exist");
			default:
				
				$type = MushroomBlockTypeIdMap::getInstance()->fromId($type);
				return $type !== null ? $block->setMushroomBlockType($type) : $block;
		}
	}

	
	public static function decodeRepeater(RedstoneRepeater $block, BlockStateReader $in) : RedstoneRepeater{
		return $block
			->setFacing($in->readCardinalHorizontalFacing())
			->setDelay($in->readBoundedInt(BlockStateNames::REPEATER_DELAY, 0, 3) + 1);
	}

	

	public static function decodeSapling(Sapling $block, BlockStateReader $in) : Sapling{
		return $block
			->setReady($in->readBool(BlockStateNames::AGE_BIT));
	}

	
	public static function decodeSimplePressurePlate(SimplePressurePlate $block, BlockStateReader $in) : SimplePressurePlate{
		
		
		return $block->setPressed($in->readBoundedInt(BlockStateNames::REDSTONE_SIGNAL, 0, 15) !== 0);
	}

	

	public static function decodeSingleSlab(Slab $block, BlockStateReader $in) : Slab{
		return $block->setSlabType($in->readSlabPosition());
	}

	

	public static function decodeDoubleSlab(Slab $block, BlockStateReader $in) : Slab{
		$in->ignored(StateNames::MINECRAFT_VERTICAL_HALF);
		return $block->setSlabType(SlabType::DOUBLE);
	}

	

	public static function decodeStairs(Stair $block, BlockStateReader $in) : Stair{
		return $block
			->setUpsideDown($in->readBool(BlockStateNames::UPSIDE_DOWN_BIT))
			->setFacing($in->readWeirdoHorizontalFacing());
	}

	
	public static function decodeStem(Stem $block, BlockStateReader $in) : Stem{
		
		
		
		$facing = $in->readFacingWithoutUp();
		return self::decodeCrops($block, $in)
			->setFacing($facing === Facing::DOWN ? Facing::UP : $facing);
	}

	

	public static function decodeTrapdoor(Trapdoor $block, BlockStateReader $in) : Trapdoor{
		return $block
			->setFacing($in->read5MinusHorizontalFacing())
			->setTop($in->readBool(BlockStateNames::UPSIDE_DOWN_BIT))
			->setOpen($in->readBool(BlockStateNames::OPEN_BIT));
	}

	
	public static function decodeWall(Wall $block, BlockStateReader $in) : Wall{
		$block->setPost($in->readBool(BlockStateNames::WALL_POST_BIT));
		$block->setConnection(Facing::NORTH, $in->readWallConnectionType(BlockStateNames::WALL_CONNECTION_TYPE_NORTH));
		$block->setConnection(Facing::SOUTH, $in->readWallConnectionType(BlockStateNames::WALL_CONNECTION_TYPE_SOUTH));
		$block->setConnection(Facing::WEST, $in->readWallConnectionType(BlockStateNames::WALL_CONNECTION_TYPE_WEST));
		$block->setConnection(Facing::EAST, $in->readWallConnectionType(BlockStateNames::WALL_CONNECTION_TYPE_EAST));

		return $block;
	}

	

	public static function decodeWallSign(WallSign $block, BlockStateReader $in) : WallSign{
		return $block
			->setFacing($in->readHorizontalFacing());
	}

	

	public static function decodeWeightedPressurePlate(WeightedPressurePlate $block, BlockStateReader $in) : WeightedPressurePlate{
		return $block
			->setOutputSignalStrength($in->readBoundedInt(BlockStateNames::REDSTONE_SIGNAL, 0, 15));
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de BlockStateReader (class). */
use pocketmine\block\utils\BellAttachmentType;
use pocketmine\block\utils\SlabType;
use pocketmine\block\utils\WallConnectionType;
use pocketmine\data\bedrock\block\BlockLegacyMetadata;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\data\bedrock\block\BlockStateNames;
use pocketmine\data\bedrock\block\BlockStateStringValues as StringValues;
use pocketmine\data\bedrock\block\convert\property\EnumFromRawStateMap;
use pocketmine\data\bedrock\block\convert\property\IntFromRawStateMap;
use pocketmine\data\bedrock\block\convert\property\ValueMappings;
use pocketmine\math\Axis;
use pocketmine\math\Facing;
use pocketmine\nbt\tag\ByteTag;
use pocketmine\nbt\tag\IntTag;
use pocketmine\nbt\tag\StringTag;
use pocketmine\nbt\tag\Tag;
use function array_keys;
use function count;
use function get_class;
use function implode;

final class BlockStateReader{

	

	private array $unusedStates;

	public function __construct(
		private BlockStateData $data
	){
		$this->unusedStates = $this->data->getStates();
	}

	public function missingOrWrongTypeException(string $name, ?Tag $tag) : BlockStateDeserializeException{
		return new BlockStateDeserializeException("Property \"$name\" " . ($tag !== null ? "has unexpected type " . get_class($tag) : "is missing"));
	}

	public function badValueException(string $name, string $stringifiedValue, ?string $reason = null) : BlockStateDeserializeException{
		return new BlockStateDeserializeException(
			"Property \"$name\" has unexpected value \"$stringifiedValue\"" . (
			$reason !== null ? " ($reason)" : ""
		));
	}

	
	public function readBool(string $name) : bool{
		unset($this->unusedStates[$name]);
		$tag = $this->data->getState($name);
		if($tag instanceof ByteTag){
			switch($tag->getValue()){
				case 0: return false;
				case 1: return true;
				default: throw $this->badValueException($name, (string) $tag->getValue());
			}
		}
		throw $this->missingOrWrongTypeException($name, $tag);
	}

	
	public function readInt(string $name) : int{
		unset($this->unusedStates[$name]);
		$tag = $this->data->getState($name);
		if($tag instanceof IntTag){
			return $tag->getValue();
		}
		throw $this->missingOrWrongTypeException($name, $tag);
	}

	
	public function readBoundedInt(string $name, int $min, int $max) : int{
		$result = $this->readInt($name);
		if($result < $min || $result > $max){
			throw $this->badValueException($name, (string) $result, "Must be inside the range $min ... $max");
		}
		return $result;
	}

	
	public function readString(string $name) : string{
		unset($this->unusedStates[$name]);
		
		$tag = $this->data->getState($name);
		if($tag instanceof StringTag){
			return $tag->getValue();
		}
		throw $this->missingOrWrongTypeException($name, $tag);
	}

	

	public function mapIntFromString(string $name, IntFromRawStateMap $map) : int{
		$raw = $this->readString($name);

		return $map->rawToValue($raw) ?? throw $this->badValueException($name, $raw);
	}

	

	public function mapIntFromInt(string $name, IntFromRawStateMap $map) : int{
		$raw = $this->readInt($name);

		return $map->rawToValue($raw) ?? throw $this->badValueException($name, (string) $raw);
	}

	

	public function readFacingDirection() : int{
		return $this->mapIntFromInt(BlockStateNames::FACING_DIRECTION, ValueMappings::getInstance()->facing);
	}

	

	public function readBlockFace() : int{
		return $this->mapIntFromString(BlockStateNames::MINECRAFT_BLOCK_FACE, ValueMappings::getInstance()->blockFace);
	}

	

	public function readFacingFlags() : array{
		$result = [];
		$flags = $this->readBoundedInt(BlockStateNames::MULTI_FACE_DIRECTION_BITS, 0, 63);
		foreach([
			BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_DOWN => Facing::DOWN,
			BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_UP => Facing::UP,
			BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_NORTH => Facing::NORTH,
			BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_SOUTH => Facing::SOUTH,
			BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_WEST => Facing::WEST,
			BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_EAST => Facing::EAST
		] as $flag => $facing){
			if(($flags & $flag) !== 0){
				$result[$facing] = $facing;
			}
		}

		return $result;
	}

	

	public function readEndRodFacingDirection() : int{
		$result = $this->readFacingDirection();
		return Facing::axis($result) !== Axis::Y ? Facing::opposite($result) : $result;
	}

	

	public function readHorizontalFacing() : int{
		return $this->mapIntFromInt(BlockStateNames::FACING_DIRECTION, ValueMappings::getInstance()->horizontalFacingClassic);
	}

	

	public function readWeirdoHorizontalFacing() : int{
		return $this->mapIntFromInt(BlockStateNames::WEIRDO_DIRECTION, ValueMappings::getInstance()->horizontalFacing5Minus);
	}

	

	public function readLegacyHorizontalFacing() : int{
		return $this->mapIntFromInt(BlockStateNames::DIRECTION, ValueMappings::getInstance()->horizontalFacingSWNE);
	}

	

	public function read5MinusHorizontalFacing() : int{
		return $this->mapIntFromInt(BlockStateNames::DIRECTION, ValueMappings::getInstance()->horizontalFacing5Minus);
	}

	

	public function readCardinalHorizontalFacing() : int{
		return $this->mapIntFromString(BlockStateNames::MINECRAFT_CARDINAL_DIRECTION, ValueMappings::getInstance()->cardinalDirection);
	}

	

	public function readCoralFacing() : int{
		return $this->mapIntFromInt(BlockStateNames::CORAL_DIRECTION, ValueMappings::getInstance()->horizontalFacingCoral);
	}

	

	public function readFacingWithoutDown() : int{
		$result = $this->readFacingDirection();
		if($result === Facing::DOWN){ 
			$result = Facing::UP;
		}
		return $result;
	}

	

	public function readFacingWithoutUp() : int{
		$result = $this->readFacingDirection();
		if($result === Facing::UP){
			$result = Facing::DOWN; 
		}
		return $result;
	}

	

	public function readPillarAxis() : int{
		return $this->mapIntFromString(BlockStateNames::PILLAR_AXIS, ValueMappings::getInstance()->pillarAxis);
	}

	

	public function readSlabPosition() : SlabType{
		return match($rawValue = $this->readString(BlockStateNames::MINECRAFT_VERTICAL_HALF)){
			StringValues::MINECRAFT_VERTICAL_HALF_BOTTOM => SlabType::BOTTOM,
			StringValues::MINECRAFT_VERTICAL_HALF_TOP => SlabType::TOP,
			default => throw $this->badValueException(BlockStateNames::MINECRAFT_VERTICAL_HALF, $rawValue, "Invalid slab position"),
		};
	}

	

	public function readTorchFacing() : int{
		return $this->mapIntFromString(BlockStateNames::TORCH_FACING_DIRECTION, ValueMappings::getInstance()->torchFacing);
	}

	

	public function readBellAttachmentType() : BellAttachmentType{
		return $this->readUnitEnum(BlockStateNames::ATTACHMENT, ValueMappings::getInstance()->bellAttachmentType);
	}

	

	public function readWallConnectionType(string $name) : ?WallConnectionType{
		return match($type = $this->readString($name)){
			
			
			
			StringValues::WALL_CONNECTION_TYPE_EAST_NONE => null,
			StringValues::WALL_CONNECTION_TYPE_EAST_SHORT => WallConnectionType::SHORT,
			StringValues::WALL_CONNECTION_TYPE_EAST_TALL => WallConnectionType::TALL,
			default => throw $this->badValueException($name, $type),
		};
	}

	

	public function readUnitEnum(string $name, EnumFromRawStateMap $map) : \UnitEnum{
		$value = $this->readString($name);

		$mapped = $map->rawToValue($value);
		if($mapped === null){
			throw $this->badValueException($name, $value);
		}
		return $mapped;
	}

	

	public function ignored(string $name) : void{
		if($this->data->getState($name) !== null){
			unset($this->unusedStates[$name]);
		}else{
			throw $this->missingOrWrongTypeException($name, null);
		}
	}

	

	public function todo(string $name) : void{
		$this->ignored($name);
	}

	

	public function checkUnreadProperties() : void{
		if(count($this->unusedStates) > 0){
			throw new BlockStateDeserializeException("Unread properties: " . implode(", ", array_keys($this->unusedStates)));
		}
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de BlockStateSerializerHelper (class). */
use pocketmine\block\Button;
use pocketmine\block\Candle;
use pocketmine\block\ChemistryTable;
use pocketmine\block\Crops;
use pocketmine\block\Door;
use pocketmine\block\DoublePlant;
use pocketmine\block\FenceGate;
use pocketmine\block\FloorSign;
use pocketmine\block\Furnace;
use pocketmine\block\ItemFrame;
use pocketmine\block\Leaves;
use pocketmine\block\Liquid;
use pocketmine\block\RedMushroomBlock;
use pocketmine\block\Sapling;
use pocketmine\block\SimplePressurePlate;
use pocketmine\block\Slab;
use pocketmine\block\Stair;
use pocketmine\block\Stem;
use pocketmine\block\Torch;
use pocketmine\block\Trapdoor;
use pocketmine\block\utils\CopperOxidation;
use pocketmine\block\utils\SlabType;
use pocketmine\block\Wall;
use pocketmine\block\WallSign;
use pocketmine\block\Wood;
use pocketmine\data\bedrock\block\BlockStateNames;
use pocketmine\data\bedrock\block\BlockStateNames as StateNames;
use pocketmine\data\bedrock\block\BlockTypeNames as Ids;
use pocketmine\data\bedrock\block\convert\BlockStateWriter as Writer;
use pocketmine\data\bedrock\block\convert\property\ValueMappings;
use pocketmine\data\bedrock\block\convert\property\WallConnectionTypeShim;
use pocketmine\data\bedrock\MushroomBlockTypeIdMap;
use pocketmine\math\Facing;



final class BlockStateSerializerHelper{
	public static function encodeButton(Button $block, Writer $out) : Writer{
		return $out
			->writeInt(BlockStateNames::FACING_DIRECTION, ValueMappings::getInstance()->facing->valueToRaw($block->getFacing()))
			->writeBool(BlockStateNames::BUTTON_PRESSED_BIT, $block->isPressed());
	}

	public static function encodeCandle(Candle $block, Writer $out) : Writer{
		return $out
			->writeBool(StateNames::LIT, $block->isLit())
			->writeInt(StateNames::CANDLES, $block->getCount() - 1);
	}

	public static function encodeChemistryTable(ChemistryTable $block, Writer $out) : Writer{
		return $out
			->writeInt(BlockStateNames::DIRECTION, ValueMappings::getInstance()->horizontalFacingSWNE->valueToRaw(Facing::opposite($block->getFacing())));
	}

	public static function encodeCrops(Crops $block, Writer $out) : Writer{
		return $out->writeInt(BlockStateNames::GROWTH, $block->getAge());
	}

	

	public static function encodeTorch(Torch $block, Writer $out) : Writer{
		return $out
			->writeString(BlockStateNames::TORCH_FACING_DIRECTION, ValueMappings::getInstance()->torchFacing->valueToRaw($block->getFacing()));
	}

	public static function encodeCauldron(string $liquid, int $fillLevel) : Writer{
		return Writer::create(Ids::CAULDRON)
			->writeString(BlockStateNames::CAULDRON_LIQUID, $liquid)
			->writeInt(BlockStateNames::FILL_LEVEL, $fillLevel);
	}

	public static function selectCopperId(CopperOxidation $oxidation, string $noneId, string $exposedId, string $weatheredId, string $oxidizedId) : string{
		return match($oxidation){
			CopperOxidation::NONE => $noneId,
			CopperOxidation::EXPOSED => $exposedId,
			CopperOxidation::WEATHERED => $weatheredId,
			CopperOxidation::OXIDIZED => $oxidizedId,
		};
	}

	

	public static function encodeDoor(Door $block, Writer $out) : Writer{
		return $out
			->writeBool(BlockStateNames::UPPER_BLOCK_BIT, $block->isTop())
			
			->writeString(BlockStateNames::MINECRAFT_CARDINAL_DIRECTION, ValueMappings::getInstance()->cardinalDirection->valueToRaw(Facing::rotateY($block->getFacing(), clockwise: true)))
			->writeBool(BlockStateNames::DOOR_HINGE_BIT, $block->isHingeRight())
			->writeBool(BlockStateNames::OPEN_BIT, $block->isOpen());
	}

	public static function encodeDoublePlant(DoublePlant $block, Writer $out) : Writer{
		return $out
			->writeBool(BlockStateNames::UPPER_BLOCK_BIT, $block->isTop());
	}

	

	public static function encodeFenceGate(FenceGate $block, Writer $out) : Writer{
		return $out
			->writeString(BlockStateNames::MINECRAFT_CARDINAL_DIRECTION, ValueMappings::getInstance()->cardinalDirection->valueToRaw($block->getFacing()))
			->writeBool(BlockStateNames::IN_WALL_BIT, $block->isInWall())
			->writeBool(BlockStateNames::OPEN_BIT, $block->isOpen());
	}

	

	public static function encodeFloorSign(FloorSign $block, Writer $out) : Writer{
		return $out
			->writeInt(BlockStateNames::GROUND_SIGN_DIRECTION, $block->getRotation());
	}

	public static function encodeFurnace(Furnace $block, string $unlitId, string $litId) : Writer{
		return Writer::create($block->isLit() ? $litId : $unlitId)
			->writeString(BlockStateNames::MINECRAFT_CARDINAL_DIRECTION, ValueMappings::getInstance()->cardinalDirection->valueToRaw($block->getFacing()));
	}

	public static function encodeItemFrame(ItemFrame $block, string $id) : Writer{
		return Writer::create($id)
			->writeBool(StateNames::ITEM_FRAME_MAP_BIT, $block->hasMap())
			->writeBool(StateNames::ITEM_FRAME_PHOTO_BIT, false)
			->writeInt(BlockStateNames::FACING_DIRECTION, ValueMappings::getInstance()->facing->valueToRaw($block->getFacing()));
	}

	

	public static function encodeLeaves(Leaves $block, Writer $out) : Writer{
		return $out
			->writeBool(BlockStateNames::PERSISTENT_BIT, $block->isNoDecay())
			->writeBool(BlockStateNames::UPDATE_BIT, $block->isCheckDecay());
	}

	public static function encodeLiquid(Liquid $block, string $stillId, string $flowingId) : Writer{
		return Writer::create($block->isStill() ? $stillId : $flowingId)
			->writeInt(BlockStateNames::LIQUID_DEPTH, $block->getDecay() | ($block->isFalling() ? 0x8 : 0));
	}

	public static function encodeLog(Wood $block, string $unstrippedId, string $strippedId) : Writer{
		$out = $block->isStripped() ?
			Writer::create($strippedId) :
			Writer::create($unstrippedId);
		return $out
			->writeString(BlockStateNames::PILLAR_AXIS, ValueMappings::getInstance()->pillarAxis->valueToRaw($block->getAxis()));
	}

	public static function encodeMushroomBlock(RedMushroomBlock $block, Writer $out) : Writer{
		return $out
			->writeInt(BlockStateNames::HUGE_MUSHROOM_BITS, MushroomBlockTypeIdMap::getInstance()->toId($block->getMushroomBlockType()));
	}

	

	public static function encodeQuartz(int $axis, Writer $out) : Writer{
		return $out
			->writeString(BlockStateNames::PILLAR_AXIS, ValueMappings::getInstance()->pillarAxis->valueToRaw($axis)); 
	}

	

	public static function encodeSapling(Sapling $block, Writer $out) : Writer{
		return $out
			->writeBool(BlockStateNames::AGE_BIT, $block->isReady());
	}

	public static function encodeSimplePressurePlate(SimplePressurePlate $block, Writer $out) : Writer{
		
		
		return $out
			->writeInt(BlockStateNames::REDSTONE_SIGNAL, $block->isPressed() ? 15 : 0);
	}

	private static function encodeSingleSlab(Slab $block, string $id) : Writer{
		return Writer::create($id)
			->writeString(BlockStateNames::MINECRAFT_VERTICAL_HALF, match($block->getSlabType()){ SlabType::TOP => \pocketmine\data\bedrock\block\BlockStateStringValues::MINECRAFT_VERTICAL_HALF_TOP, SlabType::BOTTOM => \pocketmine\data\bedrock\block\BlockStateStringValues::MINECRAFT_VERTICAL_HALF_BOTTOM, default => throw new \pocketmine\data\bedrock\block\BlockStateSerializeException("SlabType no valido") });
	}

	private static function encodeDoubleSlab(Slab $block, string $id) : Writer{
		return Writer::create($id)
			
			->writeString(BlockStateNames::MINECRAFT_VERTICAL_HALF, match(SlabType::BOTTOM){ SlabType::TOP => \pocketmine\data\bedrock\block\BlockStateStringValues::MINECRAFT_VERTICAL_HALF_TOP, SlabType::BOTTOM => \pocketmine\data\bedrock\block\BlockStateStringValues::MINECRAFT_VERTICAL_HALF_BOTTOM, default => throw new \pocketmine\data\bedrock\block\BlockStateSerializeException("SlabType no valido") });
	}

	public static function encodeSlab(Slab $block, string $singleId, string $doubleId) : Writer{
		return $block->getSlabType() === SlabType::DOUBLE ?
			self::encodeDoubleSlab($block, $doubleId) :
			self::encodeSingleSlab($block, $singleId);
	}

	

	public static function encodeStairs(Stair $block, Writer $out) : Writer{
		return $out
			->writeBool(BlockStateNames::UPSIDE_DOWN_BIT, $block->isUpsideDown())
			->writeInt(BlockStateNames::WEIRDO_DIRECTION, ValueMappings::getInstance()->horizontalFacing5Minus->valueToRaw($block->getFacing()));
	}

	public static function encodeStem(Stem $block, Writer $out) : Writer{
		
		
		
		$facing = $block->getFacing();
		return self::encodeCrops($block, $out)
			->writeInt(BlockStateNames::FACING_DIRECTION, ValueMappings::getInstance()->facingExceptUp->valueToRaw($facing === Facing::UP ? Facing::DOWN : $facing));
	}

	

	public static function encodeTrapdoor(Trapdoor $block, Writer $out) : Writer{
		return $out
			->writeInt(BlockStateNames::DIRECTION, ValueMappings::getInstance()->horizontalFacing5Minus->valueToRaw($block->getFacing()))
			->writeBool(BlockStateNames::UPSIDE_DOWN_BIT, $block->isTop())
			->writeBool(BlockStateNames::OPEN_BIT, $block->isOpen());
	}

	public static function encodeWall(Wall $block, Writer $out) : Writer{
		return $out
			->writeBool(BlockStateNames::WALL_POST_BIT, $block->isPost())
			->writeString(BlockStateNames::WALL_CONNECTION_TYPE_EAST, WallConnectionTypeShim::serialize($block->getConnection(Facing::EAST))->getValue())
			->writeString(BlockStateNames::WALL_CONNECTION_TYPE_NORTH, WallConnectionTypeShim::serialize($block->getConnection(Facing::NORTH))->getValue())
			->writeString(BlockStateNames::WALL_CONNECTION_TYPE_SOUTH, WallConnectionTypeShim::serialize($block->getConnection(Facing::SOUTH))->getValue())
			->writeString(BlockStateNames::WALL_CONNECTION_TYPE_WEST, WallConnectionTypeShim::serialize($block->getConnection(Facing::WEST))->getValue());
	}

	

	public static function encodeWallSign(WallSign $block, Writer $out) : Writer{
		return $out
			->writeInt(BlockStateNames::FACING_DIRECTION, ValueMappings::getInstance()->horizontalFacingClassic->valueToRaw($block->getFacing()));
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de BlockStateToObjectDeserializer (class). */
use pocketmine\block\Block;
use pocketmine\block\RuntimeBlockStateRegistry;
use pocketmine\block\Slab;
use pocketmine\block\Stair;
use pocketmine\block\Wood;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\data\bedrock\block\BlockStateDeserializer;
use pocketmine\data\bedrock\block\convert\BlockStateDeserializerHelper as Helper;
use pocketmine\data\bedrock\block\convert\BlockStateReader as Reader;
use function array_key_exists;
use function count;

final class BlockStateToObjectDeserializer implements BlockStateDeserializer{

	

	private array $deserializeFuncs = [];

	

	private array $simpleCache = [];

	public function deserialize(BlockStateData $stateData) : int{
		if(count($stateData->getStates()) === 0){
			
			return $this->simpleCache[$stateData->getName()] ??= $this->deserializeToStateId($stateData);
		}

		
		return $this->deserializeToStateId($stateData);
	}

	private function deserializeToStateId(BlockStateData $stateData) : int{
		$stateId = $this->deserializeBlock($stateData)->getStateId();
		// El registro del puente puede estar vacio; validamos contra el host en ese caso.
		$registered = RuntimeBlockStateRegistry::getInstance()->fromStateId($stateId) ?? Block::fromStateId($stateId);
		if($registered->getStateId() !== $stateId){
			throw new \LogicException("State ID $stateId returned by deserializer for " . $stateData->getName() . " is not registered in RuntimeBlockStateRegistry");
		}
		return $stateId;
	}

	
	public function map(string $id, \Closure $c) : void{
		$this->deserializeFuncs[$id] = $c;
		$this->simpleCache = [];
	}

	

	public function getDeserializerForId(string $id) : ?\Closure{
		return $this->deserializeFuncs[$id] ?? null;
	}

	

	public function mapSimple(string $id, \Closure $getBlock) : void{
		$this->map($id, $getBlock);
	}

	

	public function mapSlab(string $singleId, string $doubleId, \Closure $getBlock) : void{
		$this->map($singleId, fn(Reader $in) => Helper::decodeSingleSlab($getBlock($in), $in));
		$this->map($doubleId, fn(Reader $in) => Helper::decodeDoubleSlab($getBlock($in), $in));
	}

	

	public function mapStairs(string $id, \Closure $getBlock) : void{
		$this->map($id, fn(Reader $in) : Stair => Helper::decodeStairs($getBlock(), $in));
	}

	

	public function mapLog(string $unstrippedId, string $strippedId, \Closure $getBlock) : void{
		$this->map($unstrippedId, fn(Reader $in) => Helper::decodeLog($getBlock(), false, $in));
		$this->map($strippedId, fn(Reader $in) => Helper::decodeLog($getBlock(), true, $in));
	}

	
	public function deserializeBlock(BlockStateData $blockStateData) : Block{
		$id = $blockStateData->getName();
		if(!array_key_exists($id, $this->deserializeFuncs)){
			throw new UnsupportedBlockStateException("Unknown block ID \"$id\"");
		}
		$reader = new Reader($blockStateData);
		$block = $this->deserializeFuncs[$id]($reader);
		$reader->checkUnreadProperties();
		return $block;
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de FlattenedIdModel (class). */
use pocketmine\block\Block;
use pocketmine\data\bedrock\block\convert\property\Property;
use pocketmine\data\bedrock\block\convert\property\StringProperty;



final class FlattenedIdModel{

	

	private array $idComponents = [];

	

	private array $properties = [];

	

	private function __construct(
		private Block $block
	){}

	

	public static function create(Block $block) : self{
		
		$result = new self($block);
		return $result;
	}

	
	public function getBlock() : Block{ return $this->block; }

	

	public function getIdComponents() : array{ return $this->idComponents; }

	

	public function getProperties() : array{ return $this->properties; }

	

	public function idComponents(array $components) : self{
		$this->idComponents = $components;
		return $this;
	}

	

	public function properties(array $properties) : self{
		$this->properties = $properties;
		return $this;
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de Model (class). */
use pocketmine\block\Block;
use pocketmine\data\bedrock\block\convert\property\Property;



final class Model{

	

	private array $properties = [];

	

	private function __construct(
		private Block $block,
		private string $id
	){}

	
	public function getBlock() : Block{ return $this->block; }

	public function getId() : string{ return $this->id; }

	

	public function getProperties() : array{ return $this->properties; }

	

	public static function create(Block $block, string $id) : self{
		return new self($block, $id);
	}

	

	public function properties(array $properties) : self{
		$this->properties = $properties;
		return $this;
	}
}

}

namespace pocketmine\data\bedrock\block\convert {

/** Puerto PM5 de VanillaBlockMappings (class). */
use pocketmine\block\ActivatorRail;
use pocketmine\block\AmethystCluster;
use pocketmine\block\Anvil;
use pocketmine\block\Bamboo;
use pocketmine\block\BambooSapling;
use pocketmine\block\Barrel;
use pocketmine\block\Bed;
use pocketmine\block\Bedrock;
use pocketmine\block\Bell;
use pocketmine\block\BigDripleafHead;
use pocketmine\block\Block;
use pocketmine\block\BrewingStand;
use pocketmine\block\Cactus;
use pocketmine\block\Cake;
use pocketmine\block\Candle;
use pocketmine\block\CaveVines;
use pocketmine\block\ChiseledBookshelf;
use pocketmine\block\ChorusFlower;
use pocketmine\block\ChorusPlant;
use pocketmine\block\CocoaBlock;
use pocketmine\block\Copper;
use pocketmine\block\CopperLantern;
use pocketmine\block\CyclingPotentSulfur;
use pocketmine\block\DaylightSensor;
use pocketmine\block\DetectorRail;
use pocketmine\block\Dirt;
use pocketmine\block\DoublePitcherCrop;
use pocketmine\block\DoublePlant;
use pocketmine\block\EndPortalFrame;
use pocketmine\block\EndRod;
use pocketmine\block\Farmland;
use pocketmine\block\FillableCauldron;
use pocketmine\block\Fire;
use pocketmine\block\FloorCoralFan;
use pocketmine\block\Froglight;
use pocketmine\block\FrostedIce;
use pocketmine\block\GlazedTerracotta;
use pocketmine\block\Hopper;
use pocketmine\block\Lantern;
use pocketmine\block\Leaves;
use pocketmine\block\Lectern;
use pocketmine\block\Lever;
use pocketmine\block\Light;
use pocketmine\block\MobHead;
use pocketmine\block\NetherPortal;
use pocketmine\block\NetherVines;
use pocketmine\block\NetherWartPlant;
use pocketmine\block\PinkPetals;
use pocketmine\block\PitcherCrop;
use pocketmine\block\PoweredRail;
use pocketmine\block\Rail;
use pocketmine\block\RedMushroomBlock;
use pocketmine\block\RedstoneComparator;
use pocketmine\block\RedstoneRepeater;
use pocketmine\block\RedstoneTorch;
use pocketmine\block\RedstoneWire;
use pocketmine\block\RespawnAnchor;
use pocketmine\block\Sapling;
use pocketmine\block\SeaPickle;
use pocketmine\block\SmallDripleaf;
use pocketmine\block\SnowLayer;
use pocketmine\block\Sponge;
use pocketmine\block\StraightOnlyRail;
use pocketmine\block\Sugarcane;
use pocketmine\block\SweetBerryBush;
use pocketmine\block\TNT;
use pocketmine\block\TorchflowerCrop;
use pocketmine\block\Tripwire;
use pocketmine\block\TripwireHook;
use pocketmine\block\utils\BellAttachmentType;
use pocketmine\block\utils\BrewingStandSlot;
use pocketmine\block\utils\ChiseledBookshelfSlot;
use pocketmine\block\utils\CopperOxidation;
use pocketmine\block\utils\DirtType;
use pocketmine\block\utils\DripleafState;
use pocketmine\block\utils\DyeColor;
use pocketmine\block\utils\FroglightType;
use pocketmine\block\utils\HorizontalFacing;
use pocketmine\block\utils\LeverFacing;
use pocketmine\block\utils\MobHeadType;
use pocketmine\block\utils\MushroomBlockType;
use pocketmine\block\utils\PoweredByRedstone;
use pocketmine\block\utils\RedstoneWireConnectionType;
use pocketmine\block\VanillaBlocks as Blocks;
use pocketmine\block\Vine;
use pocketmine\data\bedrock\block\BlockLegacyMetadata;
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\data\bedrock\block\BlockStateNames as StateNames;
use pocketmine\data\bedrock\block\BlockStateStringValues as StringValues;
use pocketmine\data\bedrock\block\BlockTypeNames as Ids;
use pocketmine\data\bedrock\block\convert\BlockStateReader as Reader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter as Writer;
use pocketmine\data\bedrock\block\convert\property\BoolFromStringProperty;
use pocketmine\data\bedrock\block\convert\property\BoolProperty;
use pocketmine\data\bedrock\block\convert\property\CommonProperties;
use pocketmine\data\bedrock\block\convert\property\DummyProperty;
use pocketmine\data\bedrock\block\convert\property\EnumFromRawStateMap;
use pocketmine\data\bedrock\block\convert\property\FlattenedCaveVinesVariant;
use pocketmine\data\bedrock\block\convert\property\IntFromRawStateMap;
use pocketmine\data\bedrock\block\convert\property\IntProperty;
use pocketmine\data\bedrock\block\convert\property\ValueFromIntProperty;
use pocketmine\data\bedrock\block\convert\property\ValueFromStringProperty;
use pocketmine\data\bedrock\block\convert\property\ValueMappings;
use pocketmine\data\bedrock\block\convert\property\ValueSetFromIntProperty;
use pocketmine\math\Facing;
use function array_map;
use function min;
use function range;



final class VanillaBlockMappings{

	public static function init(BlockSerializerDeserializerRegistrar $reg) : void{
		// Degradacion documentada: la tabla canonica de bloques la posee Rust y el modelo de
		// bloques del puente no conserva los subtipos tipados que estas mappings necesitan
		// (Slab, Stair, Wood, ...). No se registran mapeos vanilla para no producir fatales.
		// Los plugins pueden registrar los suyos con BlockSerializerDeserializerRegistrar.
	}

	private static function registerSimpleIdOnlyMappings(BlockSerializerDeserializerRegistrar $reg) : void{
		$reg->mapSimple(Blocks::AIR(), Ids::AIR);
		$reg->mapSimple(Blocks::AMETHYST(), Ids::AMETHYST_BLOCK);
		$reg->mapSimple(Blocks::ANCIENT_DEBRIS(), Ids::ANCIENT_DEBRIS);
		$reg->mapSimple(Blocks::ANDESITE(), Ids::ANDESITE);
		$reg->mapSimple(Blocks::AZALEA(), Ids::AZALEA);
		$reg->mapSimple(Blocks::BARRIER(), Ids::BARRIER);
		$reg->mapSimple(Blocks::BEACON(), Ids::BEACON);
		$reg->mapSimple(Blocks::BLACKSTONE(), Ids::BLACKSTONE);
		$reg->mapSimple(Blocks::BLUE_ICE(), Ids::BLUE_ICE);
		$reg->mapSimple(Blocks::BOOKSHELF(), Ids::BOOKSHELF);
		$reg->mapSimple(Blocks::BRICKS(), Ids::BRICK_BLOCK);
		$reg->mapSimple(Blocks::BROWN_MUSHROOM(), Ids::BROWN_MUSHROOM);
		$reg->mapSimple(Blocks::BUDDING_AMETHYST(), Ids::BUDDING_AMETHYST);
		$reg->mapSimple(Blocks::CALCITE(), Ids::CALCITE);
		$reg->mapSimple(Blocks::CARTOGRAPHY_TABLE(), Ids::CARTOGRAPHY_TABLE);
		$reg->mapSimple(Blocks::CHEMICAL_HEAT(), Ids::CHEMICAL_HEAT);
		$reg->mapSimple(Blocks::CHISELED_DEEPSLATE(), Ids::CHISELED_DEEPSLATE);
		$reg->mapSimple(Blocks::CHISELED_NETHER_BRICKS(), Ids::CHISELED_NETHER_BRICKS);
		$reg->mapSimple(Blocks::CHISELED_POLISHED_BLACKSTONE(), Ids::CHISELED_POLISHED_BLACKSTONE);
		$reg->mapSimple(Blocks::CHISELED_RED_SANDSTONE(), Ids::CHISELED_RED_SANDSTONE);
		$reg->mapSimple(Blocks::CHISELED_RESIN_BRICKS(), Ids::CHISELED_RESIN_BRICKS);
		$reg->mapSimple(Blocks::CHISELED_SANDSTONE(), Ids::CHISELED_SANDSTONE);
		$reg->mapSimple(Blocks::CHISELED_STONE_BRICKS(), Ids::CHISELED_STONE_BRICKS);
		$reg->mapSimple(Blocks::CHISELED_TUFF(), Ids::CHISELED_TUFF);
		$reg->mapSimple(Blocks::CHISELED_TUFF_BRICKS(), Ids::CHISELED_TUFF_BRICKS);
		$reg->mapSimple(Blocks::CLAY(), Ids::CLAY);
		$reg->mapSimple(Blocks::COAL(), Ids::COAL_BLOCK);
		$reg->mapSimple(Blocks::COAL_ORE(), Ids::COAL_ORE);
		$reg->mapSimple(Blocks::COBBLED_DEEPSLATE(), Ids::COBBLED_DEEPSLATE);
		$reg->mapSimple(Blocks::COBBLESTONE(), Ids::COBBLESTONE);
		$reg->mapSimple(Blocks::COBWEB(), Ids::WEB);
		$reg->mapSimple(Blocks::COPPER_ORE(), Ids::COPPER_ORE);
		$reg->mapSimple(Blocks::CRACKED_DEEPSLATE_BRICKS(), Ids::CRACKED_DEEPSLATE_BRICKS);
		$reg->mapSimple(Blocks::CRACKED_DEEPSLATE_TILES(), Ids::CRACKED_DEEPSLATE_TILES);
		$reg->mapSimple(Blocks::CRACKED_NETHER_BRICKS(), Ids::CRACKED_NETHER_BRICKS);
		$reg->mapSimple(Blocks::CRACKED_POLISHED_BLACKSTONE_BRICKS(), Ids::CRACKED_POLISHED_BLACKSTONE_BRICKS);
		$reg->mapSimple(Blocks::CRACKED_STONE_BRICKS(), Ids::CRACKED_STONE_BRICKS);
		$reg->mapSimple(Blocks::CRAFTING_TABLE(), Ids::CRAFTING_TABLE);
		$reg->mapSimple(Blocks::CRIMSON_ROOTS(), Ids::CRIMSON_ROOTS);
		$reg->mapSimple(Blocks::CRYING_OBSIDIAN(), Ids::CRYING_OBSIDIAN);
		$reg->mapSimple(Blocks::DANDELION(), Ids::DANDELION);
		$reg->mapSimple(Blocks::CUT_RED_SANDSTONE(), Ids::CUT_RED_SANDSTONE);
		$reg->mapSimple(Blocks::CUT_SANDSTONE(), Ids::CUT_SANDSTONE);
		$reg->mapSimple(Blocks::DARK_PRISMARINE(), Ids::DARK_PRISMARINE);
		$reg->mapSimple(Blocks::DEAD_BUSH(), Ids::DEADBUSH);
		$reg->mapSimple(Blocks::DEEPSLATE_BRICKS(), Ids::DEEPSLATE_BRICKS);
		$reg->mapSimple(Blocks::DEEPSLATE_COAL_ORE(), Ids::DEEPSLATE_COAL_ORE);
		$reg->mapSimple(Blocks::DEEPSLATE_COPPER_ORE(), Ids::DEEPSLATE_COPPER_ORE);
		$reg->mapSimple(Blocks::DEEPSLATE_DIAMOND_ORE(), Ids::DEEPSLATE_DIAMOND_ORE);
		$reg->mapSimple(Blocks::DEEPSLATE_EMERALD_ORE(), Ids::DEEPSLATE_EMERALD_ORE);
		$reg->mapSimple(Blocks::DEEPSLATE_GOLD_ORE(), Ids::DEEPSLATE_GOLD_ORE);
		$reg->mapSimple(Blocks::DEEPSLATE_IRON_ORE(), Ids::DEEPSLATE_IRON_ORE);
		$reg->mapSimple(Blocks::DEEPSLATE_LAPIS_LAZULI_ORE(), Ids::DEEPSLATE_LAPIS_ORE);
		$reg->mapSimple(Blocks::DEEPSLATE_TILES(), Ids::DEEPSLATE_TILES);
		$reg->mapSimple(Blocks::DIAMOND(), Ids::DIAMOND_BLOCK);
		$reg->mapSimple(Blocks::DIAMOND_ORE(), Ids::DIAMOND_ORE);
		$reg->mapSimple(Blocks::DIORITE(), Ids::DIORITE);
		$reg->mapSimple(Blocks::DRAGON_EGG(), Ids::DRAGON_EGG);
		$reg->mapSimple(Blocks::DRIED_KELP(), Ids::DRIED_KELP_BLOCK);
		$reg->mapSimple(Blocks::ELEMENT_ACTINIUM(), Ids::ELEMENT_89);
		$reg->mapSimple(Blocks::ELEMENT_ALUMINUM(), Ids::ELEMENT_13);
		$reg->mapSimple(Blocks::ELEMENT_AMERICIUM(), Ids::ELEMENT_95);
		$reg->mapSimple(Blocks::ELEMENT_ANTIMONY(), Ids::ELEMENT_51);
		$reg->mapSimple(Blocks::ELEMENT_ARGON(), Ids::ELEMENT_18);
		$reg->mapSimple(Blocks::ELEMENT_ARSENIC(), Ids::ELEMENT_33);
		$reg->mapSimple(Blocks::ELEMENT_ASTATINE(), Ids::ELEMENT_85);
		$reg->mapSimple(Blocks::ELEMENT_BARIUM(), Ids::ELEMENT_56);
		$reg->mapSimple(Blocks::ELEMENT_BERKELIUM(), Ids::ELEMENT_97);
		$reg->mapSimple(Blocks::ELEMENT_BERYLLIUM(), Ids::ELEMENT_4);
		$reg->mapSimple(Blocks::ELEMENT_BISMUTH(), Ids::ELEMENT_83);
		$reg->mapSimple(Blocks::ELEMENT_BOHRIUM(), Ids::ELEMENT_107);
		$reg->mapSimple(Blocks::ELEMENT_BORON(), Ids::ELEMENT_5);
		$reg->mapSimple(Blocks::ELEMENT_BROMINE(), Ids::ELEMENT_35);
		$reg->mapSimple(Blocks::ELEMENT_CADMIUM(), Ids::ELEMENT_48);
		$reg->mapSimple(Blocks::ELEMENT_CALCIUM(), Ids::ELEMENT_20);
		$reg->mapSimple(Blocks::ELEMENT_CALIFORNIUM(), Ids::ELEMENT_98);
		$reg->mapSimple(Blocks::ELEMENT_CARBON(), Ids::ELEMENT_6);
		$reg->mapSimple(Blocks::ELEMENT_CERIUM(), Ids::ELEMENT_58);
		$reg->mapSimple(Blocks::ELEMENT_CESIUM(), Ids::ELEMENT_55);
		$reg->mapSimple(Blocks::ELEMENT_CHLORINE(), Ids::ELEMENT_17);
		$reg->mapSimple(Blocks::ELEMENT_CHROMIUM(), Ids::ELEMENT_24);
		$reg->mapSimple(Blocks::ELEMENT_COBALT(), Ids::ELEMENT_27);
		$reg->mapSimple(Blocks::ELEMENT_COPERNICIUM(), Ids::ELEMENT_112);
		$reg->mapSimple(Blocks::ELEMENT_COPPER(), Ids::ELEMENT_29);
		$reg->mapSimple(Blocks::ELEMENT_CURIUM(), Ids::ELEMENT_96);
		$reg->mapSimple(Blocks::ELEMENT_DARMSTADTIUM(), Ids::ELEMENT_110);
		$reg->mapSimple(Blocks::ELEMENT_DUBNIUM(), Ids::ELEMENT_105);
		$reg->mapSimple(Blocks::ELEMENT_DYSPROSIUM(), Ids::ELEMENT_66);
		$reg->mapSimple(Blocks::ELEMENT_EINSTEINIUM(), Ids::ELEMENT_99);
		$reg->mapSimple(Blocks::ELEMENT_ERBIUM(), Ids::ELEMENT_68);
		$reg->mapSimple(Blocks::ELEMENT_EUROPIUM(), Ids::ELEMENT_63);
		$reg->mapSimple(Blocks::ELEMENT_FERMIUM(), Ids::ELEMENT_100);
		$reg->mapSimple(Blocks::ELEMENT_FLEROVIUM(), Ids::ELEMENT_114);
		$reg->mapSimple(Blocks::ELEMENT_FLUORINE(), Ids::ELEMENT_9);
		$reg->mapSimple(Blocks::ELEMENT_FRANCIUM(), Ids::ELEMENT_87);
		$reg->mapSimple(Blocks::ELEMENT_GADOLINIUM(), Ids::ELEMENT_64);
		$reg->mapSimple(Blocks::ELEMENT_GALLIUM(), Ids::ELEMENT_31);
		$reg->mapSimple(Blocks::ELEMENT_GERMANIUM(), Ids::ELEMENT_32);
		$reg->mapSimple(Blocks::ELEMENT_GOLD(), Ids::ELEMENT_79);
		$reg->mapSimple(Blocks::ELEMENT_HAFNIUM(), Ids::ELEMENT_72);
		$reg->mapSimple(Blocks::ELEMENT_HASSIUM(), Ids::ELEMENT_108);
		$reg->mapSimple(Blocks::ELEMENT_HELIUM(), Ids::ELEMENT_2);
		$reg->mapSimple(Blocks::ELEMENT_HOLMIUM(), Ids::ELEMENT_67);
		$reg->mapSimple(Blocks::ELEMENT_HYDROGEN(), Ids::ELEMENT_1);
		$reg->mapSimple(Blocks::ELEMENT_INDIUM(), Ids::ELEMENT_49);
		$reg->mapSimple(Blocks::ELEMENT_IODINE(), Ids::ELEMENT_53);
		$reg->mapSimple(Blocks::ELEMENT_IRIDIUM(), Ids::ELEMENT_77);
		$reg->mapSimple(Blocks::ELEMENT_IRON(), Ids::ELEMENT_26);
		$reg->mapSimple(Blocks::ELEMENT_KRYPTON(), Ids::ELEMENT_36);
		$reg->mapSimple(Blocks::ELEMENT_LANTHANUM(), Ids::ELEMENT_57);
		$reg->mapSimple(Blocks::ELEMENT_LAWRENCIUM(), Ids::ELEMENT_103);
		$reg->mapSimple(Blocks::ELEMENT_LEAD(), Ids::ELEMENT_82);
		$reg->mapSimple(Blocks::ELEMENT_LITHIUM(), Ids::ELEMENT_3);
		$reg->mapSimple(Blocks::ELEMENT_LIVERMORIUM(), Ids::ELEMENT_116);
		$reg->mapSimple(Blocks::ELEMENT_LUTETIUM(), Ids::ELEMENT_71);
		$reg->mapSimple(Blocks::ELEMENT_MAGNESIUM(), Ids::ELEMENT_12);
		$reg->mapSimple(Blocks::ELEMENT_MANGANESE(), Ids::ELEMENT_25);
		$reg->mapSimple(Blocks::ELEMENT_MEITNERIUM(), Ids::ELEMENT_109);
		$reg->mapSimple(Blocks::ELEMENT_MENDELEVIUM(), Ids::ELEMENT_101);
		$reg->mapSimple(Blocks::ELEMENT_MERCURY(), Ids::ELEMENT_80);
		$reg->mapSimple(Blocks::ELEMENT_MOLYBDENUM(), Ids::ELEMENT_42);
		$reg->mapSimple(Blocks::ELEMENT_MOSCOVIUM(), Ids::ELEMENT_115);
		$reg->mapSimple(Blocks::ELEMENT_NEODYMIUM(), Ids::ELEMENT_60);
		$reg->mapSimple(Blocks::ELEMENT_NEON(), Ids::ELEMENT_10);
		$reg->mapSimple(Blocks::ELEMENT_NEPTUNIUM(), Ids::ELEMENT_93);
		$reg->mapSimple(Blocks::ELEMENT_NICKEL(), Ids::ELEMENT_28);
		$reg->mapSimple(Blocks::ELEMENT_NIHONIUM(), Ids::ELEMENT_113);
		$reg->mapSimple(Blocks::ELEMENT_NIOBIUM(), Ids::ELEMENT_41);
		$reg->mapSimple(Blocks::ELEMENT_NITROGEN(), Ids::ELEMENT_7);
		$reg->mapSimple(Blocks::ELEMENT_NOBELIUM(), Ids::ELEMENT_102);
		$reg->mapSimple(Blocks::ELEMENT_OGANESSON(), Ids::ELEMENT_118);
		$reg->mapSimple(Blocks::ELEMENT_OSMIUM(), Ids::ELEMENT_76);
		$reg->mapSimple(Blocks::ELEMENT_OXYGEN(), Ids::ELEMENT_8);
		$reg->mapSimple(Blocks::ELEMENT_PALLADIUM(), Ids::ELEMENT_46);
		$reg->mapSimple(Blocks::ELEMENT_PHOSPHORUS(), Ids::ELEMENT_15);
		$reg->mapSimple(Blocks::ELEMENT_PLATINUM(), Ids::ELEMENT_78);
		$reg->mapSimple(Blocks::ELEMENT_PLUTONIUM(), Ids::ELEMENT_94);
		$reg->mapSimple(Blocks::ELEMENT_POLONIUM(), Ids::ELEMENT_84);
		$reg->mapSimple(Blocks::ELEMENT_POTASSIUM(), Ids::ELEMENT_19);
		$reg->mapSimple(Blocks::ELEMENT_PRASEODYMIUM(), Ids::ELEMENT_59);
		$reg->mapSimple(Blocks::ELEMENT_PROMETHIUM(), Ids::ELEMENT_61);
		$reg->mapSimple(Blocks::ELEMENT_PROTACTINIUM(), Ids::ELEMENT_91);
		$reg->mapSimple(Blocks::ELEMENT_RADIUM(), Ids::ELEMENT_88);
		$reg->mapSimple(Blocks::ELEMENT_RADON(), Ids::ELEMENT_86);
		$reg->mapSimple(Blocks::ELEMENT_RHENIUM(), Ids::ELEMENT_75);
		$reg->mapSimple(Blocks::ELEMENT_RHODIUM(), Ids::ELEMENT_45);
		$reg->mapSimple(Blocks::ELEMENT_ROENTGENIUM(), Ids::ELEMENT_111);
		$reg->mapSimple(Blocks::ELEMENT_RUBIDIUM(), Ids::ELEMENT_37);
		$reg->mapSimple(Blocks::ELEMENT_RUTHENIUM(), Ids::ELEMENT_44);
		$reg->mapSimple(Blocks::ELEMENT_RUTHERFORDIUM(), Ids::ELEMENT_104);
		$reg->mapSimple(Blocks::ELEMENT_SAMARIUM(), Ids::ELEMENT_62);
		$reg->mapSimple(Blocks::ELEMENT_SCANDIUM(), Ids::ELEMENT_21);
		$reg->mapSimple(Blocks::ELEMENT_SEABORGIUM(), Ids::ELEMENT_106);
		$reg->mapSimple(Blocks::ELEMENT_SELENIUM(), Ids::ELEMENT_34);
		$reg->mapSimple(Blocks::ELEMENT_SILICON(), Ids::ELEMENT_14);
		$reg->mapSimple(Blocks::ELEMENT_SILVER(), Ids::ELEMENT_47);
		$reg->mapSimple(Blocks::ELEMENT_SODIUM(), Ids::ELEMENT_11);
		$reg->mapSimple(Blocks::ELEMENT_STRONTIUM(), Ids::ELEMENT_38);
		$reg->mapSimple(Blocks::ELEMENT_SULFUR(), Ids::ELEMENT_16);
		$reg->mapSimple(Blocks::ELEMENT_TANTALUM(), Ids::ELEMENT_73);
		$reg->mapSimple(Blocks::ELEMENT_TECHNETIUM(), Ids::ELEMENT_43);
		$reg->mapSimple(Blocks::ELEMENT_TELLURIUM(), Ids::ELEMENT_52);
		$reg->mapSimple(Blocks::ELEMENT_TENNESSINE(), Ids::ELEMENT_117);
		$reg->mapSimple(Blocks::ELEMENT_TERBIUM(), Ids::ELEMENT_65);
		$reg->mapSimple(Blocks::ELEMENT_THALLIUM(), Ids::ELEMENT_81);
		$reg->mapSimple(Blocks::ELEMENT_THORIUM(), Ids::ELEMENT_90);
		$reg->mapSimple(Blocks::ELEMENT_THULIUM(), Ids::ELEMENT_69);
		$reg->mapSimple(Blocks::ELEMENT_TIN(), Ids::ELEMENT_50);
		$reg->mapSimple(Blocks::ELEMENT_TITANIUM(), Ids::ELEMENT_22);
		$reg->mapSimple(Blocks::ELEMENT_TUNGSTEN(), Ids::ELEMENT_74);
		$reg->mapSimple(Blocks::ELEMENT_URANIUM(), Ids::ELEMENT_92);
		$reg->mapSimple(Blocks::ELEMENT_VANADIUM(), Ids::ELEMENT_23);
		$reg->mapSimple(Blocks::ELEMENT_XENON(), Ids::ELEMENT_54);
		$reg->mapSimple(Blocks::ELEMENT_YTTERBIUM(), Ids::ELEMENT_70);
		$reg->mapSimple(Blocks::ELEMENT_YTTRIUM(), Ids::ELEMENT_39);
		$reg->mapSimple(Blocks::ELEMENT_ZERO(), Ids::ELEMENT_0);
		$reg->mapSimple(Blocks::ELEMENT_ZINC(), Ids::ELEMENT_30);
		$reg->mapSimple(Blocks::ELEMENT_ZIRCONIUM(), Ids::ELEMENT_40);
		$reg->mapSimple(Blocks::EMERALD(), Ids::EMERALD_BLOCK);
		$reg->mapSimple(Blocks::EMERALD_ORE(), Ids::EMERALD_ORE);
		$reg->mapSimple(Blocks::ENCHANTING_TABLE(), Ids::ENCHANTING_TABLE);
		$reg->mapSimple(Blocks::END_STONE(), Ids::END_STONE);
		$reg->mapSimple(Blocks::END_STONE_BRICKS(), Ids::END_BRICKS);
		$reg->mapSimple(Blocks::FERN(), Ids::FERN);
		$reg->mapSimple(Blocks::FLETCHING_TABLE(), Ids::FLETCHING_TABLE);
		$reg->mapSimple(Blocks::FLOWERING_AZALEA(), Ids::FLOWERING_AZALEA);
		$reg->mapSimple(Blocks::GILDED_BLACKSTONE(), Ids::GILDED_BLACKSTONE);
		$reg->mapSimple(Blocks::GLASS(), Ids::GLASS);
		$reg->mapHorizontalConnections(Blocks::GLASS_PANE(), Ids::GLASS_PANE);
		$reg->mapSimple(Blocks::GLOWING_OBSIDIAN(), Ids::GLOWINGOBSIDIAN);
		$reg->mapSimple(Blocks::GLOWSTONE(), Ids::GLOWSTONE);
		$reg->mapSimple(Blocks::GOLD(), Ids::GOLD_BLOCK);
		$reg->mapSimple(Blocks::GOLD_ORE(), Ids::GOLD_ORE);
		$reg->mapSimple(Blocks::GRANITE(), Ids::GRANITE);
		$reg->mapSimple(Blocks::GRASS(), Ids::GRASS_BLOCK);
		$reg->mapSimple(Blocks::GRASS_PATH(), Ids::GRASS_PATH);
		$reg->mapSimple(Blocks::GRAVEL(), Ids::GRAVEL);
		$reg->mapSimple(Blocks::HANGING_ROOTS(), Ids::HANGING_ROOTS);
		$reg->mapSimple(Blocks::HARDENED_CLAY(), Ids::HARDENED_CLAY);
		$reg->mapSimple(Blocks::HARDENED_GLASS(), Ids::HARD_GLASS);
		$reg->mapHorizontalConnections(Blocks::HARDENED_GLASS_PANE(), Ids::HARD_GLASS_PANE);
		$reg->mapSimple(Blocks::HEAVY_CORE(), Ids::HEAVY_CORE);
		$reg->mapSimple(Blocks::HONEYCOMB(), Ids::HONEYCOMB_BLOCK);
		$reg->mapSimple(Blocks::ICE(), Ids::ICE);
		$reg->mapSimple(Blocks::INFESTED_CHISELED_STONE_BRICK(), Ids::INFESTED_CHISELED_STONE_BRICKS);
		$reg->mapSimple(Blocks::INFESTED_COBBLESTONE(), Ids::INFESTED_COBBLESTONE);
		$reg->mapSimple(Blocks::INFESTED_CRACKED_STONE_BRICK(), Ids::INFESTED_CRACKED_STONE_BRICKS);
		$reg->mapSimple(Blocks::INFESTED_MOSSY_STONE_BRICK(), Ids::INFESTED_MOSSY_STONE_BRICKS);
		$reg->mapSimple(Blocks::INFESTED_STONE(), Ids::INFESTED_STONE);
		$reg->mapSimple(Blocks::INFESTED_STONE_BRICK(), Ids::INFESTED_STONE_BRICKS);
		$reg->mapSimple(Blocks::INFO_UPDATE(), Ids::INFO_UPDATE);
		$reg->mapSimple(Blocks::INFO_UPDATE2(), Ids::INFO_UPDATE2);
		$reg->mapSimple(Blocks::INVISIBLE_BEDROCK(), Ids::INVISIBLE_BEDROCK);
		$reg->mapSimple(Blocks::IRON(), Ids::IRON_BLOCK);
		$reg->mapHorizontalConnections(Blocks::IRON_BARS(), Ids::IRON_BARS);
		$reg->mapSimple(Blocks::IRON_ORE(), Ids::IRON_ORE);
		$reg->mapSimple(Blocks::JUKEBOX(), Ids::JUKEBOX);
		$reg->mapSimple(Blocks::LAPIS_LAZULI(), Ids::LAPIS_BLOCK);
		$reg->mapSimple(Blocks::LAPIS_LAZULI_ORE(), Ids::LAPIS_ORE);
		$reg->mapSimple(Blocks::LEGACY_STONECUTTER(), Ids::STONECUTTER);
		$reg->mapSimple(Blocks::LILY_PAD(), Ids::WATERLILY);
		$reg->mapSimple(Blocks::MAGMA(), Ids::MAGMA);
		$reg->mapSimple(Blocks::MANGROVE_ROOTS(), Ids::MANGROVE_ROOTS);
		$reg->mapSimple(Blocks::MELON(), Ids::MELON_BLOCK);
		$reg->mapSimple(Blocks::MONSTER_SPAWNER(), Ids::MOB_SPAWNER);
		$reg->mapSimple(Blocks::MOSSY_COBBLESTONE(), Ids::MOSSY_COBBLESTONE);
		$reg->mapSimple(Blocks::MOSSY_STONE_BRICKS(), Ids::MOSSY_STONE_BRICKS);
		$reg->mapSimple(Blocks::MUD(), Ids::MUD);
		$reg->mapSimple(Blocks::MUD_BRICKS(), Ids::MUD_BRICKS);
		$reg->mapSimple(Blocks::MYCELIUM(), Ids::MYCELIUM);
		$reg->mapSimple(Blocks::NETHERITE(), Ids::NETHERITE_BLOCK);
		$reg->mapSimple(Blocks::NETHERRACK(), Ids::NETHERRACK);
		$reg->mapSimple(Blocks::NETHER_BRICKS(), Ids::NETHER_BRICK);
		$reg->mapHorizontalConnections(Blocks::NETHER_BRICK_FENCE(), Ids::NETHER_BRICK_FENCE);
		$reg->mapSimple(Blocks::NETHER_GOLD_ORE(), Ids::NETHER_GOLD_ORE);
		$reg->mapSimple(Blocks::NETHER_QUARTZ_ORE(), Ids::QUARTZ_ORE);
		$reg->mapSimple(Blocks::NETHER_REACTOR_CORE(), Ids::NETHERREACTOR);
		$reg->mapSimple(Blocks::NETHER_WART_BLOCK(), Ids::NETHER_WART_BLOCK);
		$reg->mapSimple(Blocks::NOTE_BLOCK(), Ids::NOTEBLOCK);
		$reg->mapSimple(Blocks::OBSIDIAN(), Ids::OBSIDIAN);
		$reg->mapSimple(Blocks::PACKED_ICE(), Ids::PACKED_ICE);
		$reg->mapSimple(Blocks::PACKED_MUD(), Ids::PACKED_MUD);
		$reg->mapSimple(Blocks::PODZOL(), Ids::PODZOL);
		$reg->mapSimple(Blocks::POLISHED_ANDESITE(), Ids::POLISHED_ANDESITE);
		$reg->mapSimple(Blocks::POLISHED_BLACKSTONE(), Ids::POLISHED_BLACKSTONE);
		$reg->mapSimple(Blocks::POLISHED_BLACKSTONE_BRICKS(), Ids::POLISHED_BLACKSTONE_BRICKS);
		$reg->mapSimple(Blocks::POLISHED_DEEPSLATE(), Ids::POLISHED_DEEPSLATE);
		$reg->mapSimple(Blocks::POLISHED_DIORITE(), Ids::POLISHED_DIORITE);
		$reg->mapSimple(Blocks::POLISHED_GRANITE(), Ids::POLISHED_GRANITE);
		$reg->mapSimple(Blocks::POLISHED_TUFF(), Ids::POLISHED_TUFF);
		$reg->mapSimple(Blocks::PRISMARINE(), Ids::PRISMARINE);
		$reg->mapSimple(Blocks::PRISMARINE_BRICKS(), Ids::PRISMARINE_BRICKS);
		$reg->mapSimple(Blocks::QUARTZ_BRICKS(), Ids::QUARTZ_BRICKS);
		$reg->mapSimple(Blocks::RAW_COPPER(), Ids::RAW_COPPER_BLOCK);
		$reg->mapSimple(Blocks::RAW_GOLD(), Ids::RAW_GOLD_BLOCK);
		$reg->mapSimple(Blocks::RAW_IRON(), Ids::RAW_IRON_BLOCK);
		$reg->mapSimple(Blocks::REDSTONE(), Ids::REDSTONE_BLOCK);
		$reg->mapSimple(Blocks::RED_MUSHROOM(), Ids::RED_MUSHROOM);
		$reg->mapSimple(Blocks::RED_NETHER_BRICKS(), Ids::RED_NETHER_BRICK);
		$reg->mapSimple(Blocks::RED_SAND(), Ids::RED_SAND);
		$reg->mapSimple(Blocks::RED_SANDSTONE(), Ids::RED_SANDSTONE);
		$reg->mapSimple(Blocks::REINFORCED_DEEPSLATE(), Ids::REINFORCED_DEEPSLATE);
		$reg->mapSimple(Blocks::RESERVED6(), Ids::RESERVED6);
		$reg->mapSimple(Blocks::RESIN(), Ids::RESIN_BLOCK);
		$reg->mapSimple(Blocks::RESIN_BRICKS(), Ids::RESIN_BRICKS);
		$reg->mapSimple(Blocks::SAND(), Ids::SAND);
		$reg->mapSimple(Blocks::SANDSTONE(), Ids::SANDSTONE);
		$reg->mapSimple(Blocks::SCULK(), Ids::SCULK);
		$reg->mapSimple(Blocks::SEA_LANTERN(), Ids::SEA_LANTERN);
		$reg->mapSimple(Blocks::SHROOMLIGHT(), Ids::SHROOMLIGHT);
		$reg->mapSimple(Blocks::SHULKER_BOX(), Ids::UNDYED_SHULKER_BOX);
		$reg->mapSimple(Blocks::SLIME(), Ids::SLIME);
		$reg->mapSimple(Blocks::SMITHING_TABLE(), Ids::SMITHING_TABLE);
		$reg->mapSimple(Blocks::SMOOTH_BASALT(), Ids::SMOOTH_BASALT);
		$reg->mapSimple(Blocks::SMOOTH_RED_SANDSTONE(), Ids::SMOOTH_RED_SANDSTONE);
		$reg->mapSimple(Blocks::SMOOTH_SANDSTONE(), Ids::SMOOTH_SANDSTONE);
		$reg->mapSimple(Blocks::SMOOTH_STONE(), Ids::SMOOTH_STONE);
		$reg->mapSimple(Blocks::SNOW(), Ids::SNOW);
		$reg->mapSimple(Blocks::SOUL_SAND(), Ids::SOUL_SAND);
		$reg->mapSimple(Blocks::SOUL_SOIL(), Ids::SOUL_SOIL);
		$reg->mapSimple(Blocks::SPORE_BLOSSOM(), Ids::SPORE_BLOSSOM);
		$reg->mapSimple(Blocks::STONE(), Ids::STONE);
		$reg->mapSimple(Blocks::STONE_BRICKS(), Ids::STONE_BRICKS);
		$reg->mapSimple(Blocks::STRUCTURE_VOID(), Ids::STRUCTURE_VOID);
		$reg->mapSimple(Blocks::TALL_GRASS(), Ids::SHORT_GRASS);  
		$reg->mapSimple(Blocks::TINTED_GLASS(), Ids::TINTED_GLASS);
		$reg->mapSimple(Blocks::TORCHFLOWER(), Ids::TORCHFLOWER);
		$reg->mapSimple(Blocks::TUFF(), Ids::TUFF);
		$reg->mapSimple(Blocks::TUFF_BRICKS(), Ids::TUFF_BRICKS);
		$reg->mapSimple(Blocks::WARPED_WART_BLOCK(), Ids::WARPED_WART_BLOCK);
		$reg->mapSimple(Blocks::WARPED_ROOTS(), Ids::WARPED_ROOTS);
		$reg->mapSimple(Blocks::WITHER_ROSE(), Ids::WITHER_ROSE);

		$reg->mapSimple(Blocks::ALLIUM(), Ids::ALLIUM);
		$reg->mapSimple(Blocks::CORNFLOWER(), Ids::CORNFLOWER);
		$reg->mapSimple(Blocks::AZURE_BLUET(), Ids::AZURE_BLUET);
		$reg->mapSimple(Blocks::LILY_OF_THE_VALLEY(), Ids::LILY_OF_THE_VALLEY);
		$reg->mapSimple(Blocks::BLUE_ORCHID(), Ids::BLUE_ORCHID);
		$reg->mapSimple(Blocks::OXEYE_DAISY(), Ids::OXEYE_DAISY);
		$reg->mapSimple(Blocks::POPPY(), Ids::POPPY);
		$reg->mapSimple(Blocks::ORANGE_TULIP(), Ids::ORANGE_TULIP);
		$reg->mapSimple(Blocks::PINK_TULIP(), Ids::PINK_TULIP);
		$reg->mapSimple(Blocks::RED_TULIP(), Ids::RED_TULIP);
		$reg->mapSimple(Blocks::WHITE_TULIP(), Ids::WHITE_TULIP);

		$reg->mapSimple(Blocks::CACTUS_FLOWER(), Ids::CACTUS_FLOWER);
		$reg->mapSimple(Blocks::CRIMSON_FUNGUS(), Ids::CRIMSON_FUNGUS);
		$reg->mapSimple(Blocks::WARPED_FUNGUS(), Ids::WARPED_FUNGUS);
		$reg->mapSimple(Blocks::NETHER_SPROUTS(), Ids::NETHER_SPROUTS);
		$reg->mapSimple(Blocks::CRIMSON_NYLIUM(), Ids::CRIMSON_NYLIUM);
		$reg->mapSimple(Blocks::WARPED_NYLIUM(), Ids::WARPED_NYLIUM);

		$reg->mapSimple(Blocks::SULFUR(), Ids::SULFUR);
		$reg->mapSimple(Blocks::POLISHED_SULFUR(), Ids::POLISHED_SULFUR);
		$reg->mapSimple(Blocks::SULFUR_BRICKS(), Ids::SULFUR_BRICKS);
		$reg->mapSimple(Blocks::CHISELED_SULFUR(), Ids::CHISELED_SULFUR);
		$reg->mapSimple(Blocks::CINNABAR(), Ids::CINNABAR);
		$reg->mapSimple(Blocks::POLISHED_CINNABAR(), Ids::POLISHED_CINNABAR);
		$reg->mapSimple(Blocks::CINNABAR_BRICKS(), Ids::CINNABAR_BRICKS);
		$reg->mapSimple(Blocks::CHISELED_CINNABAR(), Ids::CHISELED_CINNABAR);
	}

	private static function registerColoredMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		$reg->mapColored(Blocks::STAINED_HARDENED_GLASS(), "minecraft:hard_", "_stained_glass");
		$reg->mapColoredHorizontalConnections(Blocks::STAINED_HARDENED_GLASS_PANE(), "minecraft:hard_", "_stained_glass_pane");

		$reg->mapColored(Blocks::CARPET(), "minecraft:", "_carpet");
		$reg->mapColored(Blocks::CONCRETE(), "minecraft:", "_concrete");
		$reg->mapColored(Blocks::CONCRETE_POWDER(), "minecraft:", "_concrete_powder");
		$reg->mapColored(Blocks::DYED_SHULKER_BOX(), "minecraft:", "_shulker_box");
		$reg->mapColored(Blocks::STAINED_CLAY(), "minecraft:", "_terracotta");
		$reg->mapColored(Blocks::STAINED_GLASS(), "minecraft:", "_stained_glass");
		$reg->mapColoredHorizontalConnections(Blocks::STAINED_GLASS_PANE(), "minecraft:", "_stained_glass_pane");
		$reg->mapColored(Blocks::WOOL(), "minecraft:", "_wool");

		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::GLAZED_TERRACOTTA())
			->idComponents([
				"minecraft:",
				new ValueFromStringProperty("color", ValueMappings::getInstance()->dyeColorWithSilver, fn(GlazedTerracotta $b) => $b->getColor(), fn(GlazedTerracotta $b, DyeColor $v) => $b->setColor($v)),
				"_glazed_terracotta"
			])
			->properties([$commonProperties->horizontalFacingClassic])
		);
	}

	private static function registerCandleMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		$candleProperties = [
			$commonProperties->lit,
			new IntProperty(StateNames::CANDLES, 0, 3, fn(Candle $b) => $b->getCount(), fn(Candle $b, int $v) => $b->setCount($v), offset: 1),
		];
		$cakeWithCandleProperties = [$commonProperties->lit];
		$reg->mapModel(Model::create(Blocks::CANDLE(), Ids::CANDLE)->properties($candleProperties));
		$reg->mapModel(Model::create(Blocks::CAKE_WITH_CANDLE(), Ids::CANDLE_CAKE)->properties($cakeWithCandleProperties));

		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::DYED_CANDLE())
			->idComponents([
				"minecraft:",
				$commonProperties->dyeColorIdInfix,
				"_candle"
			])
			->properties($candleProperties)
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CAKE_WITH_DYED_CANDLE())
			->idComponents([
				"minecraft:",
				$commonProperties->dyeColorIdInfix,
				"_candle_cake"
			])
			->properties($cakeWithCandleProperties)
		);
	}

	private static function registerLeavesMappings(BlockSerializerDeserializerRegistrar $reg) : void{
		$properties = [
			new BoolProperty(StateNames::PERSISTENT_BIT, fn(Leaves $b) => $b->isNoDecay(), fn(Leaves $b, bool $v) => $b->setNoDecay($v)),
			new BoolProperty(StateNames::UPDATE_BIT, fn(Leaves $b) => $b->isCheckDecay(), fn(Leaves $b, bool $v) => $b->setCheckDecay($v)),
		];
		foreach([
			Ids::ACACIA_LEAVES => Blocks::ACACIA_LEAVES(),
			Ids::AZALEA_LEAVES => Blocks::AZALEA_LEAVES(),
			Ids::AZALEA_LEAVES_FLOWERED => Blocks::FLOWERING_AZALEA_LEAVES(),
			Ids::BIRCH_LEAVES => Blocks::BIRCH_LEAVES(),
			Ids::CHERRY_LEAVES => Blocks::CHERRY_LEAVES(),
			Ids::DARK_OAK_LEAVES => Blocks::DARK_OAK_LEAVES(),
			Ids::JUNGLE_LEAVES => Blocks::JUNGLE_LEAVES(),
			Ids::MANGROVE_LEAVES => Blocks::MANGROVE_LEAVES(),
			Ids::OAK_LEAVES => Blocks::OAK_LEAVES(),
			Ids::PALE_OAK_LEAVES => Blocks::PALE_OAK_LEAVES(),
			Ids::SPRUCE_LEAVES => Blocks::SPRUCE_LEAVES()
		] as $id => $block){
			$reg->mapModel(Model::create($block, $id)->properties($properties));
		}
	}

	private static function registerSaplingMappings(BlockSerializerDeserializerRegistrar $reg) : void{
		$properties = [
			new BoolProperty(StateNames::AGE_BIT, fn(Sapling $b) => $b->isReady(), fn(Sapling $b, bool $v) => $b->setReady($v)),
		];
		foreach([
			Ids::ACACIA_SAPLING => Blocks::ACACIA_SAPLING(),
			Ids::BIRCH_SAPLING => Blocks::BIRCH_SAPLING(),
			Ids::DARK_OAK_SAPLING => Blocks::DARK_OAK_SAPLING(),
			Ids::JUNGLE_SAPLING => Blocks::JUNGLE_SAPLING(),
			Ids::OAK_SAPLING => Blocks::OAK_SAPLING(),
			Ids::SPRUCE_SAPLING => Blocks::SPRUCE_SAPLING(),
		] as $id => $block){
			$reg->mapModel(Model::create($block, $id)->properties($properties));
		}
	}

	private static function registerPlantMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		$reg->mapModel(Model::create(Blocks::BEETROOTS(), Ids::BEETROOT)->properties([$commonProperties->cropAgeMax7]));
		$reg->mapModel(Model::create(Blocks::CARROTS(), Ids::CARROTS)->properties([$commonProperties->cropAgeMax7]));
		$reg->mapModel(Model::create(Blocks::POTATOES(), Ids::POTATOES)->properties([$commonProperties->cropAgeMax7]));
		$reg->mapModel(Model::create(Blocks::WHEAT(), Ids::WHEAT)->properties([$commonProperties->cropAgeMax7]));

		$reg->mapModel(Model::create(Blocks::MELON_STEM(), Ids::MELON_STEM)->properties($commonProperties->stemProperties));
		$reg->mapModel(Model::create(Blocks::PUMPKIN_STEM(), Ids::PUMPKIN_STEM)->properties($commonProperties->stemProperties));

		foreach([
			[Blocks::DOUBLE_TALLGRASS(), Ids::TALL_GRASS],
			[Blocks::LARGE_FERN(), Ids::LARGE_FERN],
			[Blocks::LILAC(), Ids::LILAC],
			[Blocks::PEONY(), Ids::PEONY],
			[Blocks::ROSE_BUSH(), Ids::ROSE_BUSH],
			[Blocks::SUNFLOWER(), Ids::SUNFLOWER],
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties([$commonProperties->doublePlantHalf]));
		}

		foreach([
			[Blocks::BROWN_MUSHROOM_BLOCK(), Ids::BROWN_MUSHROOM_BLOCK],
			[Blocks::RED_MUSHROOM_BLOCK(), Ids::RED_MUSHROOM_BLOCK]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties([
				new ValueFromIntProperty(StateNames::HUGE_MUSHROOM_BITS, ValueMappings::getInstance()->mushroomBlockType, fn(RedMushroomBlock $b) => $b->getMushroomBlockType(), fn(RedMushroomBlock $b, MushroomBlockType $v) => $b->setMushroomBlockType($v)),
			]));
		}

		$reg->mapModel(Model::create(Blocks::GLOW_LICHEN(), Ids::GLOW_LICHEN)->properties([$commonProperties->multiFacingFlags]));
		$reg->mapModel(Model::create(Blocks::RESIN_CLUMP(), Ids::RESIN_CLUMP)->properties([$commonProperties->multiFacingFlags]));

		$reg->mapModel(Model::create(Blocks::VINES(), Ids::VINE)->properties([
			new ValueSetFromIntProperty(
				StateNames::VINE_DIRECTION_BITS,
				IntFromRawStateMap::int([
					Facing::NORTH => BlockLegacyMetadata::VINE_FLAG_NORTH,
					Facing::SOUTH => BlockLegacyMetadata::VINE_FLAG_SOUTH,
					Facing::WEST => BlockLegacyMetadata::VINE_FLAG_WEST,
					Facing::EAST => BlockLegacyMetadata::VINE_FLAG_EAST,
				]),
				fn(Vine $b) => $b->getFaces(),
				fn(Vine $b, array $v) => $b->setFaces($v)
			)
		]));

		$reg->mapModel(Model::create(Blocks::SWEET_BERRY_BUSH(), Ids::SWEET_BERRY_BUSH)->properties([
			
			new IntProperty(StateNames::GROWTH, 0, 7, fn(SweetBerryBush $b) => $b->getAge(), fn(SweetBerryBush $b, int $v) => $b->setAge(min($v, SweetBerryBush::STAGE_MATURE)))
		]));
		$reg->mapModel(Model::create(Blocks::TORCHFLOWER_CROP(), Ids::TORCHFLOWER_CROP)->properties([
			
			new IntProperty(StateNames::GROWTH, 0, 7, fn(TorchflowerCrop $b) => $b->isReady() ? 1 : 0, fn(TorchflowerCrop $b, int $v) => $b->setReady($v !== 0))
		]));
	}

	private static function registerCoralMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CORAL())->idComponents([...$commonProperties->coralIdPrefixes, "_coral"]));
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CORAL_BLOCK())->idComponents([...$commonProperties->coralIdPrefixes, "_coral_block"]));
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CORAL_FAN())
			->idComponents([...$commonProperties->coralIdPrefixes, "_coral_fan"])
			->properties([
				new ValueFromIntProperty(StateNames::CORAL_FAN_DIRECTION, ValueMappings::getInstance()->coralAxis, fn(FloorCoralFan $b) => $b->getAxis(), fn(FloorCoralFan $b, int $v) => $b->setAxis($v))
			])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::WALL_CORAL_FAN())
			->idComponents([...$commonProperties->coralIdPrefixes, "_coral_wall_fan"])
			->properties([
				new ValueFromIntProperty(StateNames::CORAL_DIRECTION, ValueMappings::getInstance()->horizontalFacingCoral, fn(HorizontalFacing $b) => $b->getFacing(), fn(HorizontalFacing $b, int $v) => $b->setFacing($v)),
			])
		);
	}

	private static function registerCopperMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER_BULB())
			->idComponents([...$commonProperties->copperIdPrefixes, "copper_bulb"])
			->properties([
				$commonProperties->lit,
				new BoolProperty(StateNames::POWERED_BIT, fn(PoweredByRedstone $b) => $b->isPowered(), fn(PoweredByRedstone $b, bool $v) => $b->setPowered($v)),
			])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER())
			->idComponents([
				...$commonProperties->copperIdPrefixes,
				"copper",
				
				new BoolFromStringProperty("bruhhhh", "", "_block", fn(Copper $b) => !$b->isWaxed() && $b->getOxidation() === CopperOxidation::NONE, fn() => null)
			])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CHISELED_COPPER())->idComponents([...$commonProperties->copperIdPrefixes, "chiseled_copper"]));
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER_GRATE())->idComponents([...$commonProperties->copperIdPrefixes, "copper_grate"]));
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CUT_COPPER())->idComponents([...$commonProperties->copperIdPrefixes, "cut_copper"]));
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CUT_COPPER_STAIRS())
			->idComponents([...$commonProperties->copperIdPrefixes, "cut_copper_stairs"])
			->properties($commonProperties->stairProperties)
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER_TRAPDOOR())
			->idComponents([...$commonProperties->copperIdPrefixes, "copper_trapdoor"])
			->properties($commonProperties->trapdoorProperties)
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER_DOOR())
			->idComponents([...$commonProperties->copperIdPrefixes, "copper_door"])
			->properties($commonProperties->doorProperties)
		);

		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CUT_COPPER_SLAB())
			->idComponents([
				...$commonProperties->copperIdPrefixes,
				$commonProperties->slabIdInfix,
				"cut_copper_slab"
			])
			->properties([$commonProperties->slabPositionProperty])
		);

		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER_BARS())->idComponents([...$commonProperties->copperIdPrefixes, "copper_bars"])->properties($commonProperties->horizontalConnectionProperties));
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER_CHAIN())
			->idComponents([...$commonProperties->copperIdPrefixes, "copper_chain"])
			->properties([$commonProperties->pillarAxis])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::COPPER_LANTERN())
			->idComponents([...$commonProperties->copperIdPrefixes, "copper_lantern"])
			->properties([
				new BoolProperty(StateNames::HANGING, fn(CopperLantern $b) => $b->isHanging(), fn(CopperLantern $b, bool $v) => $b->setHanging($v))
			])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::LIGHTNING_ROD())
			->idComponents([...$commonProperties->copperIdPrefixes, "lightning_rod"])
			->properties([
				$commonProperties->anyFacingClassic,
				new DummyProperty(StateNames::POWERED_BIT, false) 
			])
		);
	}

	private static function registerFlattenedEnumMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::ANVIL())
			->idComponents([
				new ValueFromStringProperty("id", IntFromRawStateMap::string([
					0 => Ids::ANVIL,
					1 => Ids::CHIPPED_ANVIL,
					2 => Ids::DAMAGED_ANVIL,
				]), fn(Anvil $b) => $b->getDamage(), fn(Anvil $b, int $v) => $b->setDamage($v))
			])
			->properties([$commonProperties->horizontalFacingCardinal])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::AMETHYST_CLUSTER())
			->idComponents([
				new ValueFromStringProperty("id", IntFromRawStateMap::string([
					AmethystCluster::STAGE_SMALL_BUD => Ids::SMALL_AMETHYST_BUD,
					AmethystCluster::STAGE_MEDIUM_BUD => Ids::MEDIUM_AMETHYST_BUD,
					AmethystCluster::STAGE_LARGE_BUD => Ids::LARGE_AMETHYST_BUD,
					AmethystCluster::STAGE_CLUSTER => Ids::AMETHYST_CLUSTER
				]), fn(AmethystCluster $b) => $b->getStage(), fn(AmethystCluster $b, int $v) => $b->setStage($v))
			])
			->properties([$commonProperties->blockFace])
		);

		
		
		
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::CAVE_VINES())
			->idComponents([
				"minecraft:cave_vines",
				new ValueFromStringProperty(
					"variant",
					EnumFromRawStateMap::string(FlattenedCaveVinesVariant::class, fn(FlattenedCaveVinesVariant $case) => $case->value),
					fn(CaveVines $b) => $b->hasBerries() ?
						($b->isHead() ?
							FlattenedCaveVinesVariant::HEAD_WITH_BERRIES :
							FlattenedCaveVinesVariant::BODY_WITH_BERRIES) :
						FlattenedCaveVinesVariant::NO_BERRIES,
					fn(CaveVines $b, FlattenedCaveVinesVariant $v) => match($v){
						FlattenedCaveVinesVariant::HEAD_WITH_BERRIES => $b->setBerries(true)->setHead(true),
						FlattenedCaveVinesVariant::BODY_WITH_BERRIES => $b->setBerries(true)->setHead(false),
						FlattenedCaveVinesVariant::NO_BERRIES => $b->setBerries(false)->setHead(false), 
					}
				)
			])
			->properties([
				new IntProperty(StateNames::GROWING_PLANT_AGE, 0, 25, fn(CaveVines $b) => $b->getAge(), fn(CaveVines $b, int $v) => $b->setAge($v)),
			])
		);

		
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::DIRT())
			->idComponents([
				new ValueFromStringProperty("id", EnumFromRawStateMap::string(DirtType::class, fn(DirtType $case) => match ($case) {
					DirtType::NORMAL => Ids::DIRT,
					DirtType::COARSE => Ids::COARSE_DIRT,
					DirtType::ROOTED => Ids::DIRT_WITH_ROOTS,
				}), fn(Dirt $b) => $b->getDirtType(), fn(Dirt $b, DirtType $v) => $b->setDirtType($v))
			])
		);

		
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::FROGLIGHT())
			->idComponents([
				new ValueFromStringProperty("id", ValueMappings::getInstance()->froglightType, fn(Froglight $b) => $b->getFroglightType(), fn(Froglight $b, FroglightType $v) => $b->setFroglightType($v)),
			])
			->properties([$commonProperties->pillarAxis])
		);

		
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::LIGHT())
			->idComponents([
				"minecraft:light_block_",
				
				new ValueFromStringProperty(
					"light_level",
					IntFromRawStateMap::string(array_map(strval(...), range(0, 15))),
					fn(Light $b) => $b->getLightLevel(),
					fn(Light $b, int $v) => $b->setLightLevel($v)
				)
			])
		);

		
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::MOB_HEAD())
			->idComponents([
				new ValueFromStringProperty("id", ValueMappings::getInstance()->mobHeadType, fn(MobHead $b) => $b->getMobHeadType(), fn(MobHead $b, MobHeadType $v) => $b->setMobHeadType($v)),
			])
			->properties([
				new ValueFromIntProperty(StateNames::FACING_DIRECTION, ValueMappings::getInstance()->facingExceptDown, fn(MobHead $b) => $b->getFacing(), fn(MobHead $b, int $v) => $b->setFacing($v))
			])
		);

		foreach([
			[Blocks::LAVA(), "lava"],
			[Blocks::WATER(), "water"]
		] as [$block, $idSuffix]){
			$reg->mapFlattenedId(FlattenedIdModel::create($block)
				->idComponents([...$commonProperties->liquidIdPrefixes, $idSuffix])
				->properties([$commonProperties->liquidData])
			);
		}
	}

	private static function registerFlattenedBoolMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		foreach([
			[Blocks::BLAST_FURNACE(), "blast_furnace"],
			[Blocks::FURNACE(), "furnace"],
			[Blocks::SMOKER(), "smoker"]
		] as [$block, $idSuffix]){
			$reg->mapFlattenedId(FlattenedIdModel::create($block)
				->idComponents([...$commonProperties->furnaceIdPrefixes, $idSuffix])
				->properties([$commonProperties->horizontalFacingCardinal])
			);
		}

		foreach([
			[Blocks::REDSTONE_LAMP(), "redstone_lamp"],
			[Blocks::REDSTONE_ORE(), "redstone_ore"],
			[Blocks::DEEPSLATE_REDSTONE_ORE(), "deepslate_redstone_ore"]
		] as [$block, $idSuffix]){
			$reg->mapFlattenedId(FlattenedIdModel::create($block)->idComponents(["minecraft:", $commonProperties->litIdInfix, $idSuffix]));
		}

		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::DAYLIGHT_SENSOR())
			->idComponents([
				"minecraft:daylight_detector",
				new BoolFromStringProperty("inverted", "", "_inverted", fn(DaylightSensor $b) => $b->isInverted(), fn(DaylightSensor $b, bool $v) => $b->setInverted($v))
			])
			->properties([$commonProperties->analogRedstoneSignal])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::REDSTONE_REPEATER())
			->idComponents([
				"minecraft:",
				new BoolFromStringProperty("powered", "un", "", fn(RedstoneRepeater $b) => $b->isPowered(), fn(RedstoneRepeater $b, bool $v) => $b->setPowered($v)),
				"powered_repeater"
			])
			->properties([
				$commonProperties->horizontalFacingCardinal,
				new IntProperty(StateNames::REPEATER_DELAY, 0, 3, fn(RedstoneRepeater $b) => $b->getDelay(), fn(RedstoneRepeater $b, int $v) => $b->setDelay($v), offset: 1),
			])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::REDSTONE_COMPARATOR())
			->idComponents([
				"minecraft:",
				
				
				new BoolFromStringProperty("dummy_powered", "un", "", fn(RedstoneComparator $b) => $b->isPowered(), fn() => null),
				"powered_comparator"
			])
			->properties([
				$commonProperties->horizontalFacingCardinal,
				new BoolProperty(StateNames::OUTPUT_LIT_BIT, fn(RedstoneComparator $b) => $b->isPowered(), fn(RedstoneComparator $b, bool $v) => $b->setPowered($v)),
				new BoolProperty(StateNames::OUTPUT_SUBTRACT_BIT, fn(RedstoneComparator $b) => $b->isSubtractMode(), fn(RedstoneComparator $b, bool $v) => $b->setSubtractMode($v)),
			])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::REDSTONE_TORCH())
			->idComponents([
				"minecraft:",
				new BoolFromStringProperty("lit", "unlit_", "", fn(RedstoneTorch $b) => $b->isLit(), fn(RedstoneTorch $b, bool $v) => $b->setLit($v)),
				"redstone_torch"
			])
			->properties([$commonProperties->torchFacing])
		);
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::SPONGE())->idComponents([
			"minecraft:",
			new BoolFromStringProperty("wet", "", "wet_", fn(Sponge $b) => $b->isWet(), fn(Sponge $b, bool $v) => $b->setWet($v)),
			"sponge"
		]));
		$reg->mapFlattenedId(FlattenedIdModel::create(Blocks::TNT())
			->idComponents([
				"minecraft:",
				new BoolFromStringProperty("underwater", "", "underwater_", fn(TNT $b) => $b->worksUnderwater(), fn(TNT $b, bool $v) => $b->setWorksUnderwater($v)),
				"tnt"
			])
			->properties([
				new BoolProperty(StateNames::EXPLODE_BIT, fn(TNT $b) => $b->isUnstable(), fn(TNT $b, bool $v) => $b->setUnstable($v)),
			])
		);
	}

	private static function registerStoneLikeSlabMappings(BlockSerializerDeserializerRegistrar $reg) : void{
		$reg->mapSlab(Blocks::ANDESITE_SLAB(), "andesite");
		$reg->mapSlab(Blocks::BLACKSTONE_SLAB(), "blackstone");
		$reg->mapSlab(Blocks::BRICK_SLAB(), "brick");
		$reg->mapSlab(Blocks::CINNABAR_BRICK_SLAB(), "cinnabar_brick");
		$reg->mapSlab(Blocks::CINNABAR_SLAB(), "cinnabar");
		$reg->mapSlab(Blocks::COBBLED_DEEPSLATE_SLAB(), "cobbled_deepslate");
		$reg->mapSlab(Blocks::COBBLESTONE_SLAB(), "cobblestone");
		$reg->mapSlab(Blocks::CUT_RED_SANDSTONE_SLAB(), "cut_red_sandstone");
		$reg->mapSlab(Blocks::CUT_SANDSTONE_SLAB(), "cut_sandstone");
		$reg->mapSlab(Blocks::DARK_PRISMARINE_SLAB(), "dark_prismarine");
		$reg->mapSlab(Blocks::DEEPSLATE_BRICK_SLAB(), "deepslate_brick");
		$reg->mapSlab(Blocks::DEEPSLATE_TILE_SLAB(), "deepslate_tile");
		$reg->mapSlab(Blocks::DIORITE_SLAB(), "diorite");
		$reg->mapSlab(Blocks::END_STONE_BRICK_SLAB(), "end_stone_brick");
		$reg->mapSlab(Blocks::FAKE_WOODEN_SLAB(), "petrified_oak");
		$reg->mapSlab(Blocks::GRANITE_SLAB(), "granite");
		$reg->mapSlab(Blocks::MOSSY_COBBLESTONE_SLAB(), "mossy_cobblestone");
		$reg->mapSlab(Blocks::MOSSY_STONE_BRICK_SLAB(), "mossy_stone_brick");
		$reg->mapSlab(Blocks::MUD_BRICK_SLAB(), "mud_brick");
		$reg->mapSlab(Blocks::NETHER_BRICK_SLAB(), "nether_brick");
		$reg->mapSlab(Blocks::POLISHED_ANDESITE_SLAB(), "polished_andesite");
		$reg->mapSlab(Blocks::POLISHED_BLACKSTONE_BRICK_SLAB(), "polished_blackstone_brick");
		$reg->mapSlab(Blocks::POLISHED_BLACKSTONE_SLAB(), "polished_blackstone");
		$reg->mapSlab(Blocks::POLISHED_CINNABAR_SLAB(), "polished_cinnabar");
		$reg->mapSlab(Blocks::POLISHED_DEEPSLATE_SLAB(), "polished_deepslate");
		$reg->mapSlab(Blocks::POLISHED_DIORITE_SLAB(), "polished_diorite");
		$reg->mapSlab(Blocks::POLISHED_GRANITE_SLAB(), "polished_granite");
		$reg->mapSlab(Blocks::POLISHED_SULFUR_SLAB(), "polished_sulfur");
		$reg->mapSlab(Blocks::POLISHED_TUFF_SLAB(), "polished_tuff");
		$reg->mapSlab(Blocks::PRISMARINE_BRICKS_SLAB(), "prismarine_brick");
		$reg->mapSlab(Blocks::PRISMARINE_SLAB(), "prismarine");
		$reg->mapSlab(Blocks::PURPUR_SLAB(), "purpur");
		$reg->mapSlab(Blocks::QUARTZ_SLAB(), "quartz");
		$reg->mapSlab(Blocks::RED_NETHER_BRICK_SLAB(), "red_nether_brick");
		$reg->mapSlab(Blocks::RED_SANDSTONE_SLAB(), "red_sandstone");
		$reg->mapSlab(Blocks::RESIN_BRICK_SLAB(), "resin_brick");
		$reg->mapSlab(Blocks::SANDSTONE_SLAB(), "sandstone");
		$reg->mapSlab(Blocks::SMOOTH_QUARTZ_SLAB(), "smooth_quartz");
		$reg->mapSlab(Blocks::SMOOTH_RED_SANDSTONE_SLAB(), "smooth_red_sandstone");
		$reg->mapSlab(Blocks::SMOOTH_SANDSTONE_SLAB(), "smooth_sandstone");
		$reg->mapSlab(Blocks::SMOOTH_STONE_SLAB(), "smooth_stone");
		$reg->mapSlab(Blocks::STONE_BRICK_SLAB(), "stone_brick");
		$reg->mapSlab(Blocks::STONE_SLAB(), "normal_stone");
		$reg->mapSlab(Blocks::SULFUR_BRICK_SLAB(), "sulfur_brick");
		$reg->mapSlab(Blocks::SULFUR_SLAB(), "sulfur");
		$reg->mapSlab(Blocks::TUFF_BRICK_SLAB(), "tuff_brick");
		$reg->mapSlab(Blocks::TUFF_SLAB(), "tuff");
	}

	private static function registerStoneLikeStairMappings(BlockSerializerDeserializerRegistrar $reg) : void{
		$reg->mapStairs(Blocks::ANDESITE_STAIRS(), Ids::ANDESITE_STAIRS);
		$reg->mapStairs(Blocks::BLACKSTONE_STAIRS(), Ids::BLACKSTONE_STAIRS);
		$reg->mapStairs(Blocks::BRICK_STAIRS(), Ids::BRICK_STAIRS);
		$reg->mapStairs(Blocks::CINNABAR_BRICK_STAIRS(), Ids::CINNABAR_BRICK_STAIRS);
		$reg->mapStairs(Blocks::CINNABAR_STAIRS(), Ids::CINNABAR_STAIRS);
		$reg->mapStairs(Blocks::COBBLED_DEEPSLATE_STAIRS(), Ids::COBBLED_DEEPSLATE_STAIRS);
		$reg->mapStairs(Blocks::COBBLESTONE_STAIRS(), Ids::STONE_STAIRS);
		$reg->mapStairs(Blocks::DARK_PRISMARINE_STAIRS(), Ids::DARK_PRISMARINE_STAIRS);
		$reg->mapStairs(Blocks::DEEPSLATE_BRICK_STAIRS(), Ids::DEEPSLATE_BRICK_STAIRS);
		$reg->mapStairs(Blocks::DEEPSLATE_TILE_STAIRS(), Ids::DEEPSLATE_TILE_STAIRS);
		$reg->mapStairs(Blocks::DIORITE_STAIRS(), Ids::DIORITE_STAIRS);
		$reg->mapStairs(Blocks::END_STONE_BRICK_STAIRS(), Ids::END_BRICK_STAIRS);
		$reg->mapStairs(Blocks::GRANITE_STAIRS(), Ids::GRANITE_STAIRS);
		$reg->mapStairs(Blocks::MOSSY_COBBLESTONE_STAIRS(), Ids::MOSSY_COBBLESTONE_STAIRS);
		$reg->mapStairs(Blocks::MOSSY_STONE_BRICK_STAIRS(), Ids::MOSSY_STONE_BRICK_STAIRS);
		$reg->mapStairs(Blocks::MUD_BRICK_STAIRS(), Ids::MUD_BRICK_STAIRS);
		$reg->mapStairs(Blocks::NETHER_BRICK_STAIRS(), Ids::NETHER_BRICK_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_ANDESITE_STAIRS(), Ids::POLISHED_ANDESITE_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_BLACKSTONE_BRICK_STAIRS(), Ids::POLISHED_BLACKSTONE_BRICK_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_BLACKSTONE_STAIRS(), Ids::POLISHED_BLACKSTONE_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_CINNABAR_STAIRS(), Ids::POLISHED_CINNABAR_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_DEEPSLATE_STAIRS(), Ids::POLISHED_DEEPSLATE_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_DIORITE_STAIRS(), Ids::POLISHED_DIORITE_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_GRANITE_STAIRS(), Ids::POLISHED_GRANITE_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_SULFUR_STAIRS(), Ids::POLISHED_SULFUR_STAIRS);
		$reg->mapStairs(Blocks::POLISHED_TUFF_STAIRS(), Ids::POLISHED_TUFF_STAIRS);
		$reg->mapStairs(Blocks::PRISMARINE_BRICKS_STAIRS(), Ids::PRISMARINE_BRICKS_STAIRS);
		$reg->mapStairs(Blocks::PRISMARINE_STAIRS(), Ids::PRISMARINE_STAIRS);
		$reg->mapStairs(Blocks::PURPUR_STAIRS(), Ids::PURPUR_STAIRS);
		$reg->mapStairs(Blocks::QUARTZ_STAIRS(), Ids::QUARTZ_STAIRS);
		$reg->mapStairs(Blocks::RED_NETHER_BRICK_STAIRS(), Ids::RED_NETHER_BRICK_STAIRS);
		$reg->mapStairs(Blocks::RED_SANDSTONE_STAIRS(), Ids::RED_SANDSTONE_STAIRS);
		$reg->mapStairs(Blocks::RESIN_BRICK_STAIRS(), Ids::RESIN_BRICK_STAIRS);
		$reg->mapStairs(Blocks::SANDSTONE_STAIRS(), Ids::SANDSTONE_STAIRS);
		$reg->mapStairs(Blocks::SMOOTH_QUARTZ_STAIRS(), Ids::SMOOTH_QUARTZ_STAIRS);
		$reg->mapStairs(Blocks::SMOOTH_RED_SANDSTONE_STAIRS(), Ids::SMOOTH_RED_SANDSTONE_STAIRS);
		$reg->mapStairs(Blocks::SMOOTH_SANDSTONE_STAIRS(), Ids::SMOOTH_SANDSTONE_STAIRS);
		$reg->mapStairs(Blocks::STONE_BRICK_STAIRS(), Ids::STONE_BRICK_STAIRS);
		$reg->mapStairs(Blocks::STONE_STAIRS(), Ids::NORMAL_STONE_STAIRS);
		$reg->mapStairs(Blocks::SULFUR_BRICK_STAIRS(), Ids::SULFUR_BRICK_STAIRS);
		$reg->mapStairs(Blocks::SULFUR_STAIRS(), Ids::SULFUR_STAIRS);
		$reg->mapStairs(Blocks::TUFF_BRICK_STAIRS(), Ids::TUFF_BRICK_STAIRS);
		$reg->mapStairs(Blocks::TUFF_STAIRS(), Ids::TUFF_STAIRS);
	}

	private static function registerStoneLikeWallMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		foreach([
			Ids::ANDESITE_WALL => Blocks::ANDESITE_WALL(),
			Ids::BLACKSTONE_WALL => Blocks::BLACKSTONE_WALL(),
			Ids::BRICK_WALL => Blocks::BRICK_WALL(),
			Ids::CINNABAR_BRICK_WALL => Blocks::CINNABAR_BRICK_WALL(),
			Ids::CINNABAR_WALL => Blocks::CINNABAR_WALL(),
			Ids::COBBLED_DEEPSLATE_WALL => Blocks::COBBLED_DEEPSLATE_WALL(),
			Ids::COBBLESTONE_WALL => Blocks::COBBLESTONE_WALL(),
			Ids::DEEPSLATE_BRICK_WALL => Blocks::DEEPSLATE_BRICK_WALL(),
			Ids::DEEPSLATE_TILE_WALL => Blocks::DEEPSLATE_TILE_WALL(),
			Ids::DIORITE_WALL => Blocks::DIORITE_WALL(),
			Ids::END_STONE_BRICK_WALL => Blocks::END_STONE_BRICK_WALL(),
			Ids::GRANITE_WALL => Blocks::GRANITE_WALL(),
			Ids::MOSSY_COBBLESTONE_WALL => Blocks::MOSSY_COBBLESTONE_WALL(),
			Ids::MOSSY_STONE_BRICK_WALL => Blocks::MOSSY_STONE_BRICK_WALL(),
			Ids::MUD_BRICK_WALL => Blocks::MUD_BRICK_WALL(),
			Ids::NETHER_BRICK_WALL => Blocks::NETHER_BRICK_WALL(),
			Ids::POLISHED_BLACKSTONE_BRICK_WALL => Blocks::POLISHED_BLACKSTONE_BRICK_WALL(),
			Ids::POLISHED_BLACKSTONE_WALL => Blocks::POLISHED_BLACKSTONE_WALL(),
			Ids::POLISHED_CINNABAR_WALL => Blocks::POLISHED_CINNABAR_WALL(),
			Ids::POLISHED_DEEPSLATE_WALL => Blocks::POLISHED_DEEPSLATE_WALL(),
			Ids::POLISHED_SULFUR_WALL => Blocks::POLISHED_SULFUR_WALL(),
			Ids::POLISHED_TUFF_WALL => Blocks::POLISHED_TUFF_WALL(),
			Ids::PRISMARINE_WALL => Blocks::PRISMARINE_WALL(),
			Ids::RED_NETHER_BRICK_WALL => Blocks::RED_NETHER_BRICK_WALL(),
			Ids::RED_SANDSTONE_WALL => Blocks::RED_SANDSTONE_WALL(),
			Ids::RESIN_BRICK_WALL => Blocks::RESIN_BRICK_WALL(),
			Ids::SANDSTONE_WALL => Blocks::SANDSTONE_WALL(),
			Ids::STONE_BRICK_WALL => Blocks::STONE_BRICK_WALL(),
			Ids::SULFUR_BRICK_WALL => Blocks::SULFUR_BRICK_WALL(),
			Ids::SULFUR_WALL => Blocks::SULFUR_WALL(),
			Ids::TUFF_BRICK_WALL => Blocks::TUFF_BRICK_WALL(),
			Ids::TUFF_WALL => Blocks::TUFF_WALL()
		] as $id => $block){
			$reg->mapModel(Model::create($block, $id)->properties($commonProperties->wallProperties));
		}
	}

	private static function registerWoodMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		
		foreach([
			[Blocks::ACACIA_BUTTON(), Ids::ACACIA_BUTTON],
			[Blocks::BAMBOO_BUTTON(), Ids::BAMBOO_BUTTON],
			[Blocks::BIRCH_BUTTON(), Ids::BIRCH_BUTTON],
			[Blocks::CHERRY_BUTTON(), Ids::CHERRY_BUTTON],
			[Blocks::CRIMSON_BUTTON(), Ids::CRIMSON_BUTTON],
			[Blocks::DARK_OAK_BUTTON(), Ids::DARK_OAK_BUTTON],
			[Blocks::JUNGLE_BUTTON(), Ids::JUNGLE_BUTTON],
			[Blocks::MANGROVE_BUTTON(), Ids::MANGROVE_BUTTON],
			[Blocks::OAK_BUTTON(), Ids::WOODEN_BUTTON],
			[Blocks::PALE_OAK_BUTTON(), Ids::PALE_OAK_BUTTON],
			[Blocks::SPRUCE_BUTTON(), Ids::SPRUCE_BUTTON],
			[Blocks::WARPED_BUTTON(), Ids::WARPED_BUTTON]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties($commonProperties->buttonProperties));
		}

		
		foreach([
			[Blocks::ACACIA_DOOR(), Ids::ACACIA_DOOR],
			[Blocks::BAMBOO_DOOR(), Ids::BAMBOO_DOOR],
			[Blocks::BIRCH_DOOR(), Ids::BIRCH_DOOR],
			[Blocks::CHERRY_DOOR(), Ids::CHERRY_DOOR],
			[Blocks::CRIMSON_DOOR(), Ids::CRIMSON_DOOR],
			[Blocks::DARK_OAK_DOOR(), Ids::DARK_OAK_DOOR],
			[Blocks::JUNGLE_DOOR(), Ids::JUNGLE_DOOR],
			[Blocks::MANGROVE_DOOR(), Ids::MANGROVE_DOOR],
			[Blocks::OAK_DOOR(), Ids::WOODEN_DOOR],
			[Blocks::PALE_OAK_DOOR(), Ids::PALE_OAK_DOOR],
			[Blocks::SPRUCE_DOOR(), Ids::SPRUCE_DOOR],
			[Blocks::WARPED_DOOR(), Ids::WARPED_DOOR]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties($commonProperties->doorProperties));
		}

		
		foreach([
			[Blocks::ACACIA_FENCE(), Ids::ACACIA_FENCE],
			[Blocks::BAMBOO_FENCE(), Ids::BAMBOO_FENCE],
			[Blocks::BIRCH_FENCE(), Ids::BIRCH_FENCE],
			[Blocks::CHERRY_FENCE(), Ids::CHERRY_FENCE],
			[Blocks::DARK_OAK_FENCE(), Ids::DARK_OAK_FENCE],
			[Blocks::JUNGLE_FENCE(), Ids::JUNGLE_FENCE],
			[Blocks::MANGROVE_FENCE(), Ids::MANGROVE_FENCE],
			[Blocks::OAK_FENCE(), Ids::OAK_FENCE],
			[Blocks::PALE_OAK_FENCE(), Ids::PALE_OAK_FENCE],
			[Blocks::SPRUCE_FENCE(), Ids::SPRUCE_FENCE],
			[Blocks::CRIMSON_FENCE(), Ids::CRIMSON_FENCE],
			[Blocks::WARPED_FENCE(), Ids::WARPED_FENCE]
		] as [$block, $id]){
			$reg->mapHorizontalConnections($block, $id);
		}

		foreach([
			[Blocks::ACACIA_FENCE_GATE(), Ids::ACACIA_FENCE_GATE],
			[Blocks::BAMBOO_FENCE_GATE(), Ids::BAMBOO_FENCE_GATE],
			[Blocks::BIRCH_FENCE_GATE(), Ids::BIRCH_FENCE_GATE],
			[Blocks::CHERRY_FENCE_GATE(), Ids::CHERRY_FENCE_GATE],
			[Blocks::DARK_OAK_FENCE_GATE(), Ids::DARK_OAK_FENCE_GATE],
			[Blocks::JUNGLE_FENCE_GATE(), Ids::JUNGLE_FENCE_GATE],
			[Blocks::MANGROVE_FENCE_GATE(), Ids::MANGROVE_FENCE_GATE],
			[Blocks::OAK_FENCE_GATE(), Ids::FENCE_GATE],
			[Blocks::PALE_OAK_FENCE_GATE(), Ids::PALE_OAK_FENCE_GATE],
			[Blocks::SPRUCE_FENCE_GATE(), Ids::SPRUCE_FENCE_GATE],
			[Blocks::CRIMSON_FENCE_GATE(), Ids::CRIMSON_FENCE_GATE],
			[Blocks::WARPED_FENCE_GATE(), Ids::WARPED_FENCE_GATE]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties($commonProperties->fenceGateProperties));
		}

		foreach([
			[Blocks::ACACIA_SIGN(), Ids::ACACIA_STANDING_SIGN],
			[Blocks::BAMBOO_SIGN(), Ids::BAMBOO_STANDING_SIGN],
			[Blocks::BIRCH_SIGN(), Ids::BIRCH_STANDING_SIGN],
			[Blocks::CHERRY_SIGN(), Ids::CHERRY_STANDING_SIGN],
			[Blocks::DARK_OAK_SIGN(), Ids::DARKOAK_STANDING_SIGN],
			[Blocks::JUNGLE_SIGN(), Ids::JUNGLE_STANDING_SIGN],
			[Blocks::MANGROVE_SIGN(), Ids::MANGROVE_STANDING_SIGN],
			[Blocks::OAK_SIGN(), Ids::STANDING_SIGN],
			[Blocks::PALE_OAK_SIGN(), Ids::PALE_OAK_STANDING_SIGN],
			[Blocks::SPRUCE_SIGN(), Ids::SPRUCE_STANDING_SIGN],
			[Blocks::CRIMSON_SIGN(), Ids::CRIMSON_STANDING_SIGN],
			[Blocks::WARPED_SIGN(), Ids::WARPED_STANDING_SIGN]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties([$commonProperties->floorSignLikeRotation]));
		}

		
		foreach([
			[Blocks::ACACIA_LOG(), "acacia_log"],
			[Blocks::BIRCH_LOG(), "birch_log"],
			[Blocks::CHERRY_LOG(), "cherry_log"],
			[Blocks::DARK_OAK_LOG(), "dark_oak_log"],
			[Blocks::JUNGLE_LOG(), "jungle_log"],
			[Blocks::MANGROVE_LOG(), "mangrove_log"],
			[Blocks::OAK_LOG(), "oak_log"],
			[Blocks::PALE_OAK_LOG(), "pale_oak_log"],
			[Blocks::SPRUCE_LOG(), "spruce_log"],
			[Blocks::CRIMSON_STEM(), "crimson_stem"],
			[Blocks::WARPED_STEM(), "warped_stem"],

			
			[Blocks::ACACIA_WOOD(), "acacia_wood"],
			[Blocks::BIRCH_WOOD(), "birch_wood"],
			[Blocks::CHERRY_WOOD(), "cherry_wood"],
			[Blocks::DARK_OAK_WOOD(), "dark_oak_wood"],
			[Blocks::JUNGLE_WOOD(), "jungle_wood"],
			[Blocks::MANGROVE_WOOD(), "mangrove_wood"],
			[Blocks::OAK_WOOD(), "oak_wood"],
			[Blocks::PALE_OAK_WOOD(), "pale_oak_wood"],
			[Blocks::SPRUCE_WOOD(), "spruce_wood"],
			[Blocks::CRIMSON_HYPHAE(), "crimson_hyphae"],
			[Blocks::WARPED_HYPHAE(), "warped_hyphae"],

			
			[Blocks::BAMBOO_BLOCK(), "bamboo_block"],
		] as [$block, $idSuffix]){
			$reg->mapFlattenedId(FlattenedIdModel::create($block)
				->idComponents([...$commonProperties->woodIdPrefixes, $idSuffix])
				->properties([$commonProperties->pillarAxis])
			);
		}

		
		foreach([
			[Blocks::ACACIA_PLANKS(), Ids::ACACIA_PLANKS],
			[Blocks::BAMBOO_PLANKS(), Ids::BAMBOO_PLANKS],
			[Blocks::BAMBOO_MOSAIC(), Ids::BAMBOO_MOSAIC], 
			[Blocks::BIRCH_PLANKS(), Ids::BIRCH_PLANKS],
			[Blocks::CHERRY_PLANKS(), Ids::CHERRY_PLANKS],
			[Blocks::DARK_OAK_PLANKS(), Ids::DARK_OAK_PLANKS],
			[Blocks::JUNGLE_PLANKS(), Ids::JUNGLE_PLANKS],
			[Blocks::MANGROVE_PLANKS(), Ids::MANGROVE_PLANKS],
			[Blocks::OAK_PLANKS(), Ids::OAK_PLANKS],
			[Blocks::PALE_OAK_PLANKS(), Ids::PALE_OAK_PLANKS],
			[Blocks::SPRUCE_PLANKS(), Ids::SPRUCE_PLANKS],
			[Blocks::CRIMSON_PLANKS(), Ids::CRIMSON_PLANKS],
			[Blocks::WARPED_PLANKS(), Ids::WARPED_PLANKS]
		] as [$block, $id]){
			$reg->mapSimple($block, $id);
		}

		
		foreach([
			[Blocks::ACACIA_PRESSURE_PLATE(), Ids::ACACIA_PRESSURE_PLATE],
			[Blocks::BAMBOO_PRESSURE_PLATE(), Ids::BAMBOO_PRESSURE_PLATE],
			[Blocks::BIRCH_PRESSURE_PLATE(), Ids::BIRCH_PRESSURE_PLATE],
			[Blocks::CHERRY_PRESSURE_PLATE(), Ids::CHERRY_PRESSURE_PLATE],
			[Blocks::DARK_OAK_PRESSURE_PLATE(), Ids::DARK_OAK_PRESSURE_PLATE],
			[Blocks::JUNGLE_PRESSURE_PLATE(), Ids::JUNGLE_PRESSURE_PLATE],
			[Blocks::MANGROVE_PRESSURE_PLATE(), Ids::MANGROVE_PRESSURE_PLATE],
			[Blocks::OAK_PRESSURE_PLATE(), Ids::WOODEN_PRESSURE_PLATE],
			[Blocks::PALE_OAK_PRESSURE_PLATE(), Ids::PALE_OAK_PRESSURE_PLATE],
			[Blocks::SPRUCE_PRESSURE_PLATE(), Ids::SPRUCE_PRESSURE_PLATE],
			[Blocks::CRIMSON_PRESSURE_PLATE(), Ids::CRIMSON_PRESSURE_PLATE],
			[Blocks::WARPED_PRESSURE_PLATE(), Ids::WARPED_PRESSURE_PLATE]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties($commonProperties->simplePressurePlateProperties));
		}

		
		foreach([
			[Blocks::ACACIA_SLAB(), "acacia"],
			[Blocks::BAMBOO_SLAB(), "bamboo"],
			[Blocks::BAMBOO_MOSAIC_SLAB(), "bamboo_mosaic"], 
			[Blocks::BIRCH_SLAB(), "birch"],
			[Blocks::CHERRY_SLAB(), "cherry"],
			[Blocks::DARK_OAK_SLAB(), "dark_oak"],
			[Blocks::JUNGLE_SLAB(), "jungle"],
			[Blocks::MANGROVE_SLAB(), "mangrove"],
			[Blocks::OAK_SLAB(), "oak"],
			[Blocks::PALE_OAK_SLAB(), "pale_oak"],
			[Blocks::SPRUCE_SLAB(), "spruce"],
			[Blocks::CRIMSON_SLAB(), "crimson"],
			[Blocks::WARPED_SLAB(), "warped"]
		] as [$block, $type]){
			$reg->mapSlab($block, $type);
		}

		
		foreach([
			[Blocks::ACACIA_STAIRS(), Ids::ACACIA_STAIRS],
			[Blocks::BAMBOO_STAIRS(), Ids::BAMBOO_STAIRS],
			[Blocks::BAMBOO_MOSAIC_STAIRS(), Ids::BAMBOO_MOSAIC_STAIRS], 
			[Blocks::BIRCH_STAIRS(), Ids::BIRCH_STAIRS],
			[Blocks::CHERRY_STAIRS(), Ids::CHERRY_STAIRS],
			[Blocks::DARK_OAK_STAIRS(), Ids::DARK_OAK_STAIRS],
			[Blocks::JUNGLE_STAIRS(), Ids::JUNGLE_STAIRS],
			[Blocks::MANGROVE_STAIRS(), Ids::MANGROVE_STAIRS],
			[Blocks::OAK_STAIRS(), Ids::OAK_STAIRS],
			[Blocks::PALE_OAK_STAIRS(), Ids::PALE_OAK_STAIRS],
			[Blocks::SPRUCE_STAIRS(), Ids::SPRUCE_STAIRS],
			[Blocks::CRIMSON_STAIRS(), Ids::CRIMSON_STAIRS],
			[Blocks::WARPED_STAIRS(), Ids::WARPED_STAIRS]
		] as [$block, $id]){
			$reg->mapStairs($block, $id);
		}

		
		foreach([
			[Blocks::ACACIA_TRAPDOOR(), Ids::ACACIA_TRAPDOOR],
			[Blocks::BAMBOO_TRAPDOOR(), Ids::BAMBOO_TRAPDOOR],
			[Blocks::BIRCH_TRAPDOOR(), Ids::BIRCH_TRAPDOOR],
			[Blocks::CHERRY_TRAPDOOR(), Ids::CHERRY_TRAPDOOR],
			[Blocks::DARK_OAK_TRAPDOOR(), Ids::DARK_OAK_TRAPDOOR],
			[Blocks::JUNGLE_TRAPDOOR(), Ids::JUNGLE_TRAPDOOR],
			[Blocks::MANGROVE_TRAPDOOR(), Ids::MANGROVE_TRAPDOOR],
			[Blocks::OAK_TRAPDOOR(), Ids::TRAPDOOR],
			[Blocks::PALE_OAK_TRAPDOOR(), Ids::PALE_OAK_TRAPDOOR],
			[Blocks::SPRUCE_TRAPDOOR(), Ids::SPRUCE_TRAPDOOR],
			[Blocks::CRIMSON_TRAPDOOR(), Ids::CRIMSON_TRAPDOOR],
			[Blocks::WARPED_TRAPDOOR(), Ids::WARPED_TRAPDOOR]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties($commonProperties->trapdoorProperties));
		}

		
		foreach([
			[Blocks::ACACIA_WALL_SIGN(), Ids::ACACIA_WALL_SIGN],
			[Blocks::BAMBOO_WALL_SIGN(), Ids::BAMBOO_WALL_SIGN],
			[Blocks::BIRCH_WALL_SIGN(), Ids::BIRCH_WALL_SIGN],
			[Blocks::CHERRY_WALL_SIGN(), Ids::CHERRY_WALL_SIGN],
			[Blocks::DARK_OAK_WALL_SIGN(), Ids::DARKOAK_WALL_SIGN],
			[Blocks::JUNGLE_WALL_SIGN(), Ids::JUNGLE_WALL_SIGN],
			[Blocks::MANGROVE_WALL_SIGN(), Ids::MANGROVE_WALL_SIGN],
			[Blocks::OAK_WALL_SIGN(), Ids::WALL_SIGN],
			[Blocks::PALE_OAK_WALL_SIGN(), Ids::PALE_OAK_WALL_SIGN],
			[Blocks::SPRUCE_WALL_SIGN(), Ids::SPRUCE_WALL_SIGN],
			[Blocks::CRIMSON_WALL_SIGN(), Ids::CRIMSON_WALL_SIGN],
			[Blocks::WARPED_WALL_SIGN(), Ids::WARPED_WALL_SIGN]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties([$commonProperties->horizontalFacingClassic]));
		}
	}

	private static function registerTorchMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		foreach([
			[Blocks::BLUE_TORCH(), Ids::COLORED_TORCH_BLUE],
			[Blocks::COPPER_TORCH(), Ids::COPPER_TORCH],
			[Blocks::GREEN_TORCH(), Ids::COLORED_TORCH_GREEN],
			[Blocks::PURPLE_TORCH(), Ids::COLORED_TORCH_PURPLE],
			[Blocks::RED_TORCH(), Ids::COLORED_TORCH_RED],
			[Blocks::SOUL_TORCH(), Ids::SOUL_TORCH],
			[Blocks::TORCH(), Ids::TORCH],
			[Blocks::UNDERWATER_TORCH(), Ids::UNDERWATER_TORCH]
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties([$commonProperties->torchFacing]));
		}
	}

	private static function registerChemistryMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		foreach([
			[Blocks::COMPOUND_CREATOR(), Ids::COMPOUND_CREATOR],
			[Blocks::ELEMENT_CONSTRUCTOR(), Ids::ELEMENT_CONSTRUCTOR],
			[Blocks::LAB_TABLE(), Ids::LAB_TABLE],
			[Blocks::MATERIAL_REDUCER(), Ids::MATERIAL_REDUCER],
		] as [$block, $id]){
			$reg->mapModel(Model::create($block, $id)->properties([$commonProperties->horizontalFacingSWNEInverted]));
		}
	}

	private static function register1to1CustomMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		
		
		$reg->mapModel(Model::create(Blocks::ACTIVATOR_RAIL(), Ids::ACTIVATOR_RAIL)->properties([
			new BoolProperty(StateNames::RAIL_DATA_BIT, fn(ActivatorRail $b) => $b->isPowered(), fn(ActivatorRail $b, bool $v) => $b->setPowered($v)),
			new IntProperty(StateNames::RAIL_DIRECTION, 0, 5, fn(ActivatorRail $b) => $b->getShape(), fn(ActivatorRail $b, int $v) => $b->setShape($v))
		]));

		
		$reg->mapModel(Model::create(Blocks::BAMBOO(), Ids::BAMBOO)->properties([
			new ValueFromStringProperty(StateNames::BAMBOO_LEAF_SIZE, ValueMappings::getInstance()->bambooLeafSize, fn(Bamboo $b) => $b->getLeafSize(), fn(Bamboo $b, int $v) => $b->setLeafSize($v)),
			new BoolProperty(StateNames::AGE_BIT, fn(Bamboo $b) => $b->isReady(), fn(Bamboo $b, bool $v) => $b->setReady($v)),
			new BoolFromStringProperty(StateNames::BAMBOO_STALK_THICKNESS, StringValues::BAMBOO_STALK_THICKNESS_THIN, StringValues::BAMBOO_STALK_THICKNESS_THICK, fn(Bamboo $b) => $b->isThick(), fn(Bamboo $b, bool $v) => $b->setThick($v))
		]));
		$reg->mapModel(Model::create(Blocks::BAMBOO_SAPLING(), Ids::BAMBOO_SAPLING)->properties([
			new BoolProperty(StateNames::AGE_BIT, fn(BambooSapling $b) => $b->isReady(), fn(BambooSapling $b, bool $v) => $b->setReady($v))
		]));
		$reg->mapModel(Model::create(Blocks::BANNER(), Ids::STANDING_BANNER)->properties([$commonProperties->floorSignLikeRotation]));
		$reg->mapModel(Model::create(Blocks::BARREL(), Ids::BARREL)->properties([
			$commonProperties->anyFacingClassic,
			new BoolProperty(StateNames::OPEN_BIT, fn(Barrel $b) => $b->isOpen(), fn(Barrel $b, bool $v) => $b->setOpen($v))
		]));
		$reg->mapModel(Model::create(Blocks::BASALT(), Ids::BASALT)->properties([$commonProperties->pillarAxis]));
		$reg->mapModel(Model::create(Blocks::BED(), Ids::BED)->properties([
			new BoolProperty(StateNames::HEAD_PIECE_BIT, fn(Bed $b) => $b->isHeadPart(), fn(Bed $b, bool $v) => $b->setHead($v)),
			new BoolProperty(StateNames::OCCUPIED_BIT, fn(Bed $b) => $b->isOccupied(), fn(Bed $b, bool $v) => $b->setOccupied($v)),
			$commonProperties->horizontalFacingSWNE
		]));
		$reg->mapModel(Model::create(Blocks::BEDROCK(), Ids::BEDROCK)->properties([
			new BoolProperty(StateNames::INFINIBURN_BIT, fn(Bedrock $b) => $b->burnsForever(), fn(Bedrock $b, bool $v) => $b->setBurnsForever($v))
		]));
		$reg->mapModel(Model::create(Blocks::BELL(), Ids::BELL)->properties([
			BoolProperty::unused(StateNames::TOGGLE_BIT, false),
			new ValueFromStringProperty(StateNames::ATTACHMENT, ValueMappings::getInstance()->bellAttachmentType, fn(Bell $b) => $b->getAttachmentType(), fn(Bell $b, BellAttachmentType $v) => $b->setAttachmentType($v)),
			$commonProperties->horizontalFacingSWNE
		]));
		$reg->mapModel(Model::create(Blocks::BONE_BLOCK(), Ids::BONE_BLOCK)->properties([
			IntProperty::unused(StateNames::DEPRECATED, 0),
			$commonProperties->pillarAxis
		]));

		$reg->mapModel(Model::create(Blocks::BREWING_STAND(), Ids::BREWING_STAND)->properties(array_map(fn(BrewingStandSlot $slot) => new BoolProperty(match ($slot) {
			BrewingStandSlot::EAST => StateNames::BREWING_STAND_SLOT_A_BIT,
			BrewingStandSlot::SOUTHWEST => StateNames::BREWING_STAND_SLOT_B_BIT,
			BrewingStandSlot::NORTHWEST => StateNames::BREWING_STAND_SLOT_C_BIT
		}, fn(BrewingStand $b) => $b->hasSlot($slot), fn(BrewingStand $b, bool $v) => $b->setSlot($slot, $v)), BrewingStandSlot::cases())));

		
		$reg->mapModel(Model::create(Blocks::CACTUS(), Ids::CACTUS)->properties([
			new IntProperty(StateNames::AGE, 0, 15, fn(Cactus $b) => $b->getAge(), fn(Cactus $b, int $v) => $b->setAge($v))
		]));
		$reg->mapModel(Model::create(Blocks::CAKE(), Ids::CAKE)->properties([
			new IntProperty(StateNames::BITE_COUNTER, 0, 6, fn(Cake $b) => $b->getBites(), fn(Cake $b, int $v) => $b->setBites($v))
		]));
		$reg->mapModel(Model::create(Blocks::CAMPFIRE(), Ids::CAMPFIRE)->properties($commonProperties->campfireProperties));
		$reg->mapModel(Model::create(Blocks::CARVED_PUMPKIN(), Ids::CARVED_PUMPKIN)->properties([
			$commonProperties->horizontalFacingCardinal
		]));
		$reg->mapModel(Model::create(Blocks::CHAIN(), Ids::IRON_CHAIN)->properties([$commonProperties->pillarAxis]));
		$reg->mapModel(Model::create(Blocks::CHISELED_BOOKSHELF(), Ids::CHISELED_BOOKSHELF)->properties([
			$commonProperties->horizontalFacingSWNE,
			new ValueSetFromIntProperty(
				StateNames::BOOKS_STORED,
				EnumFromRawStateMap::int(ChiseledBookshelfSlot::class, fn(ChiseledBookshelfSlot $case) => match($case){
					
					ChiseledBookshelfSlot::TOP_LEFT => 1 << 0,
					ChiseledBookshelfSlot::TOP_MIDDLE => 1 << 1,
					ChiseledBookshelfSlot::TOP_RIGHT => 1 << 2,
					ChiseledBookshelfSlot::BOTTOM_LEFT => 1 << 3,
					ChiseledBookshelfSlot::BOTTOM_MIDDLE => 1 << 4,
					ChiseledBookshelfSlot::BOTTOM_RIGHT => 1 << 5
				}),
				fn(ChiseledBookshelf $b) => $b->getSlots(),
				fn(ChiseledBookshelf $b, array $v) => $b->setSlots($v)
			)
		]));
		$reg->mapModel(Model::create(Blocks::CHISELED_QUARTZ(), Ids::CHISELED_QUARTZ_BLOCK)->properties([$commonProperties->pillarAxis]));
		$reg->mapModel(Model::create(Blocks::CHEST(), Ids::CHEST)->properties([$commonProperties->horizontalFacingCardinal]));
		$reg->mapModel(Model::create(Blocks::CHORUS_FLOWER(), Ids::CHORUS_FLOWER)->properties([
			new IntProperty(StateNames::AGE, ChorusFlower::MIN_AGE, ChorusFlower::MAX_AGE, fn(ChorusFlower $b) => $b->getAge(), fn(ChorusFlower $b, int $v) => $b->setAge($v))
		]));
		$reg->mapModel(Model::create(Blocks::CHORUS_PLANT(), Ids::CHORUS_PLANT)->properties([
			...$commonProperties->horizontalConnectionProperties,
			new BoolProperty(StateNames::MINECRAFT_CONNECTION_DOWN, fn(ChorusPlant $b) => $b->isConnectedAt(Facing::DOWN), fn(ChorusPlant $b, bool $v) => $b->setConnectedAt(Facing::DOWN, $v)),
			new BoolProperty(StateNames::MINECRAFT_CONNECTION_UP, fn(ChorusPlant $b) => $b->isConnectedAt(Facing::UP), fn(ChorusPlant $b, bool $v) => $b->setConnectedAt(Facing::UP, $v)),
		]));
		$reg->mapModel(Model::create(Blocks::COCOA_POD(), Ids::COCOA)->properties([
			new IntProperty(StateNames::AGE, 0, 2, fn(CocoaBlock $b) => $b->getAge(), fn(CocoaBlock $b, int $v) => $b->setAge($v)),
			$commonProperties->horizontalFacingSWNEInverted
		]));

		
		$reg->mapModel(Model::create(Blocks::DEEPSLATE(), Ids::DEEPSLATE)->properties([$commonProperties->pillarAxis]));
		$reg->mapModel(Model::create(Blocks::DETECTOR_RAIL(), Ids::DETECTOR_RAIL)->properties([
			new BoolProperty(StateNames::RAIL_DATA_BIT, fn(DetectorRail $b) => $b->isActivated(), fn(DetectorRail $b, bool $v) => $b->setActivated($v)),
			new IntProperty(StateNames::RAIL_DIRECTION, 0, 5, fn(StraightOnlyRail $b) => $b->getShape(), fn(StraightOnlyRail $b, int $v) => $b->setShape($v)) 
		]));

		
		$reg->mapModel(Model::create(Blocks::ENDER_CHEST(), Ids::ENDER_CHEST)->properties([$commonProperties->horizontalFacingCardinal]));
		$reg->mapModel(Model::create(Blocks::END_PORTAL_FRAME(), Ids::END_PORTAL_FRAME)->properties([
			new BoolProperty(StateNames::END_PORTAL_EYE_BIT, fn(EndPortalFrame $b) => $b->hasEye(), fn(EndPortalFrame $b, bool $v) => $b->setEye($v)),
			$commonProperties->horizontalFacingCardinal
		]));
		$reg->mapModel(Model::create(Blocks::END_ROD(), Ids::END_ROD)->properties([
			new ValueFromIntProperty(StateNames::FACING_DIRECTION, ValueMappings::getInstance()->facingEndRod, fn(EndRod $b) => $b->getFacing(), fn(EndRod $b, int $v) => $b->setFacing($v)),
		]));

		
		$reg->mapModel(Model::create(Blocks::FARMLAND(), Ids::FARMLAND)->properties([
			new IntProperty(StateNames::MOISTURIZED_AMOUNT, 0, 7, fn(Farmland $b) => $b->getWetness(), fn(Farmland $b, int $v) => $b->setWetness($v))
		]));
		$reg->mapModel(Model::create(Blocks::FIRE(), Ids::FIRE)->properties([
			new IntProperty(StateNames::AGE, 0, 15, fn(Fire $b) => $b->getAge(), fn(Fire $b, int $v) => $b->setAge($v)),
			...$commonProperties->horizontalConnectionProperties,
			new BoolProperty(StateNames::MINECRAFT_CONNECTION_UP, fn(Fire $b) => $b->isConnectedAt(Facing::UP), fn(Fire $b, bool $v) => $b->setConnectedAt(Facing::UP, $v)),
		]));
		$reg->mapModel(Model::create(Blocks::FLOWER_POT(), Ids::FLOWER_POT)->properties([
			BoolProperty::unused(StateNames::UPDATE_BIT, false)
		]));
		$reg->mapModel(Model::create(Blocks::FROSTED_ICE(), Ids::FROSTED_ICE)->properties([
			new IntProperty(StateNames::AGE, 0, 3, fn(FrostedIce $b) => $b->getAge(), fn(FrostedIce $b, int $v) => $b->setAge($v))
		]));

		
		$reg->mapModel(Model::create(Blocks::GLOWING_ITEM_FRAME(), Ids::GLOW_FRAME)->properties($commonProperties->itemFrameProperties));

		
		$reg->mapModel(Model::create(Blocks::HAY_BALE(), Ids::HAY_BLOCK)->properties([
			IntProperty::unused(StateNames::DEPRECATED, 0),
			$commonProperties->pillarAxis
		]));
		$reg->mapModel(Model::create(Blocks::HOPPER(), Ids::HOPPER)->properties([
			
			new BoolProperty(StateNames::TOGGLE_BIT, fn(PoweredByRedstone $b) => $b->isPowered(), fn(PoweredByRedstone $b, bool $v) => $b->setPowered($v)),
			new ValueFromIntProperty(StateNames::FACING_DIRECTION, ValueMappings::getInstance()->facingExceptUp, fn(Hopper $b) => $b->getFacing(), fn(Hopper $b, int $v) => $b->setFacing($v)),
		]));

		
		$reg->mapModel(Model::create(Blocks::INFESTED_DEEPSLATE(), Ids::INFESTED_DEEPSLATE)->properties([$commonProperties->pillarAxis]));
		$reg->mapModel(Model::create(Blocks::IRON_DOOR(), Ids::IRON_DOOR)->properties($commonProperties->doorProperties));
		$reg->mapModel(Model::create(Blocks::IRON_TRAPDOOR(), Ids::IRON_TRAPDOOR)->properties($commonProperties->trapdoorProperties));
		$reg->mapModel(Model::create(Blocks::ITEM_FRAME(), Ids::FRAME)->properties($commonProperties->itemFrameProperties));

		
		$reg->mapModel(Model::create(Blocks::LADDER(), Ids::LADDER)->properties([$commonProperties->horizontalFacingClassic]));
		$reg->mapModel(Model::create(Blocks::LANTERN(), Ids::LANTERN)->properties([
			new BoolProperty(StateNames::HANGING, fn(Lantern $b) => $b->isHanging(), fn(Lantern $b, bool $v) => $b->setHanging($v))
		]));
		$reg->mapModel(Model::create(Blocks::LECTERN(), Ids::LECTERN)->properties([
			new BoolProperty(StateNames::POWERED_BIT, fn(Lectern $b) => $b->isProducingSignal(), fn(Lectern $b, bool $v) => $b->setProducingSignal($v)),
			$commonProperties->horizontalFacingCardinal,
		]));
		$reg->mapModel(Model::create(Blocks::LEVER(), Ids::LEVER)->properties([
			new ValueFromStringProperty(StateNames::LEVER_DIRECTION, ValueMappings::getInstance()->leverFacing, fn(Lever $b) => $b->getFacing(), fn(Lever $b, LeverFacing $v) => $b->setFacing($v)),
			new BoolProperty(StateNames::OPEN_BIT, fn(Lever $b) => $b->isActivated(), fn(Lever $b, bool $v) => $b->setActivated($v)),
		]));
		$reg->mapModel(Model::create(Blocks::LIT_PUMPKIN(), Ids::LIT_PUMPKIN)->properties([$commonProperties->horizontalFacingCardinal]));
		$reg->mapModel(Model::create(Blocks::LOOM(), Ids::LOOM)->properties([$commonProperties->horizontalFacingSWNE]));

		
		$reg->mapModel(Model::create(Blocks::MUDDY_MANGROVE_ROOTS(), Ids::MUDDY_MANGROVE_ROOTS)->properties([$commonProperties->pillarAxis]));
		$reg->mapModel(Model::create(Blocks::NETHER_WART(), Ids::NETHER_WART)->properties([
			new IntProperty(StateNames::AGE, 0, 3, fn(NetherWartPlant $b) => $b->getAge(), fn(NetherWartPlant $b, int $v) => $b->setAge($v))
		]));
		$reg->mapModel(Model::create(Blocks::NETHER_PORTAL(), Ids::PORTAL)->properties([
			new ValueFromStringProperty(StateNames::PORTAL_AXIS, ValueMappings::getInstance()->portalAxis, fn(NetherPortal $b) => $b->getAxis(), fn(NetherPortal $b, int $v) => $b->setAxis($v))
		]));

		
		$reg->mapModel(Model::create(Blocks::PINK_PETALS(), Ids::PINK_PETALS)->properties([
			
			new IntProperty(StateNames::GROWTH, 0, 7, fn(PinkPetals $b) => $b->getCount(), fn(PinkPetals $b, int $v) => $b->setCount(min($v, PinkPetals::MAX_COUNT)), offset: 1),
			$commonProperties->horizontalFacingCardinal
		]));
		$reg->mapModel(Model::create(Blocks::POWERED_RAIL(), Ids::GOLDEN_RAIL)->properties([
			new BoolProperty(StateNames::RAIL_DATA_BIT, fn(PoweredRail $b) => $b->isPowered(), fn(PoweredRail $b, bool $v) => $b->setPowered($v)), 
			new IntProperty(StateNames::RAIL_DIRECTION, 0, 5, fn(StraightOnlyRail $b) => $b->getShape(), fn(StraightOnlyRail $b, int $v) => $b->setShape($v)) 
		]));
		$reg->mapModel(Model::create(Blocks::PITCHER_PLANT(), Ids::PITCHER_PLANT)->properties([
			new BoolProperty(StateNames::UPPER_BLOCK_BIT, fn(DoublePlant $b) => $b->isTop(), fn(DoublePlant $b, bool $v) => $b->setTop($v)), 
		]));
		$reg->mapModel(Model::create(Blocks::POLISHED_BASALT(), Ids::POLISHED_BASALT)->properties([$commonProperties->pillarAxis]));
		$reg->mapModel(Model::create(Blocks::POLISHED_BLACKSTONE_BUTTON(), Ids::POLISHED_BLACKSTONE_BUTTON)->properties($commonProperties->buttonProperties));
		$reg->mapModel(Model::create(Blocks::POLISHED_BLACKSTONE_PRESSURE_PLATE(), Ids::POLISHED_BLACKSTONE_PRESSURE_PLATE)->properties($commonProperties->simplePressurePlateProperties));
		$reg->mapModel(Model::create(Blocks::PUMPKIN(), Ids::PUMPKIN)->properties([
			
			$commonProperties->dummyCardinalDirection
		]));
		$reg->mapModel(Model::create(Blocks::PURPUR(), Ids::PURPUR_BLOCK)->properties([
			$commonProperties->dummyPillarAxis
		]));
		$reg->mapModel(Model::create(Blocks::PURPUR_PILLAR(), Ids::PURPUR_PILLAR)->properties([$commonProperties->pillarAxis]));

		
		$reg->mapModel(Model::create(Blocks::QUARTZ(), Ids::QUARTZ_BLOCK)->properties([
			$commonProperties->dummyPillarAxis
		]));
		$reg->mapModel(Model::create(Blocks::QUARTZ_PILLAR(), Ids::QUARTZ_PILLAR)->properties([$commonProperties->pillarAxis]));

		
		$reg->mapModel(Model::create(Blocks::RAIL(), Ids::RAIL)->properties([
			new IntProperty(StateNames::RAIL_DIRECTION, 0, 9, fn(Rail $b) => $b->getShape(), fn(Rail $b, int $v) => $b->setShape($v))
		]));
		$redstoneWireConnection = fn(string $stateName, int $facing) => new ValueFromStringProperty(
			$stateName,
			ValueMappings::getInstance()->redstoneWireConnectionType,
			fn(RedstoneWire $b) => $b->getConnection($facing),
			fn(RedstoneWire $b, RedstoneWireConnectionType $v) => $b->setConnection($facing, $v)
		);
		$reg->mapModel(Model::create(Blocks::REDSTONE_WIRE(), Ids::REDSTONE_WIRE)->properties([
			$commonProperties->analogRedstoneSignal,
			$redstoneWireConnection(StateNames::REDSTONE_EAST, Facing::EAST),
			$redstoneWireConnection(StateNames::REDSTONE_NORTH, Facing::NORTH),
			$redstoneWireConnection(StateNames::REDSTONE_SOUTH, Facing::SOUTH),
			$redstoneWireConnection(StateNames::REDSTONE_WEST, Facing::WEST),
		]));
		$reg->mapModel(Model::create(Blocks::RESPAWN_ANCHOR(), Ids::RESPAWN_ANCHOR)->properties([
			new IntProperty(StateNames::RESPAWN_ANCHOR_CHARGE, 0, 4, fn(RespawnAnchor $b) => $b->getCharges(), fn(RespawnAnchor $b, int $v) => $b->setCharges($v))
		]));

		
		$reg->mapModel(Model::create(Blocks::SEA_PICKLE(), Ids::SEA_PICKLE)->properties([
			new IntProperty(StateNames::CLUSTER_COUNT, 0, 3, fn(SeaPickle $b) => $b->getCount(), fn(SeaPickle $b, int $v) => $b->setCount($v), offset: 1),
			new BoolProperty(StateNames::DEAD_BIT, fn(SeaPickle $b) => $b->isUnderwater(), fn(SeaPickle $b, bool $v) => $b->setUnderwater($v), inverted: true)
		]));
		$reg->mapModel(Model::create(Blocks::SMALL_DRIPLEAF(), Ids::SMALL_DRIPLEAF_BLOCK)->properties([
			new BoolProperty(StateNames::UPPER_BLOCK_BIT, fn(SmallDripleaf $b) => $b->isTop(), fn(SmallDripleaf $b, bool $v) => $b->setTop($v)),
			$commonProperties->horizontalFacingCardinal
		]));
		$reg->mapModel(Model::create(Blocks::SMOOTH_QUARTZ(), Ids::SMOOTH_QUARTZ)->properties([
			$commonProperties->dummyPillarAxis
		]));
		$reg->mapModel(Model::create(Blocks::SNOW_LAYER(), Ids::SNOW_LAYER)->properties([
			new DummyProperty(StateNames::COVERED_BIT, false),
			new IntProperty(StateNames::HEIGHT, 0, 7, fn(SnowLayer $b) => $b->getLayers(), fn(SnowLayer $b, int $v) => $b->setLayers($v), offset: 1)
		]));
		$reg->mapModel(Model::create(Blocks::SOUL_CAMPFIRE(), Ids::SOUL_CAMPFIRE)->properties($commonProperties->campfireProperties));
		$reg->mapModel(Model::create(Blocks::SOUL_FIRE(), Ids::SOUL_FIRE)->properties([
			new DummyProperty(StateNames::AGE, 0) 
		]));
		$reg->mapModel(Model::create(Blocks::SOUL_LANTERN(), Ids::SOUL_LANTERN)->properties([
			new BoolProperty(StateNames::HANGING, fn(Lantern $b) => $b->isHanging(), fn(Lantern $b, bool $v) => $b->setHanging($v)) 
		]));
		$reg->mapModel(Model::create(Blocks::STONE_BUTTON(), Ids::STONE_BUTTON)->properties($commonProperties->buttonProperties));
		$reg->mapModel(Model::create(Blocks::STONE_PRESSURE_PLATE(), Ids::STONE_PRESSURE_PLATE)->properties($commonProperties->simplePressurePlateProperties));
		$reg->mapModel(Model::create(Blocks::STONECUTTER(), Ids::STONECUTTER_BLOCK)->properties([
			$commonProperties->horizontalFacingCardinal
		]));
		$reg->mapModel(Model::create(Blocks::SUGARCANE(), Ids::REEDS)->properties([
			new IntProperty(StateNames::AGE, 0, 15, fn(Sugarcane $b) => $b->getAge(), fn(Sugarcane $b, int $v) => $b->setAge($v))
		]));

		
		$reg->mapModel(Model::create(Blocks::TRAPPED_CHEST(), Ids::TRAPPED_CHEST)->properties([
			$commonProperties->horizontalFacingCardinal
		]));
		$reg->mapModel(Model::create(Blocks::TRIPWIRE(), Ids::TRIP_WIRE)->properties([
			new BoolProperty(StateNames::ATTACHED_BIT, fn(Tripwire $b) => $b->isConnected(), fn(Tripwire $b, bool $v) => $b->setConnected($v)),
			new BoolProperty(StateNames::DISARMED_BIT, fn(Tripwire $b) => $b->isDisarmed(), fn(Tripwire $b, bool $v) => $b->setDisarmed($v)),
			new BoolProperty(StateNames::SUSPENDED_BIT, fn(Tripwire $b) => $b->isSuspended(), fn(Tripwire $b, bool $v) => $b->setSuspended($v)),
			new BoolProperty(StateNames::POWERED_BIT, fn(Tripwire $b) => $b->isTriggered(), fn(Tripwire $b, bool $v) => $b->setTriggered($v)),
			...$commonProperties->dummyHorizontalConnectionProperties
		]));
		$reg->mapModel(Model::create(Blocks::TRIPWIRE_HOOK(), Ids::TRIPWIRE_HOOK)->properties([
			new BoolProperty(StateNames::ATTACHED_BIT, fn(TripwireHook $b) => $b->isConnected(), fn(TripwireHook $b, bool $v) => $b->setConnected($v)),
			new BoolProperty(StateNames::POWERED_BIT, fn(TripwireHook $b) => $b->isPowered(), fn(TripwireHook $b, bool $v) => $b->setPowered($v)),
			$commonProperties->horizontalFacingSWNE
		]));

		$reg->mapModel(Model::create(Blocks::TWISTING_VINES(), Ids::TWISTING_VINES)->properties([
			new IntProperty(StateNames::TWISTING_VINES_AGE, 0, 25, fn(NetherVines $b) => $b->getAge(), fn(NetherVines $b, int $v) => $b->setAge($v))
		]));

		
		$reg->mapModel(Model::create(Blocks::WALL_BANNER(), Ids::WALL_BANNER)->properties([$commonProperties->horizontalFacingClassic]));
		$reg->mapModel(Model::create(Blocks::WEEPING_VINES(), Ids::WEEPING_VINES)->properties([
			new IntProperty(StateNames::WEEPING_VINES_AGE, 0, 25, fn(NetherVines $b) => $b->getAge(), fn(NetherVines $b, int $v) => $b->setAge($v))
		]));
		$reg->mapModel(Model::create(Blocks::WEIGHTED_PRESSURE_PLATE_HEAVY(), Ids::HEAVY_WEIGHTED_PRESSURE_PLATE)->properties([$commonProperties->analogRedstoneSignal]));
		$reg->mapModel(Model::create(Blocks::WEIGHTED_PRESSURE_PLATE_LIGHT(), Ids::LIGHT_WEIGHTED_PRESSURE_PLATE)->properties([$commonProperties->analogRedstoneSignal]));
	}

	

	private static function mapAsymmetricSerializer(BlockSerializerDeserializerRegistrar $reg, Model $model) : void{
		$id = $model->getId();
		$properties = $model->getProperties();
		$reg->serializer->map($model->getBlock(), function(Block $block) use ($id, $properties) : Writer{
			$writer = Writer::create($id);
			foreach($properties as $property){
				$property->serialize($block, $writer);
			}
			return $writer;
		});
	}

	

	private static function deserializeAsymmetric(Model $model, Reader $in) : Block{
		$block = clone $model->getBlock();
		foreach($model->getProperties() as $property){
			$property->deserialize($block, $in);
		}
		return $block;
	}

	

	private static function registerSplitMappings(BlockSerializerDeserializerRegistrar $reg, CommonProperties $commonProperties) : void{
		
		$bigDripleafHeadModel = Model::create(Blocks::BIG_DRIPLEAF_HEAD(), Ids::BIG_DRIPLEAF)->properties([
			$commonProperties->horizontalFacingCardinal,
			new ValueFromStringProperty(StateNames::BIG_DRIPLEAF_TILT, ValueMappings::getInstance()->dripleafState, fn(BigDripleafHead $b) => $b->getLeafState(), fn(BigDripleafHead $b, DripleafState $v) => $b->setLeafState($v)),
			new DummyProperty(StateNames::BIG_DRIPLEAF_HEAD, true)
		]);
		$bigDripleafStemModel = Model::create(Blocks::BIG_DRIPLEAF_STEM(), Ids::BIG_DRIPLEAF)->properties([
			$commonProperties->horizontalFacingCardinal,
			new DummyProperty(StateNames::BIG_DRIPLEAF_TILT, StringValues::BIG_DRIPLEAF_TILT_NONE),
			new DummyProperty(StateNames::BIG_DRIPLEAF_HEAD, false)
		]);
		self::mapAsymmetricSerializer($reg, $bigDripleafHeadModel);
		self::mapAsymmetricSerializer($reg, $bigDripleafStemModel);
		$reg->deserializer->map(Ids::BIG_DRIPLEAF, fn(Reader $in) => $in->readBool(StateNames::BIG_DRIPLEAF_HEAD) ?
			self::deserializeAsymmetric($bigDripleafHeadModel, $in) :
			self::deserializeAsymmetric($bigDripleafStemModel, $in)
		);

		$fillLevelProperty = new IntProperty(StateNames::FILL_LEVEL, 1, 6, fn(FillableCauldron $b) => $b->getFillLevel(), fn(FillableCauldron $b, int $v) => $b->setFillLevel($v));

		
		self::mapAsymmetricSerializer($reg, Model::create(Blocks::POTION_CAULDRON(), Ids::CAULDRON)->properties([$fillLevelProperty, new DummyProperty(StateNames::CAULDRON_LIQUID, StringValues::CAULDRON_LIQUID_WATER)]));

		$lavaCauldronModel = Model::create(Blocks::LAVA_CAULDRON(), Ids::CAULDRON)->properties([
			$fillLevelProperty,
			new DummyProperty(StateNames::CAULDRON_LIQUID, StringValues::CAULDRON_LIQUID_LAVA)
		]);
		$waterCauldronModel = Model::create(Blocks::WATER_CAULDRON(), Ids::CAULDRON)->properties([
			$fillLevelProperty,
			new DummyProperty(StateNames::CAULDRON_LIQUID, StringValues::CAULDRON_LIQUID_WATER)
		]);
		$emptyCauldronModel = Model::create(Blocks::CAULDRON(), Ids::CAULDRON)->properties([
			new DummyProperty(StateNames::FILL_LEVEL, 0),
			new DummyProperty(StateNames::CAULDRON_LIQUID, StringValues::CAULDRON_LIQUID_WATER)
		]);
		self::mapAsymmetricSerializer($reg, $lavaCauldronModel);
		self::mapAsymmetricSerializer($reg, $waterCauldronModel);
		self::mapAsymmetricSerializer($reg, $emptyCauldronModel);
		$reg->deserializer->map(Ids::CAULDRON, fn(Reader $in) => $in->readInt(StateNames::FILL_LEVEL) === 0 ?
			self::deserializeAsymmetric($emptyCauldronModel, $in) :
			match ($liquid = $in->readString(StateNames::CAULDRON_LIQUID)) {
				StringValues::CAULDRON_LIQUID_WATER => self::deserializeAsymmetric($waterCauldronModel, $in),
				StringValues::CAULDRON_LIQUID_LAVA => self::deserializeAsymmetric($lavaCauldronModel, $in),
				StringValues::CAULDRON_LIQUID_POWDER_SNOW => throw new UnsupportedBlockStateException("Powder snow is not supported yet"),
				default => throw $in->badValueException(StateNames::CAULDRON_LIQUID, $liquid)
			}
		);

		
		$allSidedMushroomStemModel = Model::create(Blocks::ALL_SIDED_MUSHROOM_STEM(), Ids::MUSHROOM_STEM)->properties([new DummyProperty(StateNames::HUGE_MUSHROOM_BITS, BlockLegacyMetadata::MUSHROOM_BLOCK_ALL_STEM)]);
		$mushroomStemModel = Model::create(Blocks::MUSHROOM_STEM(), Ids::MUSHROOM_STEM)->properties([new DummyProperty(StateNames::HUGE_MUSHROOM_BITS, BlockLegacyMetadata::MUSHROOM_BLOCK_STEM)]);
		self::mapAsymmetricSerializer($reg, $allSidedMushroomStemModel);
		self::mapAsymmetricSerializer($reg, $mushroomStemModel);
		$reg->deserializer->map(Ids::MUSHROOM_STEM, fn(Reader $in) : Block => match ($in->readInt(StateNames::HUGE_MUSHROOM_BITS)) {
			BlockLegacyMetadata::MUSHROOM_BLOCK_ALL_STEM => self::deserializeAsymmetric($allSidedMushroomStemModel, $in),
			BlockLegacyMetadata::MUSHROOM_BLOCK_STEM => self::deserializeAsymmetric($mushroomStemModel, $in),
			default => throw new BlockStateDeserializeException("This state does not exist"),
		});

		
		
		$pitcherCropModel = Model::create(Blocks::PITCHER_CROP(), Ids::PITCHER_CROP)->properties([
			new IntProperty(StateNames::GROWTH, 0, PitcherCrop::MAX_AGE, fn(PitcherCrop $b) => $b->getAge(), fn(PitcherCrop $b, int $v) => $b->setAge($v)),
			new DummyProperty(StateNames::UPPER_BLOCK_BIT, false)
		]);
		$doublePitcherCropAgeOffset = PitcherCrop::MAX_AGE + 1;
		$doublePitcherCropModel = Model::create(Blocks::DOUBLE_PITCHER_CROP(), Ids::PITCHER_CROP)->properties([
			new IntProperty(
				StateNames::GROWTH,
				$doublePitcherCropAgeOffset, 
				7,
				fn(DoublePitcherCrop $b) => $b->getAge(),
				fn(DoublePitcherCrop $b, int $v) => $b->setAge(min($v, DoublePitcherCrop::MAX_AGE)), 
				offset: -$doublePitcherCropAgeOffset
			),
			new BoolProperty(StateNames::UPPER_BLOCK_BIT, fn(DoublePitcherCrop $b) => $b->isTop(), fn(DoublePitcherCrop $b, bool $v) => $b->setTop($v))
		]);
		self::mapAsymmetricSerializer($reg, $pitcherCropModel);
		self::mapAsymmetricSerializer($reg, $doublePitcherCropModel);
		$reg->deserializer->map(Ids::PITCHER_CROP, fn(Reader $in) => $in->readInt(StateNames::GROWTH) <= PitcherCrop::MAX_AGE ?
			($in->readBool(StateNames::UPPER_BLOCK_BIT) ?
				
				Blocks::AIR() :
				self::deserializeAsymmetric($pitcherCropModel, $in)
			) : self::deserializeAsymmetric($doublePitcherCropModel, $in)
		);

		
		
		self::mapAsymmetricSerializer($reg, Model::create(Blocks::OMINOUS_BANNER(), Ids::STANDING_BANNER)->properties([$commonProperties->floorSignLikeRotation]));
		self::mapAsymmetricSerializer($reg, Model::create(Blocks::OMINOUS_WALL_BANNER(), Ids::WALL_BANNER)->properties([$commonProperties->horizontalFacingClassic]));

		foreach([
			Ids::ACACIA_HANGING_SIGN => [Blocks::ACACIA_CEILING_CENTER_HANGING_SIGN(), Blocks::ACACIA_CEILING_EDGES_HANGING_SIGN(), Blocks::ACACIA_WALL_HANGING_SIGN()],
			Ids::BAMBOO_HANGING_SIGN => [Blocks::BAMBOO_CEILING_CENTER_HANGING_SIGN(), Blocks::BAMBOO_CEILING_EDGES_HANGING_SIGN(), Blocks::BAMBOO_WALL_HANGING_SIGN()],
			Ids::BIRCH_HANGING_SIGN => [Blocks::BIRCH_CEILING_CENTER_HANGING_SIGN(), Blocks::BIRCH_CEILING_EDGES_HANGING_SIGN(), Blocks::BIRCH_WALL_HANGING_SIGN()],
			Ids::CHERRY_HANGING_SIGN => [Blocks::CHERRY_CEILING_CENTER_HANGING_SIGN(), Blocks::CHERRY_CEILING_EDGES_HANGING_SIGN(), Blocks::CHERRY_WALL_HANGING_SIGN()],
			Ids::CRIMSON_HANGING_SIGN => [Blocks::CRIMSON_CEILING_CENTER_HANGING_SIGN(), Blocks::CRIMSON_CEILING_EDGES_HANGING_SIGN(), Blocks::CRIMSON_WALL_HANGING_SIGN()],
			Ids::DARK_OAK_HANGING_SIGN => [Blocks::DARK_OAK_CEILING_CENTER_HANGING_SIGN(), Blocks::DARK_OAK_CEILING_EDGES_HANGING_SIGN(), Blocks::DARK_OAK_WALL_HANGING_SIGN()],
			Ids::JUNGLE_HANGING_SIGN => [Blocks::JUNGLE_CEILING_CENTER_HANGING_SIGN(), Blocks::JUNGLE_CEILING_EDGES_HANGING_SIGN(), Blocks::JUNGLE_WALL_HANGING_SIGN()],
			Ids::MANGROVE_HANGING_SIGN => [Blocks::MANGROVE_CEILING_CENTER_HANGING_SIGN(), Blocks::MANGROVE_CEILING_EDGES_HANGING_SIGN(), Blocks::MANGROVE_WALL_HANGING_SIGN()],
			Ids::OAK_HANGING_SIGN => [Blocks::OAK_CEILING_CENTER_HANGING_SIGN(), Blocks::OAK_CEILING_EDGES_HANGING_SIGN(), Blocks::OAK_WALL_HANGING_SIGN()],
			Ids::PALE_OAK_HANGING_SIGN => [Blocks::PALE_OAK_CEILING_CENTER_HANGING_SIGN(), Blocks::PALE_OAK_CEILING_EDGES_HANGING_SIGN(), Blocks::PALE_OAK_WALL_HANGING_SIGN()],
			Ids::SPRUCE_HANGING_SIGN => [Blocks::SPRUCE_CEILING_CENTER_HANGING_SIGN(), Blocks::SPRUCE_CEILING_EDGES_HANGING_SIGN(), Blocks::SPRUCE_WALL_HANGING_SIGN()],
			Ids::WARPED_HANGING_SIGN => [Blocks::WARPED_CEILING_CENTER_HANGING_SIGN(), Blocks::WARPED_CEILING_EDGES_HANGING_SIGN(), Blocks::WARPED_WALL_HANGING_SIGN()],
		] as $id => [$center, $edges, $wall]){
			
			
			
			
			$centerModel = Model::create($center, $id)->properties([
				$commonProperties->floorSignLikeRotation,
				new DummyProperty(StateNames::ATTACHED_BIT, true),
				new DummyProperty(StateNames::HANGING, true),
				new DummyProperty(StateNames::FACING_DIRECTION, 2)
			]);
			$edgesModel = Model::create($edges, $id)->properties([
				new DummyProperty(StateNames::GROUND_SIGN_DIRECTION, 0),
				new DummyProperty(StateNames::ATTACHED_BIT, false),
				new DummyProperty(StateNames::HANGING, true),
				$commonProperties->horizontalFacingClassic,
			]);
			$wallModel = Model::create($wall, $id)->properties([
				new DummyProperty(StateNames::GROUND_SIGN_DIRECTION, 0),
				new DummyProperty(StateNames::ATTACHED_BIT, false),
				new DummyProperty(StateNames::HANGING, false),
				$commonProperties->horizontalFacingClassic
			]);
			self::mapAsymmetricSerializer($reg, $centerModel);
			self::mapAsymmetricSerializer($reg, $edgesModel);
			self::mapAsymmetricSerializer($reg, $wallModel);
			$reg->deserializer->map($id, fn(Reader $in) => $in->readBool(StateNames::HANGING) ?
				($in->readBool(StateNames::ATTACHED_BIT) ?
					self::deserializeAsymmetric($centerModel, $in) :
					self::deserializeAsymmetric($edgesModel, $in)
				) :
				self::deserializeAsymmetric($wallModel, $in));
		}

		
		
		
		$dryPotentSulfurModel = Model::create(Blocks::POTENT_SULFUR(), Ids::POTENT_SULFUR)->properties([
			new DummyProperty(StateNames::POTENT_SULFUR_STATE, StringValues::POTENT_SULFUR_STATE_DRY)
		]);
		$wetPotentSulfurModel = Model::create(Blocks::WET_POTENT_SULFUR(), Ids::POTENT_SULFUR)->properties([
			new DummyProperty(StateNames::POTENT_SULFUR_STATE, StringValues::POTENT_SULFUR_STATE_WET)
		]);
		$continuousPotentSulfurModel = Model::create(Blocks::CONTINUOUS_POTENT_SULFUR(), Ids::POTENT_SULFUR)->properties([
			new DummyProperty(StateNames::POTENT_SULFUR_STATE, StringValues::POTENT_SULFUR_STATE_CONTINUOUS)
		]);
		$cyclingPotentSulfurModel = Model::create(Blocks::CYCLING_POTENT_SULFUR(), Ids::POTENT_SULFUR)->properties([
			new BoolFromStringProperty(StateNames::POTENT_SULFUR_STATE, StringValues::POTENT_SULFUR_STATE_DORMANT, StringValues::POTENT_SULFUR_STATE_ERUPTING, fn(CyclingPotentSulfur $b) => $b->isErupting(), fn(CyclingPotentSulfur $b, bool $v) => $b->setErupting($v))
		]);
		self::mapAsymmetricSerializer($reg, $dryPotentSulfurModel);
		self::mapAsymmetricSerializer($reg, $wetPotentSulfurModel);
		self::mapAsymmetricSerializer($reg, $continuousPotentSulfurModel);
		self::mapAsymmetricSerializer($reg, $cyclingPotentSulfurModel);
		$reg->deserializer->map(Ids::POTENT_SULFUR, fn(Reader $in) => match($state = $in->readString(StateNames::POTENT_SULFUR_STATE)){
				StringValues::POTENT_SULFUR_STATE_DRY => self::deserializeAsymmetric($dryPotentSulfurModel, $in),
				StringValues::POTENT_SULFUR_STATE_WET => self::deserializeAsymmetric($wetPotentSulfurModel, $in),
				StringValues::POTENT_SULFUR_STATE_CONTINUOUS => self::deserializeAsymmetric($continuousPotentSulfurModel, $in),
				default => self::deserializeAsymmetric($cyclingPotentSulfurModel, $in)
			}
		);
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de BoolFromStringProperty (class). */
use pocketmine\data\bedrock\block\BlockStateSerializeException;
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;



final class BoolFromStringProperty implements StringProperty{

	

	public function __construct(
		private string $name,
		private string $falseValue,
		private string $trueValue,
		private \Closure $getter,
		private \Closure $setter
	){}

	public function getName() : string{
		return $this->name;
	}

	public function getPossibleValues() : array{
		return [$this->falseValue, $this->trueValue];
	}

	public function deserialize(object $block, BlockStateReader $in) : void{
		$this->deserializePlain($block, $in->readString($this->name));
	}

	public function deserializePlain(object $block, string $raw) : void{
		$value = match($raw){
			$this->falseValue => false,
			$this->trueValue => true,
			default => throw new BlockStateSerializeException("Invalid value for {$this->name}: $raw"),
		};

		($this->setter)($block, $value);
	}

	public function serialize(object $block, BlockStateWriter $out) : void{
		$out->writeString($this->name, $this->serializePlain($block));
	}

	public function serializePlain(object $block) : string{
		$value = ($this->getter)($block);
		return $value ? $this->trueValue : $this->falseValue;
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de BoolProperty (class). */
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;



final class BoolProperty implements Property{
	

	public function __construct(
		private string $name,
		private \Closure $getter,
		private \Closure $setter,
		private bool $inverted = false 
	){}

	

	public static function unused(string $name, bool $serializedValue) : self{
		return new self($name, fn() => $serializedValue, fn() => null);
	}

	public function getName() : string{ return $this->name; }

	

	public function deserialize(object $block, BlockStateReader $in) : void{
		$raw = $in->readBool($this->name);
		$value = $raw !== $this->inverted;
		($this->setter)($block, $value);
	}

	

	public function serialize(object $block, BlockStateWriter $out) : void{
		$value = ($this->getter)($block);
		$raw = $value !== $this->inverted;
		$out->writeBool($this->name, $raw);
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de CommonProperties (class). */
use pocketmine\block\Button;
use pocketmine\block\Door;
use pocketmine\block\DoublePlant;
use pocketmine\block\FenceGate;
use pocketmine\block\ItemFrame;
use pocketmine\block\Liquid;
use pocketmine\block\SimplePressurePlate;
use pocketmine\block\Slab;
use pocketmine\block\Stair;
use pocketmine\block\Stem;
use pocketmine\block\Torch;
use pocketmine\block\Trapdoor;
use pocketmine\block\utils\Ageable;
use pocketmine\block\utils\AnalogRedstoneSignalEmitter;
use pocketmine\block\utils\AnyFacing;
use pocketmine\block\utils\Colored;
use pocketmine\block\utils\CopperMaterial;
use pocketmine\block\utils\CopperOxidation;
use pocketmine\block\utils\CoralMaterial;
use pocketmine\block\utils\CoralType;
use pocketmine\block\utils\DyeColor;
use pocketmine\block\utils\HorizontalConnectable;
use pocketmine\block\utils\HorizontalFacing;
use pocketmine\block\utils\Lightable;
use pocketmine\block\utils\MultiAnyFacing;
use pocketmine\block\utils\PillarRotation;
use pocketmine\block\utils\SignLikeRotation;
use pocketmine\block\utils\SlabType;
use pocketmine\block\utils\StairShape;
use pocketmine\block\Wall;
use pocketmine\block\Wood;
use pocketmine\data\bedrock\block\BlockLegacyMetadata;
use pocketmine\data\bedrock\block\BlockStateNames as StateNames;
use pocketmine\data\bedrock\block\BlockStateStringValues;
use pocketmine\math\Facing;
use pocketmine\utils\SingletonTrait;

final class CommonProperties{
	use SingletonTrait;

	
	public readonly ValueFromStringProperty $blockFace;
	
	public readonly ValueFromStringProperty $pillarAxis;
	
	public readonly ValueFromStringProperty $torchFacing;

	
	public readonly ValueFromStringProperty $horizontalFacingCardinal;
	
	public readonly ValueFromIntProperty $horizontalFacingSWNE;
	
	public readonly ValueFromIntProperty $horizontalFacingSWNEInverted;
	
	public readonly ValueFromIntProperty $horizontalFacingClassic;

	
	public readonly ValueFromIntProperty $anyFacingClassic;

	
	public readonly ValueSetFromIntProperty $multiFacingFlags;

	
	public readonly IntProperty $floorSignLikeRotation;

	
	public readonly IntProperty $analogRedstoneSignal;

	
	public readonly IntProperty $cropAgeMax7;
	
	public readonly BoolProperty $doublePlantHalf;

	
	public readonly IntProperty $liquidData;

	
	public readonly BoolProperty $lit;

	public readonly DummyProperty $dummyCardinalDirection;
	public readonly DummyProperty $dummyPillarAxis;

	
	public readonly ValueFromStringProperty $dyeColorIdInfix;

	
	public readonly BoolFromStringProperty $litIdInfix;

	
	public readonly BoolFromStringProperty $slabIdInfix;
	
	public readonly BoolFromStringProperty $slabPositionProperty;

	

	public readonly array $coralIdPrefixes;
	

	public readonly array $copperIdPrefixes;

	

	public readonly array $furnaceIdPrefixes;

	

	public readonly array $liquidIdPrefixes;

	

	public readonly array $woodIdPrefixes;

	

	public readonly array $buttonProperties;

	

	public readonly array $campfireProperties;

	

	public readonly array $doorProperties;

	

	public readonly array $fenceGateProperties;

	

	public readonly array $itemFrameProperties;

	

	public readonly array $simplePressurePlateProperties;

	

	public readonly array $stairProperties;

	

	public readonly array $stemProperties;

	

	public readonly array $trapdoorProperties;

	

	public readonly array $wallProperties;

	

	public readonly array $horizontalConnectionProperties;

	

	public readonly array $dummyHorizontalConnectionProperties;

	private function __construct(){
		$vm = ValueMappings::getInstance();

		$hfGet = fn(HorizontalFacing $v) => $v->getFacing();
		$hfSet = fn(HorizontalFacing $v, int $facing) => $v->setFacing($facing);
		$this->horizontalFacingCardinal = new ValueFromStringProperty(StateNames::MINECRAFT_CARDINAL_DIRECTION, $vm->cardinalDirection, $hfGet, $hfSet);

		$this->blockFace = new ValueFromStringProperty(
			StateNames::MINECRAFT_BLOCK_FACE,
			$vm->blockFace,
			fn(AnyFacing $b) => $b->getFacing(),
			fn(AnyFacing $b, int $v) => $b->setFacing($v)
		);

		$this->pillarAxis = new ValueFromStringProperty(
			StateNames::PILLAR_AXIS,
			$vm->pillarAxis,
			fn(PillarRotation $b) => $b->getAxis(),
			fn(PillarRotation $b, int $v) => $b->setAxis($v)
		);

		$this->torchFacing = new ValueFromStringProperty(
			StateNames::TORCH_FACING_DIRECTION,
			$vm->torchFacing,
			fn(Torch $b) => $b->getFacing(),
			fn(Torch $b, int $v) => $b->setFacing($v)
		);

		$this->horizontalFacingSWNE = new ValueFromIntProperty(StateNames::DIRECTION, $vm->horizontalFacingSWNE, $hfGet, $hfSet);
		$this->horizontalFacingSWNEInverted = new ValueFromIntProperty(StateNames::DIRECTION, $vm->horizontalFacingSWNEInverted, $hfGet, $hfSet);
		$this->horizontalFacingClassic = new ValueFromIntProperty(StateNames::FACING_DIRECTION, $vm->horizontalFacingClassic, $hfGet, $hfSet);

		$this->anyFacingClassic = new ValueFromIntProperty(
			StateNames::FACING_DIRECTION,
			$vm->facing,
			fn(AnyFacing $b) => $b->getFacing(),
			fn(AnyFacing $b, int $v) => $b->setFacing($v)
		);

		$this->multiFacingFlags = new ValueSetFromIntProperty(
			StateNames::MULTI_FACE_DIRECTION_BITS,
			IntFromRawStateMap::int([
				Facing::DOWN => BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_DOWN,
				Facing::UP => BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_UP,
				Facing::NORTH => BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_NORTH,
				Facing::SOUTH => BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_SOUTH,
				Facing::WEST => BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_WEST,
				Facing::EAST => BlockLegacyMetadata::MULTI_FACE_DIRECTION_FLAG_EAST
			]),
			fn(MultiAnyFacing $b) => $b->getFaces(),
			fn(MultiAnyFacing $b, array $v) => $b->setFaces($v)
		);

		$this->floorSignLikeRotation = new IntProperty(StateNames::GROUND_SIGN_DIRECTION, 0, 15, fn(SignLikeRotation $b) => $b->getRotation(), fn(SignLikeRotation $b, int $v) => $b->setRotation($v));

		$this->analogRedstoneSignal = new IntProperty(StateNames::REDSTONE_SIGNAL, 0, 15, fn(AnalogRedstoneSignalEmitter $b) => $b->getOutputSignalStrength(), fn(AnalogRedstoneSignalEmitter $b, int $v) => $b->setOutputSignalStrength($v));

		$this->cropAgeMax7 = new IntProperty(StateNames::GROWTH, 0, 7, fn(Ageable $b) => $b->getAge(), fn(Ageable $b, int $v) => $b->setAge($v));
		$this->doublePlantHalf = new BoolProperty(StateNames::UPPER_BLOCK_BIT, fn(DoublePlant $b) => $b->isTop(), fn(DoublePlant $b, bool $v) => $b->setTop($v));

		$fallingFlag = BlockLegacyMetadata::LIQUID_FALLING_FLAG;
		$this->liquidData = new IntProperty(
			StateNames::LIQUID_DEPTH,
			0,
			15,
			fn(Liquid $b) => $b->getDecay() | ($b->isFalling() ? $fallingFlag : 0),
			fn(Liquid $b, int $v) => $b->setDecay($v & ~$fallingFlag)->setFalling(($v & $fallingFlag) !== 0)
		);

		$this->lit = new BoolProperty(StateNames::LIT, fn(Lightable $b) => $b->isLit(), fn(Lightable $b, bool $v) => $b->setLit($v));

		$this->dummyCardinalDirection = new DummyProperty(StateNames::MINECRAFT_CARDINAL_DIRECTION, BlockStateStringValues::MINECRAFT_CARDINAL_DIRECTION_SOUTH);
		$this->dummyPillarAxis = new DummyProperty(StateNames::PILLAR_AXIS, BlockStateStringValues::PILLAR_AXIS_Y);

		$this->dyeColorIdInfix = new ValueFromStringProperty("color", $vm->dyeColor, fn(Colored $b) => $b->getColor(), fn(Colored $b, DyeColor $v) => $b->setColor($v));
		$this->litIdInfix = new BoolFromStringProperty("lit", "", "lit_", fn(Lightable $b) => $b->isLit(), fn(Lightable $b, bool $v) => $b->setLit($v));

		$this->slabIdInfix = new BoolFromStringProperty(
			"double",
			"",
			"double_",
			fn(Slab $b) => $b->getSlabType() === SlabType::DOUBLE,

			
			
			
			
			fn(Slab $b, bool $v) => $b->setSlabType($v ? SlabType::DOUBLE : SlabType::BOTTOM)
		);
		$this->slabPositionProperty = new BoolFromStringProperty(
			StateNames::MINECRAFT_VERTICAL_HALF,
			BlockStateStringValues::MINECRAFT_VERTICAL_HALF_BOTTOM,
			BlockStateStringValues::MINECRAFT_VERTICAL_HALF_TOP,
			fn(Slab $b) => $b->getSlabType() === SlabType::TOP,

			
			fn(Slab $b, bool $v) => $b->getSlabType() !== SlabType::DOUBLE ? $b->setSlabType($v ? SlabType::TOP : SlabType::BOTTOM) : null
		);

		$this->coralIdPrefixes = [
			"minecraft:",
			new BoolFromStringProperty("dead", "", "dead_", fn(CoralMaterial $b) => $b->isDead(), fn(CoralMaterial $b, bool $v) => $b->setDead($v)),
			new ValueFromStringProperty("type", EnumFromRawStateMap::string(CoralType::class, fn(CoralType $case) => match ($case) {
				CoralType::BRAIN => "brain",
				CoralType::BUBBLE => "bubble",
				CoralType::FIRE => "fire",
				CoralType::HORN => "horn",
				CoralType::TUBE => "tube"
			}), fn(CoralMaterial $b) => $b->getCoralType(), fn(CoralMaterial $b, CoralType $v) => $b->setCoralType($v)),
		];
		$this->copperIdPrefixes = [
			"minecraft:",
			new BoolFromStringProperty("waxed", "", "waxed_", fn(CopperMaterial $b) => $b->isWaxed(), fn(CopperMaterial $b, bool $v) => $b->setWaxed($v)),
			new ValueFromStringProperty("oxidation", EnumFromRawStateMap::string(CopperOxidation::class, fn(CopperOxidation $case) => match ($case) {
				CopperOxidation::NONE => "",
				CopperOxidation::EXPOSED => "exposed_",
				CopperOxidation::WEATHERED => "weathered_",
				CopperOxidation::OXIDIZED => "oxidized_",
			}), fn(CopperMaterial $b) => $b->getOxidation(), fn(CopperMaterial $b, CopperOxidation $v) => $b->setOxidation($v))
		];

		$this->furnaceIdPrefixes = ["minecraft:", $this->litIdInfix];

		$this->liquidIdPrefixes = [
			"minecraft:",
			new BoolFromStringProperty("still", "flowing_", "", fn(Liquid $b) => $b->isStill(), fn(Liquid $b, bool $v) => $b->setStill($v))
		];

		$this->woodIdPrefixes = [
			"minecraft:",
			new BoolFromStringProperty("stripped", "", "stripped_", fn(Wood $b) => $b->isStripped(), fn(Wood $b, bool $v) => $b->setStripped($v)),
		];

		$this->buttonProperties = [
			$this->anyFacingClassic,
			new BoolProperty(StateNames::BUTTON_PRESSED_BIT, fn(Button $b) => $b->isPressed(), fn(Button $b, bool $v) => $b->setPressed($v)),
		];

		$this->campfireProperties = [
			$this->horizontalFacingCardinal,
			new BoolProperty(StateNames::EXTINGUISHED, fn(Lightable $b) => $b->isLit(), fn(Lightable $b, bool $v) => $b->setLit($v), inverted: true),
		];

		
		$this->doorProperties = [
			new BoolProperty(StateNames::UPPER_BLOCK_BIT, fn(Door $b) => $b->isTop(), fn(Door $b, bool $v) => $b->setTop($v)),
			new BoolProperty(StateNames::DOOR_HINGE_BIT, fn(Door $b) => $b->isHingeRight(), fn(Door $b, bool $v) => $b->setHingeRight($v)),
			new BoolProperty(StateNames::OPEN_BIT, fn(Door $b) => $b->isOpen(), fn(Door $b, bool $v) => $b->setOpen($v)),
			new ValueFromStringProperty(
				StateNames::MINECRAFT_CARDINAL_DIRECTION,
				IntFromRawStateMap::string([
					
					Facing::NORTH => BlockStateStringValues::MINECRAFT_CARDINAL_DIRECTION_EAST,
					Facing::EAST => BlockStateStringValues::MINECRAFT_CARDINAL_DIRECTION_SOUTH,
					Facing::SOUTH => BlockStateStringValues::MINECRAFT_CARDINAL_DIRECTION_WEST,
					Facing::WEST => BlockStateStringValues::MINECRAFT_CARDINAL_DIRECTION_NORTH
				]),
				fn(HorizontalFacing $b) => $b->getFacing(),
				fn(HorizontalFacing $b, int $v) => $b->setFacing($v)
			)
		];

		$this->fenceGateProperties = [
			new BoolProperty(StateNames::IN_WALL_BIT, fn(FenceGate $b) => $b->isInWall(), fn(FenceGate $b, bool $v) => $b->setInWall($v)),
			new BoolProperty(StateNames::OPEN_BIT, fn(FenceGate $b) => $b->isOpen(), fn(FenceGate $b, bool $v) => $b->setOpen($v)),
			$this->horizontalFacingCardinal,
		];

		$this->itemFrameProperties = [
			new DummyProperty(StateNames::ITEM_FRAME_PHOTO_BIT, false), 
			new BoolProperty(StateNames::ITEM_FRAME_MAP_BIT, fn(ItemFrame $b) => $b->hasMap(), fn(ItemFrame $b, bool $v) => $b->setHasMap($v)),
			$this->anyFacingClassic
		];

		$this->simplePressurePlateProperties = [
			
			
			new IntProperty(
				StateNames::REDSTONE_SIGNAL,
				0,
				15,
				fn(SimplePressurePlate $b) => $b->isPressed() ? 15 : 0,
				fn(SimplePressurePlate $b, int $v) => $b->setPressed($v !== 0)
			)
		];

		$this->stairProperties = [
			new ValueFromStringProperty(StateNames::MINECRAFT_CORNER, $vm->stairCorner, fn(Stair $b) => $b->getShape(), fn(Stair $b, StairShape $v) => $b->setShape($v)),
			new BoolProperty(StateNames::UPSIDE_DOWN_BIT, fn(Stair $b) => $b->isUpsideDown(), fn(Stair $b, bool $v) => $b->setUpsideDown($v)),
			new ValueFromIntProperty(StateNames::WEIRDO_DIRECTION, $vm->horizontalFacing5Minus, $hfGet, $hfSet),
		];

		$connectionProperty = static fn(string $stateName, int $facing) : BoolProperty => new BoolProperty(
			$stateName,
			static fn(HorizontalConnectable $b) => $b->isConnectedAt($facing),
			static fn(HorizontalConnectable $b, bool $connected) => $b->setConnectedAt($facing, $connected)
		);
		$this->horizontalConnectionProperties = [
			$connectionProperty(StateNames::MINECRAFT_CONNECTION_EAST, Facing::EAST),
			$connectionProperty(StateNames::MINECRAFT_CONNECTION_NORTH, Facing::NORTH),
			$connectionProperty(StateNames::MINECRAFT_CONNECTION_SOUTH, Facing::SOUTH),
			$connectionProperty(StateNames::MINECRAFT_CONNECTION_WEST, Facing::WEST),
		];
		$this->dummyHorizontalConnectionProperties = [
			new DummyProperty(StateNames::MINECRAFT_CONNECTION_EAST, false),
			new DummyProperty(StateNames::MINECRAFT_CONNECTION_NORTH, false),
			new DummyProperty(StateNames::MINECRAFT_CONNECTION_SOUTH, false),
			new DummyProperty(StateNames::MINECRAFT_CONNECTION_WEST, false),
		];

		$this->stemProperties = [
			new ValueFromIntProperty(StateNames::FACING_DIRECTION, $vm->facingStem, fn(Stem $b) => $b->getFacing(), fn(Stem $b, int $v) => $b->setFacing($v)),
			$this->cropAgeMax7
		];

		$this->trapdoorProperties = [
			
			new ValueFromIntProperty(StateNames::DIRECTION, $vm->horizontalFacing5Minus, $hfGet, $hfSet),

			new BoolProperty(StateNames::UPSIDE_DOWN_BIT, fn(Trapdoor $b) => $b->isTop(), fn(Trapdoor $b, bool $v) => $b->setTop($v)),
			new BoolProperty(StateNames::OPEN_BIT, fn(Trapdoor $b) => $b->isOpen(), fn(Trapdoor $b, bool $v) => $b->setOpen($v)),
		];

		$wallProperties = [
			new BoolProperty(StateNames::WALL_POST_BIT, fn(Wall $b) => $b->isPost(), fn(Wall $b, bool $v) => $b->setPost($v)),
		];
		foreach([
			Facing::NORTH => StateNames::WALL_CONNECTION_TYPE_NORTH,
			Facing::SOUTH => StateNames::WALL_CONNECTION_TYPE_SOUTH,
			Facing::WEST => StateNames::WALL_CONNECTION_TYPE_WEST,
			Facing::EAST => StateNames::WALL_CONNECTION_TYPE_EAST
		] as $facing => $stateName){
			$wallProperties[] = new ValueFromStringProperty(
				$stateName,
				EnumFromRawStateMap::string(WallConnectionTypeShim::class, fn(WallConnectionTypeShim $case) => $case->getValue()),
				fn(Wall $b) => WallConnectionTypeShim::serialize($b->getConnection($facing)),
				fn(Wall $b, WallConnectionTypeShim $v) => $b->setConnection($facing, $v->deserialize())
			);
		}
		$this->wallProperties = $wallProperties;
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de DummyProperty (class). */
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;
use function is_bool;
use function is_int;
use function is_string;



final class DummyProperty implements Property{
	public function __construct(
		private string $name,
		private bool|int|string $value
	){}

	public function getName() : string{
		return $this->name;
	}

	public function deserialize(object $block, BlockStateReader $in) : void{
		$in->ignored($this->name);
	}

	public function serialize(object $block, BlockStateWriter $out) : void{
		if(is_bool($this->value)){
			$out->writeBool($this->name, $this->value);
		}elseif(is_int($this->value)){
			$out->writeInt($this->name, $this->value);
		}elseif(is_string($this->value)){
			$out->writeString($this->name, $this->value);
		}else{
			throw new \Error();
		}
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de EnumFromRawStateMap (class). */
use function spl_object_id;



class EnumFromRawStateMap implements StateMap{
	

	private array $enumToValue = [];

	

	private array $valueToEnum = [];

	

	public function __construct(
		string $class,
		\Closure $mapper,
		?\Closure $aliasMapper = null
	){
		foreach($class::cases() as $case){
			$int = $mapper($case);
			$this->valueToEnum[$int] = $case;
			$this->enumToValue[spl_object_id($case)] = $int;

			if($aliasMapper !== null){
				$aliases = $aliasMapper($case);
				foreach($aliases as $alias){
					$this->valueToEnum[$alias] = $case;
				}
			}
		}
	}

	

	public static function string(string $class, \Closure $mapper, ?\Closure $aliasMapper = null) : self{ return new self($class, $mapper, $aliasMapper); }

	

	public static function int(string $class, \Closure $mapper, ?\Closure $aliasMapper = null) : self{ return new self($class, $mapper, $aliasMapper); }

	public function getRawToValueMap() : array{
		return $this->valueToEnum;
	}

	public function valueToRaw(mixed $value) : int|string{
		return $this->enumToValue[spl_object_id($value)];
	}

	public function rawToValue(int|string $raw) : ?\UnitEnum{
		return $this->valueToEnum[$raw] ?? null;
	}

	public function printableValue(mixed $value) : string{
		return $value::class . "::" . $value->name;
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de FlattenedCaveVinesVariant (enum). */
enum FlattenedCaveVinesVariant : string{
	case NO_BERRIES = "";
	case HEAD_WITH_BERRIES = "_head_with_berries";
	case BODY_WITH_BERRIES = "_body_with_berries";
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de IntFromRawStateMap (class). */
use function array_flip;
use function is_array;



class IntFromRawStateMap implements StateMap{

	

	private array $deserializeMap;

	

	public function __construct(
		private array $serializeMap,
		array $deserializeAliases = []
	){
		$this->deserializeMap = array_flip($this->serializeMap);
		foreach($deserializeAliases as $pmValue => $mcValues){
			if(!is_array($mcValues)){
				$this->deserializeMap[$mcValues] = $pmValue;
			}else{
				foreach($mcValues as $mcValue){
					$this->deserializeMap[$mcValue] = $pmValue;
				}
			}
		}
	}

	

	public static function int(array $serializeMap, array $deserializeAliases = []) : self{ return new self($serializeMap, $deserializeAliases); }

	

	public static function string(array $serializeMap, array $deserializeAliases = []) : self{ return new self($serializeMap, $deserializeAliases); }

	public function getRawToValueMap() : array{
		return $this->deserializeMap;
	}

	public function valueToRaw(mixed $value) : int|string{
		return $this->serializeMap[$value];
	}

	public function rawToValue(int|string $raw) : mixed{
		return $this->deserializeMap[$raw] ?? null;
	}

	public function printableValue(mixed $value) : string{
		return "$value";
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de IntProperty (class). */
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;
use pocketmine\utils\Limits;



final class IntProperty implements Property{
	

	public function __construct(
		private string $name,
		private int $min,
		private int $max,
		private \Closure $getter,
		private \Closure $setter,
		private int $offset = 0
	){
		if($min > $max){
			throw new \InvalidArgumentException("Min value cannot be greater than max value");
		}
	}

	public function getName() : string{ return $this->name; }

	

	public static function unused(string $name, int $serializedValue) : self{
		return new self($name, Limits::INT32_MIN, Limits::INT32_MAX, fn() => $serializedValue, fn() => null);
	}

	public function deserialize(object $block, BlockStateReader $in) : void{
		$value = $in->readBoundedInt($this->name, $this->min, $this->max);
		($this->setter)($block, $value + $this->offset);
	}

	public function serialize(object $block, BlockStateWriter $out) : void{
		$value = ($this->getter)($block);
		$out->writeInt($this->name, $value - $this->offset);
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de ValueFromIntProperty (class). */
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;
use function array_keys;



final class ValueFromIntProperty implements Property{

	

	public function __construct(
		private string $name,
		private StateMap $map,
		private \Closure $getter,
		private \Closure $setter
	){}

	public function getName() : string{ return $this->name; }

	

	public function getPossibleValues() : array{
		return array_keys($this->map->getRawToValueMap());
	}

	public function deserialize(object $block, BlockStateReader $in) : void{
		$raw = $in->readInt($this->name);
		$value = $this->map->rawToValue($raw);

		if($value === null){
			throw $in->badValueException($this->name, (string) $raw);
		}
		($this->setter)($block, $value);
	}

	public function serialize(object $block, BlockStateWriter $out) : void{
		$value = ($this->getter)($block);
		$raw = $this->map->valueToRaw($value);

		$out->writeInt($this->name, $raw);
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de ValueFromStringProperty (class). */
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;
use function array_keys;
use function array_map;
use function strval;



final class ValueFromStringProperty implements StringProperty{

	

	public function __construct(
		private string $name,
		private StateMap $map,
		private \Closure $getter,
		private \Closure $setter
	){}

	public function getName() : string{ return $this->name; }

	

	public function getPossibleValues() : array{
		
		return array_map(strval(...), array_keys($this->map->getRawToValueMap()));
	}

	public function deserialize(object $block, BlockStateReader $in) : void{
		$this->deserializePlain($block, $in->readString($this->name));
	}

	public function deserializePlain(object $block, string $raw) : void{
		
		$value = $this->map->rawToValue($raw) ?? throw new BlockStateDeserializeException("Property \"$this->name\" has invalid value \"$raw\"");
		($this->setter)($block, $value);
	}

	public function serialize(object $block, BlockStateWriter $out) : void{
		$out->writeString($this->name, $this->serializePlain($block));
	}

	public function serializePlain(object $block) : string{
		$value = ($this->getter)($block);
		return $this->map->valueToRaw($value);
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de ValueMappings (class). */
use pocketmine\block\Bamboo;
use pocketmine\block\utils\BellAttachmentType;
use pocketmine\block\utils\DirtType;
use pocketmine\block\utils\DripleafState;
use pocketmine\block\utils\DyeColor;
use pocketmine\block\utils\FroglightType;
use pocketmine\block\utils\LeverFacing;
use pocketmine\block\utils\MobHeadType;
use pocketmine\block\utils\MushroomBlockType;
use pocketmine\block\utils\RedstoneWireConnectionType;
use pocketmine\block\utils\StairShape;
use pocketmine\data\bedrock\block\BlockLegacyMetadata as LegacyMeta;
use pocketmine\data\bedrock\block\BlockStateStringValues as StringValues;
use pocketmine\data\bedrock\block\BlockTypeNames as Ids;
use pocketmine\math\Axis;
use pocketmine\math\Facing;
use pocketmine\utils\SingletonTrait;

final class ValueMappings{
	use SingletonTrait; 

	
	public readonly EnumFromRawStateMap $dyeColor;
	
	public readonly EnumFromRawStateMap $dyeColorWithSilver;
	
	public readonly EnumFromRawStateMap $mobHeadType;
	
	public readonly EnumFromRawStateMap $froglightType;
	
	public readonly EnumFromRawStateMap $dirtType;

	
	public readonly EnumFromRawStateMap $dripleafState;
	
	public readonly EnumFromRawStateMap $bellAttachmentType;
	
	public readonly EnumFromRawStateMap $leverFacing;
	
	public readonly EnumFromRawStateMap $stairCorner;
	
	public readonly EnumFromRawStateMap $redstoneWireConnectionType;

	
	public readonly EnumFromRawStateMap $mushroomBlockType;

	
	public readonly IntFromRawStateMap $cardinalDirection;
	
	public readonly IntFromRawStateMap $blockFace;
	
	public readonly IntFromRawStateMap $pillarAxis;
	
	public readonly IntFromRawStateMap $torchFacing;
	
	public readonly IntFromRawStateMap $portalAxis;
	
	public readonly IntFromRawStateMap $bambooLeafSize;

	
	public readonly IntFromRawStateMap $horizontalFacing5Minus;
	
	public readonly IntFromRawStateMap $horizontalFacingSWNE;
	
	public readonly IntFromRawStateMap $horizontalFacingSWNEInverted;
	
	public readonly IntFromRawStateMap $horizontalFacingCoral;
	
	public readonly IntFromRawStateMap $horizontalFacingClassic;
	
	public readonly IntFromRawStateMap $facing;
	
	public readonly IntFromRawStateMap $facingEndRod;
	
	public readonly IntFromRawStateMap $coralAxis;

	
	public readonly IntFromRawStateMap $facingExceptDown;
	
	public readonly IntFromRawStateMap $facingExceptUp;
	
	public readonly IntFromRawStateMap $facingStem;

	public function __construct(){
		
		$this->dyeColor = EnumFromRawStateMap::string(DyeColor::class, fn(DyeColor $case) => match ($case) {
			DyeColor::BLACK => "black",
			DyeColor::BLUE => "blue",
			DyeColor::BROWN => "brown",
			DyeColor::CYAN => "cyan",
			DyeColor::GRAY => "gray",
			DyeColor::GREEN => "green",
			DyeColor::LIGHT_BLUE => "light_blue",
			DyeColor::LIGHT_GRAY => "light_gray",
			DyeColor::LIME => "lime",
			DyeColor::MAGENTA => "magenta",
			DyeColor::ORANGE => "orange",
			DyeColor::PINK => "pink",
			DyeColor::PURPLE => "purple",
			DyeColor::RED => "red",
			DyeColor::WHITE => "white",
			DyeColor::YELLOW => "yellow"
		});
		$this->dyeColorWithSilver = EnumFromRawStateMap::string(DyeColor::class, fn(DyeColor $case) => match ($case) {
			DyeColor::LIGHT_GRAY => "silver",
			default => $this->dyeColor->valueToRaw($case)
		});

		$this->mobHeadType = EnumFromRawStateMap::string(MobHeadType::class, fn(MobHeadType $case) => match ($case) {
			MobHeadType::CREEPER => Ids::CREEPER_HEAD,
			MobHeadType::DRAGON => Ids::DRAGON_HEAD,
			MobHeadType::PIGLIN => Ids::PIGLIN_HEAD,
			MobHeadType::PLAYER => Ids::PLAYER_HEAD,
			MobHeadType::SKELETON => Ids::SKELETON_SKULL,
			MobHeadType::WITHER_SKELETON => Ids::WITHER_SKELETON_SKULL,
			MobHeadType::ZOMBIE => Ids::ZOMBIE_HEAD
		});
		$this->froglightType = EnumFromRawStateMap::string(FroglightType::class, fn(FroglightType $case) => match ($case) {
			FroglightType::OCHRE => Ids::OCHRE_FROGLIGHT,
			FroglightType::PEARLESCENT => Ids::PEARLESCENT_FROGLIGHT,
			FroglightType::VERDANT => Ids::VERDANT_FROGLIGHT,
		});
		$this->dirtType = EnumFromRawStateMap::string(DirtType::class, fn(DirtType $case) => match ($case) {
			DirtType::NORMAL => Ids::DIRT,
			DirtType::COARSE => Ids::COARSE_DIRT,
			DirtType::ROOTED => Ids::DIRT_WITH_ROOTS,
		});

		
		$this->dripleafState = EnumFromRawStateMap::string(DripleafState::class, fn(DripleafState $case) => match ($case) {
			DripleafState::STABLE => StringValues::BIG_DRIPLEAF_TILT_NONE,
			DripleafState::UNSTABLE => StringValues::BIG_DRIPLEAF_TILT_UNSTABLE,
			DripleafState::PARTIAL_TILT => StringValues::BIG_DRIPLEAF_TILT_PARTIAL_TILT,
			DripleafState::FULL_TILT => StringValues::BIG_DRIPLEAF_TILT_FULL_TILT
		});
		$this->bellAttachmentType = EnumFromRawStateMap::string(BellAttachmentType::class, fn(BellAttachmentType $case) => match ($case) {
			BellAttachmentType::FLOOR => StringValues::ATTACHMENT_STANDING,
			BellAttachmentType::CEILING => StringValues::ATTACHMENT_HANGING,
			BellAttachmentType::ONE_WALL => StringValues::ATTACHMENT_SIDE,
			BellAttachmentType::TWO_WALLS => StringValues::ATTACHMENT_MULTIPLE,
		});
		$this->leverFacing = EnumFromRawStateMap::string(LeverFacing::class, fn(LeverFacing $case) => match ($case) {
			LeverFacing::DOWN_AXIS_Z => StringValues::LEVER_DIRECTION_DOWN_NORTH_SOUTH,
			LeverFacing::DOWN_AXIS_X => StringValues::LEVER_DIRECTION_DOWN_EAST_WEST,
			LeverFacing::UP_AXIS_Z => StringValues::LEVER_DIRECTION_UP_NORTH_SOUTH,
			LeverFacing::UP_AXIS_X => StringValues::LEVER_DIRECTION_UP_EAST_WEST,
			LeverFacing::NORTH => StringValues::LEVER_DIRECTION_NORTH,
			LeverFacing::SOUTH => StringValues::LEVER_DIRECTION_SOUTH,
			LeverFacing::WEST => StringValues::LEVER_DIRECTION_WEST,
			LeverFacing::EAST => StringValues::LEVER_DIRECTION_EAST
		});
		$this->stairCorner = EnumFromRawStateMap::string(StairShape::class, fn(StairShape $case) => match($case){
			StairShape::STRAIGHT => StringValues::MINECRAFT_CORNER_NONE,
			StairShape::INNER_LEFT => StringValues::MINECRAFT_CORNER_INNER_LEFT,
			StairShape::INNER_RIGHT => StringValues::MINECRAFT_CORNER_INNER_RIGHT,
			StairShape::OUTER_LEFT => StringValues::MINECRAFT_CORNER_OUTER_LEFT,
			StairShape::OUTER_RIGHT => StringValues::MINECRAFT_CORNER_OUTER_RIGHT,
		});
		$this->redstoneWireConnectionType = EnumFromRawStateMap::string(RedstoneWireConnectionType::class, fn(RedstoneWireConnectionType $case) => match($case){
			RedstoneWireConnectionType::NONE => StringValues::REDSTONE_EAST_NONE,
			RedstoneWireConnectionType::SIDE => StringValues::REDSTONE_EAST_SIDE,
			RedstoneWireConnectionType::UP => StringValues::REDSTONE_EAST_UP,
		});

		$this->mushroomBlockType = EnumFromRawStateMap::int(
			MushroomBlockType::class,
			fn(MushroomBlockType $case) => match ($case) {
				MushroomBlockType::PORES => LegacyMeta::MUSHROOM_BLOCK_ALL_PORES,
				MushroomBlockType::CAP_NORTHWEST => LegacyMeta::MUSHROOM_BLOCK_CAP_NORTHWEST_CORNER,
				MushroomBlockType::CAP_NORTH => LegacyMeta::MUSHROOM_BLOCK_CAP_NORTH_SIDE,
				MushroomBlockType::CAP_NORTHEAST => LegacyMeta::MUSHROOM_BLOCK_CAP_NORTHEAST_CORNER,
				MushroomBlockType::CAP_WEST => LegacyMeta::MUSHROOM_BLOCK_CAP_WEST_SIDE,
				MushroomBlockType::CAP_MIDDLE => LegacyMeta::MUSHROOM_BLOCK_CAP_TOP_ONLY,
				MushroomBlockType::CAP_EAST => LegacyMeta::MUSHROOM_BLOCK_CAP_EAST_SIDE,
				MushroomBlockType::CAP_SOUTHWEST => LegacyMeta::MUSHROOM_BLOCK_CAP_SOUTHWEST_CORNER,
				MushroomBlockType::CAP_SOUTH => LegacyMeta::MUSHROOM_BLOCK_CAP_SOUTH_SIDE,
				MushroomBlockType::CAP_SOUTHEAST => LegacyMeta::MUSHROOM_BLOCK_CAP_SOUTHEAST_CORNER,
				MushroomBlockType::ALL_CAP => LegacyMeta::MUSHROOM_BLOCK_ALL_CAP,
			},
			fn(MushroomBlockType $case) => match ($case) {
				MushroomBlockType::ALL_CAP => [11, 12, 13],
				default => []
			}
		);

		$this->cardinalDirection = IntFromRawStateMap::string([
			Facing::NORTH => StringValues::MINECRAFT_CARDINAL_DIRECTION_NORTH,
			Facing::SOUTH => StringValues::MINECRAFT_CARDINAL_DIRECTION_SOUTH,
			Facing::WEST => StringValues::MINECRAFT_CARDINAL_DIRECTION_WEST,
			Facing::EAST => StringValues::MINECRAFT_CARDINAL_DIRECTION_EAST,
		]);
		$this->blockFace = IntFromRawStateMap::string([
			Facing::DOWN => StringValues::MINECRAFT_BLOCK_FACE_DOWN,
			Facing::UP => StringValues::MINECRAFT_BLOCK_FACE_UP,
			Facing::NORTH => StringValues::MINECRAFT_BLOCK_FACE_NORTH,
			Facing::SOUTH => StringValues::MINECRAFT_BLOCK_FACE_SOUTH,
			Facing::WEST => StringValues::MINECRAFT_BLOCK_FACE_WEST,
			Facing::EAST => StringValues::MINECRAFT_BLOCK_FACE_EAST,
		]);
		$this->pillarAxis = IntFromRawStateMap::string([
			Axis::X => StringValues::PILLAR_AXIS_X,
			Axis::Y => StringValues::PILLAR_AXIS_Y,
			Axis::Z => StringValues::PILLAR_AXIS_Z
		]);
		$this->torchFacing = IntFromRawStateMap::string([
			
			Facing::WEST => StringValues::TORCH_FACING_DIRECTION_EAST,
			Facing::SOUTH => StringValues::TORCH_FACING_DIRECTION_NORTH,
			Facing::NORTH => StringValues::TORCH_FACING_DIRECTION_SOUTH,
			Facing::UP => StringValues::TORCH_FACING_DIRECTION_TOP,
			Facing::EAST => StringValues::TORCH_FACING_DIRECTION_WEST,
		], deserializeAliases: [
			Facing::UP => StringValues::TORCH_FACING_DIRECTION_UNKNOWN 
		]);
		$this->portalAxis = IntFromRawStateMap::string([
			Axis::X => StringValues::PORTAL_AXIS_X,
			Axis::Z => StringValues::PORTAL_AXIS_Z,
		], deserializeAliases: [
			Axis::X => StringValues::PORTAL_AXIS_UNKNOWN,
		]);
		$this->bambooLeafSize = IntFromRawStateMap::string([
			Bamboo::NO_LEAVES => StringValues::BAMBOO_LEAF_SIZE_NO_LEAVES,
			Bamboo::SMALL_LEAVES => StringValues::BAMBOO_LEAF_SIZE_SMALL_LEAVES,
			Bamboo::LARGE_LEAVES => StringValues::BAMBOO_LEAF_SIZE_LARGE_LEAVES,
		]);

		$this->horizontalFacing5Minus = IntFromRawStateMap::int([
			Facing::EAST => 0,
			Facing::WEST => 1,
			Facing::SOUTH => 2,
			Facing::NORTH => 3
		]);
		$this->horizontalFacingSWNE = IntFromRawStateMap::int([
			Facing::SOUTH => 0,
			Facing::WEST => 1,
			Facing::NORTH => 2,
			Facing::EAST => 3
		]);
		$this->horizontalFacingSWNEInverted = IntFromRawStateMap::int([
			Facing::NORTH => 0,
			Facing::EAST => 1,
			Facing::SOUTH => 2,
			Facing::WEST => 3,
		]);
		$this->horizontalFacingCoral = IntFromRawStateMap::int([
			Facing::WEST => 0,
			Facing::EAST => 1,
			Facing::NORTH => 2,
			Facing::SOUTH => 3
		]);
		$horizontalFacingClassicTable = [
			Facing::NORTH => 2,
			Facing::SOUTH => 3,
			Facing::WEST => 4,
			Facing::EAST => 5
		];
		$this->horizontalFacingClassic = IntFromRawStateMap::int($horizontalFacingClassicTable, deserializeAliases: [
			Facing::NORTH => [0, 1] 
		]);

		$this->facing = IntFromRawStateMap::int([
			Facing::DOWN => 0,
			Facing::UP => 1
		] + $horizontalFacingClassicTable);

		
		$this->facingEndRod = IntFromRawStateMap::int([
			Facing::DOWN => 0,
			Facing::UP => 1,
			Facing::SOUTH => 2,
			Facing::NORTH => 3,
			Facing::EAST => 4,
			Facing::WEST => 5,
		]);

		$this->coralAxis = IntFromRawStateMap::int([
			Axis::X => 0,
			Axis::Z => 1,
		]);

		
		$this->facingExceptDown = IntFromRawStateMap::int(
			[Facing::UP => 1] + $horizontalFacingClassicTable,
			deserializeAliases: [Facing::UP => 0]);
		$this->facingExceptUp = IntFromRawStateMap::int(
			[Facing::DOWN => 0] + $horizontalFacingClassicTable,
			deserializeAliases: [Facing::DOWN => 1]
		);

		
		
		
		$this->facingStem = IntFromRawStateMap::int(
			[Facing::UP => 0] + $horizontalFacingClassicTable,
			deserializeAliases: [Facing::UP => 1]
		);
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de ValueSetFromIntProperty (class). */
use pocketmine\data\bedrock\block\convert\BlockStateReader;
use pocketmine\data\bedrock\block\convert\BlockStateWriter;
class ValueSetFromIntProperty implements Property{

	private int $maxValue = 0;

	

	public function __construct(
		private string $name,
		private StateMap $map,
		private \Closure $getter,
		private \Closure $setter
	){
		$flagsToCases = $this->map->getRawToValueMap();
		foreach($flagsToCases as $possibleFlag => $option){
			if(($this->maxValue & $possibleFlag) !== 0){
				foreach($flagsToCases as $otherFlag => $otherOption){
					if(($possibleFlag & $otherFlag) === $otherFlag && $otherOption !== $option){
						$printableOption = $this->map->printableValue($option);
						$printableOtherOption = $this->map->printableValue($otherOption);
						throw new \InvalidArgumentException("Flag for option $printableOption overlaps with flag for option $printableOtherOption in property $this->name");
					}
				}

				throw new \Error("Unreachable");
			}

			$this->maxValue |= $possibleFlag;
		}
	}

	public function getName() : string{ return $this->name; }

	public function deserialize(object $block, BlockStateReader $in) : void{
		$flags = $in->readBoundedInt($this->name, 0, $this->maxValue);

		$value = [];
		foreach($this->map->getRawToValueMap() as $possibleFlag => $option){
			if(($flags & $possibleFlag) === $possibleFlag){
				$value[] = $option;
			}
		}

		($this->setter)($block, $value);
	}

	public function serialize(object $block, BlockStateWriter $out) : void{
		$flags = 0;

		$value = ($this->getter)($block);
		foreach($value as $option){
			$flags |= $this->map->valueToRaw($option);
		}

		$out->writeInt($this->name, $flags);
	}
}

}

namespace pocketmine\data\bedrock\block\convert\property {

/** Puerto PM5 de WallConnectionTypeShim (enum). */
use pocketmine\block\utils\WallConnectionType;
use pocketmine\data\bedrock\block\BlockStateStringValues;



enum WallConnectionTypeShim{
	case NONE;
	case SHORT;
	case TALL;

	

	public function getValue() : string{
		return match($this){
			self::NONE => BlockStateStringValues::WALL_CONNECTION_TYPE_EAST_NONE,
			self::SHORT => BlockStateStringValues::WALL_CONNECTION_TYPE_EAST_SHORT,
			self::TALL => BlockStateStringValues::WALL_CONNECTION_TYPE_EAST_TALL,
		};
	}

	public function deserialize() : ?WallConnectionType{
		return match($this){
			self::NONE => null,
			self::SHORT => WallConnectionType::SHORT,
			self::TALL => WallConnectionType::TALL,
		};
	}

	public static function serialize(?WallConnectionType $value) : self{
		return match($value){
			null => self::NONE,
			WallConnectionType::SHORT => self::SHORT,
			WallConnectionType::TALL => self::TALL,
		};
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockDataUpgrader (class). */
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\nbt\tag\CompoundTag;

final class BlockDataUpgrader{

	public function __construct(
		private BlockIdMetaUpgrader $blockIdMetaUpgrader,
		private BlockStateUpgrader $blockStateUpgrader
	){}

	

	public function upgradeIntIdMeta(int $id, int $meta) : BlockStateData{
		return $this->blockIdMetaUpgrader->fromIntIdMeta($id, $meta);
	}

	

	public function upgradeStringIdMeta(string $id, int $meta) : BlockStateData{
		return $this->blockIdMetaUpgrader->fromStringIdMeta($id, $meta);
	}

	

	public function upgradeBlockStateNbt(CompoundTag $tag) : BlockStateData{
		if($tag->getTag("name") !== null && $tag->getTag("val") !== null){
			
			$id = $tag->getString("name");
			$data = $tag->getShort("val");

			$blockStateData = $this->upgradeStringIdMeta($id, $data);
		}else{
			
			$blockStateData = BlockStateData::fromNbt($tag);
		}

		return $this->blockStateUpgrader->upgrade($blockStateData);
	}

	public function getBlockStateUpgrader() : BlockStateUpgrader{ return $this->blockStateUpgrader; }

	public function getBlockIdMetaUpgrader() : BlockIdMetaUpgrader{ return $this->blockIdMetaUpgrader; }
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockIdMetaUpgrader (class). */
use pmmp\encoding\ByteBufferReader;
use pmmp\encoding\DataDecodeException;
use pmmp\encoding\VarInt;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\nbt\LittleEndianNbtSerializer;



final class BlockIdMetaUpgrader{
	

	public function __construct(
		private array $mappingTable,
		private LegacyBlockIdToStringIdMap $legacyNumericIdMap
	){}

	

	public function fromStringIdMeta(string $id, int $meta) : BlockStateData{
		return $this->mappingTable[$id][$meta] ??
			$this->mappingTable[$id][0] ??
			throw new BlockStateDeserializeException("Unknown legacy block string ID $id");
	}

	

	public function fromIntIdMeta(int $id, int $meta) : BlockStateData{
		$stringId = $this->legacyNumericIdMap->legacyToString($id);
		if($stringId === null){
			throw new BlockStateDeserializeException("Unknown legacy block numeric ID $id");
		}
		return $this->fromStringIdMeta($stringId, $meta);
	}

	

	public function addIntIdToStringIdMapping(int $intId, string $stringId) : void{
		$this->legacyNumericIdMap->add($stringId, $intId);
	}

	

	public function addIdMetaToStateMapping(string $stringId, int $meta, BlockStateData $stateData) : void{
		if(isset($this->mappingTable[$stringId][$meta])){
			throw new \InvalidArgumentException("A mapping for $stringId:$meta already exists");
		}
		$this->mappingTable[$stringId][$meta] = $stateData;
	}

	public static function loadFromString(string $data, LegacyBlockIdToStringIdMap $idMap, BlockStateUpgrader $blockStateUpgrader) : self{
		// Degradacion documentada: el puente no expone pmmp/encoding (ByteBufferReader/VarInt)
		// ni un lector NBT con offset. Use addIdMetaToStateMapping() para construir la tabla.
		throw new \RuntimeException("BlockIdMetaUpgrader::loadFromString no esta disponible en el puente: falta pmmp/encoding y lectura NBT con offset");
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockStateUpgradeSchema (class). */
use pocketmine\data\bedrock\block\upgrade\BlockStateUpgradeSchemaFlattenInfo as FlattenInfo;
use pocketmine\data\bedrock\block\upgrade\BlockStateUpgradeSchemaValueRemap as ValueRemap;
use pocketmine\nbt\tag\Tag;
use function count;

final class BlockStateUpgradeSchema{
	

	public array $renamedIds = [];

	

	public array $addedProperties = [];

	

	public array $removedProperties = [];

	

	public array $renamedProperties = [];

	

	public array $remappedPropertyValues = [];

	

	public array $flattenedProperties = [];

	

	public array $remappedStates = [];

	public readonly int $versionId;

	public function __construct(
		public readonly int $maxVersionMajor,
		public readonly int $maxVersionMinor,
		public readonly int $maxVersionPatch,
		public readonly int $maxVersionRevision,
		private int $schemaId
	){
		$this->versionId = ($this->maxVersionMajor << 24) | ($this->maxVersionMinor << 16) | ($this->maxVersionPatch << 8) | $this->maxVersionRevision;
	}

	

	public function getVersionId() : int{
		return $this->versionId;
	}

	public function getSchemaId() : int{ return $this->schemaId; }

	public function isEmpty() : bool{
		foreach([
			$this->renamedIds,
			$this->addedProperties,
			$this->removedProperties,
			$this->renamedProperties,
			$this->remappedPropertyValues,
			$this->flattenedProperties,
			$this->remappedStates,
		] as $list){
			if(count($list) !== 0){
				return false;
			}
		}

		return true;
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockStateUpgradeSchemaBlockRemap (class). */
use pocketmine\nbt\tag\Tag;
use pocketmine\utils\Utils;
use function array_diff;
use function count;

final class BlockStateUpgradeSchemaBlockRemap{
	

	public function __construct(
		public array $oldState,
		public string|BlockStateUpgradeSchemaFlattenInfo $newName,
		public array $newState,
		public array $copiedState
	){}

	public function equals(self $that) : bool{
		$sameName = $this->newName === $that->newName ||
			(
				$this->newName instanceof BlockStateUpgradeSchemaFlattenInfo &&
				$that->newName instanceof BlockStateUpgradeSchemaFlattenInfo &&
				$this->newName->equals($that->newName)
			);
		if(!$sameName){
			return false;
		}

		if(
			count($this->oldState) !== count($that->oldState) ||
			count($this->newState) !== count($that->newState) ||
			count($this->copiedState) !== count($that->copiedState) ||
			count(array_diff($this->copiedState, $that->copiedState)) !== 0
		){
			return false;
		}
		foreach(\pocketmine\data\compat_stringify_keys($this->oldState) as $propertyName => $propertyValue){
			if(!isset($that->oldState[$propertyName]) || !$that->oldState[$propertyName]->equals($propertyValue)){
				
				return false;
			}
		}
		foreach(\pocketmine\data\compat_stringify_keys($this->newState) as $propertyName => $propertyValue){
			if(!isset($that->newState[$propertyName]) || !$that->newState[$propertyName]->equals($propertyValue)){
				
				return false;
			}
		}

		return true;
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockStateUpgradeSchemaFlattenInfo (class). */
use pocketmine\nbt\tag\ByteTag;
use pocketmine\nbt\tag\IntTag;
use pocketmine\nbt\tag\StringTag;
use function ksort;
use const SORT_STRING;

final class BlockStateUpgradeSchemaFlattenInfo{

	

	public function __construct(
		public string $prefix,
		public string $flattenedProperty,
		public string $suffix,
		public array $flattenedValueRemaps,
		public ?string $flattenedPropertyType = null
	){
		ksort($this->flattenedValueRemaps, SORT_STRING);
	}

	public function equals(self $that) : bool{
		return $this->prefix === $that->prefix &&
			$this->flattenedProperty === $that->flattenedProperty &&
			$this->suffix === $that->suffix &&
			$this->flattenedValueRemaps === $that->flattenedValueRemaps &&
			$this->flattenedPropertyType === $that->flattenedPropertyType;
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockStateUpgradeSchemaUtils (class). */
use pocketmine\data\bedrock\block\upgrade\model\BlockStateUpgradeSchemaModel;
use pocketmine\data\bedrock\block\upgrade\model\BlockStateUpgradeSchemaModelBlockRemap;
use pocketmine\data\bedrock\block\upgrade\model\BlockStateUpgradeSchemaModelFlattenInfo;
use pocketmine\data\bedrock\block\upgrade\model\BlockStateUpgradeSchemaModelTag;
use pocketmine\data\bedrock\block\upgrade\model\BlockStateUpgradeSchemaModelValueRemap;
use pocketmine\nbt\tag\ByteTag;
use pocketmine\nbt\tag\IntTag;
use pocketmine\nbt\tag\StringTag;
use pocketmine\nbt\tag\Tag;
use pocketmine\utils\Filesystem;
use pocketmine\utils\Utils;
use Symfony\Component\Filesystem\Path;
use function array_key_last;
use function array_map;
use function assert;
use function count;
use function get_debug_type;
use function gettype;
use function implode;
use function is_object;
use function is_string;
use function json_decode;
use function json_encode;
use function ksort;
use function sort;
use function str_pad;
use function strval;
use function usort;
use const JSON_THROW_ON_ERROR;
use const SORT_NUMERIC;
use const STR_PAD_LEFT;

final class BlockStateUpgradeSchemaUtils{

	public static function describe(BlockStateUpgradeSchema $schema) : string{
		$lines = [];
		$lines[] = "Renames:";
		foreach($schema->renamedIds as $rename){
			$lines[] = "- $rename";
		}
		$lines[] = "Added properties:";
		foreach(\pocketmine\data\compat_stringify_keys($schema->addedProperties) as $blockName => $tags){
			foreach(\pocketmine\data\compat_stringify_keys($tags) as $k => $v){
				$lines[] = "- $blockName has $k added: $v";
			}
		}

		$lines[] = "Removed properties:";
		foreach(\pocketmine\data\compat_stringify_keys($schema->removedProperties) as $blockName => $tagNames){
			foreach($tagNames as $tagName){
				$lines[] = "- $blockName has $tagName removed";
			}
		}
		$lines[] = "Renamed properties:";
		foreach(\pocketmine\data\compat_stringify_keys($schema->renamedProperties) as $blockName => $tagNames){
			foreach(\pocketmine\data\compat_stringify_keys($tagNames) as $oldTagName => $newTagName){
				$lines[] = "- $blockName has $oldTagName renamed to $newTagName";
			}
		}
		$lines[] = "Remapped property values:";
		foreach(\pocketmine\data\compat_stringify_keys($schema->remappedPropertyValues) as $blockName => $remaps){
			foreach(\pocketmine\data\compat_stringify_keys($remaps) as $tagName => $oldNewList){
				foreach($oldNewList as $oldNew){
					$lines[] = "- $blockName has $tagName value changed from $oldNew->old to $oldNew->new";
				}
			}
		}
		return implode("\n", $lines);
	}

	public static function tagToJsonModel(Tag $tag) : BlockStateUpgradeSchemaModelTag{
		$model = new BlockStateUpgradeSchemaModelTag();
		if($tag instanceof IntTag){
			$model->int = $tag->getValue();
		}elseif($tag instanceof StringTag){
			$model->string = $tag->getValue();
		}elseif($tag instanceof ByteTag){
			$model->byte = $tag->getValue();
		}else{
			throw new \UnexpectedValueException("Unexpected value type " . get_debug_type($tag));
		}

		return $model;
	}

	private static function jsonModelToTag(BlockStateUpgradeSchemaModelTag $model) : Tag{
		return match(true){
			isset($model->byte) && !isset($model->int) && !isset($model->string) => new ByteTag($model->byte),
			!isset($model->byte) && isset($model->int) && !isset($model->string) => new IntTag($model->int),
			!isset($model->byte) && !isset($model->int) && isset($model->string) => new StringTag($model->string),
			default => throw new \UnexpectedValueException("Malformed JSON model tag, expected exactly one of 'byte', 'int' or 'string' properties")
		};
	}

	public static function fromJsonModel(BlockStateUpgradeSchemaModel $model, int $schemaId) : BlockStateUpgradeSchema{
		$result = new BlockStateUpgradeSchema(
			$model->maxVersionMajor,
			$model->maxVersionMinor,
			$model->maxVersionPatch,
			$model->maxVersionRevision,
			$schemaId
		);
		$result->renamedIds = $model->renamedIds ?? [];
		$result->renamedProperties = $model->renamedProperties ?? [];
		$result->removedProperties = $model->removedProperties ?? [];

		foreach(\pocketmine\data\compat_stringify_keys($model->addedProperties ?? []) as $blockName => $properties){
			foreach(\pocketmine\data\compat_stringify_keys($properties) as $propertyName => $propertyValue){
				$result->addedProperties[$blockName][$propertyName] = self::jsonModelToTag($propertyValue);
			}
		}

		$convertedRemappedValuesIndex = [];
		foreach(\pocketmine\data\compat_stringify_keys($model->remappedPropertyValuesIndex ?? []) as $mappingKey => $mappingValues){
			foreach($mappingValues as $oldNew){
				$convertedRemappedValuesIndex[$mappingKey][] = new BlockStateUpgradeSchemaValueRemap(
					self::jsonModelToTag($oldNew->old),
					self::jsonModelToTag($oldNew->new)
				);
			}
		}

		foreach(\pocketmine\data\compat_stringify_keys($model->remappedPropertyValues ?? []) as $blockName => $properties){
			foreach(\pocketmine\data\compat_stringify_keys($properties) as $property => $mappedValuesKey){
				if(!isset($convertedRemappedValuesIndex[$mappedValuesKey])){
					throw new \UnexpectedValueException("Missing key from schema values index $mappedValuesKey");
				}
				$result->remappedPropertyValues[$blockName][$property] = $convertedRemappedValuesIndex[$mappedValuesKey];
			}
		}

		foreach(\pocketmine\data\compat_stringify_keys($model->flattenedProperties ?? []) as $blockName => $flattenRule){
			$result->flattenedProperties[$blockName] = self::jsonModelToFlattenRule($flattenRule);
		}

		foreach(\pocketmine\data\compat_stringify_keys($model->remappedStates ?? []) as $oldBlockName => $remaps){
			foreach($remaps as $remap){
				if(isset($remap->newName)){
					$remapName = $remap->newName;
				}elseif(isset($remap->newFlattenedName)){
					$flattenRule = $remap->newFlattenedName;
					$remapName = self::jsonModelToFlattenRule($flattenRule);
				}else{
					throw new \UnexpectedValueException("Expected exactly one of 'newName' or 'newFlattenedName' properties to be set");
				}

				$result->remappedStates[$oldBlockName][] = new BlockStateUpgradeSchemaBlockRemap(
					array_map(fn(BlockStateUpgradeSchemaModelTag $tag) => self::jsonModelToTag($tag), $remap->oldState ?? []),
					$remapName,
					array_map(fn(BlockStateUpgradeSchemaModelTag $tag) => self::jsonModelToTag($tag), $remap->newState ?? []),
					$remap->copiedState ?? []
				);
			}
		}

		return $result;
	}

	private static function buildRemappedValuesIndex(BlockStateUpgradeSchema $schema, BlockStateUpgradeSchemaModel $model) : void{
		if(count($schema->remappedPropertyValues) === 0){
			return;
		}
		$dedupMapping = [];
		$dedupTableMap = [];

		$orderedRemappedValues = $schema->remappedPropertyValues;
		ksort($orderedRemappedValues);
		foreach(\pocketmine\data\compat_stringify_keys($orderedRemappedValues) as $blockName => $remaps){
			ksort($remaps);
			foreach(\pocketmine\data\compat_stringify_keys($remaps) as $propertyName => $remappedValues){
				$remappedValuesMap = [];
				foreach($remappedValues as $oldNew){
					$remappedValuesMap[$oldNew->old->toString()] = $oldNew;
				}
				ksort($remappedValuesMap);

				if(isset($dedupTableMap[$propertyName])){
					foreach($dedupTableMap[$propertyName] as $k => $dedupValuesMap){
						if(count($remappedValuesMap) !== count($dedupValuesMap)){
							continue;
						}

						foreach(\pocketmine\data\compat_stringify_keys($remappedValuesMap) as $oldHash => $remappedOldNew){
							if(
								!isset($dedupValuesMap[$oldHash]) ||
								!$remappedOldNew->old->equals($dedupValuesMap[$oldHash]->old) ||
								!$remappedOldNew->new->equals($dedupValuesMap[$oldHash]->new)
							){
								continue 2;
							}
						}

						
						$dedupMapping[$blockName][$propertyName] = $k;
						continue 2;
					}
				}

				
				$dedupTableMap[$propertyName][] = $remappedValuesMap;
				$dedupMapping[$blockName][$propertyName] = array_key_last($dedupTableMap[$propertyName]);
			}
		}

		$modelTable = [];
		foreach(\pocketmine\data\compat_stringify_keys($dedupTableMap) as $propertyName => $mappingSet){
			foreach($mappingSet as $setId => $valuePairs){
				$newDedupName = $propertyName . "_" . str_pad(strval($setId), 2, "0", STR_PAD_LEFT);
				foreach($valuePairs as $pair){
					$modelTable[$newDedupName][] = new BlockStateUpgradeSchemaModelValueRemap(
						BlockStateUpgradeSchemaUtils::tagToJsonModel($pair->old),
						BlockStateUpgradeSchemaUtils::tagToJsonModel($pair->new),
					);
				}
			}
		}
		$modelDedupMapping = [];
		foreach(\pocketmine\data\compat_stringify_keys($dedupMapping) as $blockName => $properties){
			foreach(\pocketmine\data\compat_stringify_keys($properties) as $propertyName => $dedupTableIndex){
				$modelDedupMapping[$blockName][$propertyName] = $propertyName . "_" . str_pad(strval($dedupTableIndex), 2, "0", STR_PAD_LEFT);
			}
		}

		ksort($modelTable);
		ksort($modelDedupMapping);
		foreach(\pocketmine\data\compat_stringify_keys($dedupMapping) as $blockName => $properties){
			ksort($properties);
			$dedupMapping[$blockName] = $properties;
		}

		$model->remappedPropertyValuesIndex = $modelTable;
		$model->remappedPropertyValues = $modelDedupMapping;
	}

	private static function flattenRuleToJsonModel(BlockStateUpgradeSchemaFlattenInfo $flattenRule) : BlockStateUpgradeSchemaModelFlattenInfo{
		return new BlockStateUpgradeSchemaModelFlattenInfo(
			$flattenRule->prefix,
			$flattenRule->flattenedProperty,
			$flattenRule->suffix,
			$flattenRule->flattenedValueRemaps,
			match($flattenRule->flattenedPropertyType){
				StringTag::class => null, 
				ByteTag::class => "byte",
				IntTag::class => "int",
				default => throw new \LogicException("Unexpected tag type " . $flattenRule->flattenedPropertyType . " in flattened property type")
			}
		);
	}

	private static function jsonModelToFlattenRule(BlockStateUpgradeSchemaModelFlattenInfo $flattenRule) : BlockStateUpgradeSchemaFlattenInfo{
		return new BlockStateUpgradeSchemaFlattenInfo(
			$flattenRule->prefix,
			$flattenRule->flattenedProperty,
			$flattenRule->suffix,
			$flattenRule->flattenedValueRemaps ?? [],
			match ($flattenRule->flattenedPropertyType) {
				"string", null => StringTag::class,
				"int" => IntTag::class,
				"byte" => ByteTag::class,
				default => throw new \UnexpectedValueException("Unexpected flattened property type $flattenRule->flattenedPropertyType, expected 'string', 'int' or 'byte'")
			}
		);
	}

	public static function toJsonModel(BlockStateUpgradeSchema $schema) : BlockStateUpgradeSchemaModel{
		$result = new BlockStateUpgradeSchemaModel();
		$result->maxVersionMajor = $schema->maxVersionMajor;
		$result->maxVersionMinor = $schema->maxVersionMinor;
		$result->maxVersionPatch = $schema->maxVersionPatch;
		$result->maxVersionRevision = $schema->maxVersionRevision;

		$result->renamedIds = $schema->renamedIds;
		ksort($result->renamedIds);

		$result->renamedProperties = $schema->renamedProperties;
		ksort($result->renamedProperties);
		foreach(\pocketmine\data\compat_stringify_keys($result->renamedProperties) as $blockName => $properties){
			ksort($properties);
			$result->renamedProperties[$blockName] = $properties;
		}

		$result->removedProperties = $schema->removedProperties;
		ksort($result->removedProperties);
		foreach(\pocketmine\data\compat_stringify_keys($result->removedProperties) as $blockName => $properties){
			sort($properties); 
			$result->removedProperties[$blockName] = $properties;
		}

		foreach(\pocketmine\data\compat_stringify_keys($schema->addedProperties) as $blockName => $properties){
			$addedProperties = [];
			foreach(\pocketmine\data\compat_stringify_keys($properties) as $propertyName => $propertyValue){
				$addedProperties[$propertyName] = self::tagToJsonModel($propertyValue);
			}
			ksort($addedProperties);
			$result->addedProperties[$blockName] = $addedProperties;
		}
		if(isset($result->addedProperties)){
			ksort($result->addedProperties);
		}

		self::buildRemappedValuesIndex($schema, $result);

		foreach(\pocketmine\data\compat_stringify_keys($schema->flattenedProperties) as $blockName => $flattenRule){
			$result->flattenedProperties[$blockName] = self::flattenRuleToJsonModel($flattenRule);
		}
		if(isset($result->flattenedProperties)){
			ksort($result->flattenedProperties);
		}

		foreach(\pocketmine\data\compat_stringify_keys($schema->remappedStates) as $oldBlockName => $remaps){
			$keyedRemaps = [];
			foreach($remaps as $remap){
				$modelRemap = new BlockStateUpgradeSchemaModelBlockRemap(
					array_map(fn(Tag $tag) => self::tagToJsonModel($tag), $remap->oldState),
					is_string($remap->newName) ? $remap->newName : self::flattenRuleToJsonModel($remap->newName),
					array_map(fn(Tag $tag) => self::tagToJsonModel($tag), $remap->newState),
					$remap->copiedState
				);
				if(count($modelRemap->copiedState) === 0){
					unset($modelRemap->copiedState); 
				}
				$key = json_encode($modelRemap);
				assert(!isset($keyedRemaps[$key]));
				if(isset($keyedRemaps[$key])){
					continue;
				}
				$keyedRemaps[$key] = $modelRemap;
			}
			usort($keyedRemaps, function(BlockStateUpgradeSchemaModelBlockRemap $a, BlockStateUpgradeSchemaModelBlockRemap $b) : int{
				
				$filterSizeCompare = count($b->oldState ?? []) <=> count($a->oldState ?? []);
				if($filterSizeCompare !== 0){
					return $filterSizeCompare;
				}
				
				return json_encode($a->oldState ?? []) <=> json_encode($b->oldState ?? []);
			});
			$result->remappedStates[$oldBlockName] = $keyedRemaps; 
		}
		if(isset($result->remappedStates)){
			ksort($result->remappedStates);
		}

		return $result;
	}

	

	public static function loadSchemas(string $path, int $maxSchemaId) : array{
		if(!is_dir($path)){
			// Sin datos empaquetados el directorio puede no existir; degradamos a lista vacia.
			return [];
		}
		$iterator = new \RegexIterator(
			new \FilesystemIterator(
				$path,
				\FilesystemIterator::KEY_AS_FILENAME | \FilesystemIterator::SKIP_DOTS
			),
			'/^(\d{4}).*\.json$/',
			\RegexIterator::GET_MATCH,
			\RegexIterator::USE_KEY
		);

		$result = [];

		
		foreach($iterator as $matches){
			$filename = $matches[0];
			$schemaId = (int) $matches[1];

			if($schemaId > $maxSchemaId){
				continue;
			}

			$fullPath = \pocketmine\data\compat_path_join($path, $filename);

			$raw = \pocketmine\data\compat_file_get_contents($fullPath);

			try{
				$schema = self::loadSchemaFromString($raw, $schemaId);
			}catch(\RuntimeException $e){
				throw new \RuntimeException("Loading schema file $fullPath: " . $e->getMessage(), 0, $e);
			}

			$result[$schemaId] = $schema;
		}

		ksort($result, SORT_NUMERIC);
		return $result;
	}

	public static function loadSchemaFromString(string $raw, int $schemaId) : BlockStateUpgradeSchema{
		try{
			$json = json_decode($raw, false, flags: JSON_THROW_ON_ERROR);
		}catch(\JsonException $e){
			throw new \RuntimeException($e->getMessage(), 0, $e);
		}
		if(!$json instanceof \stdClass){
			throw new \RuntimeException("Unexpected root type of schema file " . gettype($json) . ", expected object");
		}

		// JsonMapper no esta disponible en el puente: hidratamos el modelo a mano.
		return self::fromJsonModel(self::hydrateSchemaModel($json), $schemaId);
	}

	private static function hydrateTag(\stdClass $json) : BlockStateUpgradeSchemaModelTag{
		$tag = new BlockStateUpgradeSchemaModelTag();
		$filled = 0;
		if(isset($json->byte)){ $tag->byte = (int) $json->byte; $filled++; }
		if(isset($json->int)){ $tag->int = (int) $json->int; $filled++; }
		if(isset($json->string)){ $tag->string = (string) $json->string; $filled++; }
		if($filled !== 1){
			throw new \RuntimeException("Malformed schema tag: se esperaba exactamente byte, int o string");
		}
		return $tag;
	}

	/** @return BlockStateUpgradeSchemaModelTag[] */
	private static function hydrateTagMap(\stdClass $json) : array{
		$result = [];
		foreach(get_object_vars($json) as $name => $value){
			if(!$value instanceof \stdClass){
				throw new \RuntimeException("Malformed schema tag map entry $name");
			}
			$result[$name] = self::hydrateTag($value);
		}
		return $result;
	}

	/** @return BlockStateUpgradeSchemaModelValueRemap[] */
	private static function hydrateValueRemaps(array $json) : array{
		$result = [];
		foreach($json as $pair){
			if(!$pair instanceof \stdClass || !isset($pair->old, $pair->new) || !$pair->old instanceof \stdClass || !$pair->new instanceof \stdClass){
				throw new \RuntimeException("Malformed schema value remap");
			}
			$result[] = new BlockStateUpgradeSchemaModelValueRemap(self::hydrateTag($pair->old), self::hydrateTag($pair->new));
		}
		return $result;
	}

	private static function hydrateFlattenInfo(\stdClass $json) : BlockStateUpgradeSchemaModelFlattenInfo{
		foreach(["prefix", "flattenedProperty", "suffix"] as $required){
			if(!isset($json->$required) || !is_string($json->$required)){
				throw new \RuntimeException("Malformed flattened property rule: falta $required");
			}
		}
		$remaps = [];
		foreach(get_object_vars($json->flattenedValueRemaps ?? new \stdClass()) as $key => $pairJson){
			if(!$pairJson instanceof \stdClass){
				throw new \RuntimeException("Malformed flattened value remap $key");
			}
			$remaps[$key] = new BlockStateUpgradeSchemaModelValueRemap(
				self::hydrateTag($pairJson->old),
				self::hydrateTag($pairJson->new)
			);
		}
		return new BlockStateUpgradeSchemaModelFlattenInfo(
			$json->prefix,
			$json->flattenedProperty,
			$json->suffix,
			$remaps,
			isset($json->flattenedPropertyType) ? (string) $json->flattenedPropertyType : null
		);
	}

	private static function hydrateSchemaModel(\stdClass $json) : BlockStateUpgradeSchemaModel{
		$model = new BlockStateUpgradeSchemaModel();
		foreach(["maxVersionMajor", "maxVersionMinor", "maxVersionPatch", "maxVersionRevision"] as $required){
			if(!isset($json->$required) || !is_int($json->$required)){
				throw new \RuntimeException("Malformed schema: falta $required");
			}
			$model->$required = $json->$required;
		}

		$model->renamedIds = isset($json->renamedIds) ? (array) $json->renamedIds : [];
		$renamedProperties = [];
		foreach(get_object_vars($json->renamedProperties ?? new \stdClass()) as $blockName => $properties){
			$renamedProperties[$blockName] = (array) $properties;
		}
		$model->renamedProperties = $renamedProperties;
		$model->removedProperties = isset($json->removedProperties) ? (array) $json->removedProperties : [];

		$added = [];
		foreach(get_object_vars($json->addedProperties ?? new \stdClass()) as $blockName => $tags){
			$added[$blockName] = $tags instanceof \stdClass ? self::hydrateTagMap($tags) : [];
		}
		$model->addedProperties = $added;

		$index = [];
		foreach(get_object_vars($json->remappedPropertyValuesIndex ?? new \stdClass()) as $key => $pairs){
			$index[$key] = self::hydrateValueRemaps((array) $pairs);
		}
		$model->remappedPropertyValuesIndex = $index;
		$remappedPropertyValues = [];
		foreach(get_object_vars($json->remappedPropertyValues ?? new \stdClass()) as $blockName => $properties){
			$remappedPropertyValues[$blockName] = (array) $properties;
		}
		$model->remappedPropertyValues = $remappedPropertyValues;

		$flattened = [];
		foreach(get_object_vars($json->flattenedProperties ?? new \stdClass()) as $blockName => $rule){
			if(!$rule instanceof \stdClass){
				throw new \RuntimeException("Malformed flattened property rule for $blockName");
			}
			$flattened[$blockName] = self::hydrateFlattenInfo($rule);
		}
		$model->flattenedProperties = $flattened;

		$remappedStates = [];
		foreach(get_object_vars($json->remappedStates ?? new \stdClass()) as $oldBlockName => $remapsJson){
			$remaps = [];
			foreach((array) $remapsJson as $remapJson){
				if(!$remapJson instanceof \stdClass){
					throw new \RuntimeException("Malformed state remap for $oldBlockName");
				}
				$newName = null;
				if(isset($remapJson->newName) && is_string($remapJson->newName)){
					$newName = $remapJson->newName;
				}elseif(isset($remapJson->newFlattenedName) && $remapJson->newFlattenedName instanceof \stdClass){
					$newName = self::hydrateFlattenInfo($remapJson->newFlattenedName);
				}else{
					throw new \RuntimeException("State remap for $oldBlockName sin newName/newFlattenedName");
				}
				$remaps[] = new BlockStateUpgradeSchemaModelBlockRemap(
					isset($remapJson->oldState) ? self::hydrateTagMap((object) $remapJson->oldState) : [],
					$newName,
					isset($remapJson->newState) ? self::hydrateTagMap((object) $remapJson->newState) : [],
					isset($remapJson->copiedState) ? (array) $remapJson->copiedState : []
				);
			}
			$remappedStates[$oldBlockName] = $remaps;
		}
		$model->remappedStates = $remappedStates;

		return $model;
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockStateUpgradeSchemaValueRemap (class). */
use pocketmine\nbt\tag\Tag;

final class BlockStateUpgradeSchemaValueRemap{

	public function __construct(
		public Tag $old,
		public Tag $new
	){}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de BlockStateUpgrader (class). */
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\nbt\tag\ByteTag;
use pocketmine\nbt\tag\IntTag;
use pocketmine\nbt\tag\StringTag;
use pocketmine\nbt\tag\Tag;
use pocketmine\utils\Utils;
use function count;
use function get_class;
use function is_string;
use function ksort;
use function max;
use function sprintf;
use const SORT_NUMERIC;

final class BlockStateUpgrader{
	

	private array $upgradeSchemas = [];

	private int $outputVersion = 0;

	

	public function __construct(array $upgradeSchemas){
		foreach($upgradeSchemas as $schema){
			$this->addSchema($schema);
		}
	}

	public function addSchema(BlockStateUpgradeSchema $schema) : void{
		$schemaId = $schema->getSchemaId();
		$versionId = $schema->getVersionId();
		if(isset($this->upgradeSchemas[$versionId][$schemaId])){
			throw new \InvalidArgumentException("Cannot add two schemas with the same schema ID and version ID");
		}

		
		$this->upgradeSchemas[$versionId][$schemaId] = $schema;

		ksort($this->upgradeSchemas, SORT_NUMERIC);
		ksort($this->upgradeSchemas[$versionId], SORT_NUMERIC);

		$this->outputVersion = max($this->outputVersion, $schema->getVersionId());
	}

	public function upgrade(BlockStateData $blockStateData) : BlockStateData{
		$version = $blockStateData->getVersion();
		$name = $blockStateData->getName();
		$states = $blockStateData->getStates();
		foreach($this->upgradeSchemas as $resultVersion => $schemaList){
			

			if($version > $resultVersion || (count($schemaList) === 1 && $version === $resultVersion)){
				continue;
			}

			foreach($schemaList as $schema){
				[$name, $states] = $this->applySchema($schema, $name, $states);
			}
		}

		return new BlockStateData($name, $states, $this->outputVersion);
	}

	

	private function applySchema(BlockStateUpgradeSchema $schema, string $oldName, array $states) : array{
		$remapped = $this->applyStateRemapped($schema, $oldName, $states);
		if($remapped !== null){
			return $remapped;
		}

		if(isset($schema->renamedIds[$oldName]) && isset($schema->flattenedProperties[$oldName])){
			
			throw new \Error("Both renamedIds and flattenedProperties are set for the same block ID \"$oldName\" - don't know what to do");
		}
		if(isset($schema->renamedIds[$oldName])){
			$newName = $schema->renamedIds[$oldName];
		}elseif(isset($schema->flattenedProperties[$oldName])){
			[$newName, $states] = $this->applyPropertyFlattened($schema->flattenedProperties[$oldName], $oldName, $states);
		}else{
			$newName = $oldName;
		}

		$states = $this->applyPropertyAdded($schema, $oldName, $states);
		$states = $this->applyPropertyRemoved($schema, $oldName, $states);
		$states = $this->applyPropertyRenamedOrValueChanged($schema, $oldName, $states);
		$states = $this->applyPropertyValueChanged($schema, $oldName, $states);

		return [$newName, $states];
	}

	

	private function applyStateRemapped(BlockStateUpgradeSchema $schema, string $oldName, array $oldState) : ?array{
		if(isset($schema->remappedStates[$oldName])){
			foreach($schema->remappedStates[$oldName] as $remap){
				if(count($remap->oldState) > count($oldState)){
					
					continue; 
				}
				foreach(\pocketmine\data\compat_stringify_keys($remap->oldState) as $k => $v){
					if(!isset($oldState[$k]) || !$oldState[$k]->equals($v)){
						continue 2; 
					}
				}

				if(is_string($remap->newName)){
					$newName = $remap->newName;
				}else{
					
					[$newName, ] = $this->applyPropertyFlattened($remap->newName, $oldName, $oldState);
				}

				$newState = $remap->newState;
				foreach($remap->copiedState as $stateName){
					if(isset($oldState[$stateName])){
						$newState[$stateName] = $oldState[$stateName];
					}
				}

				return [$newName, $newState];
			}
		}

		return null;
	}

	

	private function applyPropertyAdded(BlockStateUpgradeSchema $schema, string $oldName, array $states) : array{
		if(isset($schema->addedProperties[$oldName])){
			foreach(\pocketmine\data\compat_stringify_keys($schema->addedProperties[$oldName]) as $propertyName => $value){
				if(!isset($states[$propertyName])){
					$states[$propertyName] = $value;
				}
			}
		}

		return $states;
	}

	

	private function applyPropertyRemoved(BlockStateUpgradeSchema $schema, string $oldName, array $states) : array{
		if(isset($schema->removedProperties[$oldName])){
			foreach($schema->removedProperties[$oldName] as $propertyName){
				unset($states[$propertyName]);
			}
		}

		return $states;
	}

	private function locateNewPropertyValue(BlockStateUpgradeSchema $schema, string $oldName, string $oldPropertyName, Tag $oldValue) : Tag{
		if(isset($schema->remappedPropertyValues[$oldName][$oldPropertyName])){
			foreach($schema->remappedPropertyValues[$oldName][$oldPropertyName] as $mappedPair){
				if($mappedPair->old->equals($oldValue)){
					return $mappedPair->new;
				}
			}
		}

		return $oldValue;
	}

	

	private function applyPropertyRenamedOrValueChanged(BlockStateUpgradeSchema $schema, string $oldName, array $states) : array{
		if(isset($schema->renamedProperties[$oldName])){
			foreach(\pocketmine\data\compat_stringify_keys($schema->renamedProperties[$oldName]) as $oldPropertyName => $newPropertyName){
				$oldValue = $states[$oldPropertyName] ?? null;
				if($oldValue !== null){
					unset($states[$oldPropertyName]);

					
					
					
					$states[$newPropertyName] = $this->locateNewPropertyValue($schema, $oldName, $oldPropertyName, $oldValue);
				}
			}
		}

		return $states;
	}

	

	private function applyPropertyValueChanged(BlockStateUpgradeSchema $schema, string $oldName, array $states) : array{
		if(isset($schema->remappedPropertyValues[$oldName])){
			foreach(\pocketmine\data\compat_stringify_keys($schema->remappedPropertyValues[$oldName]) as $oldPropertyName => $remappedValues){
				$oldValue = $states[$oldPropertyName] ?? null;
				if($oldValue !== null){
					$newValue = $this->locateNewPropertyValue($schema, $oldName, $oldPropertyName, $oldValue);
					$states[$oldPropertyName] = $newValue;
				}
			}
		}

		return $states;
	}

	

	private function applyPropertyFlattened(BlockStateUpgradeSchemaFlattenInfo $flattenInfo, string $oldName, array $states) : array{
		$flattenedValue = $states[$flattenInfo->flattenedProperty] ?? null;
		$expectedType = $flattenInfo->flattenedPropertyType;
		if($expectedType === null){
			
			throw new \Error("We never give this null");
		}
		if(!$flattenedValue instanceof $expectedType){
			
			return [$oldName, $states];
		}
		$embedKey = match(get_class($flattenedValue)){
			StringTag::class => $flattenedValue->getValue(),
			ByteTag::class => (string) $flattenedValue->getValue(),
			IntTag::class => (string) $flattenedValue->getValue(),
			
			default => throw new \Error("flattenedPropertyType should be one of these three types, but have " . get_class($flattenedValue)),
		};
		$embedValue = $flattenInfo->flattenedValueRemaps[$embedKey] ?? $embedKey;
		$newName = sprintf("%s%s%s", $flattenInfo->prefix, $embedValue, $flattenInfo->suffix);
		unset($states[$flattenInfo->flattenedProperty]);

		return [$newName, $states];
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade {

/** Puerto PM5 de LegacyBlockIdToStringIdMap (class). */
use pocketmine\data\bedrock\LegacyToStringIdMap;
use pocketmine\utils\SingletonTrait;
use Symfony\Component\Filesystem\Path;

final class LegacyBlockIdToStringIdMap extends LegacyToStringIdMap{
	use SingletonTrait;

	public function __construct(){
		parent::__construct(\pocketmine\data\compat_path_join('block_upgrade_schemas', 'block_legacy_id_map.json'));
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade\model {

/** Puerto PM5 de BlockStateUpgradeSchemaModel (class). */
use function count;
use function is_array;



final class BlockStateUpgradeSchemaModel implements \JsonSerializable{
	
	public int $maxVersionMajor;
	
	public int $maxVersionMinor;
	
	public int $maxVersionPatch;
	
	public int $maxVersionRevision;

	

	public array $renamedIds;

	

	public array $addedProperties;

	

	public array $removedProperties;

	

	public array $renamedProperties;

	

	public array $remappedPropertyValues;

	

	public array $remappedPropertyValuesIndex;

	

	public array $flattenedProperties;

	

	public array $remappedStates;

	

	public function jsonSerialize() : array{
		$result = (array) $this;

		foreach($result as $k => $v){
			if(is_array($v) && count($v) === 0){
				unset($result[$k]);
			}
		}

		return $result;
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade\model {

/** Puerto PM5 de BlockStateUpgradeSchemaModelBlockRemap (class). */
use function count;

final class BlockStateUpgradeSchemaModelBlockRemap{

	

	public ?array $oldState;

	

	public string $newName;
	

	public BlockStateUpgradeSchemaModelFlattenInfo $newFlattenedName;

	

	public ?array $newState;

	

	public array $copiedState;

	

	public function __construct(array $oldState, string|BlockStateUpgradeSchemaModelFlattenInfo $newNameRule, array $newState, array $copiedState){
		$this->oldState = count($oldState) === 0 ? null : $oldState;
		if($newNameRule instanceof BlockStateUpgradeSchemaModelFlattenInfo){
			$this->newFlattenedName = $newNameRule;
		}else{
			$this->newName = $newNameRule;
		}
		$this->newState = count($newState) === 0 ? null : $newState;
		$this->copiedState = $copiedState;
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade\model {

/** Puerto PM5 de BlockStateUpgradeSchemaModelFlattenInfo (class). */
use function count;

final class BlockStateUpgradeSchemaModelFlattenInfo implements \JsonSerializable{

	
	public string $prefix;
	
	public string $flattenedProperty;
	public ?string $flattenedPropertyType = null;
	
	public string $suffix;
	

	public array $flattenedValueRemaps;

	

	public function __construct(string $prefix, string $flattenedProperty, string $suffix, array $flattenedValueRemaps, ?string $flattenedPropertyType = null){
		$this->prefix = $prefix;
		$this->flattenedProperty = $flattenedProperty;
		$this->suffix = $suffix;
		$this->flattenedValueRemaps = $flattenedValueRemaps;
		$this->flattenedPropertyType = $flattenedPropertyType;
	}

	

	public function jsonSerialize() : array{
		$result = (array) $this;
		if(count($this->flattenedValueRemaps) === 0){
			unset($result["flattenedValueRemaps"]);
		}
		if($this->flattenedPropertyType === null){
			unset($result["flattenedPropertyType"]);
		}
		return $result;
	}
}

}

namespace pocketmine\data\bedrock\block\upgrade\model {

/** Puerto PM5 de BlockStateUpgradeSchemaModelTag (class). */
final class BlockStateUpgradeSchemaModelTag{
	public int $byte;
	public int $int;
	public string $string;
}

}

namespace pocketmine\data\bedrock\block\upgrade\model {

/** Puerto PM5 de BlockStateUpgradeSchemaModelValueRemap (class). */
final class BlockStateUpgradeSchemaModelValueRemap{
	
	public BlockStateUpgradeSchemaModelTag $old;
	
	public BlockStateUpgradeSchemaModelTag $new;

	public function __construct(BlockStateUpgradeSchemaModelTag $old, BlockStateUpgradeSchemaModelTag $new){
		$this->old = $old;
		$this->new = $new;
	}
}

}

namespace pocketmine\data\bedrock\item {

/** Puerto PM5 de BlockItemIdMap (class). */
use pocketmine\data\bedrock\BedrockDataFiles;
use pocketmine\utils\Filesystem;
use pocketmine\utils\SingletonTrait;
use function array_flip;
use function is_array;
use function json_decode;
use const JSON_THROW_ON_ERROR;



final class BlockItemIdMap{
	private static ?self $instance = null;

	public static function getInstance() : self{
		return self::$instance ??= self::make();
	}

	public static function setInstance(?self $instance) : void{
		self::$instance = $instance;
	}

	public static function reset() : void{
		self::$instance = null;
	}

	public function __clone(){
		throw new \LogicException("No se puede clonar un singleton");
	}

	public function __wakeup(){
		throw new \LogicException("No se puede deserializar un singleton");
	}

	private static function make() : self{
		$map = json_decode(
			\pocketmine\data\compat_file_get_contents('block_id_to_item_id_map.json'),
			associative: true,
			flags: JSON_THROW_ON_ERROR
		);
		if(!is_array($map)){
			throw new \Error("Invalid blockitem ID mapping table, expected array as root type");
		}

		return new self($map);
	}

	

	private array $itemToBlockId;

	

	public function __construct(private array $blockToItemId){
		$this->itemToBlockId = array_flip($this->blockToItemId);
	}

	public function lookupItemId(string $blockId) : ?string{
		return $this->blockToItemId[$blockId] ?? null;
	}

	public function lookupBlockId(string $itemId) : ?string{
		return $this->itemToBlockId[$itemId] ?? null;
	}
}

}

namespace pocketmine\data\bedrock\item {

/** Puerto PM5 de ItemDeserializer (class). */
use pocketmine\block\Block;
use pocketmine\block\RuntimeBlockStateRegistry;
use pocketmine\data\bedrock\block\BlockStateDeserializeException;
use pocketmine\data\bedrock\block\BlockStateDeserializer;
use pocketmine\data\bedrock\block\BlockStateData;
use pocketmine\data\bedrock\block\convert\UnsupportedBlockStateException;
use pocketmine\data\bedrock\item\SavedItemData as Data;
use pocketmine\item\Durable;
use pocketmine\nbt\tag\CompoundTag;
use pocketmine\item\Item;
use pocketmine\nbt\NbtException;
use function min;

final class ItemDeserializer{
	

	private array $deserializers = [];

	public function __construct(
		private BlockStateDeserializer $blockStateDeserializer
	){
		new ItemSerializerDeserializerRegistrar($this, null);
	}

	

	public function map(string $id, \Closure $deserializer) : void{
		$this->deserializers[$id] = $deserializer;
	}

	

	public function getDeserializerForId(string $id) : ?\Closure{
		return $this->deserializers[$id] ?? null;
	}

	

	public function mapBlock(string $id, \Closure $deserializer) : void{
		$this->map($id, fn(Data $data) => $deserializer($data)->asItem());
	}

	

	public function deserializeType(Data $data) : Item{
		$tag = $data->getTag();
		$blockTag = $tag instanceof CompoundTag ? $tag->getTag("Block") : null;
		if($blockTag instanceof CompoundTag){
			// SavedItemData del puente no tiene getBlock(): el blockstate viaja en el tag "Block".
			try{
				$blockData = BlockStateData::fromNbt($blockTag);
				$blockStateId = $this->blockStateDeserializer->deserialize($blockData);
			}catch(UnsupportedBlockStateException $e){
				throw new UnsupportedItemTypeException($e->getMessage(), 0, $e);
			}catch(BlockStateDeserializeException $e){
				throw new ItemTypeDeserializeException("Failed to deserialize item data: " . $e->getMessage(), 0, $e);
			}

			$block = RuntimeBlockStateRegistry::getInstance()->fromStateId($blockStateId) ?? Block::fromStateId($blockStateId);
			return $block->asItem();
		}
		$id = $data->getName();
		if(!isset($this->deserializers[$id])){
			throw new UnsupportedItemTypeException("No deserializer found for ID $id");
		}

		return ($this->deserializers[$id])($data);
	}

	

	public function deserializeStack(SavedItemStackData $data) : Item{
		// En el puente SavedItemStackData extiende SavedItemData: no hay getTypeData().
		$itemStack = $this->deserializeType($data);

		$itemStack->setCount($data->getCount());
		$tagTag = $data->getTag();
		if($tagTag instanceof CompoundTag){
			try{
				$tagCopy = clone $tagTag;
				$tagCopy->removeTag("Block");
				$itemStack->setNamedTag($tagCopy);
			}catch(NbtException $e){
				throw new ItemTypeDeserializeException("Invalid item saved NBT: " . $e->getMessage(), 0, $e);
			}
		}

		
		if($itemStack instanceof Durable && $itemStack->getDamage() === 0 && ($damage = $data->getMeta()) > 0){
			$itemStack->setDamage(min($damage, $itemStack->getMaxDurability()));
		}

		

		return $itemStack;
	}
}

}

namespace pocketmine\data\bedrock\item {

/** Puerto PM5 de ItemSerializer (class). */
use pocketmine\block\Block;
use pocketmine\block\VanillaBlocks as Blocks;
use pocketmine\data\bedrock\block\BlockStateSerializeException;
use pocketmine\data\bedrock\block\BlockStateSerializer;
use pocketmine\data\bedrock\item\SavedItemData as Data;
use pocketmine\item\CoralFan;
use pocketmine\item\Item;
use pocketmine\item\ItemBlock;
use pocketmine\item\VanillaItems as Items;
use pocketmine\nbt\tag\CompoundTag;
use function get_class;

final class ItemSerializer{
	

	private array $itemSerializers = [];

	

	private array $blockItemSerializers = [];

	public function __construct(
		private BlockStateSerializer $blockStateSerializer
	){
		$this->registerSpecialBlockSerializers();
		new ItemSerializerDeserializerRegistrar(null, $this);
	}

	

	public function map(Item $item, \Closure $serializer) : void{
		$index = $item->getTypeId();
		if(isset($this->itemSerializers[$index])){
			throw new \InvalidArgumentException("Item type ID " . $index . " already has a serializer registered");
		}
		$this->itemSerializers[$index] = $serializer;
	}

	

	public function mapBlock(Block $block, \Closure $serializer) : void{
		$index = $block->getTypeId();
		if(isset($this->blockItemSerializers[$index])){
			throw new \InvalidArgumentException("Block type ID " . $index . " already has a serializer registered");
		}
		$this->blockItemSerializers[$index] = $serializer;
	}

	

	public function serializeType(Item $item) : Data{
		if($item->isNull()){
			throw new \InvalidArgumentException("Cannot serialize a null itemstack");
		}
		if($item instanceof ItemBlock){
			$data = $this->serializeBlockItem($item->getBlock());
		}else{
			$index = $item->getTypeId();

			$locatedSerializer = $this->itemSerializers[$index] ?? null;
			if($locatedSerializer === null){
				throw new ItemTypeSerializeException("No serializer registered for " . get_class($item) . " ($index) " . $item->getName());
			}

			

			$serializer = $locatedSerializer;

			
			$data = $serializer($item);
		}

		$resultTag = $item->getNamedTag();
		if($resultTag->count() > 0){
			$extraTag = $data->getTag();
			$resultTag = clone $resultTag;
			if($extraTag instanceof CompoundTag){
				// CompoundTag del puente no tiene merge(): copiamos los tags a mano.
				foreach($extraTag->getValue() as $name => $tag){
					$resultTag->setTag((string) $name, clone $tag);
				}
			}
			$data = new Data($data->getName(), $data->getMeta(), $resultTag);
		}

		return $data;
	}

	public function serializeStack(Item $item, ?int $slot = null) : SavedItemStackData{
		$data = $this->serializeType($item);
		return new SavedItemStackData(
			$data->getName(),
			$data->getMeta(),
			$item->getCount(),
			$slot,
			$data->getTag()
		);
	}

	

	private function serializeBlockItem(Block $block) : Data{
		$index = $block->getTypeId();

		$locatedSerializer = $this->blockItemSerializers[$index] ?? null;
		if($locatedSerializer !== null){
			

			$serializer = $locatedSerializer;
			$data = $serializer($block);
		}else{
			$data = $this->standardBlock($block);
		}

		return $data;
	}

	

	private function standardBlock(Block $block) : Data{
		try{
			$blockStateData = $this->blockStateSerializer->serialize($block->getStateId());
		}catch(BlockStateSerializeException $e){
			throw new ItemTypeSerializeException($e->getMessage(), 0, $e);
		}

		
		$itemNameId = BlockItemIdMap::getInstance()->lookupItemId($blockStateData->getName()) ?? $blockStateData->getName();

		return new Data($itemNameId, 0, CompoundTag::create()->setTag("Block", $blockStateData->toNbt()));
	}

	private function registerSpecialBlockSerializers() : void{
		
		
		$this->map(Items::BAMBOO(), fn() => $this->standardBlock(Blocks::BAMBOO()));
		$this->map(Items::CORAL_FAN(), fn(CoralFan $item) => $this->standardBlock($item->getBlock()));
	}
}

}

namespace pocketmine\data\bedrock\item {

/** Registrador de items vanilla; sin ItemTypeNames en el puente no precarga mapeos, pero la API es real. */
use pocketmine\block\Block;
use pocketmine\data\bedrock\item\SavedItemData as Data;
use pocketmine\item\Item;

final class ItemSerializerDeserializerRegistrar{

	public function __construct(
		private ?ItemDeserializer $deserializer,
		private ?ItemSerializer $serializer
	){
		// Sin ItemTypeNames ni todas las clases de items vanilla, no se precargan mapeos.
		// Los plugins pueden registrar los suyos con los metodos publicos.
	}

	public function map1to1Item(string $id, Item $item) : void{
		$this->deserializer?->map($id, fn() => clone $item);
		$this->serializer?->map($item, fn() => new Data($id));
	}

	public function map1to1ItemWithMeta(string $id, Item $item, \Closure $deserializeMeta, \Closure $serializeMeta) : void{
		$this->deserializer?->map($id, function(Data $data) use ($item, $deserializeMeta) : Item{
			$result = clone $item;
			$deserializeMeta($result, $data->getMeta());
			return $result;
		});
		$this->serializer?->map($item, function(Item $item) use ($id, $serializeMeta) : Data{
			return new Data($id, $serializeMeta($item));
		});
	}

	public function map1to1Block(string $id, Block $block) : void{
		$this->deserializer?->mapBlock($id, fn() => $block);
		$this->serializer?->mapBlock($block, fn() => new Data($id));
	}

	public function map1to1BlockWithMeta(string $id, Block $block, \Closure $deserializeMeta, \Closure $serializeMeta) : void{
		$this->deserializer?->mapBlock($id, function(Data $data) use ($block, $deserializeMeta) : Block{
			$result = clone $block;
			$deserializeMeta($result, $data->getMeta());
			return $result;
		});
		$this->serializer?->mapBlock($block, function(Block $block) use ($id, $serializeMeta) : Data{
			return new Data($id, $serializeMeta($block));
		});
	}

	/** @param Item[] $items */
	public function map1ToNItem(string $id, array $items) : void{
		$this->deserializer?->map($id, function(Data $data) use ($items) : Item{
			$result = $items[$data->getMeta()] ?? null;
			if($result === null){
				throw new ItemTypeDeserializeException("Unhandled meta value " . $data->getMeta() . " for item ID " . $data->getName());
			}
			return clone $result;
		});
		foreach($items as $meta => $item){
			$this->serializer?->map($item, fn() => new Data($id, $meta));
		}
	}
}

}

namespace pocketmine\data\bedrock\item {

/** Puerto PM5 de ItemTypeSerializeException (class). */
final class ItemTypeSerializeException extends \LogicException{

}

}

namespace pocketmine\data\bedrock\item {

/** Puerto PM5 de UnsupportedItemTypeException (class). */
final class UnsupportedItemTypeException extends ItemTypeDeserializeException{

}

}

namespace pocketmine\data\bedrock\item\upgrade {

/** Puerto PM5 de ItemIdMetaUpgradeSchema (class). */
use function mb_strtolower;

final class ItemIdMetaUpgradeSchema{

	

	public function __construct(
		private array $renamedIds,
		private array $remappedMetas,
		private int $schemaId
	){}

	public function getSchemaId() : int{ return $this->schemaId; }

	

	public function getRenamedIds() : array{ return $this->renamedIds; }

	

	public function getRemappedMetas() : array{ return $this->remappedMetas; }

	public function renameId(string $id) : ?string{
		return $this->renamedIds[mb_strtolower($id, 'US-ASCII')] ?? null;
	}

	public function remapMeta(string $id, int $meta) : ?string{
		return $this->remappedMetas[mb_strtolower($id, 'US-ASCII')][$meta] ?? null;
	}
}

}

namespace pocketmine\data\bedrock\item\upgrade {

/** Puerto PM5 de ItemIdMetaUpgradeSchemaUtils (class). */
use pocketmine\data\bedrock\item\upgrade\model\ItemIdMetaUpgradeSchemaModel;
use pocketmine\utils\Filesystem;
use Symfony\Component\Filesystem\Path;
use function gettype;
use function is_object;
use function json_decode;
use function ksort;
use const JSON_THROW_ON_ERROR;
use const SORT_NUMERIC;

final class ItemIdMetaUpgradeSchemaUtils{

	

	public static function loadSchemas(string $path, int $maxSchemaId) : array{
		if(!is_dir($path)){
			// Sin datos empaquetados el directorio puede no existir; degradamos a lista vacia.
			return [];
		}
		$iterator = new \RegexIterator(
			new \FilesystemIterator(
				$path,
				\FilesystemIterator::KEY_AS_FILENAME | \FilesystemIterator::SKIP_DOTS
			),
			'/^(\d{4}).*\.json$/',
			\RegexIterator::GET_MATCH,
			\RegexIterator::USE_KEY
		);

		$result = [];

		
		foreach($iterator as $matches){
			$filename = $matches[0];
			$schemaId = (int) $matches[1];
			if($schemaId > $maxSchemaId){
				continue;
			}

			$fullPath = \pocketmine\data\compat_path_join($path, $filename);

			$raw = \pocketmine\data\compat_file_get_contents($fullPath);

			try{
				$schema = self::loadSchemaFromString($raw, $schemaId);
			}catch(\RuntimeException $e){
				throw new \RuntimeException("Loading schema file $fullPath: " . $e->getMessage(), 0, $e);
			}

			$result[$schemaId] = $schema;
		}

		ksort($result, SORT_NUMERIC);
		return $result;
	}

	public static function loadSchemaFromString(string $raw, int $schemaId) : ItemIdMetaUpgradeSchema{
		try{
			$json = json_decode($raw, false, flags: JSON_THROW_ON_ERROR);
		}catch(\JsonException $e){
			throw new \RuntimeException($e->getMessage(), 0, $e);
		}
		if(!$json instanceof \stdClass){
			throw new \RuntimeException("Unexpected root type of schema file " . gettype($json) . ", expected object");
		}

		// JsonMapper no esta disponible en el puente: leemos las tablas directamente.
		$renamedIds = isset($json->renamedIds) && is_object($json->renamedIds) ? (array) $json->renamedIds : [];
		$remappedMetas = isset($json->remappedMetas) && is_object($json->remappedMetas) ? (array) $json->remappedMetas : [];
		foreach($renamedIds as $from => $to){
			if(!is_string($to)){
				throw new \RuntimeException("Invalid renamed item ID for $from");
			}
		}

		return new ItemIdMetaUpgradeSchema($renamedIds, $remappedMetas, $schemaId);
	}
}

}

namespace pocketmine\data\bedrock\item\upgrade {

/** Puerto PM5 de ItemIdMetaUpgrader (class). */
use function ksort;
use const SORT_NUMERIC;



final class ItemIdMetaUpgrader{

	

	private array $idMetaUpgradeSchemas = [];

	

	public function __construct(
		array $idMetaUpgradeSchemas,
	){
		foreach($idMetaUpgradeSchemas as $schema){
			$this->addSchema($schema);
		}
	}

	public function addSchema(ItemIdMetaUpgradeSchema $schema) : void{
		if(isset($this->idMetaUpgradeSchemas[$schema->getSchemaId()])){
			throw new \InvalidArgumentException("Already have a schema with priority " . $schema->getSchemaId());
		}
		$this->idMetaUpgradeSchemas[$schema->getSchemaId()] = $schema;
		ksort($this->idMetaUpgradeSchemas, SORT_NUMERIC);
	}

	

	public function getSchemas() : array{ return $this->idMetaUpgradeSchemas; }

	

	public function upgrade(string $id, int $meta) : array{
		$newId = $id;
		$newMeta = $meta;
		foreach($this->idMetaUpgradeSchemas as $schema){
			if(($remappedMetaId = $schema->remapMeta($newId, $newMeta)) !== null){
				$newId = $remappedMetaId;
				$newMeta = 0;
			}elseif(($renamedId = $schema->renameId($newId)) !== null){
				$newId = $renamedId;
			}
		}

		return [$newId, $newMeta];
	}
}

}

namespace pocketmine\data\bedrock\item\upgrade {

/** Puerto PM5 de LegacyItemIdToStringIdMap (class). */
use pocketmine\data\bedrock\LegacyToStringIdMap;
use pocketmine\utils\SingletonTrait;
use Symfony\Component\Filesystem\Path;

final class LegacyItemIdToStringIdMap extends LegacyToStringIdMap{
	use SingletonTrait;

	public function __construct(){
		parent::__construct(\pocketmine\data\compat_path_join('item_upgrade_schemas', 'item_legacy_id_map.json'));
	}
}

}

namespace pocketmine\data\bedrock\item\upgrade {

/** Puerto PM5 de R12ItemIdToBlockIdMap (class). */
use pocketmine\utils\Filesystem;
use pocketmine\utils\SingletonTrait;
use pocketmine\utils\Utils;
use Symfony\Component\Filesystem\Path;
use function is_array;
use function is_string;
use function json_decode;
use function mb_strtolower;
use const JSON_THROW_ON_ERROR;
final class R12ItemIdToBlockIdMap{
	private static ?self $instance = null;

	public static function getInstance() : self{
		return self::$instance ??= self::make();
	}

	public static function setInstance(?self $instance) : void{
		self::$instance = $instance;
	}

	public static function reset() : void{
		self::$instance = null;
	}

	public function __clone(){
		throw new \LogicException("No se puede clonar un singleton");
	}

	public function __wakeup(){
		throw new \LogicException("No se puede deserializar un singleton");
	}

	private static function make() : self{
		$map = json_decode(
			\pocketmine\data\compat_file_get_contents(\pocketmine\data\compat_path_join('item_upgrade_schemas', '1.12.0_item_id_to_block_id_map.json')),
			associative: true,
			flags: JSON_THROW_ON_ERROR
		);
		if(!is_array($map)){
			throw new \Error("Invalid blockitem ID mapping table, expected array as root type");
		}

		$builtMap = [];
		foreach(\pocketmine\data\compat_promote_keys($map) as $itemId => $blockId){
			if(!is_string($itemId)){
				throw new \Error("Invalid blockitem ID mapping table, expected string as key");
			}
			if(!is_string($blockId)){
				throw new \Error("Invalid blockitem ID mapping table, expected string as value");
			}
			$builtMap[$itemId] = $blockId;
		}

		return new self($builtMap);
	}

	

	private array $itemToBlock = [];
	

	private array $blockToItem = [];

	

	public function __construct(array $itemToBlock){
		foreach(\pocketmine\data\compat_stringify_keys($itemToBlock) as $itemId => $blockId){
			$this->itemToBlock[mb_strtolower($itemId, 'US-ASCII')] = $blockId;
			$this->blockToItem[mb_strtolower($blockId, 'US-ASCII')] = $itemId;
		}
	}

	public function itemIdToBlockId(string $itemId) : ?string{
		return $this->itemToBlock[mb_strtolower($itemId, 'US-ASCII')] ?? null;
	}

	public function blockIdToItemId(string $blockId) : ?string{
		
		return $this->blockToItem[mb_strtolower($blockId, 'US-ASCII')] ?? null;
	}
}

}

namespace pocketmine\data\bedrock\item\upgrade\model {

/** Puerto PM5 de ItemIdMetaUpgradeSchemaModel (class). */
final class ItemIdMetaUpgradeSchemaModel{

	

	public array $renamedIds = [];

	

	public array $remappedMetas = [];
}

}

namespace pocketmine\data\java {

/** Puerto PM5 de GameModeIdMap (class). */
use pocketmine\player\GameMode;
use pocketmine\utils\SingletonTrait;
use function array_key_exists;
use function spl_object_id;

final class GameModeIdMap{
	use SingletonTrait;

	// El GameMode del puente es una clase de constantes int, no un enum: no existe cases().
	public function fromId(int $id) : GameMode|int|null{
		return match($id){
			0 => GameMode::SURVIVAL,
			1 => GameMode::CREATIVE,
			2 => GameMode::ADVENTURE,
			3 => GameMode::SPECTATOR,
			default => null
		};
	}

	public function toId(GameMode|int $mode) : int{
		if(is_int($mode)){
			if($mode < 0 || $mode > 3){
				throw new \InvalidArgumentException("Game mode $mode does not have a mapped ID");
			}
			return $mode;
		}
		throw new \InvalidArgumentException("El puente no usa objetos GameMode; pase la constante int");
	}
}

}

namespace pocketmine\data\runtime {

/** Puerto PM5 de RuntimeDataReader (class). */
use pocketmine\block\utils\BrewingStandSlot;
use pocketmine\block\utils\RailConnectionInfo;
use pocketmine\block\utils\WallConnectionType;
use pocketmine\math\Axis;
use pocketmine\math\Facing;
use function get_class;
use function intdiv;
use function log;
use function spl_object_id;

final class RuntimeDataReader implements RuntimeDataDescriber{
	use LegacyRuntimeEnumDescriberTrait;

	private int $offset = 0;

	public function __construct(
		private int $maxBits,
		private int $value
	){}

	public function readInt(int $bits) : int{
		$bitsLeft = $this->maxBits - $this->offset;
		if($bits > $bitsLeft){
			throw new \InvalidArgumentException("No bits left in buffer (need $bits, have $bitsLeft");
		}

		$value = ($this->value >> $this->offset) & ~(~0 << $bits);
		$this->offset += $bits;
		return $value;
	}

	public function int(int $bits, int &$value) : void{
		$value = $this->readInt($bits);
	}

	

	public function boundedInt(int $bits, int $min, int $max, int &$value) : void{
		$offset = $this->offset;
		$this->boundedIntAuto($min, $max, $value);
		$actualBits = $this->offset - $offset;
		if($this->offset !== $offset + $bits){
			throw new \InvalidArgumentException("Bits should be $actualBits for the given bounds, but received $bits. Use boundedIntAuto() for automatic bits calculation.");
		}
	}

	private function readBoundedIntAuto(int $min, int $max) : int{
		$bits = ((int) log($max - $min, 2)) + 1;
		$result = $this->readInt($bits) + $min;
		if($result < $min || $result > $max){
			throw new InvalidSerializedRuntimeDataException("Value is outside the range $min - $max");
		}
		return $result;
	}

	public function boundedIntAuto(int $min, int $max, int &$value) : void{
		$value = $this->readBoundedIntAuto($min, $max);
	}

	protected function readBool() : bool{
		return $this->readInt(1) === 1;
	}

	public function bool(bool &$value) : void{
		$value = $this->readBool();
	}

	public function horizontalFacing(int &$facing) : void{
		$facing = match($this->readInt(2)){
			0 => Facing::NORTH,
			1 => Facing::EAST,
			2 => Facing::SOUTH,
			3 => Facing::WEST,
			default => throw new \Error("Unreachable")
		};
	}

	

	public function facingFlags(array &$faces) : void{
		$result = [];
		foreach(Facing::ALL as $facing){
			if($this->readBool()){
				$result[$facing] = $facing;
			}
		}

		$faces = $result;
	}

	

	public function horizontalFacingFlags(array &$faces) : void{
		$result = [];
		foreach(Facing::HORIZONTAL as $facing){
			if($this->readBool()){
				$result[$facing] = $facing;
			}
		}

		$faces = $result;
	}

	public function facing(int &$facing) : void{
		$facing = match($this->readInt(3)){
			0 => Facing::DOWN,
			1 => Facing::UP,
			2 => Facing::NORTH,
			3 => Facing::SOUTH,
			4 => Facing::WEST,
			5 => Facing::EAST,
			default => throw new InvalidSerializedRuntimeDataException("Invalid facing value")
		};
	}

	public function facingExcept(int &$facing, int $except) : void{
		$result = 0;
		$this->facing($result);
		if($result === $except){
			throw new InvalidSerializedRuntimeDataException("Illegal facing value");
		}

		$facing = $result;
	}

	public function axis(int &$axis) : void{
		$axis = match($this->readInt(2)){
			0 => Axis::X,
			1 => Axis::Z,
			2 => Axis::Y,
			default => throw new InvalidSerializedRuntimeDataException("Invalid axis value")
		};
	}

	public function horizontalAxis(int &$axis) : void{
		$axis = match($this->readInt(1)){
			0 => Axis::X,
			1 => Axis::Z,
			default => throw new \Error("Unreachable")
		};
	}

	

	public function wallConnections(array &$connections) : void{
		$result = [];
		$offset = 0;
		$packed = $this->readBoundedIntAuto(0, (3 ** 4) - 1);
		foreach(Facing::HORIZONTAL as $facing){
			$type = intdiv($packed,  (3 ** $offset)) % 3;
			if($type !== 0){
				$result[$facing] = match($type){
					1 => WallConnectionType::SHORT,
					2 => WallConnectionType::TALL,
					default => throw new \Error("Unreachable")
				};
			}
			$offset++;
		}

		$connections = $result;
	}

	

	public function brewingStandSlots(array &$slots) : void{
		$this->enumSet($slots, BrewingStandSlot::cases());
	}

	public function railShape(int &$railShape) : void{
		$result = $this->readInt(4);
		if(!isset(RailConnectionInfo::CONNECTIONS[$result]) && !isset(RailConnectionInfo::CURVE_CONNECTIONS[$result])){
			throw new InvalidSerializedRuntimeDataException("Invalid rail shape $result");
		}

		$railShape = $result;
	}

	public function straightOnlyRailShape(int &$railShape) : void{
		$result = $this->readInt(3);
		if(!isset(RailConnectionInfo::CONNECTIONS[$result])){
			throw new InvalidSerializedRuntimeDataException("No rail shape matches meta $result");
		}

		$railShape = $result;
	}

	public function int32(int $value) : void{
		// Por valor en el contrato del puente: no hay nada que leer.
	}

	public function byte(int $value) : void{
		// Por valor en el contrato del puente: no hay nada que leer.
	}

	public function float(float $value) : void{
		// Por valor en el contrato del puente: no hay nada que leer.
	}

	public function string(string $value) : void{
		// Por valor en el contrato del puente: no hay nada que leer.
	}

	public function enum(mixed &$case) : void{
		if(!$case instanceof \UnitEnum){
			throw new \InvalidArgumentException("Se esperaba un UnitEnum");
		}
		$metadata = RuntimeEnumMetadata::from($case);
		$raw = $this->readInt($metadata->bits);
		$result = $metadata->intToEnum($raw);
		if($result === null){
			throw new InvalidSerializedRuntimeDataException("Invalid serialized value $raw for " . get_class($case));
		}

		$case = $result;
	}

	public function enumSet(array &$set, array $allCases) : void{
		$result = [];
		foreach($allCases as $case){
			if($this->readBool()){
				$result[spl_object_id($case)] = $case;
			}
		}
		$set = $result;
	}

	public function getOffset() : int{ return $this->offset; }
}

}

namespace pocketmine\data\runtime {

/** Puerto PM5 de RuntimeDataSizeCalculator (class). */
use pocketmine\block\utils\BrewingStandSlot;
use pocketmine\math\Facing;
use function count;
use function log;

final class RuntimeDataSizeCalculator implements RuntimeDataDescriber{
	use LegacyRuntimeEnumDescriberTrait;

	private int $bits = 0;

	protected function addBits(int $bits) : void{
		$this->bits += $bits;
	}

	public function getBitsUsed() : int{
		return $this->bits;
	}

	public function int(int $bits, int &$value) : void{
		$this->addBits($bits);
	}

	

	public function boundedInt(int $bits, int $min, int $max, int &$value) : void{
		$currentBits = $this->bits;
		$this->boundedIntAuto($min, $max, $value);
		$actualBits = $this->bits - $currentBits;
		if($actualBits !== $bits){
			throw new \InvalidArgumentException("Bits should be $actualBits for the given bounds, but received $bits. Use boundedIntAuto() for automatic bits calculation.");
		}
	}

	public function boundedIntAuto(int $min, int $max, int &$value) : void{
		$this->addBits(((int) log($max - $min, 2)) + 1);
	}

	public function bool(bool &$value) : void{
		$this->addBits(1);
	}

	public function horizontalFacing(int &$facing) : void{
		$this->addBits(2);
	}

	public function facingFlags(array &$faces) : void{
		$this->addBits(count(Facing::ALL));
	}

	public function horizontalFacingFlags(array &$faces) : void{
		$this->addBits(count(Facing::HORIZONTAL));
	}

	public function facing(int &$facing) : void{
		$this->addBits(3);
	}

	public function facingExcept(int &$facing, int $except) : void{
		$this->facing($facing);
	}

	public function axis(int &$axis) : void{
		$this->addBits(2);
	}

	public function horizontalAxis(int &$axis) : void{
		$this->addBits(1);
	}

	public function wallConnections(array &$connections) : void{
		$this->addBits(7);
	}

	public function brewingStandSlots(array &$slots) : void{
		$this->addBits(count(BrewingStandSlot::cases()));
	}

	public function railShape(int &$railShape) : void{
		$this->addBits(4);
	}

	public function straightOnlyRailShape(int &$railShape) : void{
		$this->addBits(3);
	}

	public function int32(int $value) : void{
		$this->addBits(32);
	}

	public function byte(int $value) : void{
		$this->addBits(8);
	}

	public function float(float $value) : void{
		$this->addBits(32);
	}

	public function string(string $value) : void{
		$this->addBits(strlen($value) * 8);
	}

	public function enum(mixed &$case) : void{
		if(!$case instanceof \UnitEnum){
			throw new \InvalidArgumentException("Se esperaba un UnitEnum");
		}
		$metadata = RuntimeEnumMetadata::from($case);
		$this->addBits($metadata->bits);
	}

	public function enumSet(array &$set, array $allCases) : void{
		$this->addBits(count($allCases));
	}
}

}

namespace pocketmine\data\runtime {

/** Puerto PM5 de RuntimeEnumMetadata (class). */
use function ceil;
use function count;
use function log;
use function spl_object_id;
use function usort;



final class RuntimeEnumMetadata{
	public readonly int $bits;

	

	private readonly array $intToEnum;
	

	private readonly array $enumToInt;

	

	public function __construct(
		array $members
	){
		usort($members, fn(\UnitEnum $a, \UnitEnum $b) => $a->name <=> $b->name); 

		$this->bits = (int) ceil(log(count($members), 2));
		$this->intToEnum = $members; 

		$reversed = [];
		foreach($this->intToEnum as $int => $enum){
			$reversed[spl_object_id($enum)] = $int;
		}

		$this->enumToInt = $reversed;
	}

	

	public function intToEnum(int $value) : ?object{
		return $this->intToEnum[$value] ?? null;
	}

	

	public function enumToInt(object $enum) : int{
		return $this->enumToInt[spl_object_id($enum)];
	}

	

	private static array $cache = [];

	

	public static function from(\UnitEnum $case) : self{
		$class = $case::class;
		
		$metadata = self::$cache[$class] ?? null;
		if($metadata === null){
			

			$cases = $case::cases();
			self::$cache[$class] = $metadata = new self($cases);
		}

		return $metadata;
	}
}

}
