//! Bedrock potion effects: IDs, potion metadata table and the vanilla
//! attribute modifiers the server has to mirror.
//!
//! The IDs are the Bedrock network ids (PM `EffectIds`), not the Java
//! registry ids. Durations are ticks.

/// Speed (1): +20% movement per level.
pub const SPEED: u32 = 1;
pub const SLOWNESS: u32 = 2;
pub const HASTE: u32 = 3;
pub const MINING_FATIGUE: u32 = 4;
pub const STRENGTH: u32 = 5;
pub const INSTANT_HEALTH: u32 = 6;
pub const INSTANT_DAMAGE: u32 = 7;
pub const JUMP_BOOST: u32 = 8;
pub const NAUSEA: u32 = 9;
pub const REGENERATION: u32 = 10;
pub const RESISTANCE: u32 = 11;
pub const FIRE_RESISTANCE: u32 = 12;
pub const WATER_BREATHING: u32 = 13;
pub const INVISIBILITY: u32 = 14;
pub const BLINDNESS: u32 = 15;
pub const NIGHT_VISION: u32 = 16;
pub const HUNGER: u32 = 17;
pub const WEAKNESS: u32 = 18;
pub const POISON: u32 = 19;
pub const WITHER: u32 = 20;
pub const HEALTH_BOOST: u32 = 21;
pub const ABSORPTION: u32 = 22;
pub const SATURATION: u32 = 23;
pub const LEVITATION: u32 = 24;
pub const FATAL_POISON: u32 = 25;
pub const CONDUIT_POWER: u32 = 26;
pub const SLOW_FALLING: u32 = 27;
pub const BAD_OMEN: u32 = 28;
pub const VILLAGE_HERO: u32 = 29;
pub const DARKNESS: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PotionEffect {
    pub id: u32,
    pub duration: i32,
    pub amplifier: u8,
    /// `EffectInstance::isVisible()`: false hides the particle trail.
    pub visible: bool,
}

impl PotionEffect {
    pub const fn new(id: u32, duration: i32, amplifier: u8) -> Self {
        Self {
            id,
            duration,
            amplifier,
            visible: true,
        }
    }

    pub const fn instant(id: u32, amplifier: u8) -> Self {
        Self {
            id,
            duration: 0,
            amplifier,
            visible: true,
        }
    }

    pub const fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub fn is_instant(&self) -> bool {
        self.duration == 0 && (self.id == INSTANT_HEALTH || self.id == INSTANT_DAMAGE)
    }
}

/// Effect id for a command name. Accepts the PM names with spaces or
/// underscores, the `minecraft:` prefix, and a few common aliases.
pub fn effect_id(name: &str) -> Option<u32> {
    let n = name
        .trim()
        .trim_start_matches("minecraft:")
        .to_ascii_lowercase()
        .replace([' ', '-'], "_");
    Some(match n.as_str() {
        "speed" | "swiftness" => SPEED,
        "slowness" => SLOWNESS,
        "haste" | "mining_haste" => HASTE,
        "mining_fatigue" | "fatigue" => MINING_FATIGUE,
        "strength" => STRENGTH,
        "instant_health" | "healing" => INSTANT_HEALTH,
        "instant_damage" | "harming" => INSTANT_DAMAGE,
        "jump_boost" | "jump" | "leaping" => JUMP_BOOST,
        "nausea" | "confusion" => NAUSEA,
        "regeneration" | "regen" => REGENERATION,
        "resistance" | "damage_resistance" => RESISTANCE,
        "fire_resistance" => FIRE_RESISTANCE,
        "water_breathing" => WATER_BREATHING,
        "invisibility" => INVISIBILITY,
        "blindness" => BLINDNESS,
        "night_vision" => NIGHT_VISION,
        "hunger" => HUNGER,
        "weakness" => WEAKNESS,
        "poison" => POISON,
        "wither" => WITHER,
        "health_boost" => HEALTH_BOOST,
        "absorption" => ABSORPTION,
        "saturation" => SATURATION,
        "levitation" => LEVITATION,
        "fatal_poison" => FATAL_POISON,
        "conduit_power" => CONDUIT_POWER,
        "slow_falling" => SLOW_FALLING,
        "bad_omen" => BAD_OMEN,
        "village_hero" | "hero_of_the_village" => VILLAGE_HERO,
        "darkness" => DARKNESS,
        _ => return None,
    })
}

