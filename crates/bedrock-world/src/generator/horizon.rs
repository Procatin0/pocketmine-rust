//! Java 26.3 worldgen mounted as a Bedrock generator.
//!
//! The algorithms are not reimplemented here: `vendor/horizon/` holds Horizon's
//! own `horizon-world` (its canonical port of vanilla's chunk generator) and the
//! crates it needs. This module is the adapter:
//!
//! - reads the resource bundle `horizon-prepare` exports for 26.3
//!   (`facts.json` for the block registry, `worldgen/` for the generator data),
//! - runs vanilla's statuses in order: `BIOMES` + `NOISE` + `SURFACE` +
//!   `CARVERS` produce a [`ProtoChunk`], and `FEATURES` runs over the 3x3
//!   neighbourhood (`decorate`), as vanilla's status graph does,
//! - translates the resulting block states to Bedrock network ids by name, so
//!   no block table is duplicated here.
//!
//! Decoration is the reason the neighbourhood has to be kept: a chunk's features
//! write into its eight neighbours, so a column's final blocks only exist once
//! the 3x3 around it has been decorated. [`Grid`] keeps those protos between
//! calls, which amortizes a chunk to one terrain pass and one decoration instead
//! of nine of each.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use horizon_core::nbt::Tag;
use horizon_core::position::ChunkPos;
use horizon_world::registry::{BlockRegistry, BlockStateId};
use horizon_world::worldgen::generator::{
    GeneratorData, GeneratorWorker, OverworldGenerator, ProtoChunk,
};

use crate::block_id;
use crate::block_states;
use crate::chunk::{Chunk, TOTAL_SUBCHUNKS};
use crate::generator::biome;
use crate::generator::WorldGenerator;
use crate::subchunk::SubChunk;

/// First Y of a column, as in Java.
pub const MIN_Y: i32 = -64;
/// Column height in blocks.
pub const HEIGHT: i32 = 384;

/// Environment variable with the prepared 26.3 resource directory.
pub const RESOURCES_ENV: &str = "HORIZON_WORLDGEN";

/// Candidate resource directories: the environment variable, the copy beside
/// the project, then Horizon's own prepared output.
pub fn resources_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(RESOURCES_ENV) {
        let dir = PathBuf::from(dir);
        if dir.join("facts.json").exists() {
            return Some(dir);
        }
    }
    for candidate in [
        Path::new("crates/bedrock-world/data/horizon/26.3"),
        Path::new("assets/horizon/26.3"),
        Path::new("target/horizon/.local/horizon-client/26.3"),
    ] {
        if candidate.join("facts.json").exists() {
            return Some(candidate.to_path_buf());
        }
    }
    None
}

/// Maximum pooled generator workers retained when idle.
const MAX_POOLED_WORKERS: usize = 32;

/// The protos kept between calls: the 5x5 terrain window and which of its
/// chunks already ran `FEATURES`.
struct Grid {
    protos: HashMap<(i32, i32), ProtoChunk>,
    order: VecDeque<(i32, i32)>,
    decorated: HashSet<(i32, i32)>,
    pinned: HashMap<(i32, i32), usize>,
    terrain_in_flight: HashSet<(i32, i32)>,
    decorating: HashSet<(i32, i32)>,
}

impl Grid {
    /// A swept region keeps its frontier; evict oldest unpinned entries one by
    /// one past this limit instead of clearing the whole cache (~400 KB/proto
    /// -> ~200 MB ceiling).
    const LIMIT: usize = 512;

    fn new() -> Self {
        Self {
            protos: HashMap::new(),
            order: VecDeque::new(),
            decorated: HashSet::new(),
            pinned: HashMap::new(),
            terrain_in_flight: HashSet::new(),
            decorating: HashSet::new(),
        }
    }

    fn is_ready(&self, chunk_x: i32, chunk_z: i32, decorates: bool) -> bool {
        if self.decorating.contains(&(chunk_x, chunk_z))
            || !self.protos.contains_key(&(chunk_x, chunk_z))
        {
            return false;
        }
        if !decorates {
            return true;
        }
        for dz in -1..=1 {
            for dx in -1..=1 {
                if !self.decorated.contains(&(chunk_x + dx, chunk_z + dz)) {
                    return false;
                }
            }
        }
        true
    }

