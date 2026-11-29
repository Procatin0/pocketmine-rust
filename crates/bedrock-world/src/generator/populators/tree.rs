//! Minecraft Java 1.18+ / 26.3 tree features, ported from Horizon.
//!
//! Sources: `horizon-world/src/worldgen/tree/trunk.rs`,
//! `tree/foliage.rs` and `tree.rs`, with the pinned 26.3
//! `data/minecraft/worldgen/feature/{oak,birch,spruce,fancy_oak}.json`
//! configurations:
//!
//! | feature | trunk placer | foliage placer |
//! |---|---|---|
//! | oak | straight, base 4, rand_a 2, rand_b 0 | blob, height 3, radius 2, offset 0 |
//! | birch | straight, base 5, rand_a 2, rand_b 0 | blob, height 3, radius 2, offset 0 |
//! | spruce | straight, base 5, rand_a 2, rand_b 1 | spruce, radius 2..3, offset 0..2, trunk_height 1..2 |
//! | fancy_oak | fancy, base 3, rand_a 11, rand_b 0 | fancy, height 4, radius 2, offset 4 |
//!
//! The placers draw from Java's `LegacyRandom` in vanilla order, so canopies
//! match Java voxel-for-voxel when the calling feature stream matches.

use crate::block_id;
use crate::generator::caves::LegacyRandom;
use crate::generator::manager::ChunkManager;
use crate::generator::random::Random;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeType {
    Oak,
    FancyOak,
    Spruce,
    Birch,
}

#[derive(Debug, Clone)]
pub struct TreePopulator {
    pub tree_type: TreeType,
    pub random_amount: i32,
    pub base_amount: i32,
}

impl TreePopulator {
    pub fn new(tree_type: TreeType, base_amount: i32, random_amount: i32) -> Self {
        Self {
            tree_type,
            random_amount,
            base_amount,
        }
    }

    pub fn set_random_amount(&mut self, amount: i32) {
        self.random_amount = amount;
    }

    pub fn set_base_amount(&mut self, amount: i32) {
        self.base_amount = amount;
    }

    /// The 26.3 configured-feature parameters for this tree type.
    fn config(&self) -> TreeConfig {
        match self.tree_type {
            TreeType::Oak => TreeConfig {
                trunk: TrunkPlacer::Straight {
                    base_height: 4,
                    height_rand_a: 2,
                    height_rand_b: 0,
                },
                foliage: FoliagePlacer::Blob {
                    height: 3,
                    radius: 2,
                    offset: 0,
                },
                log: block_id::OAK_LOG,
                leaves: block_id::OAK_LEAVES,
            },
            TreeType::Birch => TreeConfig {
                trunk: TrunkPlacer::Straight {
                    base_height: 5,
                    height_rand_a: 2,
                    height_rand_b: 0,
                },
                foliage: FoliagePlacer::Blob {
                    height: 3,
                    radius: 2,
                    offset: 0,
                },
                log: block_id::BIRCH_LOG,
                leaves: block_id::BIRCH_LEAVES,
            },
            TreeType::Spruce => TreeConfig {
                trunk: TrunkPlacer::Straight {
                    base_height: 5,
                    height_rand_a: 2,
                    height_rand_b: 1,
                },
                foliage: FoliagePlacer::Spruce {
                    radius_min: 2,
                    radius_max: 3,
                    offset_min: 0,
                    offset_max: 2,
                    trunk_height_min: 1,
                    trunk_height_max: 2,
                },
                log: block_id::SPRUCE_LOG,
                leaves: block_id::SPRUCE_LEAVES,
            },
            TreeType::FancyOak => TreeConfig {
                trunk: TrunkPlacer::Fancy {
                    base_height: 3,
                    height_rand_a: 11,
                    height_rand_b: 0,
                },
                foliage: FoliagePlacer::Fancy {
                    height: 4,
                    radius: 2,
                    offset: 4,
                },
                log: block_id::OAK_LOG,
                leaves: block_id::OAK_LEAVES,
            },
        }
    }

