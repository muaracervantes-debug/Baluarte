use macroquad::prelude::*;
use crate::{CHUNK_CELLS, random01};
use super::water::{WaterSettings, WATER_REGION_CELLS, water_region_seed, regional_water_biome_factor, local_water_shape_scale};
use crate::value_noise;
pub(crate) type Lake = (Vec2, f32, f32, f32);
// Lagos são elementos independentes: cada região decide deterministicamente
// se terá um lago, sua posição e suas dimensões.
fn lake_for_region(rx:i32,ry:i32,settings:&WaterSettings,biome_index:usize)->Option<(Vec2,f32,f32,f32)>{
    let seed=water_region_seed(rx,ry) ^ ((biome_index as u32 + 1).wrapping_mul(0x27D4EB2D)); let region_size=WATER_REGION_CELLS*settings.distance;
    let region_origin=vec2(rx as f32*region_size,ry as f32*region_size);
    let margin=region_size*0.14;
    let center=region_origin+vec2(margin+random01(seed.wrapping_add(11))*(region_size-margin*2.0),margin+random01(seed.wrapping_add(23))*(region_size-margin*2.0));
    // A frequência considera nove amostras, cobrindo a região e suas transições.
    let biome_factor = regional_water_biome_factor(rx, ry, settings, false, biome_index);
    let regional_chance = (settings.lake_rarity * biome_factor).clamp(0.0, 1.0);
    if random01(seed)>regional_chance {
        return None;
    }
    // Distribuicao assimetrica: muitos lagos pequenos, alguns medios e poucos grandes.
    let size_roll = random01(seed.wrapping_add(31));
    let size_factor = 0.45 + size_roll * size_roll * 2.15;
    let radius_x = (7.0 + random01(seed.wrapping_add(37)) * 15.0) * size_factor * settings.lake_size;
    let radius_y = (6.0 + random01(seed.wrapping_add(53)) * 13.0) * size_factor * settings.lake_size;
    Some((center, radius_x, radius_y, settings.lake_sinuosity))
}

fn lake_contains(gx: i32, gy: i32, center: Vec2, radius_x: f32, radius_y: f32, sinuosity: f32) -> bool {
    let local_x = gx as f32 + 0.5 - center.x;
    let local_y = gy as f32 + 0.5 - center.y;

    // Distorcao espacial suave desloca a massa inteira do lago; nao cria
    // apenas pequenas ondulacoes na borda de uma elipse.
    let warp_scale = 0.035;
    let warp_x = (value_noise(
        local_x * warp_scale + center.x * 0.013,
        local_y * warp_scale - center.y * 0.017,
    ) - 0.5) * radius_x * (0.35 + sinuosity * 0.30);
    let warp_y = (value_noise(
        local_x * warp_scale - center.x * 0.019 + 41.0,
        local_y * warp_scale + center.y * 0.011 - 23.0,
    ) - 0.5) * radius_y * (0.35 + sinuosity * 0.30);
    let dx = (local_x + warp_x) / radius_x;
    let dy = (local_y + warp_y) / radius_y;

    // Um campo de baixa frequencia cria enseadas e saliencias largas.
    let broad_edge = value_noise(
        local_x * 0.045 + center.x * 0.009,
        local_y * 0.045 - center.y * 0.012,
    );
    let edge = 1.0 + (broad_edge - 0.5) * (0.42 + sinuosity * 0.38);
    dx * dx + dy * dy <= edge * edge
}

pub(crate) fn features_for_chunk(chunk_x: i32, chunk_y: i32, settings_by_biome: &[WaterSettings; 5]) -> Vec<Lake> {
    let first_gx = chunk_x * CHUNK_CELLS;
    let last_gx = first_gx + CHUNK_CELLS - 1;
    let first_gy = chunk_y * CHUNK_CELLS;
    let last_gy = first_gy + CHUNK_CELLS - 1;
    let mut lakes = Vec::new();
    for (biome_index, settings) in settings_by_biome.iter().enumerate() {
        let region_cells=(WATER_REGION_CELLS*settings.distance).max(16.0);
        let min_rx=(first_gx as f32/region_cells).floor() as i32;
        let max_rx=(last_gx as f32/region_cells).floor() as i32;
        let min_ry=(first_gy as f32/region_cells).floor() as i32;
        let max_ry=(last_gy as f32/region_cells).floor() as i32;
        for ry in (min_ry - 1)..=(max_ry + 1) {
            for rx in (min_rx - 1)..=(max_rx + 1) {
                if let Some(lake) = lake_for_region(rx,ry,settings,biome_index) { lakes.push(lake); }
            }
        }
    }
    lakes
}
pub(crate) fn contains(gx: i32, gy: i32, lakes: &[Lake]) -> bool {
    for &(center, radius_x, radius_y, lake_sinuosity) in lakes {
        // Evita amostrar o bioma para células muito distantes do lago.
        let dx = (gx as f32 + 0.5 - center.x).abs();
        let dy = (gy as f32 + 0.5 - center.y).abs();
        if dx > radius_x * 1.6 || dy > radius_y * 1.6 {
            continue;
        }
        let lake_scale = local_water_shape_scale(gx, gy, false);
        if lake_contains(gx, gy, center, radius_x * lake_scale, radius_y * lake_scale, lake_sinuosity) {
            return true;
        }
    }
    false
}
