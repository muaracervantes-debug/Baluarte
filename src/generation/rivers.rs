use macroquad::prelude::*;
use crate::{CHUNK_CELLS, random01};
use super::water::{WaterSettings, WATER_REGION_CELLS, water_region_seed, regional_water_biome_factor, local_water_shape_scale};
#[derive(Clone, Copy)]
pub(crate) struct RiverRoute {
    start: Vec2,
    end: Vec2,
    direction: Vec2,
    phase: f32,
    meander: f32,
    width_start: f32,
    width_end: f32,
    seed: u32,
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
    let seed=water_region_seed(rx,ry).wrapping_add(0x6D2B79F5) ^ ((biome_index as u32 + 1).wrapping_mul(0x165667B1)); let region_size=WATER_REGION_CELLS*settings.distance;
    let region_origin=vec2(rx as f32*region_size,ry as f32*region_size);
    // A média regional evita decisões baseadas somente no centro. A rota
    // continua contínua; sua largura será ajustada suavemente em cada bioma.
    let biome_factor = regional_water_biome_factor(rx, ry, settings, true, biome_index);
    let regional_chance = (settings.river_rarity * biome_factor).clamp(0.0, 1.0);
    if random01(seed)>regional_chance {
        return None;
    }
    let start = region_origin + vec2(
        region_size*0.12+random01(seed.wrapping_add(5))*region_size*0.76,
        region_size*0.12+random01(seed.wrapping_add(7))*region_size*0.76,
    );

    let angle = random01(seed.wrapping_add(13)) * std::f32::consts::TAU;
    let direction = vec2(angle.cos(), angle.sin());
    let end=start+direction*(180.0+random01(seed.wrapping_add(17))*180.0)*settings.river_length;
    let length = (end - start).length().max(1.0);
    Some(RiverRoute {
        start,
        end,
        direction: (end - start) / length,
        phase: random01(seed.wrapping_add(29)) * std::f32::consts::TAU,
        meander:(10.0+random01(seed.wrapping_add(31))*20.0)*settings.river_sinuosity,
        width_start:1.4*settings.river_width,
        width_end:2.0*settings.river_width,
        seed,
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
    let amplitude = route.meander * 1.22 + 4.0;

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
    let biome_width_scale = local_water_shape_scale(gx, gy, true);
    let mut previous = route.start;
    for step in 1..=20 {
        let t = step as f32 / 20.0;
        let current = river_point(route, t);
        let width = (route.width_start
            + (route.width_end - route.width_start) * t
            + (random01(route.seed.wrapping_add(step * 19)) - 0.5) * 0.30)
            * biome_width_scale;
        if segment_distance_squared(point, previous, current) <= width * width {
            return true;
        }
        previous = current;
    }
    false
}

// Prepara os elementos hidrográficos uma única vez por chunk, em vez de
// recalcular as mesmas regiões para cada célula. A margem cobre rios que
// começam fora do chunk e atravessam sua área.
fn river_segments_cross(a: RiverRoute, b: RiverRoute) -> bool {
    let margin_a = a.meander.abs() * 1.3 + a.width_start.max(a.width_end);
    let margin_b = b.meander.abs() * 1.3 + b.width_start.max(b.width_end);
    if a.start.x.min(a.end.x) - margin_a > b.start.x.max(b.end.x) + margin_b
        || b.start.x.min(b.end.x) - margin_b > a.start.x.max(a.end.x) + margin_a
        || a.start.y.min(a.end.y) - margin_a > b.start.y.max(b.end.y) + margin_b
        || b.start.y.min(b.end.y) - margin_b > a.start.y.max(a.end.y) + margin_a
    {
        return false;
    }
    fn orientation(p: Vec2, q: Vec2, r: Vec2) -> f32 {
        (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x)
    }
    let mut a0 = river_point(a, 0.0);
    let b0 = river_point(b, 0.0);
    for i in 1..=16 {
        let a1 = river_point(a, i as f32 / 16.0);
        let mut previous_b = b0;
        for j in 1..=16 {
            let b1 = river_point(b, j as f32 / 16.0);
            let o1 = orientation(a0, a1, previous_b);
            let o2 = orientation(a0, a1, b1);
            let o3 = orientation(previous_b, b1, a0);
            let o4 = orientation(previous_b, b1, a1);
            if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
                // Cruzamentos muito perto das pontas sao tratados como juncoes.
                let ta = i as f32 / 16.0;
                let tb = j as f32 / 16.0;
                if (ta > 0.10 && ta < 0.90) || (tb > 0.10 && tb < 0.90) {
                    return true;
                }
            }
            previous_b = b1;
        }
        a0 = a1;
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
        let region_cells=(WATER_REGION_CELLS*settings.distance).max(16.0);
        let min_rx=(first_gx as f32/region_cells).floor() as i32;
        let max_rx=(last_gx as f32/region_cells).floor() as i32;
        let min_ry=(first_gy as f32/region_cells).floor() as i32;
        let max_ry=(last_gy as f32/region_cells).floor() as i32;
        let river_margin = ((360.0 * settings.river_length + 90.0) / region_cells).ceil() as i32 + 1;
        for ry in (min_ry - river_margin)..=(max_ry + river_margin) {
            for rx in (min_rx - river_margin)..=(max_rx + river_margin) {
                if let Some(route) = river_for_region(rx, ry, settings,biome_index) { candidates.push(route); }
            }
        }
    }

    candidates.sort_by_key(|route| route.seed);
    let mut rivers: Vec<RiverRoute> = Vec::new();
    for candidate in candidates {
        if !rivers.iter().any(|accepted| river_segments_cross(candidate, *accepted)) { rivers.push(candidate); }
    }
    rivers
}
pub(crate) fn contains(gx: i32, gy: i32, rivers: &[RiverRoute]) -> bool {
    rivers.iter().any(|&route| river_contains(gx, gy, route))
}