    fn insert_proto(&mut self, coord: (i32, i32), proto: ProtoChunk) {
        if !self.protos.contains_key(&coord) {
            self.order.push_back(coord);
        }
        self.protos.insert(coord, proto);
    }

    fn evict_excess(&mut self) {
        let mut remaining = self.order.len();
        while self.protos.len() > Self::LIMIT && remaining > 0 {
            remaining -= 1;
            let Some(coord) = self.order.pop_front() else {
                break;
            };
            if !self.protos.contains_key(&coord) {
                continue;
            }
            if self.pinned.contains_key(&coord)
                || self.decorating.contains(&coord)
                || self.terrain_in_flight.contains(&coord)
            {
                self.order.push_back(coord);
                continue;
            }
            self.protos.remove(&coord);
            self.decorated.remove(&coord);
        }
    }
}

/// Returns a [`GeneratorWorker`] to the pool when dropped.
struct WorkerGuard<'a> {
    pool: &'a Mutex<Vec<GeneratorWorker>>,
    worker: Option<GeneratorWorker>,
}

impl std::ops::Deref for WorkerGuard<'_> {
    type Target = GeneratorWorker;

    fn deref(&self) -> &Self::Target {
        self.worker.as_ref().expect("worker present")
    }
}

impl std::ops::DerefMut for WorkerGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.worker.as_mut().expect("worker present")
    }
}

impl Drop for WorkerGuard<'_> {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let mut pool = self.pool.lock().unwrap_or_else(|e| e.into_inner());
            if pool.len() < MAX_POOLED_WORKERS {
                pool.push(worker);
            }
        }
    }
}

/// Pins the caller's neighborhood in [`Grid`] so concurrent evictions cannot
/// remove needed protos before decoration finishes.
struct PinGuard<'a> {
    grid: &'a Mutex<Grid>,
    radius: i32,
    center: (i32, i32),
    active: bool,
}

impl<'a> PinGuard<'a> {
    fn new(grid: &'a Mutex<Grid>, center: (i32, i32), radius: i32) -> Self {
        let mut g = grid.lock().unwrap_or_else(|e| e.into_inner());
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                *g.pinned.entry((center.0 + dx, center.1 + dz)).or_insert(0) += 1;
            }
        }
        drop(g);
        Self {
            grid,
            radius,
            center,
            active: true,
        }
    }

    fn unpin_in(g: &mut Grid, center: (i32, i32), radius: i32) {
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let coord = (center.0 + dx, center.1 + dz);
                if let Some(count) = g.pinned.get_mut(&coord) {
                    *count -= 1;
                    if *count == 0 {
                        g.pinned.remove(&coord);
                    }
                }
            }
        }
    }

    fn release(mut self, g: &mut Grid) {
        if self.active {
            Self::unpin_in(g, self.center, self.radius);
            self.active = false;
        }
    }
}

impl Drop for PinGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            Self::unpin_in(&mut g, self.center, self.radius);
            self.active = false;
        }
    }
}

/// Ensures an in-flight terrain claim is always cleared even on panic or error.
struct TerrainClaim<'a> {
    grid: &'a Mutex<Grid>,
    cv: &'a Condvar,
    coord: (i32, i32),
    active: bool,
}

impl<'a> TerrainClaim<'a> {
    fn new(grid: &'a Mutex<Grid>, cv: &'a Condvar, coord: (i32, i32)) -> Self {
        Self {
            grid,
            cv,
            coord,
            active: true,
        }
    }

    fn release(mut self, g: &mut Grid) {
        g.terrain_in_flight.remove(&self.coord);
        self.active = false;
        self.cv.notify_all();
    }
}

impl Drop for TerrainClaim<'_> {
    fn drop(&mut self) {
        if self.active {
            let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            g.terrain_in_flight.remove(&self.coord);
            self.cv.notify_all();
        }
    }
}

/// Ensures a 3x3 decoration claim (and its protos if panicked) is restored safely.
struct DecorateClaim<'a> {
    grid: &'a Mutex<Grid>,
    cv: &'a Condvar,
    center: (i32, i32),
    ready: Option<[ProtoChunk; 9]>,
}

