//! 3D Terrain Shape Matrix and Parity Comparator against Java/Horizon.
//!
//! Rather than comparing arbitrary block types (e.g. granite vs diorite) or 2D heightmap averages,
//! this harness models the 3D terrain shape (solid rock/terrain vs open fluid/water vs air)
//! as a discrete 3D matrix across the entire chunk build height (Y = -64 to 319, 98,304 voxels).
//!
//! It provides:
//! 1. Voxel-by-voxel shape classification (`Air`, `Water`, `Solid`).
//! 2. Intersection-over-Union (IoU) and Dice metrics for Solid, Water, and Air volumes.
//! 3. Confusion matrix isolating missing terrain, excess solid, and floating water bugs.
//! 4. 2D ASCII cross-section rendering (both horizontal slices at any Y and vertical profiles).

use crate::block_id;
use crate::chunk::Chunk;
use crate::generator::java_density::{TerrainDensity, WORLD_BOTTOM};
use crate::generator::vanilla::{CELLS_X, CELLS_Y, CELLS_Z, CELL_SIZE_X, CELL_SIZE_Y, CELL_SIZE_Z, SEA_LEVEL};

pub const WORLD_HEIGHT: usize = 384;

/// 3-state volumetric terrain occupancy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TerrainShape {
    Air = 0,
    Water = 1,
    Solid = 2,
}

impl TerrainShape {
    #[inline]
    pub fn is_solid(self) -> bool {
        self == TerrainShape::Solid
    }

    #[inline]
    pub fn is_water(self) -> bool {
        self == TerrainShape::Water
    }

    #[inline]
    pub fn is_air(self) -> bool {
        self == TerrainShape::Air
    }
}

/// 3D discrete shape matrix of a chunk (16 x 16 x height).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainShapeMatrix {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub min_y: i32,
    pub height: usize,
    /// Voxels indexed by `(lx * 16 + lz) * height + (y - min_y)`.
    pub voxels: Vec<TerrainShape>,
}

impl TerrainShapeMatrix {
    pub fn new(chunk_x: i32, chunk_z: i32, min_y: i32, height: usize) -> Self {
        let size = 16 * 16 * height;
        Self {
            chunk_x,
            chunk_z,
            min_y,
            height,
            voxels: vec![TerrainShape::Air; size],
        }
    }

    #[inline]
    fn index(&self, lx: usize, y: i32, lz: usize) -> Option<usize> {
        if lx >= 16 || lz >= 16 || y < self.min_y || y >= (self.min_y + self.height as i32) {
            None
        } else {
            let dy = (y - self.min_y) as usize;
            Some((lx * 16 + lz) * self.height + dy)
        }
    }

    #[inline]
    pub fn get(&self, lx: usize, y: i32, lz: usize) -> TerrainShape {
        match self.index(lx, y, lz) {
            Some(idx) => self.voxels[idx],
            None => TerrainShape::Air,
        }
    }

    #[inline]
    pub fn set(&mut self, lx: usize, y: i32, lz: usize, shape: TerrainShape) {
        if let Some(idx) = self.index(lx, y, lz) {
            self.voxels[idx] = shape;
        }
    }

    /// Extracts the 3D terrain shape matrix from an actual generated `Chunk`.
    pub fn from_chunk(chunk: &Chunk, chunk_x: i32, chunk_z: i32) -> Self {
        let mut matrix = Self::new(chunk_x, chunk_z, WORLD_BOTTOM, WORLD_HEIGHT);
        for lx in 0..16 {
            for lz in 0..16 {
                for y in WORLD_BOTTOM..(WORLD_BOTTOM + WORLD_HEIGHT as i32) {
                    let block = chunk.get_block(lx, y, lz);
                    let shape = if block == block_id::AIR {
                        TerrainShape::Air
                    } else if block == block_id::WATER || block_id::is_water_plant(block) {
                        TerrainShape::Water
                    } else {
                        TerrainShape::Solid
                    };
                    matrix.set(lx, y, lz, shape);
                }
            }
        }
        matrix
    }