    /// Populates trees in a chunk (PocketMine-style scatter). Kept for the
    /// random-tick path; each tree is grown with the Java placers.
    pub fn populate<M: ChunkManager>(
        &self,
        world: &mut M,
        chunk_x: i32,
        chunk_z: i32,
        random: &mut Random,
    ) {
        let amount = random.next_range(0, self.random_amount) + self.base_amount;
        let base_x = chunk_x << 4;
        let base_z = chunk_z << 4;
        for _ in 0..amount {
            let x = random.next_range(base_x, base_x + 16);
            let z = random.next_range(base_z, base_z + 16);
            self.grow_at(world, x, self.ground_height(world, x, z), z, random);
        }
    }

    /// Populates trees from a neighbouring chunk whose canopy can cross into
    /// `target_chunk`. Trees too far from the border are skipped.
    pub fn populate_border<M: ChunkManager>(
        &self,
        world: &mut M,
        chunk_x: i32,
        chunk_z: i32,
        target_chunk_x: i32,
        target_chunk_z: i32,
        random: &mut Random,
    ) {
        let amount = random.next_range(0, self.random_amount) + self.base_amount;
        let base_x = chunk_x << 4;
        let base_z = chunk_z << 4;
        let target_min_x = target_chunk_x << 4;
        let target_max_x = target_min_x + 15;
        let target_min_z = target_chunk_z << 4;
        let target_max_z = target_min_z + 15;

        for _ in 0..amount {
            let x = random.next_range(base_x, base_x + 16);
            let z = random.next_range(base_z, base_z + 16);
            let dist_x = if x < target_min_x {
                target_min_x - x
            } else if x > target_max_x {
                x - target_max_x
            } else {
                0
            };
            let dist_z = if z < target_min_z {
                target_min_z - z
            } else if z > target_max_z {
                z - target_max_z
            } else {
                0
            };
            // The widest canopy this port grows reaches 6 blocks (fancy oak).
            if dist_x > 6 || dist_z > 6 {
                continue;
            }
            self.grow_at(world, x, self.ground_height(world, x, z), z, random);
        }
    }

    /// Grows one tree with its trunk base at `(x, y, z)`.
    pub fn grow_at<M: ChunkManager>(
        &self,
        world: &mut M,
        x: i32,
        y: i32,
        z: i32,
        random: &mut Random,
    ) {
        // Vanilla features draw from the Java LCG; seed it from the caller's
        // stream so saplings stay deterministic per position.
        let mut java = LegacyRandom::new(random.next_int() as i64);
        self.grow(world, x, y, z, &mut java);
    }

    /// Grows one tree at a known trunk base with Java's random stream.
    pub fn grow<M: ChunkManager>(
        &self,
        world: &mut M,
        x: i32,
        y: i32,
        z: i32,
        random: &mut LegacyRandom,
    ) {
        // The placed features gate trees on `would_survive` of the matching
        // sapling: soil below and a free cell at the trunk origin.
        if !(-64..320).contains(&y) || !block_id::can_override_for_tree(world.get_block_at(x, y, z)) {
            return;
        }
        let soil = world.get_block_at(x, y - 1, z);
        if soil != block_id::GRASS_BLOCK
            && soil != block_id::DIRT
            && soil != block_id::PODZOL
            && soil != block_id::COARSE_DIRT
        {
            return;
        }
        let config = self.config();
        let tree_height = config.trunk.tree_height(random);
        let foliage_height = config.foliage.foliage_height(random, tree_height);
        let radius = config.foliage.radius(random);
        // `TreeFeature.freeTreeHeight` / minimum size check.
        if !free_tree_height(world, x, y, z, tree_height, radius) {
            return;
        }
        // `below_trunk_provider: soil_beneath_tree` -> dirt under the trunk.
        if y > -64 {
            let below = world.get_block_at(x, y - 1, z);
            if below == block_id::GRASS_BLOCK
                || below == block_id::DIRT
                || below == block_id::PODZOL
                || below == block_id::COARSE_DIRT
            {
                world.set_block_at(x, y - 1, z, block_id::DIRT);
            }
        }

        let mut leaves = LeafWriter {
            world,
            leaves: config.leaves,
        };
        let attachments = config
            .trunk
            .place_trunk(&mut leaves, random, x, y, z, tree_height, config.log);
        for attachment in attachments {
            config.foliage.create_foliage(
                &mut leaves,
                random,
                attachment.pos,
                foliage_height,
                radius + attachment.radius_offset,
            );
        }
    }

