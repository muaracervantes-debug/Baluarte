use macroquad::prelude::*;
use std::collections::HashMap;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_SIZE: f32 = 32.0;
const PLAYER_HEIGHT: f32 = 18.0;
const CHUNK_CELLS: i32 = 16;
const CHUNK_SIZE: f32 = ROCK_GRID * CHUNK_CELLS as f32;
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 1.5;
const ZOOM_SMOOTHING: f32 = 7.0;
const ZOOM_STEP: f32 = 0.10;
const ROCK_GRID: f32 = 128.0;
const ROCK_HEIGHT: f32 = 64.0;
const CAMERA_HEIGHT: f32 = 2048.0;

struct Player { position: Vec2 }

struct Rock {
    position: Vec2,
    width: f32,
    depth: f32,
    color: Color,
}

struct Chunk {
    rocks: Vec<Rock>,
    mesh: Mesh,
}

fn add_quad(mesh: &mut Mesh, corners: [Vec3; 4], color: Color) {
    let base = mesh.vertices.len() as u16;
    let edge_a = corners[1] - corners[0];
    let edge_b = corners[2] - corners[0];
    let face_normal = edge_a.cross(edge_b).normalize_or_zero();
    for position in corners {
        mesh.vertices.push(Vertex { position, uv: Vec2::ZERO, color: color.into(), normal: face_normal.extend(0.0) });
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn same_color(a: Color, b: Color) -> bool {
    a.r == b.r && a.g == b.g && a.b == b.b && a.a == b.a
}

// Greedy meshing por células: combina superfícies superiores adjacentes
// somente quando possuem a mesma cor. As bordas individuais são preservadas.
fn build_chunk_mesh(rocks: &[Rock], chunk_x: i32, chunk_y: i32) -> Mesh {
    let cell_count = (CHUNK_CELLS * CHUNK_CELLS) as usize;
    let mut cells: Vec<Option<&Rock>> = vec![None; cell_count];
    for rock in rocks {
        let gx = (rock.position.x / ROCK_GRID).floor() as i32;
        let gy = (rock.position.y / ROCK_GRID).floor() as i32;
        let lx = gx - chunk_x * CHUNK_CELLS;
        let ly = gy - chunk_y * CHUNK_CELLS;
        if (0..CHUNK_CELLS).contains(&lx) && (0..CHUNK_CELLS).contains(&ly) {
            cells[(ly * CHUNK_CELLS + lx) as usize] = Some(rock);
        }
    }

    let mut visited = vec![false; cell_count];
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(rocks.len() * 18),
        indices: Vec::with_capacity(rocks.len() * 27),
        texture: None,
    };

    // Mescla retângulos de células ocupadas e com cores idênticas.
    for y in 0..CHUNK_CELLS {
        for x in 0..CHUNK_CELLS {
            let index = (y * CHUNK_CELLS + x) as usize;
            let Some(rock) = cells[index] else { continue };
            if visited[index] { continue; }

            let color = rock.color;
            let mut width = 1;
            while x + width < CHUNK_CELLS {
                let next = (y * CHUNK_CELLS + x + width) as usize;
                if visited[next] || !cells[next].is_some_and(|r| same_color(r.color, color)) {
                    break;
                }
                width += 1;
            }

            let mut height = 1;
            'expand: while y + height < CHUNK_CELLS {
                for dx in 0..width {
                    let next = ((y + height) * CHUNK_CELLS + x + dx) as usize;
                    if visited[next] || !cells[next].is_some_and(|r| same_color(r.color, color)) {
                        break 'expand;
                    }
                }
                height += 1;
            }

            for dy in 0..height {
                for dx in 0..width {
                    visited[((y + dy) * CHUNK_CELLS + x + dx) as usize] = true;
                }
            }

            let x0 = (chunk_x * CHUNK_CELLS + x) as f32 * ROCK_GRID;
            let x1 = x0 + width as f32 * ROCK_GRID;
            let z0 = (chunk_y * CHUNK_CELLS + y) as f32 * ROCK_GRID;
            let z1 = z0 + height as f32 * ROCK_GRID;
            let top = ROCK_HEIGHT;
            add_quad(&mut mesh, [
                vec3(x0, top, z0), vec3(x0, top, z1),
                vec3(x1, top, z1), vec3(x1, top, z0),
            ], color);
        }
    }

    // Fecha os volumes com faces laterais somente onde não há outra pedra.
    // A consulta inclui células vizinhas fora do chunk para evitar paredes internas
    // artificiais nas fronteiras entre chunks.
    for rock in rocks {
        let gx = (rock.position.x / ROCK_GRID).floor() as i32;
        let gy = (rock.position.y / ROCK_GRID).floor() as i32;
        let x0 = gx as f32 * ROCK_GRID;
        let x1 = x0 + ROCK_GRID;
        let z0 = gy as f32 * ROCK_GRID;
        let z1 = z0 + ROCK_GRID;
        let bottom = 0.0;
        let top = ROCK_HEIGHT;
        let side = Color::new(rock.color.r * 0.62, rock.color.g * 0.62, rock.color.b * 0.62, rock.color.a);

        if !is_rock_cell(gx - 1, gy) {
            add_quad(&mut mesh, [vec3(x0,bottom,z0), vec3(x0,bottom,z1), vec3(x0,top,z1), vec3(x0,top,z0)], side);
        }
        if !is_rock_cell(gx + 1, gy) {
            add_quad(&mut mesh, [vec3(x1,bottom,z1), vec3(x1,bottom,z0), vec3(x1,top,z0), vec3(x1,top,z1)], side);
        }
        if !is_rock_cell(gx, gy - 1) {
            add_quad(&mut mesh, [vec3(x1,bottom,z0), vec3(x0,bottom,z0), vec3(x0,top,z0), vec3(x1,top,z0)], side);
        }
        if !is_rock_cell(gx, gy + 1) {
            add_quad(&mut mesh, [vec3(x0,bottom,z1), vec3(x1,bottom,z1), vec3(x1,top,z1), vec3(x0,top,z1)], side);
        }
    }

    // Mantém os contornos pretos de cada pedra, sem alterar a aparência.
    for rock in rocks {
        let x0 = rock.position.x - rock.width * 0.5;
        let x1 = rock.position.x + rock.width * 0.5;
        let z0 = rock.position.y - rock.depth * 0.5;
        let z1 = rock.position.y + rock.depth * 0.5;
        let y = ROCK_HEIGHT + 0.1;
        let b = 2.0;

        add_quad(&mut mesh, [vec3(x0,y,z0), vec3(x0,y,z0+b), vec3(x1,y,z0+b), vec3(x1,y,z0)], BLACK);
        add_quad(&mut mesh, [vec3(x0,y,z1-b), vec3(x0,y,z1), vec3(x1,y,z1), vec3(x1,y,z1-b)], BLACK);
        add_quad(&mut mesh, [vec3(x0,y,z0+b), vec3(x0,y,z1-b), vec3(x0+b,y,z1-b), vec3(x0+b,y,z0+b)], BLACK);
        add_quad(&mut mesh, [vec3(x1-b,y,z0+b), vec3(x1-b,y,z1-b), vec3(x1,y,z1-b), vec3(x1,y,z0+b)], BLACK);
    }
    mesh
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

fn smoothstep(value: f32) -> f32 {
    value * value * (3.0 - 2.0 * value)
}

fn lattice_random(x: i32, y: i32) -> f32 {
    let seed = (x as u32).wrapping_mul(0x8da6b343)
        ^ (y as u32).wrapping_mul(0xd8163841)
        ^ 0xCB1AB31F;
    random01(seed)
}

// Ruído contínuo interpolado entre pontos aleatórios da grade.
fn value_noise(x: f32, y: f32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = smoothstep(x - x.floor());
    let ty = smoothstep(y - y.floor());

    let a = lattice_random(x0, y0);
    let b = lattice_random(x0 + 1, y0);
    let c = lattice_random(x0, y0 + 1);
    let d = lattice_random(x0 + 1, y0 + 1);

    let top = a + (b - a) * tx;
    let bottom = c + (d - c) * tx;
    top + (bottom - top) * ty
}

fn island_noise(gx: i32, gy: i32) -> f32 {
    let x = gx as f32;
    let y = gy as f32;
    let broad = value_noise(x * 0.075, y * 0.075);
    let detail = value_noise(x * 0.19 + 37.0, y * 0.19 + 19.0);
    broad * 0.76 + detail * 0.24
}

fn is_rock_cell(gx: i32, gy: i32) -> bool {
    const SPAWN_CLEAR_RADIUS: f32 = 8.0;
    const ISLAND_THRESHOLD: f32 = 0.52;
    let nx = if gx > 0 { gx as f32 } else if gx < -1 { -(gx + 1) as f32 } else { 0.0 };
    let ny = if gy > 0 { gy as f32 } else if gy < -1 { -(gy + 1) as f32 } else { 0.0 };
    nx * nx + ny * ny >= SPAWN_CLEAR_RADIUS * SPAWN_CLEAR_RADIUS
        && island_noise(gx, gy) >= ISLAND_THRESHOLD
}

fn generate_chunk(chunk_x: i32, chunk_y: i32) -> Chunk {
    let mut rocks = Vec::new();
    const SPAWN_CLEAR_RADIUS: f32 = 8.0;
    const ISLAND_THRESHOLD: f32 = 0.52;
    for ly in 0..CHUNK_CELLS {
        for lx in 0..CHUNK_CELLS {
            let gx = chunk_x * CHUNK_CELLS + lx;
            let gy = chunk_y * CHUNK_CELLS + ly;
            let nx = if gx > 0 { gx as f32 } else if gx < -1 { -(gx + 1) as f32 } else { 0.0 };
            let ny = if gy > 0 { gy as f32 } else if gy < -1 { -(gy + 1) as f32 } else { 0.0 };
            if nx * nx + ny * ny < SPAWN_CLEAR_RADIUS * SPAWN_CLEAR_RADIUS { continue; }
            if island_noise(gx, gy) < ISLAND_THRESHOLD { continue; }
            let seed = (gx as u32).wrapping_mul(73856093)
                ^ (gy as u32).wrapping_mul(19349663) ^ 0xBADA55;
            let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;
            rocks.push(Rock {
                position: vec2((gx as f32 + 0.5) * ROCK_GRID, (gy as f32 + 0.5) * ROCK_GRID),
                width: ROCK_GRID,
                depth: ROCK_GRID,
                color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
            });
        }
    }
    let mesh = build_chunk_mesh(&rocks, chunk_x, chunk_y);
    Chunk { rocks, mesh }
}

fn update_loaded_chunks(
    player: Vec2,
    half_view_width: f32,
    half_view_height: f32,
    chunks: &mut HashMap<(i32, i32), Chunk>,
) {
    // Mantém somente os chunks que cobrem a área visível, sem margem extra.
    let min_x = ((player.x - half_view_width) / CHUNK_SIZE).floor() as i32;
    let max_x = ((player.x + half_view_width) / CHUNK_SIZE).floor() as i32;
    let min_y = ((player.y - half_view_height) / CHUNK_SIZE).floor() as i32;
    let max_y = ((player.y + half_view_height) / CHUNK_SIZE).floor() as i32;

    chunks.retain(|&(x, y), _| x >= min_x && x <= max_x && y >= min_y && y <= max_y);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            chunks.entry((x, y)).or_insert_with(|| generate_chunk(x, y));
        }
    }
}

