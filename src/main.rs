use macroquad::prelude::*;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_SIZE: f32 = 28.0;
const WORLD_SIZE: f32 = 4000.0;
const GRID_SIZE: f32 = 64.0;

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

        if is_key_down(KeyCode::W) || is_key_down(KeyCode::Up) {
            direction.y -= 1.0;
        }
        if is_key_down(KeyCode::S) || is_key_down(KeyCode::Down) {
            direction.y += 1.0;
        }
        if is_key_down(KeyCode::A) || is_key_down(KeyCode::Left) {
            direction.x -= 1.0;
        }
        if is_key_down(KeyCode::D) || is_key_down(KeyCode::Right) {
            direction.x += 1.0;
        }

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
        draw_circle(
            self.position.x,
            self.position.y,
            4.0,
            Color::from_rgba(35, 30, 25, 255),
        );
    }
}

fn draw_world() {
    clear_background(Color::from_rgba(28, 38, 34, 255));

    let camera = camera_world_bounds();
    let start_x = (camera.x / GRID_SIZE).floor() as i32;
    let end_x = ((camera.x + camera.w) / GRID_SIZE).ceil() as i32;
    let start_y = (camera.y / GRID_SIZE).floor() as i32;
    let end_y = ((camera.y + camera.h) / GRID_SIZE).ceil() as i32;

    for x in start_x..=end_x {
        let world_x = x as f32 * GRID_SIZE;
        draw_line(
            world_x,
            0.0,
            world_x,
            WORLD_SIZE,
            1.0,
            Color::from_rgba(48, 61, 53, 255),
        );
    }

    for y in start_y..=end_y {
        let world_y = y as f32 * GRID_SIZE;
        draw_line(
            0.0,
            world_y,
            WORLD_SIZE,
            world_y,
            1.0,
            Color::from_rgba(48, 61, 53, 255),
        );
    }

    draw_rectangle_lines(
        0.0,
        0.0,
        WORLD_SIZE,
        WORLD_SIZE,
        5.0,
        Color::from_rgba(115, 130, 105, 255),
    );
}

fn camera_world_bounds() -> Rect {
    let camera = get_camera_matrix();
    let inverse = camera.inverse();
    let top_left = inverse.transform_point2(Vec2::ZERO);
    let bottom_right = inverse.transform_point2(vec2(screen_width(), screen_height()));

    Rect::new(
        top_left.x.min(bottom_right.x),
        top_left.y.min(bottom_right.y),
        (bottom_right.x - top_left.x).abs(),
        (bottom_right.y - top_left.y).abs(),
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

        let aspect = screen_width() / screen_height();
        let camera = Camera2D {
            target: player.position,
            zoom: vec2(2.0 * zoom / screen_width(), -2.0 * zoom / screen_height()),
            offset: vec2(0.0, 0.0),
            ..Default::default()
        };
        let _ = aspect;
        set_camera(&camera);

        draw_world();
        player.draw();

        set_default_camera();
        draw_text("BALUARTE  |  PROTOTIPO", 20.0, 30.0, 24.0, WHITE);
        draw_text("WASD / SETAS: mover   +/-: zoom   R: reiniciar", 20.0, 56.0, 18.0, LIGHTGRAY);
        draw_text(
            &format!("POS: {:.0}, {:.0}", player.position.x, player.position.y),
            20.0,
            82.0,
            16.0,
            LIGHTGRAY,
        );
        draw_text(
            &format!("FPS: {}", get_fps()),
            screen_width() - 100.0,
            30.0,
            18.0,
            LIGHTGRAY,
        );

        next_frame().await;
    }
}