    /// Generates the canonical Java/Horizon reference 3D shape matrix from density.
    ///
    /// Evaluates the 4x8x4 coarse density grid and interpolates tri-linearly into blocks.
    /// In vanilla/Horizon, positive density forms solid terrain.
    /// Negative density below sea level forms oceans/rivers, and above sea level forms open air.
    pub fn from_horizon_density(density: &TerrainDensity, chunk_x: i32, chunk_z: i32) -> Self {
        let mut matrix = Self::new(chunk_x, chunk_z, WORLD_BOTTOM, WORLD_HEIGHT);
        let base_x = chunk_x * 16;
        let base_z = chunk_z * 16;

        // Sample the 5x5x49 coarse cell grid
        let mut grid = [[[0.0f32; CELLS_Y + 1]; CELLS_Z + 1]; CELLS_X + 1];
        for cx in 0..=CELLS_X {
            let wx = (base_x + (cx * CELL_SIZE_X) as i32) as f64;
            for cz in 0..=CELLS_Z {
                let wz = (base_z + (cz * CELL_SIZE_Z) as i32) as f64;
                for cy in 0..=CELLS_Y {
                    let wy = (WORLD_BOTTOM + (cy * CELL_SIZE_Y) as i32) as f64;
                    grid[cx][cz][cy] = density.density(wx, wy, wz) as f32;
                }
            }
        }

        // Tri-linear interpolation across voxels
        for cell_x in 0..CELLS_X {
            let x_base = cell_x * CELL_SIZE_X;
            for cell_z in 0..CELLS_Z {
                let z_base = cell_z * CELL_SIZE_Z;
                for cell_y in 0..CELLS_Y {
                    let y_base = WORLD_BOTTOM + (cell_y * CELL_SIZE_Y) as i32;

                    let c000 = grid[cell_x][cell_z][cell_y];
                    let c100 = grid[cell_x + 1][cell_z][cell_y];
                    let c010 = grid[cell_x][cell_z][cell_y + 1];
                    let c110 = grid[cell_x + 1][cell_z][cell_y + 1];
                    let c001 = grid[cell_x][cell_z + 1][cell_y];
                    let c101 = grid[cell_x + 1][cell_z + 1][cell_y];
                    let c011 = grid[cell_x][cell_z + 1][cell_y + 1];
                    let c111 = grid[cell_x + 1][cell_z + 1][cell_y + 1];

                    for dx in 0..CELL_SIZE_X {
                        let tx = dx as f32 * (1.0 / CELL_SIZE_X as f32);
                        let lx = x_base + dx;

                        let x00 = c000 + tx * (c100 - c000);
                        let x01 = c001 + tx * (c101 - c001);
                        let x10 = c010 + tx * (c110 - c010);
                        let x11 = c011 + tx * (c111 - c011);

                        for dz in 0..CELL_SIZE_Z {
                            let tz = dz as f32 * (1.0 / CELL_SIZE_Z as f32);
                            let lz = z_base + dz;

                            let z0 = x00 + tz * (x01 - x00);
                            let z1 = x10 + tz * (x11 - x10);

                            for dy in 0..CELL_SIZE_Y {
                                let ty = dy as f32 * (1.0 / CELL_SIZE_Y as f32);
                                let y = y_base + dy as i32;

                                let d = z0 + ty * (z1 - z0);
                                let shape = if d > 0.0 {
                                    TerrainShape::Solid
                                } else if y <= SEA_LEVEL {
                                    TerrainShape::Water
                                } else {
                                    TerrainShape::Air
                                };
                                matrix.set(lx, y, lz, shape);
                            }
                        }
                    }
                }
            }
        }

        matrix
    }

    /// Finds any uncontained water voxels (water with air directly underneath).
    pub fn find_floating_water(&self) -> Vec<[i32; 3]> {
        let mut floating = Vec::new();
        for lx in 0..16 {
            for lz in 0..16 {
                for y in (self.min_y + 1)..(self.min_y + self.height as i32) {
                    if self.get(lx, y, lz).is_water() && self.get(lx, y - 1, lz).is_air() {
                        floating.push([lx as i32, y, lz as i32]);
                    }
                }
            }
        }
        floating
    }

