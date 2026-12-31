//! Composição dos elementos naturais, preservando a prioridade de ocupação existente.
use macroquad::prelude::*;
use std::collections::HashSet;
use crate::{CHUNK_CELLS, ROCK_GRID, Rock, random01};
use super::{lakes, rivers, stones};

pub(crate) struct ComposedChunk {
    pub(crate) rocks: Vec<Rock>,
    pub(crate) water_cells: Vec<(i32, i32)>,
    pub(crate) trees: Vec<(f32, f32, f32)>,
    pub(crate) rock_mask: Vec<bool>,
    pub(crate) ores: Vec<Option<ores::Ore>>,
}

pub(crate) fn compose(
    chunk_x: i32, chunk_y: i32,
    mut rock_mask: Vec<bool>,
    water_lakes: &[lakes::Lake],
    water_rivers: &[rivers::RiverRoute],
    stone_candidate_mask: &[bool],
    tree_candidates: Vec<(i32, i32, f32, f32, f32)>,
    ore_settings: &[ores::OreSettings; 4],
) -> ComposedChunk {
    const MASK_WIDTH: usize = (CHUNK_CELLS + 2) as usize;
    let mut rocks = Vec::new();
    let mut water_cells = Vec::new();
    let mut scattered_stones = Vec::new();
    for ly in 0..CHUNK_CELLS {
        for lx in 0..CHUNK_CELLS {
            let gx = chunk_x * CHUNK_CELLS + lx;
            let gy = chunk_y * CHUNK_CELLS + ly;
            let mask_index = ((ly + 1) as usize) * MASK_WIDTH + (lx + 1) as usize;
            if !rock_mask[mask_index] {
                if lakes::contains(gx, gy, water_lakes) || rivers::contains(gx, gy, water_rivers) {
                    water_cells.push((gx, gy));
                } else if stone_candidate_mask[mask_index] {
                    // Só aceita células sem montanhas vizinhas e elimina
                    // candidatos adjacentes para manter cada cubo isolado.
                    let mut touches_rock = false;
                    let mut beaten_by_neighbor = false;
                    let own_priority = stones::priority(gx, gy, random01);
                    for oy in -1..=1 {
                        for ox in -1..=1 {
                            if ox == 0 && oy == 0 { continue; }
                            let neighbor_index = (ly + 1 + oy) as usize * MASK_WIDTH
                                + (lx + 1 + ox) as usize;
                            if rock_mask[neighbor_index] {
                                touches_rock = true;
                                continue;
                            }
                            let nx = gx + ox;
                            let ny = gy + oy;
                            if stone_candidate_mask[neighbor_index]
                                && stones::priority(nx, ny, random01) < own_priority
                            {
                                beaten_by_neighbor = true;
                            }
                        }
                    }
                    if !touches_rock && !beaten_by_neighbor {
                        scattered_stones.push((gx, gy));
                    }
                }
                continue;
            }
            let seed = (gx as u32).wrapping_mul(73856093)
                ^ (gy as u32).wrapping_mul(19349663) ^ 0xBADA55;
            let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;
            rocks.push(Rock {
                position: vec2((gx as f32 + 0.5) * ROCK_GRID, (gy as f32 + 0.5) * ROCK_GRID),
                color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
            });
        }
    }

    // Pedras isoladas usam exatamente a mesma célula cúbica e a mesma
    // construção de malha das rochas que compõem as montanhas.
    for (gx, gy) in scattered_stones {
        let mask_index = ((gy - chunk_y * CHUNK_CELLS + 1) as usize) * MASK_WIDTH
            + (gx - chunk_x * CHUNK_CELLS + 1) as usize;
        rock_mask[mask_index] = true;
        let seed = (gx as u32).wrapping_mul(73856093)
            ^ (gy as u32).wrapping_mul(19349663) ^ 0xBADA55;
        let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;
        rocks.push(Rock {
            position: vec2((gx as f32 + 0.5) * ROCK_GRID, (gy as f32 + 0.5) * ROCK_GRID),
            color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
        });
    }
    // O gerador de árvores cria candidatos sem consultar rochas ou água.
    // A composição do chunk resolve as colisões depois, sem alterar os sorteios.
    let water_lookup: HashSet<(i32, i32)> = water_cells.iter().copied().collect();
    let mut trees = Vec::new();
    for (gx, gy, x, z, scale) in tree_candidates {
        let local_x = gx - chunk_x * CHUNK_CELLS + 1;
        let local_y = gy - chunk_y * CHUNK_CELLS + 1;
        let mut blocked = false;
        for oy in -1..=1 {
            for ox in -1..=1 {
                let index = ((local_y + oy) as usize) * MASK_WIDTH + (local_x + ox) as usize;
                if rock_mask[index] { blocked = true; }
            }
        }
        if !blocked && !water_lookup.contains(&(gx, gy)) {
            trees.push((x, z, scale));
        }
    }

    let ores = ores::for_rocks(chunk_x, chunk_y, &rocks, ore_settings);
    ComposedChunk { rocks, water_cells, trees, rock_mask, ores }
}

