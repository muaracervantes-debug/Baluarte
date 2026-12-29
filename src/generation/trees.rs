//! Geração determinística de candidatos a árvores.
//!
//! O módulo não consulta rochas nem água. A resolução de colisões fica na
//! composição do chunk, depois que cada gerador produz seus candidatos.

use crate::biomes::{biome_tree_density, sample_biome_weights};
use super::{seed_for, GenerationSystem, probability_accepts};

/// Retorna (coordenada_x, coordenada_y, posição_x, posição_z, escala).
pub(crate) fn candidates_for_chunk(
    chunk_x: i32,
    chunk_y: i32,
    chunk_cells: i32,
    rock_grid: f32,
    random01: fn(u32) -> f32,
) -> Vec<(i32, i32, f32, f32, f32)> {
    let mut candidates = Vec::new();
    let start_gx = (chunk_x * chunk_cells).div_euclid(8) * 8;
    let start_gy = (chunk_y * chunk_cells).div_euclid(8) * 8;

    for gy in (start_gy..start_gy + chunk_cells).step_by(8) {
        for gx in (start_gx..start_gx + chunk_cells).step_by(8) {
            let seed = seed_for(GenerationSystem::Trees, gx, gy);
            let jitter_x = (random01(seed) - 0.5) * rock_grid * 1.2;
            let jitter_z = (random01(seed.wrapping_add(1)) - 0.5) * rock_grid * 1.2;
            let x = (gx as f32 + 0.5) * rock_grid + jitter_x;
            let z = (gy as f32 + 0.5) * rock_grid + jitter_z;
            let biome = sample_biome_weights(x, z);
            let chance = biome_tree_density(biome.dominant());
            if !probability_accepts(chance, random01(seed.wrapping_add(2))) {
                continue;
            }
            let scale = 0.82 + random01(seed.wrapping_add(3)) * 0.42;
            candidates.push((gx, gy, x, z, scale));
        }
    }
    candidates
}
