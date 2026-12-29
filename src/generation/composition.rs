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
}

pub(crate) fn compose(
    chunk_x: i32, chunk_y: i32,
    mut rock_mask: Vec<bool>,
    water_lakes: &[lakes::Lake],
    water_rivers: &[rivers::RiverRoute],
    stone_candidate_mask: &[bool],
    tree_candidates: Vec<(i32, i32, f32, f32, f32)>,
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

    ComposedChunk { rocks, water_cells, trees, rock_mask }
}