impl<'a> DecorateClaim<'a> {
    fn clear_flags(g: &mut Grid, center: (i32, i32)) {
        for dz in -1..=1 {
            for dx in -1..=1 {
                g.decorating.remove(&(center.0 + dx, center.1 + dz));
            }
        }
    }

    fn finish(mut self, g: &mut Grid) {
        if let Some(ready) = self.ready.take() {
            let mut rest = ready.into_iter();
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if let Some(proto) = rest.next() {
                        g.insert_proto((self.center.0 + dx, self.center.1 + dz), proto);
                    }
                }
            }
        }
        Self::clear_flags(g, self.center);
        self.cv.notify_all();
    }
}

impl Drop for DecorateClaim<'_> {
    fn drop(&mut self) {
        if let Some(ready) = self.ready.take() {
            let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            let mut rest = ready.into_iter();
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if let Some(proto) = rest.next() {
                        g.insert_proto((self.center.0 + dx, self.center.1 + dz), proto);
                    }
                }
            }
            Self::clear_flags(&mut g, self.center);
            self.cv.notify_all();
        }
    }
}

pub struct HorizonGenerator {
    seed: u64,
    /// The generator itself, shared with every worker it hands out.
    generator: Arc<OverworldGenerator>,
    /// Idle per-thread scratch workers pulled around [`OverworldGenerator::worker`].
    workers: Mutex<Vec<GeneratorWorker>>,
    grid: Mutex<Grid>,
    grid_cv: Condvar,
    /// Precomputed Java `BlockStateId` -> Bedrock network block id lookup table.
    state_map: Vec<u32>,
    spawn_pos: OnceLock<(i32, i32, i32)>,
    decorates: AtomicBool,
    /// Keeps the generator data alive for as long as the protos do.
    _data: Arc<GeneratorData>,
}

impl HorizonGenerator {
    /// Mount the generator from a prepared 26.3 resource directory.
    pub fn load(resources: &Path, seed: u64) -> Result<Self, String> {
        let registry = load_registry(resources)?;
        let data = GeneratorData::load(&resources.join("worldgen"), registry)
            .map_err(|e| format!("horizon worldgen bundle at {}: {e}", resources.display()))?;
        // The saved world this is checked against has no structures in the
        // sampled chunks; `with_structures` can be turned on once the structure
        // templates are part of the comparison.
        let generator = OverworldGenerator::without_structures(data.clone(), seed as i64)
            .map_err(|e| format!("horizon overworld generator: {e}"))?;
        let mut state_map = Vec::with_capacity(registry.len());
        for raw in 0..registry.len() {
            let name = registry
                .state(BlockStateId(raw as u32))
                .map(|s| s.name.as_str())
                .unwrap_or("minecraft:air");
            let id = block_states::java_to_bedrock_block_name(name)
                .and_then(|bedrock_name| block_states::network_id(bedrock_name.as_ref()))
                .unwrap_or(block_id::AIR);
            state_map.push(id);
        }
        Ok(Self {
            seed,
            generator: Arc::new(generator),
            workers: Mutex::new(Vec::new()),
            grid: Mutex::new(Grid::new()),
            grid_cv: Condvar::new(),
            state_map,
            spawn_pos: OnceLock::new(),
            decorates: AtomicBool::new(true),
            _data: data,
        })
    }

    /// Mount from [`resources_dir`].
    pub fn from_env(seed: u64) -> Result<Self, String> {
        let dir = resources_dir().ok_or_else(|| {
            format!(
                "no 26.3 resources: set {RESOURCES_ENV} to the directory `horizon-prepare` wrote \
                 (facts.json and worldgen/), or copy it to assets/horizon/26.3"
            )
        })?;
        Self::load(&dir, seed)
    }

    /// Whether the `FEATURES` status runs (trees, ores, plants, ...).
    pub fn set_decorates(&self, decorates: bool) {
        self.decorates.store(decorates, Ordering::Relaxed);
    }

