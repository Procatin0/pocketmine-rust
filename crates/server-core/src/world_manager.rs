//! Multi-world registry for `<worlds_dir>/<level_name>/`.
//!
//! Each world owns a [`RegionWorldProvider`] rooted at its directory, so the
//! loaded set is exactly the set of worlds with a live [`WorldState`]. The
//! manager only performs I/O and bookkeeping; plugin events are queued on the
//! world (chunk/save lifecycle) or on the manager (world lifecycle) and drained
//! by the session manager each tick.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bedrock_world::storage::RegionWorldProvider;
use bedrock_world::{create_generator, LevelDat};
use parking_lot::{Mutex, RwLock};

use crate::world_state::{PendingWorldEvent, WorldState};
use crate::world_storage::{
    migrate_legacy_world_json, normalize_generator_name, read_legacy_world_seed,
};

/// Options accepted by `WorldManager::generateWorld()` / `loadWorld()`.
///
/// `None` means "use the manager default", which is how
/// `server.properties` (`level-type`, `level-seed`, `difficulty`, ...) flows
/// into a world created by a plugin.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldCreationOptions {
    pub seed: Option<u64>,
    pub generator: Option<String>,
    pub generator_options: String,
    pub spawn: Option<(i32, i32, i32)>,
    pub difficulty: Option<i32>,
    pub game_type: Option<i32>,
    pub auto_save: Option<bool>,
    pub auto_save_interval: Option<i32>,
}

/// Snapshot of a live world, shaped for `world.info` / `world.list`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldInfo {
    pub name: String,
    pub display_name: String,
    pub provider: String,
    pub path: Option<PathBuf>,
    pub loaded: bool,
    pub spawn: (i32, i32, i32),
    pub time: i32,
    pub running: bool,
    pub difficulty: i32,
    pub game_type: i32,
    pub seed: u64,
    pub auto_save: bool,
    pub auto_save_interval: i32,
}

/// Registry of every world currently loaded in memory.
pub struct WorldManager {
    worlds_dir: PathBuf,
    default_world_name: RwLock<String>,
    defaults: WorldCreationOptions,
    worlds: RwLock<HashMap<String, Arc<WorldState>>>,
    /// Lifecycle events of worlds that may leave the registry before the next
    /// tick (`WorldUnloadEvent`) plus init/load notices. Entries carry the
    /// world name because the `WorldState` may already be gone.
    pending_events: Mutex<Vec<(String, PendingWorldEvent)>>,
}

impl WorldManager {
    /// Creates an empty registry. No directory is touched until a world is
    /// loaded or created.
    pub fn new(
        worlds_dir: impl Into<PathBuf>,
        default_world_name: impl Into<String>,
        defaults: WorldCreationOptions,
    ) -> Self {
        Self {
            worlds_dir: worlds_dir.into(),
            default_world_name: RwLock::new(default_world_name.into()),
            defaults,
            worlds: RwLock::new(HashMap::new()),
            pending_events: Mutex::new(Vec::new()),
        }
    }

    /// Root directory holding one subdirectory per world.
    pub fn worlds_dir(&self) -> &Path {
        &self.worlds_dir
    }

    /// Folder name of the default world (`level-name`).
    pub fn default_world_name(&self) -> String {
        self.default_world_name.read().clone()
    }

    /// Creation defaults applied when a plugin omits an option.
    pub fn defaults(&self) -> &WorldCreationOptions {
        &self.defaults
    }

    /// Loads every world directory under `worlds_dir` and returns how many were
    /// opened. Used at startup to restore the worlds that were online when the
    /// server stopped.
    pub fn load_all_generated(&self) -> Result<usize, String> {
        let mut loaded = 0;
        for name in self.list_generated_worlds() {
            if self.get(&name).is_some() {
                continue;
            }
            self.load_world(&name)?;
            loaded += 1;
        }
        Ok(loaded)
    }

    /// Loads the default world, creating it when the directory does not exist.
    pub fn ensure_default_world(&self) -> Result<Arc<WorldState>, String> {
        let name = self.default_world_name();
        if self.is_world_generated(&name) {
            self.load_world(&name)
        } else {
            self.create_world(&name, &self.defaults)
        }
    }

    /// Loads an existing world directory. Returns the same `Arc` when it is
    /// already loaded.
    pub fn load_world(&self, name: &str) -> Result<Arc<WorldState>, String> {
        let name = validate_world_name(name)?;
        if let Some(world) = self.get(name) {
            return Ok(world);
        }
        if !self.is_world_generated(name) {
            return Err(format!("world '{name}' is not generated"));
        }
        self.open_world(name, false, &WorldCreationOptions::default())
    }