pub fn effect_name(id: u32) -> &'static str {
    match id {
        SPEED => "speed",
        SLOWNESS => "slowness",
        HASTE => "haste",
        MINING_FATIGUE => "mining_fatigue",
        STRENGTH => "strength",
        INSTANT_HEALTH => "instant_health",
        INSTANT_DAMAGE => "instant_damage",
        JUMP_BOOST => "jump_boost",
        NAUSEA => "nausea",
        REGENERATION => "regeneration",
        RESISTANCE => "resistance",
        FIRE_RESISTANCE => "fire_resistance",
        WATER_BREATHING => "water_breathing",
        INVISIBILITY => "invisibility",
        BLINDNESS => "blindness",
        NIGHT_VISION => "night_vision",
        HUNGER => "hunger",
        WEAKNESS => "weakness",
        POISON => "poison",
        WITHER => "wither",
        HEALTH_BOOST => "health_boost",
        ABSORPTION => "absorption",
        SATURATION => "saturation",
        LEVITATION => "levitation",
        FATAL_POISON => "fatal_poison",
        CONDUIT_POWER => "conduit_power",
        SLOW_FALLING => "slow_falling",
        BAD_OMEN => "bad_omen",
        VILLAGE_HERO => "village_hero",
        DARKNESS => "darkness",
        _ => "unknown",
    }
}

/// PM `PotionType` effects for a Bedrock potion metadata value.
///
/// Slow Falling is empty in PM5 (`PotionType::SLOW_FALLING => []` with a
/// TODO), so it is intentionally empty here too.
pub fn potion_effects(meta: i32) -> Vec<PotionEffect> {
    use PotionEffect as E;
    match meta {
        5 => vec![E::new(NIGHT_VISION, 3600, 0)],
        6 => vec![E::new(NIGHT_VISION, 9600, 0)],
        7 => vec![E::new(INVISIBILITY, 3600, 0)],
        8 => vec![E::new(INVISIBILITY, 9600, 0)],
        9 => vec![E::new(JUMP_BOOST, 3600, 0)],
        10 => vec![E::new(JUMP_BOOST, 9600, 0)],
        11 => vec![E::new(JUMP_BOOST, 1800, 1)],
        12 => vec![E::new(FIRE_RESISTANCE, 3600, 0)],
        13 => vec![E::new(FIRE_RESISTANCE, 9600, 0)],
        14 => vec![E::new(SPEED, 3600, 0)],
        15 => vec![E::new(SPEED, 9600, 0)],
        16 => vec![E::new(SPEED, 1800, 1)],
        17 => vec![E::new(SLOWNESS, 1800, 0)],
        18 => vec![E::new(SLOWNESS, 4800, 0)],
        19 => vec![E::new(WATER_BREATHING, 3600, 0)],
        20 => vec![E::new(WATER_BREATHING, 9600, 0)],
        21 => vec![E::instant(INSTANT_HEALTH, 0)],
        22 => vec![E::instant(INSTANT_HEALTH, 1)],
        23 => vec![E::instant(INSTANT_DAMAGE, 0)],
        24 => vec![E::instant(INSTANT_DAMAGE, 1)],
        25 => vec![E::new(POISON, 900, 0)],
        26 => vec![E::new(POISON, 2400, 0)],
        27 => vec![E::new(POISON, 440, 1)],
        28 => vec![E::new(REGENERATION, 900, 0)],
        29 => vec![E::new(REGENERATION, 2400, 0)],
        30 => vec![E::new(REGENERATION, 440, 1)],
        31 => vec![E::new(STRENGTH, 3600, 0)],
        32 => vec![E::new(STRENGTH, 9600, 0)],
        33 => vec![E::new(STRENGTH, 1800, 1)],
        34 => vec![E::new(WEAKNESS, 1800, 0)],
        35 => vec![E::new(WEAKNESS, 4800, 0)],
        36 => vec![E::new(WITHER, 800, 1)],
        37 => vec![E::new(SLOWNESS, 400, 3), E::new(RESISTANCE, 400, 2)],
        38 => vec![E::new(SLOWNESS, 800, 3), E::new(RESISTANCE, 800, 2)],
        39 => vec![E::new(SLOWNESS, 400, 5), E::new(RESISTANCE, 400, 3)],
        42 => vec![E::new(SLOWNESS, 400, 3)],
        _ => Vec::new(),
    }
}