    fn take_worker(&self) -> WorkerGuard<'_> {
        let existing = self.workers.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let worker = existing.unwrap_or_else(|| self.generator.worker());
        WorkerGuard {
            pool: &self.workers,
            worker: Some(worker),
        }
    }

    /// Terrain only, without decoration: vanilla's statuses up to `CARVERS`.
    ///
    /// A parity knob: the saved world this is checked against was generated
    /// with features, so its heights are always taller by whatever grew.
    pub fn terrain_proto(&self, chunk_x: i32, chunk_z: i32) -> Option<ProtoChunk> {
        let mut worker = self.take_worker();
        worker
            .generate_proto(ChunkPos::new(chunk_x, chunk_z))
            .ok()
    }

    /// Generates missing terrain protos in `window`, claiming one missing coord
    /// at a time so concurrent callers split a 5x5 halo across all threads.
    fn ensure_terrain_window<'a>(
        &'a self,
        worker_slot: &mut Option<WorkerGuard<'a>>,
        center: (i32, i32),
        radius: i32,
    ) -> Result<(), String> {
        loop {
            let mut action = None;
            let mut any_missing = false;
            let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            'search: for dz in -radius..=radius {
                for dx in -radius..=radius {
                    let coord = (center.0 + dx, center.1 + dz);
                    if !g.protos.contains_key(&coord) {
                        any_missing = true;
                        if !g.terrain_in_flight.contains(&coord) && !g.decorating.contains(&coord) {
                            g.terrain_in_flight.insert(coord);
                            action = Some(coord);
                            break 'search;
                        }
                    }
                }
            }
            if !any_missing {
                return Ok(());
            }
            let Some(coord) = action else {
                let _g = self.grid_cv.wait(g).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            drop(g);

            let claim = TerrainClaim::new(&self.grid, &self.grid_cv, coord);
            let worker = worker_slot.get_or_insert_with(|| self.take_worker());
            let result = worker
                .generate_proto(ChunkPos::new(coord.0, coord.1))
                .map_err(|e| format!("terrain at {coord:?}: {e}"));

            let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            claim.release(&mut g);
            let proto = result?;
            g.decorated.remove(&coord);
            g.insert_proto(coord, proto);
            self.grid_cv.notify_all();
        }
    }

    /// Runs `FEATURES` for one `(chunk_x, chunk_z)` if needed, holding no locks
    /// during terrain generation or feature placement.
    fn ensure_decorated<'a>(
        &'a self,
        worker_slot: &mut Option<WorkerGuard<'a>>,
        center: (i32, i32),
    ) -> Result<(), String> {
        loop {
            let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            if g.decorated.contains(&center) {
                return Ok(());
            }
            let mut conflict = false;
            let mut missing = None;
            'scan: for dz in -1..=1 {
                for dx in -1..=1 {
                    let coord = (center.0 + dx, center.1 + dz);
                    if g.decorating.contains(&coord) || g.terrain_in_flight.contains(&coord) {
                        conflict = true;
                        break 'scan;
                    }
                    if !g.protos.contains_key(&coord) {
                        missing = Some(coord);
                        break 'scan;
                    }
                }
            }
            if let Some(coord) = missing {
                g.terrain_in_flight.insert(coord);
                drop(g);
                let claim = TerrainClaim::new(&self.grid, &self.grid_cv, coord);
                let worker = worker_slot.get_or_insert_with(|| self.take_worker());
                let result = worker
                    .generate_proto(ChunkPos::new(coord.0, coord.1))
                    .map_err(|e| format!("terrain at {coord:?}: {e}"));
                let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
                claim.release(&mut g);
                let proto = result?;
                g.decorated.remove(&coord);
                g.insert_proto(coord, proto);
                self.grid_cv.notify_all();
                continue;
            }
            if conflict {
                let _g = self.grid_cv.wait(g).unwrap_or_else(|e| e.into_inner());
                continue;
            }

            // Lift the nine protos out while marking their region active so
            // overlapping threads wait instead of duplicating or racing.
            let mut region: [Option<ProtoChunk>; 9] = Default::default();
            for dz in -1..=1i32 {
                for dx in -1..=1i32 {
                    let coord = (center.0 + dx, center.1 + dz);
                    g.decorating.insert(coord);
                    region[((dz + 1) * 3 + (dx + 1)) as usize] = g.protos.remove(&coord);
                }
            }
            let collected: Option<Vec<ProtoChunk>> = region.into_iter().collect();
            let Some(ready) = collected.and_then(|v| <[ProtoChunk; 9]>::try_from(v).ok()) else {
                DecorateClaim::clear_flags(&mut g, center);
                self.grid_cv.notify_all();
                return Err(format!("missing neighbourhood protos for {center:?}"));
            };
            drop(g);

            let mut claim = DecorateClaim {
                grid: &self.grid,
                cv: &self.grid_cv,
                center,
                ready: Some(ready),
            };
            let worker = worker_slot.get_or_insert_with(|| self.take_worker());
            let dec_res = worker
                .decorate(claim.ready.as_mut().expect("ready region"))
                .map_err(|e| format!("features at {center:?}: {e}"));

            let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            claim.finish(&mut g);
            dec_res?;
            g.decorated.insert(center);
            return Ok(());
        }
    }

    /// The final column at `(chunk_x, chunk_z)`: terrain, then `FEATURES` over
    /// the 3x3 around it.
    fn finalize(&self, chunk_x: i32, chunk_z: i32) -> Result<Chunk, String> {
        let decorates = self.decorates.load(Ordering::Relaxed);
        {
            let g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            if g.is_ready(chunk_x, chunk_z, decorates) {
                let proto = g
                    .protos
                    .get(&(chunk_x, chunk_z))
                    .ok_or_else(|| format!("no proto for {:?}", (chunk_x, chunk_z)))?;
                return Ok(self.to_chunk(proto));
            }
        }

        let radius = if decorates { 2 } else { 0 };
        let pin = PinGuard::new(&self.grid, (chunk_x, chunk_z), radius);
        let mut worker_slot: Option<WorkerGuard<'_>> = None;

        self.ensure_terrain_window(&mut worker_slot, (chunk_x, chunk_z), radius)?;
        if decorates {
            for dz in -1..=1i32 {
                for dx in -1..=1i32 {
                    self.ensure_decorated(&mut worker_slot, (chunk_x + dx, chunk_z + dz))?;
                }
            }
        }

        let mut g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
        while g.decorating.contains(&(chunk_x, chunk_z)) {
            g = self.grid_cv.wait(g).unwrap_or_else(|e| e.into_inner());
        }
        let chunk = {
            let proto = g
                .protos
                .get(&(chunk_x, chunk_z))
                .ok_or_else(|| format!("no proto for {:?}", (chunk_x, chunk_z)))?;
            self.to_chunk(proto)
        };
        pin.release(&mut g);
        g.evict_excess();
        Ok(chunk)
    }

    /// Bedrock network id for a Java block state, from the precomputed table.
    #[inline]
    fn bedrock_id(&self, state: u32) -> u32 {
        self.state_map
            .get(state as usize)
            .copied()
            .unwrap_or(block_id::AIR)
    }

    /// Translates a generated proto into a Bedrock column.
    fn to_chunk(&self, proto: &ProtoChunk) -> Chunk {
        // The wire format carries one biome per column; the surface decides.
        let mut chunk = Chunk::new(biome_id_for(proto.biome_at(8, 70, 8)));
        let mut states = [0u32; 4096];
        for sc_idx in 0..TOTAL_SUBCHUNKS {
            let sec_y = MIN_Y + (sc_idx as i32) * 16;
            if !proto.terrain.section_states(sec_y, &mut states) {
                continue;
            }
            let first = states[0];
            if states.iter().all(|&s| s == first) {
                let id = self.bedrock_id(first);
                if id == block_id::AIR {
                    continue;
                }
                if !block_id::is_water_plant(id) {
                    chunk.subchunks[sc_idx] = SubChunk::new(id);
                    continue;
                }
            }
            let subchunk = &mut chunk.subchunks[sc_idx];
            for bx in 0..16usize {
                for bz in 0..16usize {
                    for by in 0..16usize {
                        let raw = states[(by << 8) | (bz << 4) | bx];
                        let id = self.bedrock_id(raw);
                        if id != block_id::AIR {
                            subchunk.set_block(bx, by, bz, 0, id);
                            if block_id::is_water_plant(id) {
                                subchunk.set_block(bx, by, bz, 1, block_id::WATER);
                            }
                        }
                    }
                }
            }
        }
        chunk
    }
}

