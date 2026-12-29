use macroquad::prelude::*;
use crate::{CHUNK_CELLS, random01};
use super::water::{WaterSettings, water_region_seed, belongs_to_biome};
use crate::value_noise;
pub(crate) type Lake = (Vec2, f32, f32, f32);
// Lagos são elementos independentes: cada região decide deterministicamente
// se terá um lago, sua posição e suas dimensões.
fn lake_for_region(rx:i32,ry:i32,settings:&WaterSettings,biome_index:usize)->Option<(Vec2,f32,f32,f32)>{
    let seed=water_region_seed(rx,ry) ^ ((biome_index as u32 + 1).wrapping_mul(0x27D4EB2D)); let region_size=settings.lake_distance;
    let region_origin=vec2(rx as f32*region_size,ry as f32*region_size);
    let margin=region_size*0.14;
    let center=region_origin+vec2(margin+random01(seed.wrapping_add(11))*(region_size-margin*2.0),margin+random01(seed.wrapping_add(23))*(region_size-margin*2.0));
    if !super::probability_accepts(settings.lake_rarity / 100.0, random01(seed))
        || !belongs_to_biome(center, biome_index) { return None; }
    let radius = settings.lake_size * 0.5;
    Some((center, radius, radius, settings.lake_sinuosity))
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
    ) - 0.5) * radius_x * (sinuosity * 0.30);
    let warp_y = (value_noise(
        local_x * warp_scale - center.x * 0.019 + 41.0,
        local_y * warp_scale + center.y * 0.011 - 23.0,
    ) - 0.5) * radius_y * (sinuosity * 0.30);
    let dx = (local_x + warp_x) / radius_x;
    let dy = (local_y + warp_y) / radius_y;

    // Um campo de baixa frequencia cria enseadas e saliencias largas.
    let broad_edge = value_noise(
        local_x * 0.045 + center.x * 0.009,
        local_y * 0.045 - center.y * 0.012,
    );
    let edge = 1.0 + (broad_edge - 0.5) * (sinuosity * 0.38);
    dx * dx + dy * dy <= edge * edge
}

pub(crate) fn features_for_chunk(chunk_x: i32, chunk_y: i32, settings_by_biome: &[WaterSettings; 5]) -> Vec<Lake> {
    let first_gx = chunk_x * CHUNK_CELLS;
    let last_gx = first_gx + CHUNK_CELLS - 1;
    let first_gy = chunk_y * CHUNK_CELLS;
    let last_gy = first_gy + CHUNK_CELLS - 1;
    let mut lakes = Vec::new();
    for (biome_index, settings) in settings_by_biome.iter().enumerate() {
        if settings.lake_rarity == 0.0 || settings.lake_size == 0.0 { continue; }
        let region_cells = settings.lake_distance;
        let margin = (settings.lake_size * 0.5 * (1.0 + settings.lake_sinuosity * 0.34) / region_cells).ceil() as i32 + 1;
        let min_rx=(first_gx as f32/region_cells).floor() as i32;
        let max_rx=(last_gx as f32/region_cells).floor() as i32;
        let min_ry=(first_gy as f32/region_cells).floor() as i32;
        let max_ry=(last_gy as f32/region_cells).floor() as i32;
        for ry in (min_ry - margin)..=(max_ry + margin) {
            for rx in (min_rx - margin)..=(max_rx + margin) {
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
        if dx > radius_x * (1.0 + lake_sinuosity * 0.34) || dy > radius_y * (1.0 + lake_sinuosity * 0.34) {
            continue;
        }
        if lake_contains(gx, gy, center, radius_x, radius_y, lake_sinuosity) {
            return true;
        }
    }
    false
}