/// Bedrock movement multiplier: Speed adds 20% per level, Slowness removes
/// 15% per level. The result is clamped so the client never gets a negative
/// attribute.
pub fn movement_multiplier(effects: &[PotionEffect]) -> f32 {
    let mut multiplier = 1.0f32;
    for effect in effects {
        let level = f32::from(effect.amplifier) + 1.0;
        match effect.id {
            SPEED => multiplier += 0.2 * level,
            SLOWNESS => multiplier -= 0.15 * level,
            _ => {}
        }
    }
    multiplier.max(0.0)
}

/// Bedrock melee bonus: Strength +3 damage per level, Weakness -4 per level.
pub fn attack_damage_bonus(effects: &[PotionEffect]) -> f32 {
    let mut bonus = 0.0f32;
    for effect in effects {
        let level = f32::from(effect.amplifier) + 1.0;
        match effect.id {
            STRENGTH => bonus += 3.0 * level,
            WEAKNESS => bonus -= 4.0 * level,
            _ => {}
        }
    }
    bonus
}

/// Bedrock Resistance: 20% damage reduction per level (cap 100%).
pub fn resistance_reduction(effects: &[PotionEffect]) -> f32 {
    let level = effects
        .iter()
        .filter(|effect| effect.id == RESISTANCE)
        .map(|effect| u32::from(effect.amplifier) + 1)
        .max()
        .unwrap_or(0);
    (0.2 * level as f32).min(1.0)
}

pub fn has(effects: &[PotionEffect], id: u32) -> bool {
    effects.iter().any(|effect| effect.id == id)
}

/// PM `Effect::getColor()` for the potion particle tint.
const fn effect_color(id: u32) -> (u8, u8, u8) {
    match id {
        SPEED => (0x7c, 0xaf, 0xc6),
        SLOWNESS => (0x5a, 0x6c, 0x81),
        HASTE => (0xd9, 0xc0, 0x43),
        MINING_FATIGUE => (0x4a, 0x42, 0x17),
        STRENGTH => (0x93, 0x24, 0x23),
        INSTANT_HEALTH => (0xf8, 0x24, 0x23),
        INSTANT_DAMAGE => (0x43, 0x0a, 0x09),
        JUMP_BOOST => (0x22, 0xff, 0x4c),
        NAUSEA => (0x55, 0x1d, 0x4a),
        REGENERATION => (0xcd, 0x5c, 0xab),
        RESISTANCE => (0x99, 0x45, 0x3a),
        FIRE_RESISTANCE => (0xe4, 0x9a, 0x3a),
        WATER_BREATHING => (0x2e, 0x52, 0x99),
        INVISIBILITY => (0x7f, 0x83, 0x92),
        BLINDNESS => (0x1f, 0x1f, 0x23),
        NIGHT_VISION => (0x1f, 0x1f, 0xa1),
        HUNGER => (0x58, 0x76, 0x53),
        WEAKNESS => (0x48, 0x4d, 0x48),
        POISON | FATAL_POISON => (0x4e, 0x93, 0x31),
        WITHER => (0x35, 0x2a, 0x27),
        HEALTH_BOOST => (0xf8, 0x7d, 0x23),
        ABSORPTION => (0x25, 0x52, 0xa5),
        SATURATION => (0xf8, 0x24, 0x23),
        LEVITATION => (0xce, 0xff, 0xff),
        CONDUIT_POWER => (0x1d, 0xc2, 0xd1),
        DARKNESS => (0x29, 0x27, 0x21),
        _ => (0xff, 0xff, 0xff),
    }
}