    /// Highest workable ground for a tree, or -1 when the column is unusable.
    fn ground_height<M: ChunkManager>(&self, world: &M, x: i32, z: i32) -> i32 {
        let Some(highest) = world.get_highest_block_at(x, z) else {
            return -1;
        };
        for y in (-64..=highest).rev() {
            let block = world.get_block_at(x, y, z);
            if block == block_id::DIRT
                || block == block_id::GRASS_BLOCK
                || block == block_id::PODZOL
                || block == block_id::COARSE_DIRT
            {
                return y + 1;
            }
            if !block_id::can_override_for_tree(block) {
                return -1;
            }
        }
        -1
    }
}

struct TreeConfig {
    trunk: TrunkPlacer,
    foliage: FoliagePlacer,
    log: u32,
    leaves: u32,
}

/// Writes logs and leaves through the chunk manager, ignoring positions that
/// cannot be replaced.
struct LeafWriter<'a, M: ChunkManager> {
    world: &'a mut M,
    leaves: u32,
}

impl<'a, M: ChunkManager> LeafWriter<'a, M> {
    fn place_log(&mut self, x: i32, y: i32, z: i32, log: u32) -> bool {
        if !(-64..320).contains(&y) {
            return false;
        }
        if block_id::can_override_for_tree(self.world.get_block_at(x, y, z)) {
            self.world.set_block_at(x, y, z, log);
            true
        } else {
            false
        }
    }

    fn free(&self, x: i32, y: i32, z: i32) -> bool {
        if !(-64..320).contains(&y) {
            return true;
        }
        block_id::can_override_for_tree(self.world.get_block_at(x, y, z))
    }

    fn try_place_leaf(&mut self, x: i32, y: i32, z: i32) {
        if !(-64..320).contains(&y) {
            return;
        }
        if block_id::can_override_for_tree(self.world.get_block_at(x, y, z)) {
            self.world.set_block_at(x, y, z, self.leaves);
        }
    }
}

#[derive(Clone, Copy)]
struct Attachment {
    pos: [i32; 3],
    radius_offset: i32,
}

