use macroquad::prelude::*;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_RADIUS: f32 = 16.0;
const WORLD_SIZE: f32 = 4000.0;
const TILE_SIZE: f32 = 64.0;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;

struct Player {
    position: Vec2,
    facing: Vec2,
}

impl Player {
    fn new() -> Self {
        Self {
            position: vec2(WORLD_SIZE / 2.0, WORLD_SIZE / 2.0),
            facing: vec2(0.0, 1.0),
        }
    }

    fn update(&mut self, delta: f32) {
        let mut direction = Vec2::ZERO;

        if is_key_down(KeyCode::W) { direction.y -= 1.0; }
        if is_key_down(KeyCode::S) { direction.y += 1.0; }
        if is_key_down(KeyCode::A) { direction.x -= 1.0; }
        if is_key_down(KeyCode::D) { direction.x += 1.0; }

        if direction.length_squared() > 0.0 {
            direction = direction.normalize();
            self.facing = direction;
            self.position += direction * PLAYER_SPEED * delta;
        }

        self.position.x = self.position.x.clamp(PLAYER_RADIUS, WORLD_SIZE - PLAYER_RADIUS);
        self.position.y = self.position.y.clamp(PLAYER_RADIUS, WORLD_SIZE - PLAYER_RADIUS);
    }

    // A small top-down adventurer assembled from shapes; no external assets required.
    fn draw(&self) {
        let p = self.position;
        let side = vec2(-self.facing.y, self.facing.x);
        let back = -self.facing;

        draw_ellipse(p.x, p.y + 8.0, 15.0, 8.0, 0.0, Color::from_rgba(20, 28, 19, 95));

        let left_boot = p + side * 6.0 + back * 5.0;
        let right_boot = p - side * 6.0 + back * 5.0;
        draw_ellipse(left_boot.x, left_boot.y, 5.0, 8.0, 0.0, Color::from_rgba(55, 38, 27, 255));
        draw_ellipse(right_boot.x, right_boot.y, 5.0, 8.0, 0.0, Color::from_rgba(55, 38, 27, 255));

        let torso = p + back * 1.0;
        draw_ellipse(torso.x, torso.y, 12.0, 14.0, 0.0, Color::from_rgba(63, 91, 116, 255));
        draw_ellipse(torso.x, torso.y - 1.0, 8.0, 10.0, 0.0, Color::from_rgba(91, 125, 145, 255));

        let head = p + self.facing * 9.0;
        draw_circle(head.x, head.y, 6.5, Color::from_rgba(205, 158, 112, 255));
        draw_circle(head.x, head.y, 6.5, Color::from_rgba(225, 184, 132, 255));
        let hood = head + back * 2.0;
        draw_arc(hood.x, hood.y, 12, 0.0, 180.0, 7.0, 3.0, Color::from_rgba(112, 76, 48, 255));

        let eye = head + self.facing * 4.0;
        draw_circle(eye.x, eye.y, 1.2, Color::from_rgba(35, 30, 25, 255));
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
    let mut paused = false;

    loop {
        let delta = get_frame_time().min(0.05);

        if is_key_pressed(KeyCode::Escape) {
            paused = !paused;
        }

        // Mouse wheel up zooms in; down zooms out.
        let (_, wheel_y) = mouse_wheel();
        if wheel_y > 0.0 {
            zoom = (zoom * 1.12_f32.powf(wheel_y)).min(MAX_ZOOM);
        } else if wheel_y < 0.0 {
            zoom = (zoom * 1.12_f32.powf(wheel_y)).max(MIN_ZOOM);
        }

        if !paused {
            player.update(delta);
        }

        // Camera is locked to the player, keeping them centered on screen.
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
        draw_text("BALUARTE", 20.0, 30.0, 24.0, WHITE);
        draw_text("WASD: mover   ESC: pausar/continuar   Roda do mouse: zoom",
            20.0, 56.0, 18.0, LIGHTGRAY);
        draw_text(&format!("ZOOM: {:.1}x", zoom), 20.0, 82.0, 16.0, LIGHTGRAY);

        if paused {
            draw_rectangle(0.0, 0.0, screen_width(), screen_height(),
                Color::from_rgba(0, 0, 0, 150));
            let title = "PAUSADO";
            let title_size = 42.0;
            let title_width = measure_text(title, None, title_size as u16, 1.0).width;
            draw_text(title, (screen_width() - title_width) / 2.0,
                screen_height() / 2.0, title_size, WHITE);
            let hint = "Pressione ESC para continuar";
            let hint_width = measure_text(hint, None, 20, 1.0).width;
            draw_text(hint, (screen_width() - hint_width) / 2.0,
                screen_height() / 2.0 + 34.0, 20.0, LIGHTGRAY);
        }

        next_frame().await;
    }
}