impl WorldGenerator for HorizonGenerator {
    fn generator_type(&self) -> i32 {
        2
    }

    fn name(&self) -> &'static str {
        "horizon 26.3"
    }

    fn seed(&self) -> i64 {
        self.seed as i64
    }

    fn spawn_position(&self) -> (i32, i32, i32) {
        *self.spawn_pos.get_or_init(|| {
            match self.generator.spawn_position() {
                Ok([x, z]) => {
                    let chunk = self.generate_chunk_object(x >> 4, z >> 4);
                    let y = chunk
                        .get_highest_block_at((x & 15) as usize, (z & 15) as usize)
                        .unwrap_or(64);
                    (x, y + 1, z)
                }
                Err(_) => (0, 80, 0),
            }
        })
    }

    fn player_position(&self) -> (f32, f32, f32) {
        let (x, y, z) = self.spawn_position();
        (x as f32 + 0.5, y as f32, z as f32 + 0.5)
    }

    fn block_at(&self, x: i32, y: i32, z: i32) -> u32 {
        if !(MIN_Y..MIN_Y + HEIGHT).contains(&y) {
            return block_id::AIR;
        }
        let chunk_x = x >> 4;
        let chunk_z = z >> 4;
        let decorates = self.decorates.load(Ordering::Relaxed);
        {
            let g = self.grid.lock().unwrap_or_else(|e| e.into_inner());
            if g.is_ready(chunk_x, chunk_z, decorates) {
                if let Some(proto) = g.protos.get(&(chunk_x, chunk_z)) {
                    return self.bedrock_id(proto.block(x & 15, y, z & 15).0);
                }
            }
        }
        self.generate_chunk_object(chunk_x, chunk_z)
            .get_block((x & 15) as usize, y, (z & 15) as usize)
    }

    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> (u32, Vec<u8>) {
        let chunk = self.generate_chunk_object(chunk_x, chunk_z);
        chunk.serialize_network_payload(chunk.biomes[7 * 16 + 7])
    }

    fn generate_chunk_object(&self, chunk_x: i32, chunk_z: i32) -> Chunk {
        match self.finalize(chunk_x, chunk_z) {
            Ok(chunk) => chunk,
            Err(e) => {
                tracing::warn!(chunk_x, chunk_z, "horizon worldgen: {e}");
                Chunk::new(biome::PLAINS)
            }
        }
    }

    fn highest_block_at(&self, x: i32, z: i32) -> i32 {
        let chunk = self.generate_chunk_object(x >> 4, z >> 4);
        chunk
            .get_highest_block_at((x & 15) as usize, (z & 15) as usize)
            .unwrap_or(MIN_Y)
    }
}

