//! Minecraft Java 1.18+ / 26.3 world carvers, ported from Horizon.
//!
//! Source: `horizon-core/src/carving.rs`, `carving/ellipsoid.rs`,
//! `horizon-world/src/worldgen/carver.rs`, `carver/canyon.rs` and
//! `carver/generation.rs`, with the parameter values of the pinned vanilla
//! 26.3 `data/minecraft/worldgen/carver/{cave,cave_extra_underground,canyon}.json`.
//!
//! The carving pass builds one union mask over the 17x17 origin neighbourhood
//! (every origin's biome carvers, each with its own ordinal legacy seed) and
//! then applies that mask to the chunk. Carved cells become air (or lava below
//! the carver's lava level) only where the block is carver-replaceable, which
//! is what keeps the pass from eating water, bedrock or already-carved cells.

use crate::block_id;
use crate::chunk::Chunk;

/// Java `java.util.Random` 48-bit Linear Congruential Generator.
#[derive(Debug, Clone)]
pub struct LegacyRandom {
    pub state: u64,
}

impl LegacyRandom {
    const MULTIPLIER: u64 = 0x5_deec_e66d;
    const MASK: u64 = (1 << 48) - 1;

    pub fn new(seed: i64) -> Self {
        let mut random = Self { state: 0 };
        random.set_seed(seed);
        random
    }

    pub fn set_seed(&mut self, seed: i64) {
        self.state = (seed as u64 ^ Self::MULTIPLIER) & Self::MASK;
    }

    pub fn bits(&mut self, count: u32) -> i32 {
        self.state = self.state.wrapping_mul(Self::MULTIPLIER).wrapping_add(11) & Self::MASK;
        (self.state >> (48 - count)) as i32
    }

    pub fn next_int(&mut self) -> i32 {
        self.bits(32)
    }

    /// `RandomSource.nextIntBound`: power-of-two bounds take the high bits.
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        if (bound & (bound - 1)) == 0 {
            return ((i64::from(bound) * i64::from(self.bits(31))) >> 31) as i32;
        }
        loop {
            let bits = self.bits(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }

    pub fn next_int_between_inclusive(&mut self, min: i32, max: i32) -> i32 {
        if min >= max {
            return min;
        }
        self.next_int_bound(max.wrapping_sub(min).wrapping_add(1)) + min
    }

    pub fn next_long(&mut self) -> i64 {
        let high = (i64::from(self.bits(32))) << 32;
        high.wrapping_add(i64::from(self.bits(32)))
    }

    pub fn next_float(&mut self) -> f32 {
        self.bits(24) as f32 * (1.0 / 16_777_216.0)
    }

    pub fn next_double(&mut self) -> f64 {
        let high = (self.bits(26) as f64) * 134_217_728.0;
        high + (self.bits(27) as f64)
    }
}

/// Java's `WorldgenRandom.setLargeFeatureSeed`.
pub fn large_feature_random(seed: i64, origin_x: i32, origin_z: i32) -> LegacyRandom {
    let mut random = LegacyRandom::new(seed);
    let x = random.next_long();
    let z = random.next_long();
    random.set_seed(i64::from(origin_x).wrapping_mul(x) ^ i64::from(origin_z).wrapping_mul(z) ^ seed);
    random
}

// ---------------------------------------------------------------------------
// Value providers (`FloatProvider` / `IntProvider` subsets used by carvers).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum FloatProvider {
    Constant(f32),
    /// `next_float() * (max - min) + min`
    Uniform { min: f32, max: f32 },
    /// Two draws: one over the middle, one over the slope.
    Trapezoid { min: f32, max: f32, plateau: f32 },
}

