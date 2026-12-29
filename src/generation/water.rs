//! Tipos e conversões de configuração dos sistemas de água.

pub(crate) const WATER_REGION_CELLS: f32 = 128.0;

#[derive(Clone, Copy)]
pub(crate) struct WaterSettings {
    pub(crate) lake_rarity: f32,
    pub(crate) river_rarity: f32,
    pub(crate) river_width: f32,
    pub(crate) river_length: f32,
    pub(crate) distance: f32,
    pub(crate) river_sinuosity: f32,
    pub(crate) lake_size: f32,
    pub(crate) lake_sinuosity: f32,
}

impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            lake_rarity: 0.24,
            river_rarity: 0.19,
            river_width: 1.0,
            river_length: 1.0,
            distance: 1.0,
            river_sinuosity: 1.0,
            lake_size: 1.0,
            lake_sinuosity: 1.0,
        }
    }
}

pub(crate) fn water_settings_section(index: usize) -> &'static str {
    ["water_plains", "water_mountainous", "water_woodland", "water_stonefield", "water_swamp"][index]
}

pub(crate) fn water_values(settings: WaterSettings) -> [f32; 8] {
    [
        settings.lake_rarity,
        settings.river_rarity,
        settings.river_width,
        settings.river_length,
        settings.distance,
        settings.river_sinuosity,
        settings.lake_size,
        settings.lake_sinuosity,
    ]
}

pub(crate) fn water_settings_from_values(values: [f32; 8]) -> WaterSettings {
    WaterSettings {
        lake_rarity: values[0],
        river_rarity: values[1],
        river_width: values[2],
        river_length: values[3],
        distance: values[4],
        river_sinuosity: values[5],
        lake_size: values[6],
        lake_sinuosity: values[7],
    }
}

use macroquad::prelude::*;
use crate::ROCK_GRID;
use crate::biomes::{sample_biome_weights, Biome};
pub(super) fn water_region_seed(rx: i32, ry: i32) -> u32 {
    super::seed_for(super::GenerationSystem::WaterRegions, rx, ry)
}

// Calcula a influência média dos biomas em vários pontos da região. Isso evita
// que uma única amostra no centro determine a distribuição de água de toda a área.
pub(super) fn regional_water_biome_factor(rx: i32, ry: i32, settings: &WaterSettings, for_rivers: bool, biome_index: usize) -> f32 {
    let region_size = WATER_REGION_CELLS * settings.distance;
    let origin = vec2(rx as f32 * region_size, ry as f32 * region_size);
    let offsets = [-0.35_f32, 0.0, 0.35];
    let mut total = 0.0;
    for oy in offsets {
        for ox in offsets {
            let point = origin + vec2(region_size * (0.5 + ox), region_size * (0.5 + oy));
            let biome = sample_biome_weights(point.x * ROCK_GRID, point.y * ROCK_GRID);
            let kind = [Biome::Plains, Biome::Mountainous, Biome::Woodland, Biome::Stonefield, Biome::Swamp][biome_index];
            let preference = if for_rivers {
                [0.35, 0.90, 1.15, 0.45, 1.80][biome_index]
            } else {
                [0.12, 0.55, 0.70, 0.45, 1.80][biome_index]
            };
            total += biome.get(kind) * preference;
        }
    }
    total / 9.0
}

// Ajuste local suave: cursos d'água ficam mais largos em pântanos e mais
// estreitos em planícies/campos de pedra, sem serem interrompidos nas bordas.
pub(super) fn local_water_shape_scale(gx: i32, gy: i32, for_rivers: bool) -> f32 {
    let biome = sample_biome_weights(
        (gx as f32 + 0.5) * ROCK_GRID,
        (gy as f32 + 0.5) * ROCK_GRID,
    );
    if for_rivers {
        0.55 * biome.get(Biome::Plains)
            + 0.90 * biome.get(Biome::Mountainous)
            + 1.05 * biome.get(Biome::Woodland)
            + 0.65 * biome.get(Biome::Stonefield)
            + 1.35 * biome.get(Biome::Swamp)
    } else {
        0.45 * biome.get(Biome::Plains)
            + 0.70 * biome.get(Biome::Mountainous)
            + 0.85 * biome.get(Biome::Woodland)
            + 0.70 * biome.get(Biome::Stonefield)
            + 1.45 * biome.get(Biome::Swamp)
    }
}