/// The block registry `facts.json` carries, leaked to the `'static` the
/// generator data wants (one per process, shared by every generator).
fn load_registry(resources: &Path) -> Result<&'static BlockRegistry, String> {
    let path = resources.join("facts.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let facts: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let missing = || format!("{}: malformed block facts", path.display());
    let states = facts
        .get("states")
        .and_then(|s| s.as_array())
        .ok_or_else(missing)?
        .iter()
        .map(|entry| entry.get(4).map(json_to_tag).ok_or_else(missing))
        .collect::<Result<Vec<_>, _>>()?;
    let defaults = facts
        .get("defaults")
        .map(json_to_tag)
        .ok_or_else(missing)?;
    let tag = Tag::compound([
        ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
        ("states", Tag::List(states)),
        ("defaults", defaults),
    ]);
    let registry =
        BlockRegistry::from_nbt(&tag).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Box::leak(Box::new(registry)))
}

/// `facts.json` stores each registry entry as plain JSON; the registry reads NBT.
fn json_to_tag(value: &serde_json::Value) -> Tag {
    match value {
        serde_json::Value::String(s) => Tag::String(s.as_str().into()),
        serde_json::Value::Number(n) => Tag::Int(n.as_i64().unwrap_or(0) as i32),
        serde_json::Value::Bool(b) => Tag::Byte(*b as i8),
        serde_json::Value::Array(a) => Tag::List(a.iter().map(json_to_tag).collect()),
        serde_json::Value::Object(o) => {
            Tag::Compound(o.iter().map(|(k, v)| (k.as_str().into(), json_to_tag(v))).collect())
        }
        serde_json::Value::Null => Tag::End,
    }
}

