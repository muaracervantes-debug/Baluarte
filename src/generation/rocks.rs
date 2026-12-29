//! Configurações e geração das formações rochosas por bioma.

use crate::{GenerationSettings, ROCK_GRID, CHUNK_CELLS, value_noise};
use crate::biomes::sample_biome_weights;
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub(crate) struct BiomeFormationSettings {
    pub(crate) mountain_size: f32,
    pub(crate) mountain_spacing: f32,
    pub(crate) small_group_frequency: f32,
    pub(crate) irregularity: f32,
    pub(crate) regional_concentration: f32,
    pub(crate) detail: f32,
    pub(crate) large_group_frequency: f32,
    pub(crate) medium_group_frequency: f32,
    pub(crate) fill_mountain_holes: bool,
}


pub(crate) fn blend_biome_formations(
    weights: crate::biomes::BiomeWeights,
    formations: &[BiomeFormationSettings; 5],
) -> BiomeFormationSettings {
    let w = weights.as_array();
    let blend = |field: fn(&BiomeFormationSettings) -> f32| {
        formations.iter().zip(w.iter()).map(|(settings, weight)| field(settings) * weight).sum()
    };
    let fill_weight: f32 = formations.iter().zip(w.iter())
        .filter(|(settings, _)| settings.fill_mountain_holes)
        .map(|(_, weight)| *weight).sum();
    BiomeFormationSettings {
        mountain_size: blend(|v| v.mountain_size),
        mountain_spacing: blend(|v| v.mountain_spacing),
        small_group_frequency: blend(|v| v.small_group_frequency),
        irregularity: blend(|v| v.irregularity),
        regional_concentration: blend(|v| v.regional_concentration),
        detail: blend(|v| v.detail),
        large_group_frequency: blend(|v| v.large_group_frequency),
        medium_group_frequency: blend(|v| v.medium_group_frequency),
        fill_mountain_holes: fill_weight >= 0.5,
    }
}


// Campo-base multiescala: as massas rochosas emergem do terreno,
// em vez de serem posicionadas como montanhas individuais.
fn base_rock_cell(gx: i32, gy: i32, settings: &GenerationSettings, formations: &[BiomeFormationSettings; 5]) -> bool {
    let x = gx as f32;
    let y = gy as f32;

    // Os parâmetros de formação são interpolados pelos pesos dos biomas,
    // preservando transições contínuas entre regiões.
    let biome = sample_biome_weights(x * ROCK_GRID, y * ROCK_GRID);
    let formation = blend_biome_formations(biome, formations);

    // Distorção de domínio evita manchas alinhadas e contornos previsíveis.
    let warp_amount = settings.warp_amount * formation.irregularity;
    let warp_x = (value_noise(x * 0.035 + 17.2, y * 0.035 - 8.4) - 0.5) * warp_amount;
    let warp_y = (value_noise(x * 0.035 - 31.7, y * 0.035 + 12.6) - 0.5) * warp_amount;
    let wx = x + warp_x;
    let wy = y + warp_y;

    // O tamanho controla diretamente a escala espacial das massas. O limite
    // anterior de 0.09 saturava valores baixos (como 0.1), impedindo que as
    // montanhas realmente diminuíssem. A faixa maior mantém esse controle útil.
    let broad_scale = (settings.broad * 0.22 / formation.mountain_size.max(0.1)).clamp(0.003, 0.36);
    let detail_scale = (formation.detail * 0.65).clamp(0.025, 0.65);
    let large_scale = broad_scale * (0.5 + formation.large_group_frequency * 0.5);
    let broad = value_noise(wx * large_scale, wy * large_scale);
    let medium_scale = broad_scale * 2.8 * (0.5 + formation.medium_group_frequency * 0.5);
    let medium = value_noise(wx * medium_scale + 43.1, wy * medium_scale - 19.7);
    let detail = value_noise(wx * detail_scale - 7.3, wy * detail_scale + 51.9);

    // Campo independente de concentração regional, em escala bem maior
    // que as formações. Ele cria zonas abertas e zonas com mais rocha,
    // sem impor espaçamento regular entre montanhas.
    let region_scale = settings.region_scale / formation.mountain_spacing.max(0.1);
    let concentration = value_noise(
        x * region_scale + 137.4,
        y * region_scale - 83.2,
    );

    // Em regiões pouco concentradas o limiar sobe; em regiões concentradas
    // ele desce. A variação é limitada para preservar a identidade do ruído
    // multiescala e seus contornos.
    let regional_threshold = (
        settings.island_threshold + (0.5 - concentration) * formation.regional_concentration
    ).clamp(0.48, 0.88);

    let small_group_adjustment = (0.35 - formation.small_group_frequency) * 0.12;
    let biome_threshold = (regional_threshold + small_group_adjustment).clamp(0.30, 0.97);

    // A escala ampla define as massas; escalas menores recortam e variam
    // as bordas sem transformar tudo em pequenos círculos.
    let weight_sum = (settings.broad_weight + settings.medium_weight + settings.detail_weight).max(0.0001);
    let terrain = broad * (settings.broad_weight / weight_sum)
        + medium * (settings.medium_weight / weight_sum)
        + detail * (settings.detail_weight / weight_sum);
    terrain >= biome_threshold
}