/// `TreeFeature.freeTreeHeight`: the trunk column and the foliage's two-layer
/// footprint must be replaceable.
fn free_tree_height<M: ChunkManager>(
    world: &M,
    x: i32,
    y: i32,
    z: i32,
    tree_height: i32,
    radius: i32,
) -> bool {
    for dy in 0..tree_height {
        let yy = y + dy;
        if !(-64..320).contains(&yy) || !block_id::can_override_for_tree(world.get_block_at(x, yy, z)) {
            return false;
        }
    }
    // The layer above the trunk and the widest foliage ring.
    for dy in 0..=1 {
        let yy = y + tree_height - 1 + dy;
        let reach = if dy == 0 { radius.max(1) } else { radius.max(1) + 1 };
        for dx in -reach..=reach {
            for dz in -reach..=reach {
                let p = (x + dx, yy, z + dz);
                if !(-64..320).contains(&p.1)
                    || !block_id::can_override_for_tree(world.get_block_at(p.0, p.1, p.2))
                {
                    return false;
                }
            }
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Trunk placers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum TrunkPlacer {
    Straight {
        base_height: i32,
        height_rand_a: i32,
        height_rand_b: i32,
    },
    Fancy {
        base_height: i32,
        height_rand_a: i32,
        height_rand_b: i32,
    },
}

impl TrunkPlacer {
    /// `TrunkPlacer.getTreeHeight`:
    /// `base + nextInt(a + 1) + nextInt(b + 1)`.
    fn tree_height(&self, random: &mut LegacyRandom) -> i32 {
        let (base, a, b) = match *self {
            Self::Straight {
                base_height,
                height_rand_a,
                height_rand_b,
            }
            | Self::Fancy {
                base_height,
                height_rand_a,
                height_rand_b,
            } => (base_height, height_rand_a, height_rand_b),
        };
        base + random.next_int_bound(a + 1) + random.next_int_bound(b + 1)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_trunk<M: ChunkManager>(
        &self,
        writer: &mut LeafWriter<'_, M>,
        random: &mut LegacyRandom,
        x: i32,
        y: i32,
        z: i32,
        tree_height: i32,
        log: u32,
    ) -> Vec<Attachment> {
        match *self {
            Self::Straight { .. } => {
                for dy in 0..tree_height {
                    writer.place_log(x, y + dy, z, log);
                }
                vec![Attachment {
                    pos: [x, y + tree_height, z],
                    radius_offset: 0,
                }]
            }
            Self::Fancy { .. } => Self::fancy(writer, random, x, y, z, tree_height, log),
        }
    }

    /// `FancyTrunkPlacer.placeTrunk`: a trunk with limbs branching out of it.
    #[allow(clippy::too_many_arguments)]
    fn fancy<M: ChunkManager>(
        writer: &mut LeafWriter<'_, M>,
        random: &mut LegacyRandom,
        x: i32,
        y: i32,
        z: i32,
        tree_height: i32,
        log: u32,
    ) -> Vec<Attachment> {
        let height = tree_height + 2;
        let trunk_height = (f64::from(height) * 0.618).floor() as i32;
        let clusters_per_y = 1.min((1.382 + f64::from(height) / 13.0).powi(2).floor() as i32);
        let trunk_top = y + trunk_height;
        let mut relative_y = height - 5;
        // (attachment position, branch base y)
        let mut coords: Vec<([i32; 3], i32)> = vec![([x, y + relative_y, z], trunk_top)];
        while relative_y >= 0 {
            let shape = tree_shape(height, relative_y);
            if shape >= 0.0 {
                for _ in 0..clusters_per_y {
                    let radius =
                        f64::from(shape) * (f64::from(random.next_float()) + 0.328);
                    let angle = f64::from(random.next_float() * 2.0) * std::f64::consts::PI;
                    let bx = f64::from(x) + radius * angle.sin();
                    let bz = f64::from(z) + radius * angle.cos();
                    let check_start = [
                        (bx).floor() as i32,
                        y + relative_y - 1,
                        (bz).floor() as i32,
                    ];
                    let check_end = [check_start[0], check_start[1] + 5, check_start[2]];
                    if make_limb(writer, check_start, check_end, false, log) {
                        let dx = x.wrapping_sub(check_start[0]);
                        let dz = z.wrapping_sub(check_start[2]);
                        let branch_height = f64::from(check_start[1])
                            - f64::from(dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz)))
                                .sqrt()
                                * 0.381;
                        let branch_top = if branch_height > f64::from(trunk_top) {
                            trunk_top
                        } else {
                            branch_height as i32
                        };
                        let base = [x, branch_top, z];
                        if make_limb(writer, base, check_start, false, log) {
                            coords.push((check_start, base[1]));
                        }
                    }
                }
            }
            relative_y -= 1;
        }
        make_limb(writer, [x, y, z], [x, y + trunk_height, z], true, log);
        for (end, branch_base) in &coords {
            let base = [x, *branch_base, z];
            if base != *end && trim_branches(height, branch_base.wrapping_sub(y)) {
                make_limb(writer, base, *end, true, log);
            }
        }
        coords
            .into_iter()
            .filter(|(_, base)| trim_branches(height, base.wrapping_sub(y)))
            .map(|(pos, _)| Attachment {
                pos,
                radius_offset: 0,
            })
            .collect()
    }
}

/// Draws a limb between two points, returning false when a non-free cell
/// blocks a non-placing limb.
fn make_limb<M: ChunkManager>(
    writer: &mut LeafWriter<'_, M>,
    start: [i32; 3],
    end: [i32; 3],
    place: bool,
    log: u32,
) -> bool {
    if !place && start == end {
        return true;
    }
    let delta: [i32; 3] = std::array::from_fn(|axis| end[axis].wrapping_sub(start[axis]));
    let steps = delta[0]
        .wrapping_abs()
        .max(delta[1].wrapping_abs().max(delta[2].wrapping_abs()));
    if steps == 0 {
        return place || writer.free(end[0], end[1], end[2]);
    }
    let step: [f32; 3] = delta.map(|d| d as f32 / steps as f32);
    for i in 0..=steps {
        let p: [i32; 3] = std::array::from_fn(|axis| {
            start[axis].wrapping_add((0.5f32 + i as f32 * step[axis]).floor() as i32)
        });
        if place {
            writer.place_log(p[0], p[1], p[2], log);
        } else if !writer.free(p[0], p[1], p[2]) {
            return false;
        }
    }
    true
}

fn trim_branches(height: i32, local_y: i32) -> bool {
    f64::from(local_y) >= f64::from(height) * 0.2
}

fn tree_shape(height: i32, y: i32) -> f32 {
    if (y as f32) < height as f32 * 0.3 {
        return -1.0;
    }
    let radius = height as f32 / 2.0;
    let adjacent = radius - y as f32;
    let mut distance = (radius * radius - adjacent * adjacent).sqrt();
    if adjacent == 0.0 {
        distance = radius;
    } else if adjacent.abs() >= radius {
        return 0.0;
    }
    distance * 0.5
}

// ---------------------------------------------------------------------------
// Foliage placers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum FoliagePlacer {
    Blob {
        height: i32,
        radius: i32,
        offset: i32,
    },
    Fancy {
        height: i32,
        radius: i32,
        offset: i32,
    },
    Spruce {
        radius_min: i32,
        radius_max: i32,
        offset_min: i32,
        offset_max: i32,
        trunk_height_min: i32,
        trunk_height_max: i32,
    },
}

impl FoliagePlacer {
    fn foliage_height(&self, random: &mut LegacyRandom, tree_height: i32) -> i32 {
        match *self {
            Self::Blob { height, .. } | Self::Fancy { height, .. } => height,
            Self::Spruce {
                trunk_height_min,
                trunk_height_max,
                ..
            } => {
                let trunk_height = random.next_int_between_inclusive(trunk_height_min, trunk_height_max);
                4.max(tree_height - trunk_height)
            }
        }
    }

    fn radius(&self, random: &mut LegacyRandom) -> i32 {
        match *self {
            Self::Blob { radius, .. } | Self::Fancy { radius, .. } => radius,
            Self::Spruce {
                radius_min,
                radius_max,
                ..
            } => random.next_int_between_inclusive(radius_min, radius_max),
        }
    }

    /// `FoliagePlacer.shouldSkipLocation` for already-unsigned offsets.
    fn skip(&self, random: &mut LegacyRandom, dx: i32, y: i32, dz: i32, r: i32) -> bool {
        match *self {
            Self::Blob { .. } => {
                dx == r && dz == r && (random.next_int_bound(2) == 0 || y == 0)
            }
            Self::Fancy { .. } => {
                let a = dx as f32 + 0.5;
                let b = dz as f32 + 0.5;
                a * a + b * b > r.wrapping_mul(r) as f32
            }
            Self::Spruce { .. } => dx == r && dz == r && r > 0,
        }
    }

    fn leaves_row<M: ChunkManager>(
        &self,
        writer: &mut LeafWriter<'_, M>,
        random: &mut LegacyRandom,
        origin: [i32; 3],
        r: i32,
        y: i32,
    ) {
        for dx in -r..=r {
            for dz in -r..=r {
                if !self.skip(random, dx.wrapping_abs(), y, dz.wrapping_abs(), r) {
                    writer.try_place_leaf(origin[0] + dx, origin[1] + y, origin[2] + dz);
                }
            }
        }
    }

    fn create_foliage<M: ChunkManager>(
        &self,
        writer: &mut LeafWriter<'_, M>,
        random: &mut LegacyRandom,
        pos: [i32; 3],
        foliage_height: i32,
        leaf_radius: i32,
    ) {
        match *self {
            Self::Blob { offset, height, .. } => {
                let with_offset = foliage_height;
                let mut yo = offset;
                while yo >= offset - with_offset {
                    let r = 0.max(leaf_radius - 1 - yo / 2);
                    self.leaves_row(writer, random, pos, r, yo);
                    yo -= 1;
                }
                let _ = height;
            }
            Self::Fancy {
                offset, height, ..
            } => {
                let mut yo = offset;
                while yo >= offset - height {
                    let r = leaf_radius + i32::from(yo != offset && yo != offset - height);
                    self.leaves_row(writer, random, pos, r, yo);
                    yo -= 1;
                }
            }
            Self::Spruce {
                offset_min,
                offset_max,
                ..
            } => {
                let offset = random.next_int_between_inclusive(offset_min, offset_max);
                let mut r = random.next_int_bound(2);
                let mut max_r = 1;
                let mut min_r = 0;
                let mut yo = offset;
                while yo >= -(foliage_height + offset) {
                    self.leaves_row(writer, random, pos, r, yo);
                    if r >= max_r {
                        r = min_r;
                        min_r = 1;
                        max_r = (max_r + 1).min(leaf_radius);
                    } else {
                        r += 1;
                    }
                    yo -= 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct TestWorld {
        blocks: HashMap<(i32, i32, i32), u32>,
        height: i32,
    }

    impl TestWorld {
        fn flat(ground: u32) -> Self {
            let mut blocks = HashMap::new();
            for x in -8..8 {
                for z in -8..8 {
                    blocks.insert((x, 63, z), ground);
                }
            }
            Self { blocks, height: 63 }
        }
    }

    impl ChunkManager for TestWorld {
        fn get_block_at(&self, x: i32, y: i32, z: i32) -> u32 {
            self.blocks.get(&(x, y, z)).copied().unwrap_or(block_id::AIR)
        }
        fn set_block_at(&mut self, x: i32, y: i32, z: i32, block: u32) {
            self.blocks.insert((x, y, z), block);
        }
        fn get_highest_block_at(&self, _x: i32, _z: i32) -> Option<i32> {
            Some(self.height)
        }
    }

    #[test]
    fn straight_trunk_height_matches_vanilla_bounds() {
        let placer = TrunkPlacer::Straight {
            base_height: 4,
            height_rand_a: 2,
            height_rand_b: 0,
        };
        let mut random = LegacyRandom::new(3);
        for _ in 0..256 {
            let height = placer.tree_height(&mut random);
            assert!((4..=6).contains(&height), "{height}");
        }
    }

    #[test]
    fn fancy_trunk_height_matches_vanilla_bounds() {
        let placer = TrunkPlacer::Fancy {
            base_height: 3,
            height_rand_a: 11,
            height_rand_b: 0,
        };
        let mut random = LegacyRandom::new(9);
        for _ in 0..256 {
            let height = placer.tree_height(&mut random);
            assert!((3..=14).contains(&height), "{height}");
        }
    }

    #[test]
    fn oak_grows_a_trunk_with_blob_foliage() {
        let mut world = TestWorld::flat(block_id::GRASS_BLOCK);
        let mut random = LegacyRandom::new(42);
        TreePopulator::new(TreeType::Oak, 0, 0).grow(&mut world, 0, 64, 0, &mut random);
        assert_eq!(world.get_block_at(0, 64, 0), block_id::OAK_LOG);
        assert_eq!(world.get_block_at(0, 63, 0), block_id::DIRT);
        // The blob's widest row is radius 2, so leaves must exist off-axis.
        let leaves = world
            .blocks
            .values()
            .filter(|&&b| b == block_id::OAK_LEAVES)
            .count();
        assert!(leaves > 10, "expected a canopy, got {leaves}");
    }

    #[test]
    fn fancy_oak_places_branch_logs_away_from_the_trunk() {
        let mut world = TestWorld::flat(block_id::GRASS_BLOCK);
        let mut random = LegacyRandom::new(1);
        TreePopulator::new(TreeType::FancyOak, 0, 0).grow(&mut world, 0, 64, 0, &mut random);
        let off_axis_logs = world
            .blocks
            .iter()
            .filter(|((x, _, z), &b)| {
                b == block_id::OAK_LOG && (*x != 0 || *z != 0)
            })
            .count();
        assert!(off_axis_logs > 0, "fancy oak should branch out from the trunk");
    }
}
