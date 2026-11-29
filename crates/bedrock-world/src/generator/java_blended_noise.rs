//! Vanilla 26.3 / 1.18+ `old_blended_noise` density function (`base_3d_noise`).
//!
//! Rebuilt directly from Minecraft 26.3 official bytecode (`BlendedNoise.class`,
//! `NoiseStack.class`, `SmearedPerlinNoise.class`).
//!
//! Seeded via world seed and MD5 hash of "minecraft:terrain":
//! - Lower limit noise: 16 octaves (-15..=0), amplitude sum = 0.9999847412109375
//! - Upper limit noise: 16 octaves (-15..=0), amplitude sum = 0.9999847412109375
//! - Main noise: 8 octaves (-7..=0), amplitude sum = 12.75
//! - Lerp selector: clamp(main + 0.5, 0.0, 1.0)

use super::java_biomes::{Perlin, Xoroshiro128PlusPlus};

/// Vanilla multiplies both scales by 684.412 before sampling.
const COORDINATE_SCALE: f64 = 684.412;

#[derive(Debug, Clone)]
struct FbmLayer {
    perlin: Perlin,
    frequency: f64,
    amplitude: f64,
}

/// Blended terrain noise (26.3 architecture).
#[derive(Debug, Clone)]
pub struct BlendedNoise {
    lower: Vec<FbmLayer>,
    upper: Vec<FbmLayer>,
    main: Vec<FbmLayer>,
    xz_multiplier: f64,
    y_multiplier: f64,
    xz_factor: f64,
    y_factor: f64,
    limit_smear: f64,
    main_smear: f64,
}

impl BlendedNoise {
    /// Builds the standard overworld `base_3d_noise` sampler for a world seed.
    pub fn base_3d_noise(seed: u64) -> Self {
        Self::new(seed, 0.25, 0.125, 80.0, 160.0, 8.0)
    }

    /// Builds a sampler with explicit parameters matching Minecraft 26.3 `BlendedNoise`.
    pub fn new(
        seed: u64,
        xz_scale: f64,
        y_scale: f64,
        xz_factor: f64,
        y_factor: f64,
        smear_scale_multiplier: f64,
    ) -> Self {
        let xz_multiplier = COORDINATE_SCALE * xz_scale;
        let y_multiplier = COORDINATE_SCALE * y_scale;
        let limit_smear = y_multiplier * smear_scale_multiplier;
        let main_smear = limit_smear / y_factor;

        let mut positional = Xoroshiro128PlusPlus::from_seed(seed);
        let low = positional.next_long();
        let high = positional.next_long();
        // MD5 of "minecraft:terrain": (0x1ee55522_2ef96f14, 0xe2bedfdb_ebe43d33)
        let mut random = Xoroshiro128PlusPlus {
            lo: low ^ 0x1ee55522_2ef96f14,
            hi: high ^ 0xe2bedfdb_ebe43d33,
        };

        let create_fbm = |random: &mut Xoroshiro128PlusPlus, first_octave: i32, total_amp: f64| -> Vec<FbmLayer> {
            let octaves = (-first_octave + 1) as usize;
            let mut factor = total_amp / ((1u64 << octaves) as f64 - 1.0);
            let mut freq = 1.0;
            let mut layers = Vec::with_capacity(octaves);
            for _ in 0..octaves {
                let perlin = Perlin::from_xoroshiro(random);
                layers.push(FbmLayer {
                    perlin,
                    frequency: freq,
                    amplitude: factor,
                });
                freq /= 2.0;
                factor *= 2.0;
            }
            layers
        };

        let lower = create_fbm(&mut random, -15, 0.9999847412109375);
        let upper = create_fbm(&mut random, -15, 0.9999847412109375);
        let main = create_fbm(&mut random, -7, 12.75);

        Self {
            lower,
            upper,
            main,
            xz_multiplier,
            y_multiplier,
            xz_factor,
            y_factor,
            limit_smear,
            main_smear,
        }
    }

    /// Samples the blended noise at a block position (x, y, z).
    pub fn sample(&self, x: f64, y: f64, z: f64) -> f64 {
        let limit_x = x * self.xz_multiplier;
        let limit_y = y * self.y_multiplier;
        let limit_z = z * self.xz_multiplier;

        let main_x = limit_x / self.xz_factor;
        let main_y = limit_y / self.y_factor;
        let main_z = limit_z / self.xz_factor;

        let mut main_val = 0.0;
        for layer in &self.main {
            let f = layer.frequency;
            main_val += layer.amplitude * layer.perlin.sample_smeared(
                main_x * f,
                main_y * f,
                main_z * f,
                self.main_smear * f,
                main_y * f,
            );
        }

        let factor = (main_val + 0.5).clamp(0.0, 1.0);

        let mut lower_val = 0.0;
        if factor < 1.0 {
            for layer in &self.lower {
                let f = layer.frequency;
                lower_val += layer.amplitude * layer.perlin.sample_smeared(
                    limit_x * f,
                    limit_y * f,
                    limit_z * f,
                    self.limit_smear * f,
                    limit_y * f,
                );
            }
        }

        let mut upper_val = 0.0;
        if factor > 0.0 {
            for layer in &self.upper {
                let f = layer.frequency;
                upper_val += layer.amplitude * layer.perlin.sample_smeared(
                    limit_x * f,
                    limit_y * f,
                    limit_z * f,
                    self.limit_smear * f,
                    limit_y * f,
                );
            }
        }

        if factor <= 0.0 {
            lower_val
        } else if factor >= 1.0 {
            upper_val
        } else {
            lower_val + factor * (upper_val - lower_val)
        }
    }
}