// Depósitos em coordenadas globais, independentes das fronteiras dos chunks.
// Cada região de 16x16 pode conter um centro por tipo de minério.
pub(crate) mod ores {
    use crate::{CHUNK_CELLS, ROCK_GRID, Rock, random01};

    const REGION: i32 = 16;
    const ORE_SEED: u32 = 0x0AE5_2026;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Ore { Iron, Copper, Coal, Gold }

    #[derive(Clone, Copy)]
    pub(crate) struct OreSettings {
        pub(crate) ore: Ore,
        pub(crate) color: [u8; 3],
        pub(crate) radius_min: f32,
        pub(crate) radius_max: f32,
        pub(crate) frequency: f32,
        salt: u32,
    }

    pub(crate) const SETTINGS: [OreSettings; 4] = [
        OreSettings { ore: Ore::Iron, color: [148, 98, 77], radius_min: 3.0, radius_max: 5.0, frequency: 0.55, salt: 11 },
        OreSettings { ore: Ore::Copper, color: [184, 119, 65], radius_min: 2.25, radius_max: 3.75, frequency: 0.45, salt: 23 },
        OreSettings { ore: Ore::Coal, color: [48, 48, 52], radius_min: 3.75, radius_max: 6.25, frequency: 0.60, salt: 37 },
        OreSettings { ore: Ore::Gold, color: [210, 175, 55], radius_min: 1.5, radius_max: 2.5, frequency: 0.18, salt: 53 },
    ];

    struct Deposit {
        x: f32,
        y: f32,
        rx: f32,
        ry: f32,
        angle: f32,
        seed: u32,
        ore: Ore,
    }

    fn seed(x: i32, y: i32, salt: u32) -> u32 {
        (x as u32).wrapping_mul(0x9E37_79B9)
            ^ (y as u32).wrapping_mul(0x85EB_CA6B)
            ^ ORE_SEED ^ salt.wrapping_mul(0x27D4_EB2D)
    }

    fn radius_for_seed(setting: &OreSettings, seed: u32) -> f32 {
        setting.radius_min + (setting.radius_max - setting.radius_min) * random01(seed.wrapping_add(3))
    }

    fn deposits_for_bounds(min_x: i32, min_y: i32, max_x: i32, max_y: i32,
        settings: &[OreSettings]) -> Vec<Deposit> {
        let mut deposits = Vec::new();
        for setting in settings {
            if setting.frequency <= 0.0 || setting.radius_max <= 0.0 { continue; }
            let padding = (setting.radius_max.ceil() as i32).saturating_add(1);
            for ry in min_y.saturating_sub(padding).div_euclid(REGION)..=max_y.saturating_add(padding).div_euclid(REGION) {
                for rx in min_x.saturating_sub(padding).div_euclid(REGION)..=max_x.saturating_add(padding).div_euclid(REGION) {
                    let s = seed(rx, ry, setting.salt);
                    if !super::super::probability_accepts(setting.frequency, random01(s)) { continue; }
                    let radius = radius_for_seed(setting, s);
                    if radius <= 0.0 { continue; }
                    deposits.push(Deposit {
                        x: rx as f32 * REGION as f32 + random01(s.wrapping_add(1)) * REGION as f32,
                        y: ry as f32 * REGION as f32 + random01(s.wrapping_add(2)) * REGION as f32,
                        rx: radius,
                        ry: radius * (0.75 + random01(s.wrapping_add(4)) * 0.25),
                        angle: random01(s.wrapping_add(5)) * std::f32::consts::TAU,
                        seed: s,
                        ore: setting.ore,
                    });
                }
            }
        }
        deposits
    }