/// PM `SplashPotion::onHit()`: the splash particle event data is the mixed
/// ARGB color of the potion effects (water uses `DEFAULT_COLOR` 0x385dc6).
pub fn potion_color(meta: i32) -> i32 {
    let effects = potion_effects(meta);
    if effects.is_empty() {
        return 0xFF38_5DC6u32 as i32;
    }
    let (mut r, mut g, mut b, mut count) = (0u32, 0u32, 0u32, 0u32);
    for effect in effects {
        let (er, eg, eb) = effect_color(effect.id);
        // `onHit()` pushes one color per effect level before `Color::mix`.
        for _ in 0..=effect.amplifier {
            r += u32::from(er);
            g += u32::from(eg);
            b += u32::from(eb);
            count += 1;
        }
    }
    let argb = 0xFF00_0000 | ((r / count) << 16) | ((g / count) << 8) | (b / count);
    argb as i32
}

/// One effect produced by a splash potion or an area-effect cloud: the
/// instance to add plus the `potency` the vanilla code uses for instant
/// effects (timed effects already carry their scaled duration).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppliedEffect {
    pub effect: PotionEffect,
    pub potency: f32,
}

/// PM `SplashPotion::onHit()`: timed effects last `0.75 * distance` of the
/// potion duration (dropped when under one second); instant effects get the
/// raw distance multiplier as potency.
pub fn splash_effects(meta: i32, distance_multiplier: f32) -> Vec<AppliedEffect> {
    let multiplier = distance_multiplier.clamp(0.0, 1.0);
    potion_effects(meta)
        .into_iter()
        .filter_map(|effect| {
            if effect.is_instant() {
                return Some(AppliedEffect {
                    effect,
                    potency: multiplier,
                });
            }
            let duration = (effect.duration as f32 * 0.75 * multiplier).round() as i32;
            (duration >= 20).then_some(AppliedEffect {
                effect: PotionEffect {
                    duration,
                    ..effect
                },
                potency: 1.0,
            })
        })
        .collect()
}

/// PM `AreaEffectCloud::entityBaseTick()`: timed effects are quartered and
/// reapplied every 40 ticks; instant effects use potency `0.5`.
pub fn cloud_effects(meta: i32) -> Vec<AppliedEffect> {
    potion_effects(meta)
        .into_iter()
        .map(|effect| {
            if effect.is_instant() {
                AppliedEffect {
                    effect,
                    potency: 0.5,
                }
            } else {
                AppliedEffect {
                    effect: PotionEffect {
                        duration: (effect.duration as f32 / 4.0).round() as i32,
                        ..effect
                    },
                    potency: 1.0,
                }
            }
        })
        .collect()
}