impl FloatProvider {
    pub fn sample(&self, random: &mut LegacyRandom) -> f32 {
        match *self {
            Self::Constant(value) => value,
            Self::Uniform { min, max } => random.next_float() * (max - min) + min,
            Self::Trapezoid { min, max, plateau } => {
                let range = max - min;
                let slope = (range - plateau) / 2.0;
                let middle = range - slope;
                (min + random.next_float() * middle) + random.next_float() * slope
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum IntProvider {
    Constant(i32),
    Uniform { min: i32, max: i32 },
    /// Three shrinking draws: strongly favours the bottom of the range.
    VeryBiasedToBottom { min: i32, max: i32 },
}

impl IntProvider {
    pub fn sample(&self, random: &mut LegacyRandom) -> i32 {
        match *self {
            Self::Constant(value) => value,
            Self::Uniform { min, max } => random.next_int_between_inclusive(min, max),
            Self::VeryBiasedToBottom { min, max } => {
                let mut value = random.next_int_bound(max.wrapping_sub(min).wrapping_add(1));
                value = random.next_int_bound(value.wrapping_add(1));
                value = random.next_int_bound(value.wrapping_add(1));
                min.wrapping_add(value)
            }
        }
    }
}

/// `HeightProvider` as a uniform inclusive range of absolute Y.
#[derive(Clone, Copy, Debug)]
pub struct HeightProvider {
    pub min: i32,
    pub max: i32,
}

impl HeightProvider {
    pub fn sample(&self, random: &mut LegacyRandom) -> i32 {
        random.next_int_between_inclusive(self.min, self.max)
    }
}

// ---------------------------------------------------------------------------
// Geometry: `CarvingMask`, reachability and the shared ellipsoid traversal.
// ---------------------------------------------------------------------------

const MASK_MAX_BITS: usize = 1 << 24;

/// Bits are contiguous in Y, then Z, then X (Horizon `CarvingMask`).
#[derive(Clone, Debug)]
pub struct CarvingMask {
    min_y: i32,
    max_y: i32,
    height: i32,
    words: Vec<u64>,
    used_words: usize,
}

impl CarvingMask {
    pub fn new(min_y: i32, max_y: i32) -> Self {
        let height = (i64::from(max_y) - i64::from(min_y) + 1).clamp(1, 4064) as i32;
        Self {
            min_y,
            max_y: min_y.wrapping_add(height).wrapping_sub(1),
            height,
            words: vec![0; (height as usize * 256).div_ceil(64)],
            used_words: 0,
        }
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.max_y
    }

    pub fn is_empty(&self) -> bool {
        self.used_words == 0
    }

    fn carve(&mut self, x: i32, y: i32, z: i32) {
        let index = y
            .wrapping_sub(self.min_y)
            .wrapping_add(z.wrapping_add(x.wrapping_shl(4)).wrapping_mul(self.height));
        if index < 0 || index as usize >= MASK_MAX_BITS {
            return;
        }
        let index = index as usize;
        let word = index / 64;
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        self.words[word] |= 1 << (index & 63);
        self.used_words = self.used_words.max(word + 1);
    }

    /// Ascending packed runs, split at column boundaries. Mirrors
    /// `CarvingMask::columns` so the apply pass visits cells in vanilla order.
    pub fn columns(&self) -> impl Iterator<Item = CarvingColumn> + '_ {
        let mut cursor = MaskCursor::default();
        std::iter::from_fn(move || cursor.next(self))
    }

    fn next_set(&self, from: usize) -> Option<usize> {
        let mut word = from / 64;
        if word >= self.used_words {
            return None;
        }
        let mut bits = self.words[word] & (u64::MAX << (from & 63));
        loop {
            if bits != 0 {
                return Some(word * 64 + bits.trailing_zeros() as usize);
            }
            word += 1;
            if word == self.used_words {
                return None;
            }
            bits = self.words[word];
        }
    }

    fn next_clear(&self, from: usize) -> usize {
        let mut word = from / 64;
        let mut bits = !self.words[word] & (u64::MAX << (from & 63));
        loop {
            if bits != 0 {
                return word * 64 + bits.trailing_zeros() as usize;
            }
            word += 1;
            if word == self.used_words {
                return word * 64;
            }
            bits = !self.words[word];
        }
    }
}

/// A contiguous carved interval in a local chunk column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarvingColumn {
    pub x: i32,
    pub z: i32,
    pub min_y: i32,
    pub max_y: i32,
}

#[derive(Default)]
struct MaskCursor {
    search: usize,
    run: Option<(usize, usize, usize)>,
}

impl MaskCursor {
    fn next(&mut self, mask: &CarvingMask) -> Option<CarvingColumn> {
        let height = mask.height as usize;
        let (start, end, column) = match self.run {
            Some(run) => run,
            None => {
                let start = mask.next_set(self.search)?;
                let end = mask.next_clear(start) - 1;
                self.search = end + 1;
                (start, end, start / height)
            }
        };
        self.run = (column < end / height).then_some((start, end, column + 1));
        let base = column * height;
        Some(CarvingColumn {
            x: ((column >> 4) & 15) as i32,
            z: (column & 15) as i32,
            min_y: mask.min_y.wrapping_add(start.saturating_sub(base) as i32),
            max_y: mask
                .min_y
                .wrapping_add((end - base).min(height - 1) as i32),
        })
    }
}

/// Tests a cave/canyon path against the target chunk's centre, exactly as
/// `WorldCarver.canReach` does (thickness rounds in float, distances in double).
pub fn can_reach(chunk_x: i32, chunk_z: i32, x: f64, z: f64, step: i32, end: i32, thickness: f32) -> bool {
    let dx = x - f64::from(chunk_x.wrapping_shl(4).wrapping_add(8));
    let dz = z - f64::from(chunk_z.wrapping_shl(4).wrapping_add(8));
    let remaining = f64::from(end.wrapping_sub(step));
    let radius = f64::from((thickness + 2.0) + 16.0);
    dx * dx + dz * dz - remaining * remaining <= radius * radius
}

/// Visit candidate cells in X/Z/descending-Y order. The lower Y limit is
/// exclusive; normalized vertical coordinates use Y - 0.5. `skip` receives the
/// normalized offset and the absolute Y. At most 2^24 candidates per path.
fn carve_ellipsoid(
    chunk_x: i32,
    chunk_z: i32,
    center: [f64; 3],
    horizontal: f64,
    vertical: f64,
    mask: &mut CarvingMask,
    mut skip: impl FnMut([f64; 3], i32) -> bool,
    budget: &mut usize,
) {
    let [x, y, z] = center;
    let cx = chunk_x.wrapping_shl(4);
    let cz = chunk_z.wrapping_shl(4);
    let reach = 16.0 + horizontal * 2.0;
    if (x - f64::from(cx.wrapping_add(8))).abs() > reach
        || (z - f64::from(cz.wrapping_add(8))).abs() > reach
    {
        return;
    }
    let min_x = ((x - horizontal).floor() as i32)
        .wrapping_sub(cx)
        .wrapping_sub(1)
        .max(0);
    let max_x = ((x + horizontal).floor() as i32).wrapping_sub(cx).min(15);
    let min_y = ((y - vertical).floor() as i32)
        .wrapping_sub(1)
        .max(mask.min_y());
    let max_y = ((y + vertical).floor() as i32)
        .wrapping_add(1)
        .min(mask.max_y());
    let min_z = ((z - horizontal).floor() as i32)
        .wrapping_sub(cz)
        .wrapping_sub(1)
        .max(0);
    let max_z = ((z + horizontal).floor() as i32).wrapping_sub(cz).min(15);

    for lx in min_x..=max_x {
        let nx = (f64::from(cx.wrapping_add(lx)) + 0.5 - x) / horizontal;
        for lz in min_z..=max_z {
            let nz = (f64::from(cz.wrapping_add(lz)) + 0.5 - z) / horizontal;
            if nx * nx + nz * nz >= 1.0 {
                continue;
            }
            let mut by = max_y;
            while by > min_y {
                if *budget == 0 {
                    return;
                }
                *budget -= 1;
                let ny = (f64::from(by) - 0.5 - y) / vertical;
                if !skip([nx, ny, nz], by) {
                    mask.carve(lx, by, lz);
                }
                by -= 1;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Carvers.
// ---------------------------------------------------------------------------

/// `minecraft:cave` (`cave.json` / `cave_extra_underground.json`).
#[derive(Clone, Copy, Debug)]
pub struct CaveCarver {
    pub probability: f32,
    pub y: HeightProvider,
    pub count: IntProvider,
    pub thickness: FloatProvider,
    pub weird_thickness_bias: bool,
    pub room_vertical_radius_multiplier: FloatProvider,
    pub horizontal_radius_multiplier: FloatProvider,
    pub vertical_radius_multiplier: FloatProvider,
    pub start_vertical_radius_multiplier: FloatProvider,
    pub floor_level: FloatProvider,
}

impl CaveCarver {
    pub fn is_start_chunk(&self, random: &mut LegacyRandom) -> bool {
        random.next_float() <= self.probability
    }

    pub fn carve(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        random: &mut LegacyRandom,
        origin_x: i32,
        origin_z: i32,
        mask: &mut CarvingMask,
    ) {
        let count = self.count.sample(random);
        if count > 4096 {
            return;
        }
        let mut budget = 1 << 24;
        for _ in 0..count {
            let x = f64::from(origin_x.wrapping_shl(4).wrapping_add(random.next_int_bound(16)));
            let y = f64::from(self.y.sample(random));
            let z = f64::from(origin_z.wrapping_shl(4).wrapping_add(random.next_int_bound(16)));
            let horizontal = f64::from(self.horizontal_radius_multiplier.sample(random));
            let vertical = f64::from(self.vertical_radius_multiplier.sample(random));
            let start_vertical = f64::from(self.start_vertical_radius_multiplier.sample(random));
            let floor = f64::from(self.floor_level.sample(random));

            let mut tunnels = 1;
            if random.next_int_bound(4) == 0 {
                let multiplier = f64::from(self.room_vertical_radius_multiplier.sample(random));
                let thickness = 1.0 + random.next_float() * 6.0;
                let radius = 1.5 + f64::from((std::f32::consts::FRAC_PI_2).sin() * thickness);
                carve_ellipsoid(
                    chunk_x,
                    chunk_z,
                    [x + 1.0, y, z],
                    radius,
                    radius * multiplier,
                    mask,
                    |[nx, ny, nz], _| ny <= floor || nx * nx + ny * ny + nz * nz >= 1.0,
                    &mut budget,
                );
                tunnels += random.next_int_bound(4);
            }

            for _ in 0..tunnels {
                let yaw = random.next_float() * std::f32::consts::TAU;
                let pitch = (random.next_float() - 0.5) / 4.0;
                let mut thickness = self.thickness.sample(random);
                if self.weird_thickness_bias && random.next_int_bound(10) == 0 {
                    thickness *= random.next_float() * random.next_float() * 3.0 + 1.0;
                }
                let end = 112 - random.next_int_bound(28);
                let tunnel = Tunnel {
                    seed: random.next_long(),
                    position: [x, y, z],
                    thickness,
                    yaw,
                    pitch,
                    start: 0,
                    end,
                    vertical_scale: start_vertical,
                };
                run_tunnel(
                    chunk_x,
                    chunk_z,
                    tunnel,
                    horizontal,
                    vertical,
                    floor,
                    mask,
                    &mut budget,
                );
            }
        }
    }
}

/// `minecraft:canyon` (`canyon.json`).
#[derive(Clone, Copy, Debug)]
pub struct CanyonCarver {
    pub probability: f32,
    pub y: HeightProvider,
    pub vertical_rotation: FloatProvider,
    pub distance_factor: FloatProvider,
    pub thickness: FloatProvider,
    pub width_smoothness: i32,
    pub horizontal_radius_factor: FloatProvider,
    pub vertical_radius_default_factor: f32,
    pub vertical_radius_center_factor: f32,
    pub y_scale: f32,
    /// Generation height, used for the per-Y width table.
    pub generation_height: i32,
    pub generation_min_y: i32,
}

impl CanyonCarver {
    pub fn is_start_chunk(&self, random: &mut LegacyRandom) -> bool {
        random.next_float() <= self.probability
    }

    pub fn carve(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        random: &mut LegacyRandom,
        origin_x: i32,
        origin_z: i32,
        mask: &mut CarvingMask,
    ) {
        let mut x = f64::from(origin_x.wrapping_shl(4).wrapping_add(random.next_int_bound(16)));
        let mut y = f64::from(self.y.sample(random));
        let mut z = f64::from(origin_z.wrapping_shl(4).wrapping_add(random.next_int_bound(16)));
        let mut yaw = random.next_float() * std::f32::consts::TAU;
        let mut pitch = self.vertical_rotation.sample(random);
        let y_scale = f64::from(self.y_scale);
        let thickness = self.thickness.sample(random);
        let end = (112.0 * self.distance_factor.sample(random)) as i32;
        let mut local = LegacyRandom::new(random.next_long());
        if end > 4096 || mask.min_y() < self.generation_min_y {
            return;
        }

        let height = self.generation_height.max(1) as usize;
        let mut width = Vec::with_capacity(height);
        let mut factor = 1.0f32;
        for index in 0..height {
            if index == 0 || local.next_int_bound(self.width_smoothness) == 0 {
                factor = 1.0 + local.next_float() * local.next_float();
            }
            width.push(factor * factor);
        }

        let (mut yaw_change, mut pitch_change) = (0.0f32, 0.0f32);
        let mut budget = 1 << 24;
        for step in 0..end {
            let mut horizontal = 1.5
                + f64::from((std::f32::consts::PI * step as f32 / end as f32).sin() * thickness);
            let mut vertical = horizontal * y_scale;
            horizontal *= f64::from(self.horizontal_radius_factor.sample(&mut local));
            let center = 1.0 - (0.5 - step as f32 / end as f32).abs() * 2.0;
            let multiplier =
                self.vertical_radius_default_factor + self.vertical_radius_center_factor * center;
            vertical = (f64::from(multiplier) * vertical)
                * f64::from(local.next_float() * (1.0 - 0.75) + 0.75);

            let cos_pitch = f64::from(pitch).cos();
            x += f64::from(f64::from(yaw).cos() * cos_pitch);
            y += f64::from(f64::from(pitch).sin());
            z += f64::from(f64::from(yaw).sin() * cos_pitch);

            pitch *= 0.7;
            pitch += pitch_change * 0.05;
            yaw += yaw_change * 0.05;
            pitch_change *= 0.8;
            yaw_change *= 0.5;
            pitch_change += (local.next_float() - local.next_float()) * local.next_float() * 2.0;
            yaw_change += (local.next_float() - local.next_float()) * local.next_float() * 4.0;

            if local.next_int_bound(4) == 0 {
                continue;
            }
            if !can_reach(chunk_x, chunk_z, x, z, step, end, thickness) {
                return;
            }

            let min_y = self.generation_min_y;
            carve_ellipsoid(
                chunk_x,
                chunk_z,
                [x, y, z],
                horizontal,
                vertical,
                mask,
                |[nx, ny, nz], by| {
                    let index = by.wrapping_sub(min_y).wrapping_sub(1);
                    let factor = width
                        .get(index.max(0) as usize)
                        .copied()
                        .unwrap_or(1.0);
                    (nx * nx + nz * nz) * f64::from(factor) + ny * ny / 6.0 >= 1.0
                },
                &mut budget,
            );
        }
    }
}

#[derive(Clone, Copy)]
struct Tunnel {
    seed: i64,
    position: [f64; 3],
    thickness: f32,
    yaw: f32,
    pitch: f32,
    start: i32,
    end: i32,
    vertical_scale: f64,
}

#[allow(clippy::too_many_arguments)]
fn run_tunnel(
    chunk_x: i32,
    chunk_z: i32,
    mut path: Tunnel,
    horizontal: f64,
    vertical: f64,
    floor: f64,
    mask: &mut CarvingMask,
    budget: &mut usize,
) {
    let mut random = LegacyRandom::new(path.seed);
    let split = random.next_int_bound(path.end / 2) + path.end / 4;
    let gentle = random.next_int_bound(6) == 0;
    let (mut yaw_change, mut pitch_change) = (0.0f32, 0.0f32);

    for step in path.start..path.end {
        let radius = 1.5
            + f64::from(
                (std::f32::consts::PI * step as f32 / path.end as f32).sin() * path.thickness,
            );
        let v_scale = radius * path.vertical_scale;
        let cos_pitch = f64::from(path.pitch).cos();

        path.position[0] += f64::from(f64::from(path.yaw).cos() * cos_pitch);
        path.position[1] += f64::from(f64::from(path.pitch).sin());
        path.position[2] += f64::from(f64::from(path.yaw).sin() * cos_pitch);

        path.pitch *= if gentle { 0.92 } else { 0.7 };
        path.pitch += pitch_change * 0.1;
        path.yaw += yaw_change * 0.1;
        pitch_change *= 0.9;
        yaw_change *= 0.75;
        pitch_change += (random.next_float() - random.next_float()) * random.next_float() * 2.0;
        yaw_change += (random.next_float() - random.next_float()) * random.next_float() * 4.0;

        if step == split && path.thickness > 1.0 {
            let seed = random.next_long();
            let thickness = random.next_float() * 0.5 + 0.5;
            run_tunnel(
                chunk_x,
                chunk_z,
                Tunnel {
                    seed,
                    thickness,
                    yaw: path.yaw - std::f32::consts::FRAC_PI_2,
                    pitch: path.pitch / 3.0,
                    start: step,
                    vertical_scale: 1.0,
                    ..path
                },
                horizontal,
                vertical,
                floor,
                mask,
                budget,
            );
            let seed = random.next_long();
            let thickness = random.next_float() * 0.5 + 0.5;
            run_tunnel(
                chunk_x,
                chunk_z,
                Tunnel {
                    seed,
                    thickness,
                    yaw: path.yaw + std::f32::consts::FRAC_PI_2,
                    pitch: path.pitch / 3.0,
                    start: step,
                    vertical_scale: 1.0,
                    ..path
                },
                horizontal,
                vertical,
                floor,
                mask,
                budget,
            );
            return;
        }

        if random.next_int_bound(4) == 0 {
            continue;
        }
        if !can_reach(
            chunk_x,
            chunk_z,
            path.position[0],
            path.position[2],
            step,
            path.end,
            path.thickness,
        ) {
            return;
        }
        carve_ellipsoid(
            chunk_x,
            chunk_z,
            path.position,
            radius * horizontal,
            v_scale * vertical,
            mask,
            |[nx, ny, nz], _| ny <= floor || nx * nx + ny * ny + nz * nz >= 1.0,
            budget,
        );
    }
}

// ---------------------------------------------------------------------------
// Biome carver selection and mask application.
// ---------------------------------------------------------------------------

/// The carvers every overworld biome lists, in vanilla order. Their index in
/// this list is the ordinal added to the world seed for the per-carver stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldCarver {
    Cave,
    CaveExtraUnderground,
    Canyon,
}

pub const OVERWORLD_CARVERS: [WorldCarver; 3] = [
    WorldCarver::Cave,
    WorldCarver::CaveExtraUnderground,
    WorldCarver::Canyon,
];

pub struct CavePopulator {
    seed: i64,
    cave: CaveCarver,
    cave_extra: CaveCarver,
    canyon: CanyonCarver,
    min_y: i32,
    height: i32,
}

impl Default for CavePopulator {
    fn default() -> Self {
        Self::new(0)
    }
}

impl CavePopulator {
    /// Vanilla 26.3 overworld generation bounds: -64 for 384 blocks.
    pub const MIN_Y: i32 = -64;
    pub const HEIGHT: i32 = 384;
    /// `cave.json`: lava fills carved cells below this Y.
    pub const LAVA_LEVEL: i32 = -54;


    pub fn new(seed: i64) -> Self {
        // cave.json
        let cave = CaveCarver {
            probability: 0.15,
            y: HeightProvider {
                min: Self::MIN_Y + 8,
                max: 180,
            },
            count: IntProvider::VeryBiasedToBottom { min: 0, max: 14 },
            thickness: FloatProvider::Trapezoid {
                min: 0.0,
                max: 3.0,
                plateau: 1.0,
            },
            weird_thickness_bias: true,
            room_vertical_radius_multiplier: FloatProvider::Uniform { min: 0.1, max: 0.9 },
            horizontal_radius_multiplier: FloatProvider::Uniform { min: 0.7, max: 1.4 },
            vertical_radius_multiplier: FloatProvider::Uniform { min: 0.8, max: 1.3 },
            start_vertical_radius_multiplier: FloatProvider::Constant(1.0),
            floor_level: FloatProvider::Uniform { min: -1.0, max: -0.4 },
        };
        // cave_extra_underground.json
        let cave_extra = CaveCarver {
            probability: 0.07,
            y: HeightProvider {
                min: Self::MIN_Y + 8,
                max: 47,
            },
            ..cave
        };
        // canyon.json
        let canyon = CanyonCarver {
            probability: 0.01,
            y: HeightProvider { min: 10, max: 67 },
            vertical_rotation: FloatProvider::Uniform {
                min: -0.125,
                max: 0.125,
            },
            distance_factor: FloatProvider::Uniform { min: 0.75, max: 1.0 },
            thickness: FloatProvider::Trapezoid {
                min: 0.0,
                max: 6.0,
                plateau: 2.0,
            },
            width_smoothness: 3,
            horizontal_radius_factor: FloatProvider::Uniform { min: 0.75, max: 1.0 },
            vertical_radius_default_factor: 1.0,
            vertical_radius_center_factor: 0.0,
            y_scale: 3.0,
            generation_height: Self::HEIGHT,
            generation_min_y: Self::MIN_Y,
        };
        Self {
            seed,
            cave,
            cave_extra,
            canyon,
            min_y: Self::MIN_Y,
            height: Self::HEIGHT,
        }
    }

    fn carver(&self, carver: WorldCarver) -> CarverRef<'_> {
        match carver {
            WorldCarver::Cave => CarverRef::Cave(&self.cave),
            WorldCarver::CaveExtraUnderground => CarverRef::Cave(&self.cave_extra),
            WorldCarver::Canyon => CarverRef::Canyon(&self.canyon),
        }
    }

    /// Carve authentic 1.18+ / 26.3 caves and canyons into the target chunk
    /// from every origin in the 17x17 neighbourhood (`generate_carving_mask`).
    pub fn carve_chunk(&self, chunk: &mut Chunk, chunk_x: i32, chunk_z: i32) {
        let mask = self.build_mask(chunk_x, chunk_z);
        self.apply_mask(chunk, chunk_x, chunk_z, &mask);
    }

    /// The union mask for one target chunk. Exposed for tests and for callers
    /// that want to carve several chunks from one neighbourhood pass.
    pub fn build_mask(&self, chunk_x: i32, chunk_z: i32) -> CarvingMask {
        let min = self.min_y.wrapping_add(1);
        let max = self
            .min_y
            .wrapping_add(self.height)
            .wrapping_sub(1)
            .wrapping_sub(7);
        let mut mask = CarvingMask::new(min, max);
        for dx in -8..=8 {
            for dz in -8..=8 {
                let origin_x = chunk_x.wrapping_add(dx);
                let origin_z = chunk_z.wrapping_add(dz);
                for (index, carver) in OVERWORLD_CARVERS.into_iter().enumerate() {
                    let mut random =
                        large_feature_random(self.seed.wrapping_add(index as i64), origin_x, origin_z);
                    let started = match self.carver(carver) {
                        CarverRef::Cave(carver) => carver.is_start_chunk(&mut random),
                        CarverRef::Canyon(carver) => carver.is_start_chunk(&mut random),
                    };
                    if !started {
                        continue;
                    }
                    match self.carver(carver) {
                        CarverRef::Cave(carver) => {
                            carver.carve(chunk_x, chunk_z, &mut random, origin_x, origin_z, &mut mask)
                        }
                        CarverRef::Canyon(carver) => {
                            carver.carve(chunk_x, chunk_z, &mut random, origin_x, origin_z, &mut mask)
                        }
                    }
                }
            }
        }
        mask
    }

    /// `apply_carving_mask`: only carver-replaceable blocks are removed, and
    /// carved cells below the cave lava level become lava.
    pub fn apply_mask(&self, chunk: &mut Chunk, chunk_x: i32, chunk_z: i32, mask: &CarvingMask) {
        if mask.is_empty() {
            return;
        }
        let _ = (chunk_x, chunk_z);
        for column in mask.columns() {
            for y in (column.min_y..=column.max_y).rev() {
                let lx = column.x as usize;
                let lz = column.z as usize;
                if !is_carver_replaceable(chunk.get_block(lx, y, lz)) {
                    continue;
                }
                // `apply_carving_mask` writes the aquifer's substance for every
                // carved cell. The noise-based aquifer is not modelled here, so
                // carved cells get cave lava below its level and air above it.
                // (Flooding every cell below sea level is the disabled-aquifer
                // behaviour and measured far worse than Java's noise aquifer.)
                let block = if y < Self::LAVA_LEVEL {
                    block_id::LAVA
                } else {
                    block_id::AIR
                };
                chunk.set_block(lx, y, lz, block);
            }
        }
    }
}

enum CarverRef<'a> {
    Cave(&'a CaveCarver),
    Canyon(&'a CanyonCarver),
}

/// `#minecraft:overworld_carver_replaceables` restricted to the blocks this
/// crate models. Everything else (air, fluids, bedrock, ores in the registry)
/// is left untouched, as in vanilla.
fn is_carver_replaceable(block: u32) -> bool {
    matches!(
        block,
        block_id::STONE
            | block_id::DEEPSLATE
            | block_id::DIRT
            | block_id::GRASS_BLOCK
            | block_id::PODZOL
            | block_id::COARSE_DIRT
            | block_id::SAND
            | block_id::RED_SAND
            | block_id::SANDSTONE
            | block_id::RED_SANDSTONE
            | block_id::GRAVEL
            | block_id::CLAY
            | block_id::SNOW_LAYER
            | block_id::ICE
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn very_biased_to_bottom_stays_in_range_and_favours_the_bottom() {
        let mut random = LegacyRandom::new(7);
        let provider = IntProvider::VeryBiasedToBottom { min: 0, max: 14 };
        let mut total = 0;
        let iterations = 4096;
        for _ in 0..iterations {
            let value = provider.sample(&mut random);
            assert!((0..=14).contains(&value));
            total += value;
        }
        // Uniform 0..14 would average 7; three shrinking draws average ~2.
        let mean = total as f64 / iterations as f64;
        assert!(mean < 4.0, "mean {mean} should be strongly biased to the bottom");
    }

    #[test]
    fn trapezoid_matches_vanilla_two_draw_shape() {
        // With plateau == range the distribution is uniform over the range.
        let mut random = LegacyRandom::new(11);
        let provider = FloatProvider::Trapezoid {
            min: 0.0,
            max: 3.0,
            plateau: 3.0,
        };
        for _ in 0..1024 {
            let value = provider.sample(&mut random);
            assert!((0.0..3.0).contains(&value), "{value}");
        }
    }

    #[test]
    fn mask_columns_split_runs_at_column_boundaries() {
        let mut mask = CarvingMask::new(-63, 312);
        // Two adjacent Y cells in one column, plus one in the next column.
        mask.carve(0, -10, 0);
        mask.carve(0, -9, 0);
        mask.carve(1, -10, 0);
        let columns: Vec<_> = mask.columns().collect();
        assert_eq!(columns.len(), 2);
        assert_eq!((columns[0].x, columns[0].z), (0, 0));
        assert_eq!((columns[0].min_y, columns[0].max_y), (-10, -9));
        assert_eq!((columns[1].x, columns[1].z), (1, 0));
        assert_eq!((columns[1].min_y, columns[1].max_y), (-10, -10));
    }

    #[test]
    fn large_feature_seed_matches_java_set_large_feature_seed() {
        // setLargeFeatureSeed(seed, x, z) = x * nextLong ^ z * nextLong ^ seed
        let mut probe = LegacyRandom::new(0);
        let a = probe.next_long();
        let b = probe.next_long();
        let expected = 0i64.wrapping_mul(a) ^ 0i64.wrapping_mul(b) ^ 0i64;
        let random = large_feature_random(0, 0, 0);
        assert_eq!(random.state, LegacyRandom::new(expected).state);
    }
}