impl Rock {
    fn blocks(&self, position: Vec2) -> bool {
        let half = PLAYER_SIZE * 0.5;
        position.x + half > self.position.x - self.width * 0.5
            && position.x - half < self.position.x + self.width * 0.5
            && position.y + half > self.position.y - self.depth * 0.5
            && position.y - half < self.position.y + self.depth * 0.5
    }
}

impl Player {
    fn new() -> Self {
        Self { position: vec2(0.0, 0.0) }
    }

    fn update(&mut self, delta: f32, chunks: &HashMap<(i32, i32), Chunk>) {
        let mut direction = Vec2::ZERO;
        if is_key_down(KeyCode::W) { direction.y -= 1.0; }
        if is_key_down(KeyCode::S) { direction.y += 1.0; }
        if is_key_down(KeyCode::A) { direction.x -= 1.0; }
        if is_key_down(KeyCode::D) { direction.x += 1.0; }

        if direction.length_squared() > 0.0 {
            let movement = direction.normalize() * PLAYER_SPEED * delta;
            let candidate_x = vec2(self.position.x + movement.x, self.position.y);
            let blocked_x = chunks.values().any(|chunk| chunk.rocks.iter().any(|rock| rock.blocks(candidate_x)));
            if !blocked_x { self.position.x = candidate_x.x; }
            let candidate_y = vec2(self.position.x, self.position.y + movement.y);
            let blocked_y = chunks.values().any(|chunk| chunk.rocks.iter().any(|rock| rock.blocks(candidate_y)));
            if !blocked_y { self.position.y = candidate_y.y; }
        }

    }