    /// Compares `self` (ours) against `horizon` (reference Java/Horizon shape).
    pub fn compare(&self, horizon: &TerrainShapeMatrix) -> ShapeDiffReport {
        assert_eq!(self.min_y, horizon.min_y);
        assert_eq!(self.height, horizon.height);

        let total = self.voxels.len();
        let mut matching = 0;

        let mut true_solid = 0;
        let mut true_water = 0;
        let mut true_air = 0;

        let mut missing_solid = 0;    // Horizon Solid, Ours Air (hole)
        let mut excess_solid = 0;     // Horizon Air, Ours Solid
        let mut missing_water = 0;    // Horizon Water, Ours Air (dry river)
        let mut uncontained_water = 0;// Horizon Air, Ours Water (floating water!)
        let mut water_to_solid = 0;   // Horizon Water, Ours Solid
        let mut solid_to_water = 0;   // Horizon Solid, Ours Water

        let mut solid_ours_count = 0;
        let mut solid_horizon_count = 0;
        let mut water_ours_count = 0;
        let mut water_horizon_count = 0;
        let mut air_ours_count = 0;
        let mut air_horizon_count = 0;

        for (&ours, &ref_s) in self.voxels.iter().zip(&horizon.voxels) {
            if ours.is_solid() { solid_ours_count += 1; }
            if ref_s.is_solid() { solid_horizon_count += 1; }
            if ours.is_water() { water_ours_count += 1; }
            if ref_s.is_water() { water_horizon_count += 1; }
            if ours.is_air() { air_ours_count += 1; }
            if ref_s.is_air() { air_horizon_count += 1; }

            if ours == ref_s {
                matching += 1;
                match ours {
                    TerrainShape::Solid => true_solid += 1,
                    TerrainShape::Water => true_water += 1,
                    TerrainShape::Air => true_air += 1,
                }
            } else {
                match (ref_s, ours) {
                    (TerrainShape::Solid, TerrainShape::Air) => missing_solid += 1,
                    (TerrainShape::Air, TerrainShape::Solid) => excess_solid += 1,
                    (TerrainShape::Water, TerrainShape::Air) => missing_water += 1,
                    (TerrainShape::Air, TerrainShape::Water) => uncontained_water += 1,
                    (TerrainShape::Water, TerrainShape::Solid) => water_to_solid += 1,
                    (TerrainShape::Solid, TerrainShape::Water) => solid_to_water += 1,
                    _ => {}
                }
            }
        }

        let accuracy_percent = (matching as f64 / total as f64) * 100.0;

        let solid_union = solid_ours_count + solid_horizon_count - true_solid;
        let solid_iou = if solid_union > 0 {
            true_solid as f64 / solid_union as f64
        } else {
            1.0
        };

        let water_union = water_ours_count + water_horizon_count - true_water;
        let water_iou = if water_union > 0 {
            true_water as f64 / water_union as f64
        } else {
            1.0
        };

        let air_union = air_ours_count + air_horizon_count - true_air;
        let air_iou = if air_union > 0 {
            true_air as f64 / air_union as f64
        } else {
            1.0
        };

        let floating_water_voxels = self.find_floating_water().len();

        ShapeDiffReport {
            chunk_x: self.chunk_x,
            chunk_z: self.chunk_z,
            total_voxels: total,
            matching_voxels: matching,
            accuracy_percent,
            solid_iou,
            water_iou,
            air_iou,
            true_solid,
            true_water,
            true_air,
            missing_solid,
            excess_solid,
            missing_water,
            uncontained_water,
            water_to_solid,
            solid_to_water,
            floating_water_voxels,
        }
    }

