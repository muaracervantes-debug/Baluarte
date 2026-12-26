use macroquad::prelude::*;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_SIZE: f32 = 24.0;
const WORLD_SIZE: f32 = 4000.0;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;
const ZOOM_SMOOTHING: f32 = 8.0;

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

        if is_key_down(KeyCode::W) { direction.y -= 1.0; }
        if is_key_down(KeyCode::S) { direction.y += 1.0; }
        if is_key_down(KeyCode::A) { direction.x -= 1.0; }
        if is_key_down(KeyCode::D) { direction.x += 1.0; }

        if direction.length_squared() > 0.0 {
            self.position += direction.normalize() * PLAYER_SPEED * delta;
        }

        let half_size = PLAYER_SIZE / 2.0;
        self.position.x = self.position.x.clamp(half_size, WORLD_SIZE - half_size);
        self.position.y = self.position.y.clamp(half_size, WORLD_SIZE - half_size);
    }

    fn draw(&self) {
        draw_rectangle(
            self.position.x - PLAYER_SIZE / 2.0,
            self.position.y - PLAYER_SIZE / 2.0,
            PLAYER_SIZE,
            PLAYER_SIZE,
            WHITE,
        );
    }
}

fn draw_ground() {
    draw_rectangle(0.0, 0.0, WORLD_SIZE, WORLD_SIZE, Color::from_rgba(65, 125, 65, 255));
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
    let mut target_zoom = 1.0_f32;
    let mut paused = false;

    loop {
        let delta = get_frame_time().min(0.05);

        if is_key_pressed(KeyCode::Escape) {
            paused = !paused;
        }

        // A roda ajusta o destino; a câmera aproxima/afasta gradualmente.
        let (_, wheel_y) = mouse_wheel();
        if wheel_y != 0.0 {
            target_zoom = (target_zoom * 1.12_f32.powf(wheel_y))
                .clamp(MIN_ZOOM, MAX_ZOOM);
        }

        let zoom_blend = 1.0 - (-ZOOM_SMOOTHING * delta).exp();
        zoom += (target_zoom - zoom) * zoom_blend;

        if !paused {
            player.update(delta);
        }

        let camera = Camera2D {
            target: player.position,
            zoom: vec2(2.0 * zoom / screen_width(), -2.0 * zoom / screen_height()),
            offset: vec2(0.0, 0.0),
            ..Default::default()
        };
        set_camera(&camera);

        clear_background(Color::from_rgba(65, 125, 65, 255));
        draw_ground();
        player.draw();

        // A pausa mantém a cena escurecida, sem textos ou HUD.
        if paused {
            draw_rectangle(
                player.position.x - screen_width() / (2.0 * zoom),
                player.position.y - screen_height() / (2.0 * zoom),
                screen_width() / zoom,
                screen_height() / zoom,
                Color::from_rgba(0, 0, 0, 110),
            );
        }

        set_default_camera();
        next_frame().await;
    }
}
