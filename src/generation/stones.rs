//! Seleção determinística de pedras isoladas.

use crate::biomes::{biome_stone_density, sample_biome_weights};
use super::{seed_for, GenerationSystem, probability_accepts};

fn scattered_stone_seed(gx: i32, gy: i32) -> u32 {
    seed_for(GenerationSystem::ScatteredStones, gx, gy)
}

pub(crate) fn is_candidate(
    gx: i32,
    gy: i32,
    rock_grid: f32,
    random01: fn(u32) -> f32,
) -> bool {
    let biome = sample_biome_weights(
        (gx as f32 + 0.5) * rock_grid,
        (gy as f32 + 0.5) * rock_grid,
    );
    probability_accepts(biome_stone_density(biome.dominant()), random01(scattered_stone_seed(gx, gy)))
}

pub(crate) fn priority(gx: i32, gy: i32, random01: fn(u32) -> f32) -> f32 {
    random01(scattered_stone_seed(gx, gy).wrapping_add(23))
}