/// Bedrock biome id for a Java biome name.
///
/// The protocol carries one biome per column here, far coarser than Java's 3D
/// biome sampler: the surface biome decides, and anything the legacy id table
/// does not name falls back to plains.
fn biome_id_for(name: &str) -> u8 {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    match bare {
        "ocean" => biome::OCEAN,
        "plains" => biome::PLAINS,
        "desert" => biome::DESERT,
        "windswept_hills" => biome::EXTREME_HILLS,
        "forest" => biome::FOREST,
        "taiga" => biome::TAIGA,
        "swamp" => biome::SWAMPLAND,
        "river" => biome::RIVER,
        "snowy_plains" => biome::ICE_PLAINS,
        "windswept_forest" => biome::WOODED_MOUNTAINS,
        "birch_forest" => biome::BIRCH_FOREST,
        "old_growth_birch_forest" => biome::BIRCH_FOREST,
        "dark_forest" => biome::DARK_FOREST,
        "savanna" => biome::SAVANNA,
        "savanna_plateau" => biome::SAVANNA_PLATEAU,
        "badlands" => biome::BADLANDS,
        "wooded_badlands" => biome::WOODED_BADLANDS_PLATEAU,
        "eroded_badlands" => biome::ERODED_BADLANDS,
        "frozen_river" => biome::FROZEN_RIVER,
        "mushroom_fields" => biome::MUSHROOM_FIELDS,
        "beach" => biome::BEACH,
        "jungle" => biome::JUNGLE,
        "sparse_jungle" => biome::JUNGLE_EDGE,
        "bamboo_jungle" => biome::BAMBOO_JUNGLE,
        "deep_ocean" => biome::DEEP_OCEAN,
        "stony_shore" => biome::STONE_SHORE,
        "snowy_beach" => biome::SNOWY_BEACH,
        "snowy_taiga" => biome::SNOWY_TAIGA,
        "old_growth_pine_taiga" | "old_growth_spruce_taiga" => biome::GIANT_TREE_TAIGA,
        "warm_ocean" => biome::WARM_OCEAN,
        "lukewarm_ocean" => biome::LUKEWARM_OCEAN,
        "deep_lukewarm_ocean" => biome::DEEP_LUKEWARM_OCEAN,
        "cold_ocean" => biome::COLD_OCEAN,
        "deep_cold_ocean" => biome::DEEP_COLD_OCEAN,
        "frozen_ocean" => biome::FROZEN_OCEAN,
        "deep_frozen_ocean" => biome::DEEP_FROZEN_OCEAN,
        "sunflower_plains" => biome::SUNFLOWER_PLAINS,
        _ => biome::PLAINS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizon_parallel_chunk_generation_and_block_at_work_when_resources_exist() {
        let Ok(gen) = HorizonGenerator::from_env(12345).map(Arc::new) else {
            return;
        };
        let spawn = gen.spawn_position();
        assert_eq!(gen.spawn_position(), spawn);

        // Concurrent decorated calls on the same and neighboring chunks must
        // neither duplicate work nor race on the 3x3 decoration window.
        std::thread::scope(|s| {
            for t in 0..4 {
                let gen = Arc::clone(&gen);
                s.spawn(move || {
                    let cx = t % 2;
                    let chunk = gen.generate_chunk_object(cx, 0);
                    let lx = 3usize;
                    let lz = 4usize;
                    let y = chunk.get_highest_block_at(lx, lz).unwrap_or(64);
                    let wx = cx * 16 + lx as i32;
                    let wz = lz as i32;
                    assert_eq!(gen.block_at(wx, y, wz), chunk.get_block(lx, y, lz));
                });
            }
        });
    }
}
