use macroquad::prelude::*;

const PLAYER_SPEED: f32 = 220.0;
const PLAYER_SIZE: f32 = 24.0;
const WORLD_SIZE: f32 = 4000.0;
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 2.5;
const ZOOM_SMOOTHING: f32 = 8.0;
const ROCK_GRID: f32 = 230.0;

struct Player {
    position: Vec2,
}

#[derive(Clone, Copy)]
struct Rock {
    rect: Rect,
    height: f32,
    top: Color,
    left: Color,
    right: Color,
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

    for gy in 0..cells {
        for gx in 0..cells {
            let seed = gx.wrapping_mul(73856093) ^ gy.wrapping_mul(19349663) ^ 0xBADA55;
            if random01(seed) > 0.58 {
                continue;
            }

            let width = 65.0 + random01(seed.wrapping_add(1)) * 105.0;
            let depth = 55.0 + random01(seed.wrapping_add(2)) * 90.0;
            let height = 28.0 + random01(seed.wrapping_add(3)) * 78.0;
            let jitter_x = 25.0 + random01(seed.wrapping_add(4)) * (ROCK_GRID - width - 35.0).max(0.0);
            let jitter_y = 25.0 + random01(seed.wrapping_add(5)) * (ROCK_GRID - depth - 35.0).max(0.0);
            let shade = 0.82 + random01(seed.wrapping_add(6)) * 0.22;
            let gray = (92.0 * shade).min(125.0) as u8;

            rocks.push(Rock {
                rect: Rect::new(gx as f32 * ROCK_GRID + jitter_x, gy as f32 * ROCK_GRID + jitter_y, width, depth),
                height,
                top: Color::from_rgba(gray.saturating_add(18), gray.saturating_add(18), gray.saturating_add(20), 255),
                left: Color::from_rgba(gray.saturating_sub(18), gray.saturating_sub(18), gray.saturating_sub(16), 255),
                right: Color::from_rgba(gray.saturating_sub(32), gray.saturating_sub(32), gray.saturating_sub(29), 255),
            });
        }
    }
    rocks
}

impl Rock {
    fn draw(&self) {
        // A face superior e as duas faces laterais criam volume 3D em perspectiva obliqua.
        let r = self.rect;
        let h = self.height;
        let a = vec2(r.x, r.y - h);
        let b = vec2(r.x + r.w, r.y - h);
        let c = vec2(r.x + r.w, r.y + r.h - h);
        let d = vec2(r.x, r.y + r.h - h);
        let e = vec2(r.x, r.y + r.h);
        let f = vec2(r.x + r.w, r.y + r.h);
        draw_triangle(a, d, e, self.left);
        draw_triangle(a, e, vec2(r.x, r.y), self.left);
        draw_triangle(d, c, f, self.right);
        draw_triangle(d, f, e, self.right);
        draw_triangle(a, b, c, self.top);
        draw_triangle(a, c, d, self.top);
        draw_line(a.x, a.y, b.x, b.y, 2.0, Color::from_rgba(35, 35, 38, 170));
        draw_line(b.x, b.y, c.x, c.y, 2.0, Color::from_rgba(35, 35, 38, 170));
        draw_line(c.x, c.y, d.x, d.y, 2.0, Color::from_rgba(35, 35, 38, 170));
        draw_line(d.x, d.y, a.x, a.y, 2.0, Color::from_rgba(35, 35, 38, 170));
    }

    fn blocks(&self, position: Vec2) -> bool {
        let player_half = PLAYER_SIZE * 0.5;
        position.x + player_half > self.rect.x
            && position.x - player_half < self.rect.x + self.rect.w
            && position.y + player_half > self.rect.y
            && position.y - player_half < self.rect.y + self.rect.h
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
            if !rocks.iter().any(|rock| rock.blocks(candidate_x)) {
                self.position.x = candidate_x.x;
            }
            let candidate_y = vec2(self.position.x, self.position.y + movement.y);
            if !rocks.iter().any(|rock| rock.blocks(candidate_y)) {
                self.position.y = candidate_y.y;
            }
        }

        let half = PLAYER_SIZE / 2.0;
        self.position.x = self.position.x.clamp(half, WORLD_SIZE - half);
        self.position.y = self.position.y.clamp(half, WORLD_SIZE - half);
    }

    fn draw(&self) {
        draw_rectangle(self.position.x - PLAYER_SIZE / 2.0, self.position.y - PLAYER_SIZE / 2.0, PLAYER_SIZE, PLAYER_SIZE, WHITE);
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
    let rocks = generate_rocks();
    let mut zoom = 1.0_f32;
    let mut target_zoom = 1.0_f32;
    let mut paused = false;

    loop {
        let delta = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::Escape) { paused = !paused; }

        let (_, wheel_y) = mouse_wheel();
        if wheel_y != 0.0 {
            target_zoom = (target_zoom * 1.12_f32.powf(wheel_y)).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        let zoom_blend = 1.0 - (-ZOOM_SMOOTHING * delta).exp();
        zoom += (target_zoom - zoom) * zoom_blend;

        if !paused { player.update(delta, &rocks); }

        let camera = Camera2D {
            target: player.position,
            zoom: vec2(2.0 * zoom / screen_width(), -2.0 * zoom / screen_height()),
            offset: vec2(0.0, 0.0),
            ..Default::default()
        };
        set_camera(&camera);
        clear_background(Color::from_rgba(65, 125, 65, 255));
        draw_ground();

        for rock in &rocks { rock.draw(); }
        player.draw();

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
