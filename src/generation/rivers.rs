use macroquad::prelude::*;
use crate::{CHUNK_CELLS, random01};
use super::water::{WaterSettings, water_region_seed, belongs_to_biome};
#[derive(Clone, Copy)]
pub(crate) struct RiverRoute {
    start: Vec2,
    end: Vec2,
    direction: Vec2,
    phase: f32,
    meander: f32,
    width_start: f32,
}

fn segment_distance_squared(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let length_squared = ab.length_squared();
    if length_squared <= 0.0001 {
        return point.distance_squared(a);
    }
    let t = ((point - a).dot(ab) / length_squared).clamp(0.0, 1.0);
    point.distance_squared(a + ab * t)
}

// Cada região gera uma rota independente dos lagos.
fn river_for_region(rx:i32,ry:i32,settings:&WaterSettings,biome_index:usize)->Option<RiverRoute>{
    let seed=water_region_seed(rx,ry).wrapping_add(0x6D2B79F5) ^ ((biome_index as u32 + 1).wrapping_mul(0x165667B1)); let region_size=settings.river_distance;
    let region_origin=vec2(rx as f32*region_size,ry as f32*region_size);
    if !super::probability_accepts(settings.river_rarity / 100.0, random01(seed)) { return None; }
    let start = region_origin + vec2(
        region_size*0.12+random01(seed.wrapping_add(5))*region_size*0.76,
        region_size*0.12+random01(seed.wrapping_add(7))*region_size*0.76,
    );

    if !belongs_to_biome(start, biome_index) { return None; }
    let angle = random01(seed.wrapping_add(13)) * std::f32::consts::TAU;
    let direction = vec2(angle.cos(), angle.sin());
    let end=start+direction*settings.river_length;
    
    Some(RiverRoute {
        start,
        end,
        direction,
        phase: random01(seed.wrapping_add(29)) * std::f32::consts::TAU,
        meander:20.0*settings.river_sinuosity,
        width_start:0.5*settings.river_width,
    })
}

fn river_point(route: RiverRoute, t: f32) -> Vec2 {
    let t = t.clamp(0.0, 1.0);
    let base = route.start + (route.end - route.start) * t;
    let perpendicular = vec2(-route.direction.y, route.direction.x);
    let envelope = (t * std::f32::consts::PI).sin();
    let broad_curve = (t * std::f32::consts::TAU + route.phase).sin();
    let small_curve = (t * std::f32::consts::TAU * 2.7 + route.phase * 1.7).sin();
    base + perpendicular * envelope * (
        broad_curve * route.meander + small_curve * route.meander * 0.22
    )
}

fn river_contains(gx: i32, gy: i32, route: RiverRoute) -> bool {
    let point = vec2(gx as f32 + 0.5, gy as f32 + 0.5);
    let amplitude = route.meander.abs() * 1.22 + route.width_start;

    // Rejeita rapidamente células fora da caixa do rio antes de medir a curva.
    let min_x = route.start.x.min(route.end.x) - amplitude - 3.0;
    let max_x = route.start.x.max(route.end.x) + amplitude + 3.0;
    let min_y = route.start.y.min(route.end.y) - amplitude - 3.0;
    let max_y = route.start.y.max(route.end.y) + amplitude + 3.0;
    if point.x < min_x || point.x > max_x || point.y < min_y || point.y > max_y {
        return false;
    }

    // A amostragem local só acontece depois do teste da caixa delimitadora,
    // reduzindo o custo para células distantes do curso.
    let mut previous = route.start;
    for step in 1..=20 {
        let t = step as f32 / 20.0;
        let current = river_point(route, t);
        let width = route.width_start;
        if segment_distance_squared(point, previous, current) <= width * width {
            return true;
        }
        previous = current;
    }
    false
}

pub(crate) fn features_for_chunk(chunk_x: i32, chunk_y: i32, settings_by_biome: &[WaterSettings; 5]) -> Vec<RiverRoute> {
    let first_gx = chunk_x * CHUNK_CELLS;
    let last_gx = first_gx + CHUNK_CELLS - 1;
    let first_gy = chunk_y * CHUNK_CELLS;
    let last_gy = first_gy + CHUNK_CELLS - 1;
    let mut candidates = Vec::new();
    for (biome_index, settings) in settings_by_biome.iter().enumerate() {
        if settings.river_rarity == 0.0 || settings.river_width == 0.0 || settings.river_length == 0.0 { continue; }
        let region_cells = settings.river_distance;
        let min_rx=(first_gx as f32/region_cells).floor() as i32;
        let max_rx=(last_gx as f32/region_cells).floor() as i32;
        let min_ry=(first_gy as f32/region_cells).floor() as i32;
        let max_ry=(last_gy as f32/region_cells).floor() as i32;
        let river_margin = ((settings.river_length + settings.river_width * 0.5 + 24.4 * settings.river_sinuosity) / region_cells).ceil() as i32 + 1;
        for ry in (min_ry - river_margin)..=(max_ry + river_margin) {
            for rx in (min_rx - river_margin)..=(max_rx + river_margin) {
                if let Some(route) = river_for_region(rx, ry, settings,biome_index) { candidates.push(route); }
            }
        }
    }

    candidates
}
pub(crate) fn contains(gx: i32, gy: i32, rivers: &[RiverRoute]) -> bool {
    rivers.iter().any(|&route| river_contains(gx, gy, route))
}