// Uma etapa determinística de autômato celular remove pontos isolados,
// fecha pequenos buracos e dá continuidade às massas rochosas.
fn is_rock_cell(gx: i32, gy: i32, settings: &GenerationSettings, formations: &[BiomeFormationSettings; 5]) -> bool {
    const SPAWN_CLEAR_RADIUS: f32 = 8.0;
    let nx = if gx > 0 { gx as f32 } else if gx < -1 { -(gx + 1) as f32 } else { 0.0 };
    let ny = if gy > 0 { gy as f32 } else if gy < -1 { -(gy + 1) as f32 } else { 0.0 };
    if nx * nx + ny * ny < SPAWN_CLEAR_RADIUS * SPAWN_CLEAR_RADIUS {
        return false;
    }

    let mut neighbors = 0;
    for oy in -1..=1 {
        for ox in -1..=1 {
            if base_rock_cell(gx + ox, gy + oy, settings, formations) {
                neighbors += 1;
            }
        }
    }

    // Regra de maioria suaviza o campo em escala de uma célula.
    // Em empate, preserva o estado original para evitar expansão excessiva.
    let formation = blend_biome_formations(sample_biome_weights(gx as f32 * ROCK_GRID, gy as f32 * ROCK_GRID), formations);
    let required_neighbors = settings.cellular_neighbors + formation.small_group_frequency * 2.0;
    (neighbors as f32) >= required_neighbors ||
        ((neighbors as f32) >= required_neighbors - 1.0 && base_rock_cell(gx, gy, settings, formations))
}


pub(crate) fn mask_for_chunk(
    chunk_x: i32,
    chunk_y: i32,
    settings: &GenerationSettings,
    biome_formations: &[BiomeFormationSettings; 5],
    base_cell_cache: &mut HashMap<(i32, i32), bool>,
) -> Vec<bool> {
    const MASK_WIDTH: usize = (CHUNK_CELLS + 2) as usize;
    const BASE_WIDTH: usize = (CHUNK_CELLS + 4) as usize;
    // Calcula o campo-base uma vez por célula, incluindo margem para o
    // autômato celular e para as faces nas bordas do chunk.
    let mut base_mask = vec![false; BASE_WIDTH * BASE_WIDTH];
    for my in 0..BASE_WIDTH {
        for mx in 0..BASE_WIDTH {
            let gx = chunk_x * CHUNK_CELLS + mx as i32 - 2;
            let gy = chunk_y * CHUNK_CELLS + my as i32 - 2;
            let is_rock = *base_cell_cache
                .entry((gx, gy))
                .or_insert_with(|| base_rock_cell(gx, gy, settings, biome_formations));
            base_mask[my * BASE_WIDTH + mx] = is_rock;
        }
    }

    let mut rock_mask = vec![false; MASK_WIDTH * MASK_WIDTH];
    for my in 0..MASK_WIDTH {
        for mx in 0..MASK_WIDTH {
            let gx = chunk_x * CHUNK_CELLS + mx as i32 - 1;
            let gy = chunk_y * CHUNK_CELLS + my as i32 - 1;
            let nx = if gx > 0 { gx as f32 } else if gx < -1 { -(gx + 1) as f32 } else { 0.0 };
            let ny = if gy > 0 { gy as f32 } else if gy < -1 { -(gy + 1) as f32 } else { 0.0 };
            if nx * nx + ny * ny < 8.0 * 8.0 { continue; }

            let mut neighbors = 0;
            for oy in 0..3 {
                for ox in 0..3 {
                    if base_mask[(my + oy) * BASE_WIDTH + mx + ox] {
                        neighbors += 1;
                    }
                }
            }
            let formation = blend_biome_formations(
                sample_biome_weights(gx as f32 * ROCK_GRID, gy as f32 * ROCK_GRID),
                biome_formations,
            );
            let required = (settings.cellular_neighbors
                + formation.small_group_frequency * 2.0).clamp(3.5, 8.5);
            let original = base_mask[(my + 1) * BASE_WIDTH + mx + 1];
            let connected = (neighbors as f32) >= required
                || ((neighbors as f32) >= required - 1.0 && original);
            rock_mask[my * MASK_WIDTH + mx] = connected;
        }
    }

    // Quando ativado, fecha cavidades de uma célula totalmente cercadas por rocha.
    // A leitura usa a máscara original para evitar que o preenchimento se propague.
    {
        let mut filled_mask = rock_mask.clone();
        for my in 1..(MASK_WIDTH - 1) {
            for mx in 1..(MASK_WIDTH - 1) {
                let index = my * MASK_WIDTH + mx;
                if rock_mask[index] { continue; }
                let gx = chunk_x * CHUNK_CELLS + mx as i32 - 1;
                let gy = chunk_y * CHUNK_CELLS + my as i32 - 1;
                let fill = blend_biome_formations(
                    sample_biome_weights(gx as f32 * ROCK_GRID, gy as f32 * ROCK_GRID),
                    biome_formations,
                ).fill_mountain_holes;
                if !fill { continue; }
                let mut enclosed = true;
                for oy in -1..=1 {
                    for ox in -1..=1 {
                        if ox == 0 && oy == 0 { continue; }
                        let neighbor = (my as isize + oy) as usize * MASK_WIDTH
                            + (mx as isize + ox) as usize;
                        enclosed &= rock_mask[neighbor];
                    }
                }
                if enclosed { filled_mask[index] = true; }
            }
        }
        rock_mask = filled_mask;
    }

    rock_mask
}