    /// Renders a 16x16 horizontal comparison slice at altitude `y`.
    ///
    /// Legend:
    /// - `.` : both Air
    /// - `#` : both Solid
    /// - `~` : both Water
    /// - `S` : Solid mismatch (one solid, one not)
    /// - `W` : Water mismatch (one water, one not)
    /// - `!` : Conflict
    pub fn render_horizontal_slice(&self, horizon: &TerrainShapeMatrix, y: i32) -> String {
        let mut out = format!("--- Slice Y = {} (Chunk {}, {}) ---\n", y, self.chunk_x, self.chunk_z);
        out.push_str("   0123456789012345\n");
        for lz in 0..16 {
            out.push_str(&format!("{:2} ", lz));
            for lx in 0..16 {
                let ours = self.get(lx, y, lz);
                let ref_s = horizon.get(lx, y, lz);
                let ch = if ours == ref_s {
                    match ours {
                        TerrainShape::Air => '.',
                        TerrainShape::Water => '~',
                        TerrainShape::Solid => '#',
                    }
                } else {
                    match (ref_s, ours) {
                        (TerrainShape::Water, _) | (_, TerrainShape::Water) => 'W',
                        (TerrainShape::Solid, _) | (_, TerrainShape::Solid) => 'S',
                        _ => '!',
                    }
                };
                out.push(ch);
            }
            out.push('\n');
        }
        out
    }

    /// Renders a vertical silhouette cross-section along `lz` for `y` in `[min_y, max_y]`.
    pub fn render_vertical_slice(
        &self,
        horizon: &TerrainShapeMatrix,
        lz: usize,
        min_y: i32,
        max_y: i32,
    ) -> String {
        let mut out = format!("--- Vertical Slice at Z = {} (Y: {}..{}) ---\n", lz, min_y, max_y);
        for y in (min_y..=max_y).rev() {
            out.push_str(&format!("{:3} ", y));
            for lx in 0..16 {
                let ours = self.get(lx, y, lz);
                let ref_s = horizon.get(lx, y, lz);
                let ch = if ours == ref_s {
                    match ours {
                        TerrainShape::Air => ' ',
                        TerrainShape::Water => '~',
                        TerrainShape::Solid => '#',
                    }
                } else {
                    '!'
                };
                out.push(ch);
            }
            out.push('\n');
        }
        out
    }
}

/// Detailed differential parity report between our world generator and Horizon reference.
#[derive(Debug, Clone)]
pub struct ShapeDiffReport {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub total_voxels: usize,
    pub matching_voxels: usize,
    pub accuracy_percent: f64,
    pub solid_iou: f64,
    pub water_iou: f64,
    pub air_iou: f64,
    pub true_solid: usize,
    pub true_water: usize,
    pub true_air: usize,
    pub missing_solid: usize,
    pub excess_solid: usize,
    pub missing_water: usize,
    pub uncontained_water: usize,
    pub water_to_solid: usize,
    pub solid_to_water: usize,
    pub floating_water_voxels: usize,
}

impl std::fmt::Display for ShapeDiffReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "==================================================")?;
        writeln!(f, "TERRAIN 3D SHAPE PARITY REPORT (Chunk {}, {})", self.chunk_x, self.chunk_z)?;
        writeln!(f, "Total 3D Voxels: {} (16x16x384)", self.total_voxels)?;
        writeln!(f, "Shape Match: {} / {} ({:.2}%)", self.matching_voxels, self.total_voxels, self.accuracy_percent)?;
        writeln!(f, "Solid IoU (Jaccard): {:.4}", self.solid_iou)?;
        writeln!(f, "Water IoU (Jaccard): {:.4}", self.water_iou)?;
        writeln!(f, "Air   IoU (Jaccard): {:.4}", self.air_iou)?;
        writeln!(f, "--------------------------------------------------")?;
        writeln!(f, "Confusion Matrix:")?;
        writeln!(f, "  True Solid:         {:6} voxels", self.true_solid)?;
        writeln!(f, "  True Water:         {:6} voxels", self.true_water)?;
        writeln!(f, "  True Air:           {:6} voxels", self.true_air)?;
        writeln!(f, "  Missing Solid:      {:6} voxels (caves / depressions)", self.missing_solid)?;
        writeln!(f, "  Excess Solid:       {:6} voxels (overhanging terrain)", self.excess_solid)?;
        writeln!(f, "  Missing Water:      {:6} voxels", self.missing_water)?;
        writeln!(f, "  Uncontained Water:  {:6} voxels (floating water!)", self.uncontained_water)?;
        writeln!(f, "  Floating Water Err: {:6} voxels with Air underneath", self.floating_water_voxels)?;
        writeln!(f, "==================================================")
    }
}
