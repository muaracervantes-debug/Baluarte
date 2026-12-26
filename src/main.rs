use macroquad::prelude::*;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_SIZE: f32 = 24.0;
const PLAYER_HEIGHT: f32 = 18.0;
const WORLD_SIZE: f32 = 4000.0;
const MIN_ZOOM: f32 = 0.55;
const MAX_ZOOM: f32 = 2.2;
const ZOOM_SMOOTHING: f32 = 7.0;
const ROCK_GRID: f32 = 200.0;
const ROCK_HEIGHT: f32 = 100.0;
const CAMERA_HEIGHT: f32 = 1050.0;

struct Player {
    position: Vec2,
}

struct Rock {
    position: Vec2,
    width: f32,
    depth: f32,
    color: Color,
}

fn hash(mut n: u32) -> u32 {
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb352d);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846ca68b);
    n ^ (n >> 16)
}

fn random01(seed: u32) -> f32 {
    hash(seed) as f32 / u32::MAX as f32
}

fn generate_rocks() -> Vec<Rock> {
    let mut rocks = Vec::new();
    let cells = (WORLD_SIZE / ROCK_GRID) as u32;

    // Cada célula pode conter no máximo uma pedra. O centro da pedra fica
    // alinhado ao centro da célula e suas dimensões nunca ultrapassam a grade.
    for gy in 0..cells {
        for gx in 0..cells {
            let seed = gx.wrapping_mul(73856093) ^ gy.wrapping_mul(19349663) ^ 0xBADA55;
            if random01(seed) > 0.58 {
                continue;
            }

            let max_size = ROCK_GRID * 0.80;
            let width = 75.0 + random01(seed.wrapping_add(1)) * (max_size - 75.0);
            let depth = 75.0 + random01(seed.wrapping_add(2)) * (max_size - 75.0);
            let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;

            rocks.push(Rock {
                position: vec2(
                    (gx as f32 + 0.5) * ROCK_GRID,
                    (gy as f32 + 0.5) * ROCK_GRID,
                ),
                width,
                depth,
                color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
            });
        }
    }
    rocks
}