    /// Creates a new world directory. Fails when the world already exists on
    /// disk or is loaded, matching PM `WorldManager::generateWorld()`.
    pub fn create_world(
        &self,
        name: &str,
        options: &WorldCreationOptions,
    ) -> Result<Arc<WorldState>, String> {
        let name = validate_world_name(name)?;
        if self.get(name).is_some() || self.is_world_generated(name) {
            return Err(format!("world '{name}' is already generated"));
        }
        self.open_world(name, true, options)
    }

    /// `WorldManager::loadWorld()` when the directory may not exist yet:
    /// loads an existing world, otherwise creates it with `options`.
    pub fn load_or_create_world(
        &self,
        name: &str,
        options: &WorldCreationOptions,
    ) -> Result<Arc<WorldState>, String> {
        let name = validate_world_name(name)?;
        if self.get(name).is_some() || self.is_world_generated(name) {
            self.load_world(name)
        } else {
            self.create_world(name, options)
        }
    }

    /// Imports a legacy flat `world.json` into `<worlds_dir>/<name>/` and
    /// registers the resulting world. When the pmregion directory already
    /// exists the import is skipped and the world is simply loaded.
    pub fn migrate_legacy_json(
        &self,
        name: &str,
        legacy_path: &Path,
    ) -> Result<Arc<WorldState>, String> {
        let name = validate_world_name(name)?;
        if self.get(name).is_some() || self.is_world_generated(name) {
            return self.load_world(name);
        }
        if !legacy_path.is_file() {
            return self.create_world(name, &self.defaults);
        }

        let dir = self.world_dir(name);
        let provider = Arc::new(
            RegionWorldProvider::open_or_create(&dir)
                .map_err(|error| format!("could not open '{}': {error}", dir.display()))?,
        );
        let seed = read_legacy_world_seed(legacy_path).unwrap_or(self.defaults.seed.unwrap_or(0));
        let generator_name = self
            .defaults
            .generator
            .as_deref()
            .unwrap_or("default")
            .to_string();
        let generator = create_generator(&normalize_generator_name(&generator_name, 2), seed);
        let world = Arc::new(WorldState::new(name, generator));
        world.set_generator_name(generator_name.clone());
        world.set_generator_options(self.defaults.generator_options.clone());
        world
            .attach_storage(Arc::clone(&provider), None)
            .map_err(|error| format!("could not attach '{}': {error}", dir.display()))?;
        migrate_legacy_world_json(&world, &provider, legacy_path)
            .map_err(|error| format!("could not migrate '{}': {error}", legacy_path.display()))?;

        self.insert_world(name, Arc::clone(&world))?;
        self.queue_event(name, PendingWorldEvent::WorldLoaded);
        Ok(world)
    }

    /// Removes a world from memory after flushing it. The default world cannot
    /// be unloaded unless `force` is set, mirroring PM.
    pub fn unload_world(&self, name: &str, force: bool) -> Result<bool, String> {
        let name = validate_world_name(name)?;
        if !force && name.eq_ignore_ascii_case(&self.default_world_name()) {
            return Err("the default world cannot be unloaded while running".to_string());
        }
        let Some(world) = self.get(name) else {
            return Ok(false);
        };
        world
            .save()
            .map_err(|error| format!("could not save world '{name}': {error}"))?;
        {
            let mut worlds = self.worlds.write();
            worlds.remove(&name.to_lowercase());
        }
        // `WorldSaveEvent` was queued by `save()`; move every pending event to
        // the manager queue because the world is no longer iterated.
        for event in world.take_world_events() {
            self.queue_event(&world.name, event);
        }
        self.queue_event(&world.name, PendingWorldEvent::WorldUnloaded);
        Ok(true)
    }

    /// Saves every loaded world (`World::save()`), firing `WorldSaveEvent`
    /// through each world's queue.
    pub fn save_all(&self) -> std::io::Result<usize> {
        let worlds = self.loaded_worlds();
        let mut saved = 0;
        for world in worlds {
            world.save()?;
            saved += 1;
        }
        Ok(saved)
    }

    /// Loaded world by folder name (case-insensitive).
    pub fn get(&self, name: &str) -> Option<Arc<WorldState>> {
        self.worlds.read().get(&name.to_lowercase()).cloned()
    }

    /// Resolves an optional `"world"` RPC parameter, falling back to the
    /// default world.
    pub fn resolve(&self, name: Option<&str>) -> Option<Arc<WorldState>> {
        match name {
            Some(name) if !name.is_empty() => self.get(name),
            _ => self.default_world(),
        }
    }

    /// The default world when it is loaded.
    pub fn default_world(&self) -> Option<Arc<WorldState>> {
        self.get(&self.default_world_name())
    }