/// Ticks between the periodic pulses of an effect.
///
/// PM `PoisonEffect::getApplyInterval` is `25 >> amplifier`,
/// `WitherEffect` is `40 >> amplifier` and `RegenerationEffect` is
/// `50 >> amplifier`; each is floored at one tick.
pub fn pulse_interval(id: u32, amplifier: u8) -> i32 {
    let base = match id {
        POISON | FATAL_POISON => 25,
        WITHER => 40,
        REGENERATION => 50,
        // PM `Effect::getApplyInterval()` defaults to 0 (no periodic tick).
        _ => return 0,
    };
    (base >> amplifier.min(5)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_names_and_ids() {
        assert_eq!(effect_id("Speed"), Some(SPEED));
        assert_eq!(effect_id("minecraft:jump-boost"), Some(JUMP_BOOST));
        assert_eq!(effect_id("instant health"), Some(INSTANT_HEALTH));
        assert_eq!(effect_id("hero_of_the_village"), Some(VILLAGE_HERO));
        assert_eq!(effect_id("nope"), None);
        assert_eq!(effect_name(REGENERATION), "regeneration");
    }

    #[test]
    fn potion_table_matches_pm() {
        assert_eq!(potion_effects(14), vec![PotionEffect::new(SPEED, 3600, 0)]);
        assert_eq!(potion_effects(16), vec![PotionEffect::new(SPEED, 1800, 1)]);
        assert_eq!(potion_effects(27), vec![PotionEffect::new(POISON, 440, 1)]);
        assert_eq!(potion_effects(36), vec![PotionEffect::new(WITHER, 800, 1)]);
        assert_eq!(
            potion_effects(39),
            vec![
                PotionEffect::new(SLOWNESS, 400, 5),
                PotionEffect::new(RESISTANCE, 400, 3)
            ]
        );
        assert!(
            potion_effects(40).is_empty(),
            "PM leaves Slow Falling empty"
        );
        assert!(potion_effects(4).is_empty(), "Awkward has no effects");
    }

    #[test]
    fn attribute_modifiers() {
        let speed = [PotionEffect::new(SPEED, 100, 1)];
        assert!((movement_multiplier(&speed) - 1.4).abs() < 1e-6);
        let slowness = [PotionEffect::new(SLOWNESS, 100, 0)];
        assert!((movement_multiplier(&slowness) - 0.85).abs() < 1e-6);
        let strength = [PotionEffect::new(STRENGTH, 100, 0)];
        assert!((attack_damage_bonus(&strength) - 3.0).abs() < 1e-6);
        let weakness = [PotionEffect::new(WEAKNESS, 100, 1)];
        assert!((attack_damage_bonus(&weakness) + 8.0).abs() < 1e-6);
        let resistance = [PotionEffect::new(RESISTANCE, 100, 2)];
        assert!((resistance_reduction(&resistance) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn splash_scales_timed_duration_and_instant_potency() {
        let effects = splash_effects(14, 0.5);
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].effect.id, SPEED);
        assert_eq!(effects[0].effect.duration, 1350);
        assert_eq!(effects[0].potency, 1.0);

        let instant = splash_effects(21, 0.5);
        assert_eq!(instant.len(), 1);
        assert!(instant[0].effect.is_instant());
        assert_eq!(instant[0].potency, 0.5);

        assert!(splash_effects(14, 0.0).is_empty(), "under one second");
    }

    #[test]
    fn splash_color_mixes_effect_colors_and_falls_back_to_water() {
        assert_eq!(potion_color(14), 0xFF7C_AFC6u32 as i32);
        assert_eq!(potion_color(0), 0xFF38_5DC6u32 as i32);

        // Slowness IV (4 parts 0x5a6c81) + Resistance III (3 parts 0x99453a).
        let mixed = potion_color(37) as u32;
        assert_eq!((mixed >> 16) & 0xff, (4 * 0x5a + 3 * 0x99) / 7);
        assert_eq!((mixed >> 8) & 0xff, (4 * 0x6c + 3 * 0x45) / 7);
        assert_eq!(mixed & 0xff, (4 * 0x81 + 3 * 0x3a) / 7);
    }

    #[test]
    fn cloud_quarters_duration_and_halves_instant_potency() {
        let effects = cloud_effects(14);
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].effect.duration, 900);

        let instant = cloud_effects(23);
        assert!(instant[0].effect.is_instant());
        assert_eq!(instant[0].potency, 0.5);
    }

    #[test]
    fn pulse_interval_halves() {
        assert_eq!(pulse_interval(SPEED, 0), 0);
        assert_eq!(pulse_interval(POISON, 0), 25);
        assert_eq!(pulse_interval(POISON, 1), 12);
        assert_eq!(pulse_interval(WITHER, 0), 40);
        assert_eq!(pulse_interval(REGENERATION, 2), 12);
        assert_eq!(pulse_interval(REGENERATION, 200), 1);
    }
}