    fn draw(&self) {
        draw_cube(
            vec3(self.position.x, PLAYER_HEIGHT / 2.0, self.position.y),
            vec3(PLAYER_SIZE, PLAYER_HEIGHT, PLAYER_SIZE),
            None,
            WHITE,
        );
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Baluarte".to_owned(),
        window_width: 1280,
        window_height: 720,
        window_resizable: true,
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut player = Player::new();
    let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
    let initial_distance = CAMERA_HEIGHT;
    let initial_half_height = initial_distance * (48.0_f32.to_radians() * 0.5).tan();
    let initial_half_width = initial_half_height * (screen_width() / screen_height());
    update_loaded_chunks(player.position, initial_half_width, initial_half_height, &mut chunks);
    let mut zoom = 1.0_f32;
    let mut target_zoom = 1.0_f32;
    let mut paused = false;
    let mut show_grid = false;

    loop {
        let delta = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::Escape) { paused = !paused; }
        if is_key_pressed(KeyCode::Tab) { show_grid = !show_grid; }

        let (_, wheel_y) = mouse_wheel();
        if wheel_y != 0.0 {
            // Cada movimento do scroll altera o zoom em um passo pequeno e previsível.
            let steps = wheel_y.clamp(-3.0, 3.0);
            target_zoom = (target_zoom + steps * ZOOM_STEP).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        let zoom_blend = 1.0 - (-ZOOM_SMOOTHING * delta).exp();
        zoom += (target_zoom - zoom) * zoom_blend;

        let camera_distance = CAMERA_HEIGHT / zoom;
        let half_view_height = camera_distance * (48.0_f32.to_radians() * 0.5).tan();
        let half_view_width = half_view_height * (screen_width() / screen_height());
        update_loaded_chunks(player.position, half_view_width, half_view_height, &mut chunks);
        if !paused { player.update(delta, &chunks); }

        let camera = Camera3D {
            position: vec3(player.position.x, camera_distance, player.position.y),
            target: vec3(player.position.x, 0.0, player.position.y),
            up: vec3(0.0, 0.0, -1.0),
            fovy: 48.0_f32.to_radians(),
            z_near: 1.0,
            z_far: camera_distance + 1000.0,
            ..Default::default()
        };

        set_camera(&camera);
        clear_background(Color::from_rgba(65, 125, 65, 255));
        draw_plane(
            vec3(player.position.x, -1.0, player.position.y),
            vec2(40000.0, 40000.0),
            None,
            Color::from_rgba(65, 125, 65, 255),
        );
        // Culling pelo retângulo visível da câmera, não por distância ao jogador.
        // Como a câmera olha verticalmente para baixo, os limites no chão são
        // derivados do FOV, da altura da câmera e da proporção da janela.
        let view_left = player.position.x - half_view_width;
        let view_right = player.position.x + half_view_width;
        let view_top = player.position.y - half_view_height;
        let view_bottom = player.position.y + half_view_height;

        // Culling por chunk e uma chamada de desenho por malha visível.
        for (&(chunk_x, chunk_y), chunk) in &chunks {
            let left = chunk_x as f32 * CHUNK_SIZE;
            let top = chunk_y as f32 * CHUNK_SIZE;
            let visible = left + CHUNK_SIZE >= view_left && left <= view_right
                && top + CHUNK_SIZE >= view_top && top <= view_bottom;
            if visible && !chunk.mesh.indices.is_empty() {
                draw_mesh(&chunk.mesh);
            }
        }

        // Grade de depuracao alinhada exatamente com as celulas usadas na geracao.
        if show_grid {
            let line_color = Color::from_rgba(0, 0, 0, 190);
            let min_x = (player.position.x / ROCK_GRID).floor() * ROCK_GRID - ROCK_GRID * 20.0;
            let max_x = min_x + ROCK_GRID * 40.0;
            let min_y = (player.position.y / ROCK_GRID).floor() * ROCK_GRID - ROCK_GRID * 20.0;
            let max_y = min_y + ROCK_GRID * 40.0;
            let mut x = min_x;
            while x <= max_x {
                draw_line_3d(vec3(x, 0.5, min_y), vec3(x, 0.5, max_y), line_color);
                x += ROCK_GRID;
            }
            let mut y = min_y;
            while y <= max_y {
                draw_line_3d(vec3(min_x, 0.5, y), vec3(max_x, 0.5, y), line_color);
                y += ROCK_GRID;
            }
        }

        player.draw();

        set_default_camera();
        if paused {
            draw_rectangle(0.0, 0.0, screen_width(), screen_height(), Color::from_rgba(0, 0, 0, 110));
        }
        next_frame().await;
    }
}