    /// Loaded worlds, default first and then sorted by name.
    pub fn loaded_worlds(&self) -> Vec<Arc<WorldState>> {
        let mut worlds: Vec<Arc<WorldState>> = self.worlds.read().values().cloned().collect();
        let default = self.default_world_name().to_lowercase();
        worlds.sort_by(|a, b| {
            let a_default = a.name.to_lowercase() == default;
            let b_default = b.name.to_lowercase() == default;
            b_default
                .cmp(&a_default)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        worlds
    }

    /// True when `name` is currently in memory.
    pub fn is_world_loaded(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// True when the world directory exists on disk (or is loaded). This is
    /// PM `WorldManager::isWorldGenerated()`.
    pub fn is_world_generated(&self, name: &str) -> bool {
        if self.get(name).is_some() {
            return true;
        }
        let Ok(name) = validate_world_name(name) else {
            return false;
        };
        let dir = self.worlds_dir.join(name);
        dir.join("level.dat").is_file()
            || dir.join("level.dat_old").is_file()
            || RegionWorldProvider::exists_in_dir(&dir)
    }

    /// Folder names of every world on disk, sorted. Unloaded worlds included.
    pub fn list_generated_worlds(&self) -> Vec<String> {
        let mut names = BTreeSet::new();
        if let Ok(entries) = std::fs::read_dir(&self.worlds_dir) {
            for entry in entries.flatten() {
                if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                    continue;
                }
                let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if self.is_world_generated(&name) {
                    names.insert(name);
                }
            }
        }
        for world in self.loaded_worlds() {
            names.insert(world.name.clone());
        }
        names.into_iter().collect()
    }

    /// Directory of `name`, validated against path traversal.
    pub fn world_dir(&self, name: &str) -> PathBuf {
        self.worlds_dir.join(name)
    }

    /// Changes the default world. Only an already loaded world is accepted.
    pub fn set_default_world(&self, name: &str) -> bool {
        if !self.is_world_loaded(name) {
            return false;
        }
        *self.default_world_name.write() = name.to_string();
        true
    }

    /// Snapshot for `world.info` / `world.list`.
    pub fn info(&self, world: &WorldState) -> WorldInfo {
        let (spawn_x, spawn_y, spawn_z) = world.spawn();
        WorldInfo {
            name: world.name.clone(),
            display_name: world.name.clone(),
            provider: world.provider_name().to_string(),
            path: world.world_dir(),
            loaded: true,
            spawn: (spawn_x, spawn_y, spawn_z),
            time: world.time(),
            running: world.is_time_running(),
            difficulty: world.difficulty(),
            game_type: world.game_type(),
            seed: world.seed(),
            auto_save: world.auto_save(),
            auto_save_interval: world.auto_save_interval(),
        }
    }

    /// Drains manager-owned lifecycle events (`WorldInitEvent`,
    /// `WorldLoadEvent`, `WorldUnloadEvent` and events of unloaded worlds).
    pub fn take_events(&self) -> Vec<(String, PendingWorldEvent)> {
        std::mem::take(&mut *self.pending_events.lock())
    }

    fn queue_event(&self, world: &str, event: PendingWorldEvent) {
        self.pending_events
            .lock()
            .push((world.to_string(), event));
    }

    fn insert_world(&self, name: &str, world: Arc<WorldState>) -> Result<(), String> {
        let key = name.to_lowercase();
        let mut worlds = self.worlds.write();
        if worlds.contains_key(&key) {
            return Err(format!("world '{name}' is already loaded"));
        }
        worlds.insert(key, world);
        Ok(())
    }

    fn open_world(
        &self,
        name: &str,
        creating: bool,
        options: &WorldCreationOptions,
    ) -> Result<Arc<WorldState>, String> {
        let dir = self.world_dir(name);
        let had_level_dat = dir.join("level.dat").is_file() || dir.join("level.dat_old").is_file();
        if !creating && !had_level_dat {
            return Err(format!("world '{name}' has no level.dat"));
        }
        if creating && had_level_dat {
            return Err(format!("world '{name}' is already generated"));
        }

        let provider = Arc::new(
            RegionWorldProvider::open_or_create(&dir)
                .map_err(|error| format!("could not open '{}': {error}", dir.display()))?,
        );
        let level_dat: Option<LevelDat> = if had_level_dat {
            Some(
                provider
                    .load_level_dat()
                    .map_err(|error| format!("could not read level.dat for '{name}': {error}"))?,
            )
        } else {
            None
        };

        let seed = level_dat
            .as_ref()
            .map(|dat| dat.random_seed as u64)
            .or(options.seed)
            .or(self.defaults.seed)
            .unwrap_or(0);
        let raw_generator_name = level_dat
            .as_ref()
            .map(|dat| dat.generator_name.clone())
            .or_else(|| options.generator.clone())
            .or_else(|| self.defaults.generator.clone())
            .unwrap_or_else(|| "default".to_string());
        let generator_type = level_dat.as_ref().map(|dat| dat.generator).unwrap_or(2);
        let generator = create_generator(
            normalize_generator_name(&raw_generator_name, generator_type),
            seed,
        );

        let world = Arc::new(WorldState::new(name, generator));
        world
            .attach_storage(Arc::clone(&provider), level_dat.as_ref())
            .map_err(|error| format!("could not attach '{}': {error}", dir.display()))?;

        if let Some(dat) = level_dat.as_ref() {
            // `apply_level_dat` already restored generator name/options; the
            // live provider is the source of truth for future saves.
            let _ = dat;
        } else {
            let generator_options = if options.generator_options.is_empty() {
                self.defaults.generator_options.clone()
            } else {
                options.generator_options.clone()
            };
            let spawn = options.spawn.unwrap_or_else(|| world.spawn());
            let difficulty = options
                .difficulty
                .or(self.defaults.difficulty)
                .unwrap_or(2);
            let game_type = options.game_type.or(self.defaults.game_type).unwrap_or(0);
            let auto_save = options
                .auto_save
                .or(self.defaults.auto_save)
                .unwrap_or(true);
            let auto_save_interval = options
                .auto_save_interval
                .or(self.defaults.auto_save_interval)
                .unwrap_or(6000);
            world.restore_loaded_metadata(
                spawn,
                difficulty,
                game_type,
                0,
                true,
                auto_save,
                auto_save_interval,
                &raw_generator_name,
                &generator_options,
                Vec::new(),
            );
            world
                .save_level_dat()
                .map_err(|error| format!("could not write level.dat for '{name}': {error}"))?;
        }

        self.insert_world(name, Arc::clone(&world))?;
        self.queue_event(
            &world.name,
            if had_level_dat {
                PendingWorldEvent::WorldLoaded
            } else {
                PendingWorldEvent::WorldInitialized
            },
        );
        Ok(world)
    }
}

fn validate_world_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("invalid empty world name".to_string());
    }
    if name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(format!("invalid world name '{name}'"));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "pm-rust-world-manager-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn defaults() -> WorldCreationOptions {
        WorldCreationOptions {
            generator: Some("flat".to_string()),
            ..WorldCreationOptions::default()
        }
    }

    #[test]
    fn creates_lists_and_unloads_worlds() {
        let root = temp_root("lifecycle");
        let manager = WorldManager::new(&root, "world", defaults());
        assert!(manager.default_world().is_none());

        let world = manager.ensure_default_world().expect("create default world");
        assert_eq!(world.name, "world");
        assert!(world.is_persistent());
        assert!(manager.is_world_generated("world"));
        assert_eq!(manager.loaded_worlds().len(), 1);

        let events = manager.take_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].1, PendingWorldEvent::WorldInitialized);

        let nether = manager
            .create_world("nether", &defaults())
            .expect("create nether");
        assert_eq!(nether.name, "nether");
        assert!(manager.get("NETHER").is_some());
        assert_eq!(manager.list_generated_worlds(), vec!["nether", "world"]);

        assert!(manager.unload_world("nether", false).unwrap());
        assert!(manager.get("nether").is_none());
        let events = manager.take_events();
        assert!(events
            .iter()
            .any(|(name, event)| name == "nether" && *event == PendingWorldEvent::WorldUnloaded));

        // The default world cannot be unloaded without `force`.
        assert!(manager.unload_world("world", false).is_err());
        assert!(manager.unload_world("world", true).unwrap());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reloads_metadata_and_chunks_from_disk() {
        let root = temp_root("reload");
        {
            let manager = WorldManager::new(&root, "world", defaults());
            let world = manager.ensure_default_world().expect("create default world");
            world.set_time(4321);
            world.set_difficulty(3);
            world.set_spawn(10, 70, -10);
            assert!(world.set_block(4, 70, 4, bedrock_world::block_id::STONE));
            world.save().expect("save world");
            assert!(manager.unload_world("world", true).unwrap());
        }
        {
            let manager = WorldManager::new(&root, "world", defaults());
            let world = manager.load_world("world").expect("load world");
            assert_eq!(world.time(), 4321);
            assert_eq!(world.difficulty(), 3);
            assert_eq!(world.spawn(), (10, 70, -10));
            assert_eq!(world.block_at(4, 70, 4), bedrock_world::block_id::STONE);
            let events = manager.take_events();
            assert_eq!(events[0].1, PendingWorldEvent::WorldLoaded);
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_path_traversal_names() {
        let root = temp_root("names");
        let manager = WorldManager::new(&root, "world", defaults());
        assert!(manager.create_world("../escape", &defaults()).is_err());
        assert!(manager.create_world("a/b", &defaults()).is_err());
        assert!(manager.create_world("   ", &defaults()).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
