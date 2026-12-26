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

fn generate_rocks() -> Vec<Rock> {
    let mut rocks = Vec::new();
    let cells = (WORLD_SIZE / ROCK_GRID) as u32;

    // Uma pedra no máximo por célula, centralizada e totalmente contida nela.
    for gy in 0..cells {
        for gx in 0..cells {
            let seed = gx.wrapping_mul(73856093) ^ gy.wrapping_mul(19349663) ^ 0xBADA55;
            if random01(seed) > 0.58 { continue; }

            let max_size = ROCK_GRID * 0.80;
            let width = 75.0 + random01(seed.wrapping_add(1)) * (max_size - 75.0);
            let depth = 75.0 + random01(seed.wrapping_add(2)) * (max_size - 75.0);
            let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;

            rocks.push(Rock {
                position: vec2((gx as f32 + 0.5) * ROCK_GRID, (gy as f32 + 0.5) * ROCK_GRID),
                width,
                depth,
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
        if is_key_down(KeyCode::W) { direction.y -= 1.0; }
        if is_key_down(KeyCode::S) { direction.y += 1.0; }
        if is_key_down(KeyCode::A) { direction.x -= 1.0; }
        if is_key_down(KeyCode::D) { direction.x += 1.0; }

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
    let mut show_grid = false;

    loop {
        let delta = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::Escape) { paused = !paused; }
        if is_key_pressed(KeyCode::Tab) { show_grid = !show_grid; }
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

        // Grade de depuracao: linhas discretas desenhadas apenas quando Tab esta ativo.
        if show_grid {
            let cells = (WORLD_SIZE / ROCK_GRID) as u32;
            let grid_color = Color::from_rgba(205, 220, 205, 105);
            for index in 0..=cells {
                let coordinate = index as f32 * ROCK_GRID;
                draw_line_3d(
                    vec3(coordinate, 0.0, 0.0),
                    vec3(coordinate, 0.0, WORLD_SIZE),
                    1.2,
                    grid_color,
                );
                draw_line_3d(
                    vec3(0.0, 0.0, coordinate),
                    vec3(WORLD_SIZE, 0.0, coordinate),
                    1.2,
                    grid_color,
                );
            }
        }

        for rock in &rocks { rock.draw(); }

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
