use macroquad::prelude::*;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_SIZE: f32 = 32.0;
const PLAYER_HEIGHT: f32 = 18.0;
const WORLD_SIZE: f32 = 12800.0;
const MIN_ZOOM: f32 = 0.55;
const MAX_ZOOM: f32 = 2.2;
const ZOOM_SMOOTHING: f32 = 7.0;
const ROCK_GRID: f32 = 128.0;
const ROCK_HEIGHT: f32 = 100.0;
const CAMERA_HEIGHT: f32 = 1050.0;

struct Player { position: Vec2 }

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

fn island_noise(gx: u32, gy: u32) -> f32 {
    let x = gx as f32;
    let y = gy as f32;

    // Frequência baixa forma grandes massas; frequência alta irregulariza as bordas.
    let broad = value_noise(x * 0.075, y * 0.075);
    let detail = value_noise(x * 0.19 + 37.0, y * 0.19 + 19.0);
    broad * 0.76 + detail * 0.24
}

fn generate_rocks() -> Vec<Rock> {
    let mut rocks = Vec::new();
    let cells = (WORLD_SIZE / ROCK_GRID) as u32;
    let spawn_grid_x = cells as f32 * 0.5;
    let spawn_grid_y = cells as f32 * 0.5;
    const SPAWN_CLEAR_RADIUS: f32 = 8.0;
    const ISLAND_THRESHOLD: f32 = 0.52;

    for gy in 0..cells {
        for gx in 0..cells {
            // Mantém um círculo totalmente livre ao redor do ponto inicial do jogador.
            let dx = gx as f32 + 0.5 - spawn_grid_x;
            let dy = gy as f32 + 0.5 - spawn_grid_y;
            if dx * dx + dy * dy <= SPAWN_CLEAR_RADIUS * SPAWN_CLEAR_RADIUS {
                continue;
            }

            // Células próximas no campo de ruído tendem a compartilhar o mesmo estado,
            // formando ilhas orgânicas em vez de pedras espalhadas aleatoriamente.
            if island_noise(gx, gy) < ISLAND_THRESHOLD {
                continue;
            }

            let seed = gx.wrapping_mul(73856093)
                ^ gy.wrapping_mul(19349663)
                ^ 0xBADA55;
            let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;

            rocks.push(Rock {
                position: vec2(
                    (gx as f32 + 0.5) * ROCK_GRID,
                    (gy as f32 + 0.5) * ROCK_GRID,
                ),
                width: ROCK_GRID,
                depth: ROCK_GRID,
                color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
            });
        }
    }
    rocks
}

impl Rock {
    fn draw(&self) {
        let center = vec3(self.position.x, ROCK_HEIGHT / 2.0, self.position.y);
        let size = vec3(self.width, ROCK_HEIGHT, self.depth);
        draw_cube(center, size, None, self.color);
        draw_cube_wires(center, size, BLACK);
    }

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
        Self { position: vec2(WORLD_SIZE / 2.0, WORLD_SIZE / 2.0) }
    }

    fn update(&mut self, delta: f32, rocks: &[Rock]) {
        let mut direction = Vec2::ZERO;
        if is_key_down(KeyCode::W) { direction.y += 1.0; }
        if is_key_down(KeyCode::S) { direction.y -= 1.0; }
        if is_key_down(KeyCode::A) { direction.x += 1.0; }
        if is_key_down(KeyCode::D) { direction.x -= 1.0; }

        if direction.length_squared() > 0.0 {
            let movement = direction.normalize() * PLAYER_SPEED * delta;
            let candidate_x = vec2(self.position.x + movement.x, self.position.y);
            if !rocks.iter().any(|rock| rock.blocks(candidate_x)) { self.position.x = candidate_x.x; }
            let candidate_y = vec2(self.position.x, self.position.y + movement.y);
            if !rocks.iter().any(|rock| rock.blocks(candidate_y)) { self.position.y = candidate_y.y; }
        }

        let half = PLAYER_SIZE / 2.0;
        self.position.x = self.position.x.clamp(half, WORLD_SIZE - half);
        self.position.y = self.position.y.clamp(half, WORLD_SIZE - half);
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
    let rocks = generate_rocks();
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
            target_zoom = (target_zoom * 1.10_f32.powf(wheel_y)).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        let zoom_blend = 1.0 - (-ZOOM_SMOOTHING * delta).exp();
        zoom += (target_zoom - zoom) * zoom_blend;

        if !paused { player.update(delta, &rocks); }

        let camera_distance = CAMERA_HEIGHT / zoom;
        let camera = Camera3D {
            position: vec3(player.position.x, camera_distance, player.position.y),
            target: vec3(player.position.x, 0.0, player.position.y),
            up: vec3(0.0, 0.0, -1.0),
            fovy: 48.0,
            z_near: 1.0,
            z_far: 10000.0,
            ..Default::default()
        };

        set_camera(&camera);
        clear_background(Color::from_rgba(65, 125, 65, 255));
        draw_plane(
            vec3(WORLD_SIZE / 2.0, -1.0, WORLD_SIZE / 2.0),
            vec2(WORLD_SIZE, WORLD_SIZE),
            None,
            Color::from_rgba(65, 125, 65, 255),
        );

        // O mundo inteiro possui pedras geradas proceduralmente; desenha apenas as próximas
        // do jogador para evitar renderizar milhares de blocos que estão fora da tela.
        const ROCK_RENDER_DISTANCE: f32 = 3200.0;
        let render_distance_squared = ROCK_RENDER_DISTANCE * ROCK_RENDER_DISTANCE;
        for rock in &rocks {
            if rock.position.distance_squared(player.position) <= render_distance_squared {
                rock.draw();
            }
        }

        // Grade de depuracao alinhada exatamente com as celulas usadas na geracao.
        if show_grid {
            let line_color = Color::from_rgba(0, 0, 0, 190);
            let mut x = 0.0;
            while x <= WORLD_SIZE {
                draw_line_3d(vec3(x, 0.5, 0.0), vec3(x, 0.5, WORLD_SIZE), line_color);
                x += ROCK_GRID;
            }
            let mut z = 0.0;
            while z <= WORLD_SIZE {
                draw_line_3d(vec3(0.0, 0.5, z), vec3(WORLD_SIZE, 0.5, z), line_color);
                z += ROCK_GRID;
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
