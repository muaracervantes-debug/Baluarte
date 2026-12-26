use macroquad::prelude::*;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_SIZE: f32 = 28.0;
const WORLD_SIZE: f32 = 4000.0;
const TILE_SIZE: f32 = 64.0;

struct Player {
    position: Vec2,
}

impl Player {
    fn new() -> Self {
        Self {
            position: vec2(WORLD_SIZE / 2.0, WORLD_SIZE / 2.0),
        }
    }

    fn update(&mut self, delta: f32) {
        let mut direction = Vec2::ZERO;

        if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) { direction.y -= 1.0; }
        if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) { direction.y += 1.0; }
        if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) { direction.x -= 1.0; }
        if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) { direction.x += 1.0; }

        if direction.length_squared() > 0.0 {
            self.position += direction.normalize() * PLAYER_SPEED * delta;
        }

        self.position.x = self.position.x.clamp(PLAYER_SIZE, WORLD_SIZE - PLAYER_SIZE);
        self.position.y = self.position.y.clamp(PLAYER_SIZE, WORLD_SIZE - PLAYER_SIZE);
    }

    fn draw(&self) {
        draw_rectangle(
            self.position.x - PLAYER_SIZE / 2.0,
            self.position.y - PLAYER_SIZE / 2.0,
            PLAYER_SIZE,
            PLAYER_SIZE,
            Color::from_rgba(235, 190, 80, 255),
        );
        draw_circle(self.position.x, self.position.y, 4.0, Color::from_rgba(35, 30, 25, 255));
    }
}

// Deterministic hash keeps tile details stable while the camera moves.
fn tile_hash(x: i32, y: i32, salt: u32) -> u32 {
    let mut value = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ salt.wrapping_mul(2_246_822_519);
    value = (value ^ (value >> 13)).wrapping_mul(1_274_126_177);
    value ^ (value >> 16)
}

fn hash_unit(value: u32) -> f32 {
    (value % 10_000) as f32 / 10_000.0
}

fn draw_ground(camera_target: Vec2, zoom: f32) {
    let bounds = camera_world_bounds(camera_target, zoom);
    let min_x = (bounds.x / TILE_SIZE).floor() as i32;
    let max_x = ((bounds.x + bounds.w) / TILE_SIZE).ceil() as i32;
    let min_y = (bounds.y / TILE_SIZE).floor() as i32;
    let max_y = ((bounds.y + bounds.h) / TILE_SIZE).ceil() as i32;

    for tile_y in min_y..=max_y {
        for tile_x in min_x..=max_x {
            let x = tile_x as f32 * TILE_SIZE;
            let y = tile_y as f32 * TILE_SIZE;
            if x < 0.0 || y < 0.0 || x >= WORLD_SIZE || y >= WORLD_SIZE { continue; }

            let variation = (tile_hash(tile_x, tile_y, 0) % 17) as i16 - 8;
            let color = Color::from_rgba(
                (65_i16 + variation / 2) as u8,
                (105_i16 + variation) as u8,
                (58_i16 + variation / 2) as u8,
                255,
            );
            let width = TILE_SIZE.min(WORLD_SIZE - x);
            let height = TILE_SIZE.min(WORLD_SIZE - y);
            draw_rectangle(x, y, width, height, color);

            for detail in 0..5_u32 {
                let seed = tile_hash(tile_x, tile_y, detail + 1);
                let px = x + 5.0 + hash_unit(seed) * (width - 10.0).max(1.0);
                let py = y + 5.0 + hash_unit(seed.rotate_left(11)) * (height - 10.0).max(1.0);

                if detail % 3 == 0 {
                    draw_circle(px, py, 1.2 + hash_unit(seed.rotate_left(5)),
                        Color::from_rgba(87, 96, 76, 110));
                } else {
                    let lean = (hash_unit(seed.rotate_left(7)) - 0.5) * 5.0;
                    draw_line(px, py + 2.0, px + lean, py - 2.0, 1.3,
                        Color::from_rgba(43, 82, 48, 125));
                }
            }
        }
    }

    draw_rectangle_lines(0.0, 0.0, WORLD_SIZE, WORLD_SIZE, 5.0,
        Color::from_rgba(151, 137, 91, 255));
}

fn camera_world_bounds(target: Vec2, zoom: f32) -> Rect {
    // Camera2D is centered on the player; its visible world size is screen / (2 * zoom).
    let half_width = screen_width() / (2.0 * zoom);
    let half_height = screen_height() / (2.0 * zoom);
    Rect::new(
        target.x - half_width,
        target.y - half_height,
        half_width * 2.0,
        half_height * 2.0,
    )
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
    let mut zoom = 1.0_f32;

    loop {
        let delta = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::Equal) || is_key_pressed(KeyCode::KpAdd) {
            zoom = (zoom * 1.1).min(2.5);
        }
        if is_key_pressed(KeyCode::Minus) || is_key_pressed(KeyCode::KpSubtract) {
            zoom = (zoom / 1.1).max(0.5);
        }
        if is_key_pressed(KeyCode::R) {
            zoom = 1.0;
            player.position = vec2(WORLD_SIZE / 2.0, WORLD_SIZE / 2.0);
        }

        player.update(delta);
        let camera = Camera2D {
            target: player.position,
            zoom: vec2(2.0 * zoom / screen_width(), -2.0 * zoom / screen_height()),
            offset: vec2(0.0, 0.0),
            ..Default::default()
        };
        set_camera(&camera);

        clear_background(Color::from_rgba(48, 70, 49, 255));
        draw_ground(player.position, zoom);
        player.draw();

        set_default_camera();
        draw_text("BALUARTE  |  PROTOTIPO", 20.0, 30.0, 24.0, WHITE);
        draw_text("WASD / SETAS: mover   +/-: zoom   R: reiniciar", 20.0, 56.0, 18.0, LIGHTGRAY);
        draw_text(&format!("POS: {:.0}, {:.0}", player.position.x, player.position.y),
            20.0, 82.0, 16.0, LIGHTGRAY);
        draw_text(&format!("FPS: {}", get_fps()), screen_width() - 100.0, 30.0, 18.0, LIGHTGRAY);
        next_frame().await;
    }
}