    fn sample(deposits: &[Deposit], gx: i32, gy: i32) -> Option<Ore> {
        let mut best: Option<(f32, u32, Ore)> = None;
        for d in deposits {
            let dx = gx as f32 + 0.5 - d.x;
            let dy = gy as f32 + 0.5 - d.y;
            if dx.abs() > d.rx.max(d.ry) || dy.abs() > d.rx.max(d.ry) { continue; }
            let (sin, cos) = d.angle.sin_cos();
            let u = (dx * cos + dy * sin) / d.rx;
            let v = (-dx * sin + dy * cos) / d.ry;
            let theta = v.atan2(u);
            let phase = random01(d.seed.wrapping_add(6)) * std::f32::consts::TAU;
            let boundary = (1.0 + 0.13 * (theta * 3.0 + phase).sin()
                + 0.07 * (theta * 5.0 - phase).cos()) / 1.2;
            let score = (u*u + v*v) / (boundary * boundary);
            if score <= 1.0 && best.map_or(true, |(old, key, _)| score < old || (score == old && d.seed < key)) {
                best = Some((score, d.seed, d.ore));
            }
        }
        best.map(|(_, _, ore)| ore)
    }

    // Máscara compacta: somente células originalmente ocupadas por rochas
    // recebem minério. Não altera a composição nem as malhas existentes.
    pub(crate) fn for_rocks(chunk_x: i32, chunk_y: i32, rocks: &[Rock], settings: &[OreSettings; 4]) -> Vec<Option<Ore>> {
        let mut result = vec![None; (CHUNK_CELLS * CHUNK_CELLS) as usize];
        if rocks.is_empty() { return result; }
        let x = chunk_x * CHUNK_CELLS;
        let y = chunk_y * CHUNK_CELLS;
        let deposits = deposits_for_bounds(x, y, x + CHUNK_CELLS - 1, y + CHUNK_CELLS - 1, settings);
        for rock in rocks {
            let gx = (rock.position.x / ROCK_GRID).floor() as i32;
            let gy = (rock.position.y / ROCK_GRID).floor() as i32;
            let lx = gx - x;
            let ly = gy - y;
            if (0..CHUNK_CELLS).contains(&lx) && (0..CHUNK_CELLS).contains(&ly) {
                result[(ly * CHUNK_CELLS + lx) as usize] = sample(&deposits, gx, gy);
            }
        }
        result
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use macroquad::prelude::*;

        #[test]
        fn deposits_agree_across_chunk_boundaries() {
            for cy in -3..=3 {
                for cx in -3..=3 {
                    let x = cx * CHUNK_CELLS;
                    let y = cy * CHUNK_CELLS;
                    let a = deposits_for_bounds(x, y, x+17, y+15, &SETTINGS);
                    let b = deposits_for_bounds(x+14, y, x+31, y+15, &SETTINGS);
                    for gy in y..y+16 {
                        for gx in x+14..=x+17 {
                            assert_eq!(sample(&a, gx, gy), sample(&b, gx, gy));
                        }
                    }
                }
            }
        }

        #[test]
        fn ores_only_exist_under_original_rocks() {
            let mut found = false;
            for cx in -8..=8 {
                let x = cx * CHUNK_CELLS;
                let rocks: Vec<_> = (0..CHUNK_CELLS).map(|i| Rock {
                    position: vec2((x+i) as f32 * ROCK_GRID + ROCK_GRID/2.0, ROCK_GRID/2.0),
                    color: GRAY,
                }).collect();
                let a = for_rocks(cx, 0, &rocks, &SETTINGS);
                assert_eq!(a, for_rocks(cx, 0, &rocks, &SETTINGS));
                assert!(a[CHUNK_CELLS as usize..].iter().all(Option::is_none));
                found |= a.iter().any(Option::is_some);
            }
            assert!(found);
        }

        #[test]
        fn deposit_radius_is_deterministic_and_within_range() {
            let mut setting = SETTINGS[0];
            setting.radius_min = 2.0;
            setting.radius_max = 8.0;
            let mut varied = false;
            let first = radius_for_seed(&setting, 0);
            for seed in 0..1000 {
                let radius = radius_for_seed(&setting, seed);
                assert!((2.0..=8.0).contains(&radius));
                assert_eq!(radius, radius_for_seed(&setting, seed));
                varied |= radius != first;
            }
            assert!(varied);
            setting.radius_min = 4.0;
            setting.radius_max = 4.0;
            assert_eq!(radius_for_seed(&setting, 5), 4.0);
        }

        #[test]
        fn zero_frequency_disables_deposits() {
            let mut settings = SETTINGS;
            for item in &mut settings { item.frequency = 0.0; }
            assert!(deposits_for_bounds(-16, -16, 16, 16, &settings).is_empty());
        }
    }
}
