use macroquad::prelude::*;
use std::collections::HashMap;

const DEFAULT_CAMERA_MOVE_SPEED: f32 = 1024.0;
const DEFAULT_MIN_ZOOM: f32 = 0.05;
const DEFAULT_MAX_ZOOM: f32 = 1.0;
const DEFAULT_ZOOM_STEP: f32 = 0.10;
const ZOOM_SMOOTHING: f32 = 7.0;
const CHUNK_CELLS: i32 = 16;
const CHUNK_SIZE: f32 = ROCK_GRID * CHUNK_CELLS as f32;
const ROCK_GRID: f32 = 32.0;
const DEFAULT_ROCK_HEIGHT: f32 = 32.0;
const DEFAULT_BROAD: f32 = 0.075;
const DEFAULT_DETAIL: f32 = 0.19;
const DEFAULT_ISLAND_THRESHOLD: f32 = 0.52;

#[derive(Clone, Copy)]
struct GenerationSettings {
    broad: f32,
    detail: f32,
    island_threshold: f32,
    rock_height: f32,
}

#[derive(Clone, Copy)]
struct CameraSettings {
    move_speed: f32,
    min_zoom: f32,
    max_zoom: f32,
    zoom_step: f32,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self { move_speed: DEFAULT_CAMERA_MOVE_SPEED, min_zoom: DEFAULT_MIN_ZOOM,
            max_zoom: DEFAULT_MAX_ZOOM, zoom_step: DEFAULT_ZOOM_STEP }
    }
}

fn load_camera_settings() -> CameraSettings {
    let Ok(contents) = std::fs::read_to_string("generation_settings.cfg") else {
        return CameraSettings::default();
    };
    let values: Vec<f32> = contents.lines().filter_map(|line| line.trim().parse().ok()).collect();
    if values.len() >= 8
        && values[4].is_finite() && values[4] > 0.0 && values[4] <= 10000.0
        && values[5].is_finite() && values[5] > 0.0 && values[5] <= 10.0
        && values[6].is_finite() && values[6] > values[5] && values[6] <= 10.0
        && values[7].is_finite() && values[7] > 0.0 && values[7] <= 10.0
    {
        CameraSettings { move_speed: values[4], min_zoom: values[5], max_zoom: values[6], zoom_step: values[7] }
    } else { CameraSettings::default() }
}


impl Default for GenerationSettings {
    fn default() -> Self {
        Self {
            broad: DEFAULT_BROAD,
            detail: DEFAULT_DETAIL,
            island_threshold: DEFAULT_ISLAND_THRESHOLD,
            rock_height: DEFAULT_ROCK_HEIGHT,
        }
    }
}

fn load_generation_settings() -> GenerationSettings {
    let Ok(contents) = std::fs::read_to_string("generation_settings.cfg") else {
        return GenerationSettings::default();
    };
    let values: Vec<f32> = contents.lines().filter_map(|line| line.trim().parse().ok()).collect();
    if values.len() >= 4 && values.iter().take(4).all(|v| v.is_finite())
        && values[0] > 0.0 && values[1] > 0.0
        && (0.0..=1.0).contains(&values[2])
        && values[3] > 0.0 && values[3] <= 10000.0
    {
        GenerationSettings {
            broad: values[0],
            detail: values[1],
            island_threshold: values[2],
            rock_height: values[3],
        }
    } else {
        GenerationSettings::default()
    }
}

fn save_settings(settings: &GenerationSettings, camera: &CameraSettings) -> std::io::Result<()> {
    std::fs::write("generation_settings.cfg", format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
        settings.broad, settings.detail, settings.island_threshold, settings.rock_height,
        camera.move_speed, camera.min_zoom, camera.max_zoom, camera.zoom_step))
}
const CAMERA_HEIGHT: f32 = 2048.0;


struct Rock {
    position: Vec2,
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
fn build_chunk_mesh(rocks: &[Rock], chunk_x: i32, chunk_y: i32, settings: &GenerationSettings) -> Mesh {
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
            let top = settings.rock_height;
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
        let top = settings.rock_height;
        let side = Color::new(rock.color.r * 0.62, rock.color.g * 0.62, rock.color.b * 0.62, rock.color.a);

        if !is_rock_cell(gx - 1, gy, settings) {
            add_quad(&mut mesh, [vec3(x0,bottom,z0), vec3(x0,bottom,z1), vec3(x0,top,z1), vec3(x0,top,z0)], side);
        }
        if !is_rock_cell(gx + 1, gy, settings) {
            add_quad(&mut mesh, [vec3(x1,bottom,z1), vec3(x1,bottom,z0), vec3(x1,top,z0), vec3(x1,top,z1)], side);
        }
        if !is_rock_cell(gx, gy - 1, settings) {
            add_quad(&mut mesh, [vec3(x1,bottom,z0), vec3(x0,bottom,z0), vec3(x0,top,z0), vec3(x1,top,z0)], side);
        }
        if !is_rock_cell(gx, gy + 1, settings) {
            add_quad(&mut mesh, [vec3(x0,bottom,z1), vec3(x1,bottom,z1), vec3(x1,top,z1), vec3(x0,top,z1)], side);
        }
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

// Cada macrocelula recebe uma formação determinística. A distribuição usa
// tamanhos ponderados: muitas pequenas, menos médias e poucas grandes.
fn formation_candidate(tx: i32, ty: i32, settings: &GenerationSettings) -> (Vec2, f32, f32, f32, u32) {
    let seed = (tx as u32).wrapping_mul(0x9E3779B9)
        ^ (ty as u32).wrapping_mul(0x85EBCA6B) ^ 0xBADA551;
    // Macrocelulas mais espaçadas permitem que as formações grandes
    // tenham dimensões realmente diferentes das pequenas.
    let spacing = (1.0 / settings.broad.max(0.015) * 4.5).clamp(48.0, 84.0);
    let jitter_x = (random01(seed.wrapping_add(11)) - 0.5) * spacing * 0.42;
    let jitter_y = (random01(seed.wrapping_add(23)) - 0.5) * spacing * 0.42;
    let center = vec2((tx as f32 + 0.5) * spacing + jitter_x,
                      (ty as f32 + 0.5) * spacing + jitter_y);

    // Raios medidos em células da grid: pequena, média e grande têm
    // escalas espaciais distintas, não apenas contagens diferentes.
    let roll = random01(seed.wrapping_add(37));
    let size = if roll < 0.42 {
        2.5 + random01(seed.wrapping_add(41)) * 2.5
    } else if roll < 0.82 {
        6.5 + random01(seed.wrapping_add(43)) * 4.5
    } else {
        17.0 + random01(seed.wrapping_add(47)) * 10.0
    };
    let angle = random01(seed.wrapping_add(53)) * std::f32::consts::TAU;
    let aspect = 0.72 + random01(seed.wrapping_add(59)) * 0.56;
    (center, size, angle, aspect, seed)
}


fn formation_contains(
    point: Vec2,
    center: Vec2,
    radius: f32,
    angle: f32,
    aspect: f32,
    seed: u32,
    settings: &GenerationSettings,
) -> bool {
    // Cada formação é uma união de núcleos irregulares. Núcleos alinhados
    // em trajetórias curvas criam massas alongadas; ramificações acrescentam
    // braços e recortes sem voltar ao contorno radial/circular.
    let count = if radius < 5.5 { 2 } else if radius < 14.0 { 4 } else { 8 };
    let axis = vec2(angle.cos(), angle.sin());
    let side = vec2(-axis.y, axis.x);
    let mut lobes = [(Vec2::ZERO, 0.0_f32); 12];

    for index in 0..count {
        let t = if count == 1 { 0.0 } else {
            index as f32 / (count - 1) as f32 - 0.5
        };
        // O eixo central faz curvas e desvios fortes, em vez de formar uma
        // cápsula simétrica. Cada núcleo também tem escala independente.
        let along = t * radius * (1.0 + (random01(seed.wrapping_add(97 + index as u32 * 29)) - 0.5) * 0.55);
        let lateral = (random01(seed.wrapping_add(101 + index as u32 * 17)) - 0.5)
            * radius * if radius >= 14.0 { 0.95 } else { 0.62 };
        let secondary = (random01(seed.wrapping_add(107 + index as u32 * 23)) - 0.5)
            * radius * 0.28;
        let offset = axis * (along + secondary) + side * lateral;
        let lobe_radius = radius * (0.22 + random01(seed.wrapping_add(103 + index as u32 * 19)) * 0.19);
        lobes[index] = (center + offset, lobe_radius);
    }

    // Braços em direções independentes, não apenas nas laterais do mesmo eixo.
    let branch_count = if radius < 5.5 { 0 } else if radius < 14.0 { 2 } else { 4 };
    for branch in 0..branch_count {
        let index = branch % count;
        let (base, _) = lobes[index];
        let branch_angle = random01(seed.wrapping_add(211 + branch as u32 * 13))
            * std::f32::consts::TAU;
        let branch_direction = vec2(branch_angle.cos(), branch_angle.sin());
        let distance = radius * (0.38 + random01(seed.wrapping_add(223 + branch as u32 * 11)) * 0.24);
        let branch_center = base + branch_direction * distance
            + side * (random01(seed.wrapping_add(227 + branch as u32 * 7)) - 0.5) * radius * 0.22;
        let branch_radius = radius * (0.19 + random01(seed.wrapping_add(229 + branch as u32 * 5)) * 0.13);
        lobes[count + branch] = (branch_center, branch_radius);
    }

    let local = point - center;
    let rotated = vec2(
        local.x * angle.cos() + local.y * angle.sin(),
        -local.x * angle.sin() + local.y * angle.cos(),
    );
    let warped = vec2(
        rotated.x + (value_noise(rotated.x * 0.24 + seed as f32 * 0.00013, rotated.y * 0.24) - 0.5) * radius * 0.16,
        rotated.y + (value_noise(rotated.x * 0.24, rotated.y * 0.24 + seed as f32 * 0.00017) - 0.5) * radius * 0.16,
    );
    let point = center + vec2(
        warped.x * angle.cos() - warped.y * angle.sin(),
        warped.x * angle.sin() + warped.y * angle.cos(),
    );

    for (lobe_center, lobe_radius) in lobes.iter().take(count + branch_count) {
        let dx = (point.x - lobe_center.x) / aspect;
        let dy = point.y - lobe_center.y;
        let edge = value_noise(
            point.x * settings.detail.max(0.01) * 1.8 + seed as f32 * 0.00019,
            point.y * settings.detail.max(0.01) * 1.8 - seed as f32 * 0.00023,
        );
        let irregular_radius = *lobe_radius * (0.82 + edge * 0.36);
        if dx * dx + dy * dy <= irregular_radius * irregular_radius {
            return true;
        }
    }
    false
}

// Impede que formações grandes se encostem. A prioridade baseada no hash
// torna o resultado estável independentemente da ordem de geração dos chunks.
fn formation_is_kept(tx: i32, ty: i32, radius: f32, seed: u32, settings: &GenerationSettings) -> bool {
    let (center, _, _, _, _) = formation_candidate(tx, ty, settings);
    for oy in -2..=2 {
        for ox in -2..=2 {
            if ox == 0 && oy == 0 { continue; }
            let nx = tx + ox;
            let ny = ty + oy;
            let (other_center, other_radius, _, _, other_seed) = formation_candidate(nx, ny, settings);
            let dx = center.x - other_center.x;
            let dy = center.y - other_center.y;
            let min_distance = radius + other_radius + 2.0;
            if dx * dx + dy * dy < min_distance * min_distance && other_seed < seed {
                return false;
            }
        }
    }
    true
}

fn is_rock_cell(gx: i32, gy: i32, settings: &GenerationSettings) -> bool {
    const SPAWN_CLEAR_RADIUS: f32 = 8.0;
    let nx = if gx > 0 { gx as f32 } else if gx < -1 { -(gx + 1) as f32 } else { 0.0 };
    let ny = if gy > 0 { gy as f32 } else if gy < -1 { -(gy + 1) as f32 } else { 0.0 };
    if nx * nx + ny * ny < SPAWN_CLEAR_RADIUS * SPAWN_CLEAR_RADIUS { return false; }

    let spacing = (1.0 / settings.broad.max(0.015) * 4.5).clamp(48.0, 84.0);
    let px = gx as f32 + 0.5;
    let py = gy as f32 + 0.5;
    let tx = (px / spacing).floor() as i32;
    let ty = (py / spacing).floor() as i32;

    for oy in -2..=2 {
        for ox in -2..=2 {
            let cx = tx + ox;
            let cy = ty + oy;
            let (center, radius, angle, aspect, seed) = formation_candidate(cx, cy, settings);
            // Pequenos grupos são deliberadamente menos frequentes para
            // evitar que o terreno fique coberto por pontos isolados.
            if radius < 5.5 && random01(seed.wrapping_add(307)) > 0.42 { continue; }
            if !formation_is_kept(cx, cy, radius, seed, settings) { continue; }

            if formation_contains(
                vec2(px, py),
                center,
                radius,
                angle,
                aspect,
                seed,
                settings,
            ) {
                return true;
            }
        }
    }
    false
}

fn generate_chunk(chunk_x: i32, chunk_y: i32, settings: &GenerationSettings) -> Chunk {
    let mut rocks = Vec::new();
    for ly in 0..CHUNK_CELLS {
        for lx in 0..CHUNK_CELLS {
            let gx = chunk_x * CHUNK_CELLS + lx;
            let gy = chunk_y * CHUNK_CELLS + ly;
            if !is_rock_cell(gx, gy, settings) { continue; }
            let seed = (gx as u32).wrapping_mul(73856093)
                ^ (gy as u32).wrapping_mul(19349663) ^ 0xBADA55;
            let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;
            rocks.push(Rock {
                position: vec2((gx as f32 + 0.5) * ROCK_GRID, (gy as f32 + 0.5) * ROCK_GRID),
                color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
            });
        }
    }
    let mesh = build_chunk_mesh(&rocks, chunk_x, chunk_y, settings);
    Chunk { rocks, mesh }
}

fn update_loaded_chunks(
    camera_center: Vec2,
    half_view_width: f32,
    half_view_height: f32,
    chunks: &mut HashMap<(i32, i32), Chunk>,
    settings: &GenerationSettings,
) {
    // Mantém somente os chunks que cobrem a área visível, sem margem extra.
    let min_x = ((camera_center.x - half_view_width) / CHUNK_SIZE).floor() as i32;
    let max_x = ((camera_center.x + half_view_width) / CHUNK_SIZE).floor() as i32;
    let min_y = ((camera_center.y - half_view_height) / CHUNK_SIZE).floor() as i32;
    let max_y = ((camera_center.y + half_view_height) / CHUNK_SIZE).floor() as i32;

    chunks.retain(|&(x, y), _| x >= min_x && x <= max_x && y >= min_y && y <= max_y);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            chunks.entry((x, y)).or_insert_with(|| generate_chunk(x, y, settings));
        }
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


enum MenuAction { None, Save, Reset }

fn draw_dev_menu(fields: &mut [String; 8], focused: &mut usize, page: &mut usize, status: &mut String) -> MenuAction {
    let sw = screen_width();
    let sh = screen_height();
    let (mx, my) = mouse_position();
    let clicked = is_mouse_button_pressed(MouseButton::Left);
    let sidebar_w = (sw * 0.24).clamp(210.0, 300.0);
    draw_rectangle(0.0, 0.0, sw, sh, Color::from_rgba(20, 23, 29, 255));
    draw_rectangle(0.0, 0.0, sidebar_w, sh, Color::from_rgba(30, 35, 44, 255));
    draw_text("MENU DE DESENVOLVEDOR", 28.0, 42.0, 23.0, WHITE);
    draw_text("FERRAMENTAS", 28.0, 94.0, 15.0, GRAY);

    for (i, label) in ["Formacoes de pedras", "Camera"].iter().enumerate() {
        let rect = Rect::new(12.0, 112.0 + i as f32 * 58.0, sidebar_w - 24.0, 48.0);
        let active = *page == i;
        let hover = rect.contains(vec2(mx, my));
        draw_rectangle(rect.x, rect.y, rect.w, rect.h,
            if active { Color::from_rgba(66, 83, 105, 255) }
            else if hover { Color::from_rgba(52, 61, 74, 255) }
            else { Color::from_rgba(38, 45, 56, 255) });
        draw_text(label, 27.0, rect.y + 30.0, 19.0, WHITE);
        if clicked && rect.contains(vec2(mx, my)) { *page = i; *focused = i * 4; }
    }

    let content_x = sidebar_w + 42.0;
    let (title, subtitle, labels, descriptions, offset) = if *page == 0 {
        ("Formacoes de pedras", "Altere os parametros e salve para regenerar o mundo.",
         ["broad", "detail", "ISLAND_THRESHOLD", "ROCK_HEIGHT"],
         ["Frequencia da estrutura principal das ilhas.", "Frequencia dos detalhes e irregularidades.",
          "Limite minimo de ruido para criar uma pedra (0 a 1).", "Altura vertical dos cubos."], 0usize)
    } else {
        ("Camera", "Configure a movimentacao e os limites de zoom.",
         ["Velocidade de movimento", "Zoom minimo", "Zoom maximo", "Avanco do zoom"],
         ["Velocidade de deslocamento da camera.", "Menor nivel de zoom permitido.",
          "Maior nivel de zoom permitido.", "Variacao do zoom a cada passo do scroll."], 4usize)
    };
    draw_text(title, content_x, 58.0, 30.0, WHITE);
    draw_text(subtitle, content_x, 88.0, 17.0, LIGHTGRAY);
    let input_x = content_x + 300.0;
    let input_w = (sw - input_x - 48.0).max(150.0);
    for i in 0..4 {
        let index = offset + i;
        let y = 145.0 + i as f32 * 105.0;
        draw_text(labels[i], content_x, y + 8.0, 21.0, WHITE);
        draw_text(descriptions[i], content_x, y + 32.0, 15.0, GRAY);
        let rect = Rect::new(input_x, y - 14.0, input_w, 48.0);
        let hover = rect.contains(vec2(mx, my));
        draw_rectangle(rect.x, rect.y, rect.w, rect.h,
            if *focused == index { Color::from_rgba(55, 76, 101, 255) }
            else if hover { Color::from_rgba(55, 61, 72, 255) }
            else { Color::from_rgba(39, 44, 54, 255) });
        draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.5,
            if *focused == index { SKYBLUE } else { GRAY });
        draw_text(&fields[index], rect.x + 12.0, rect.y + 31.0, 21.0, WHITE);
        if clicked && rect.contains(vec2(mx, my)) { *focused = index; }
    }
    for ch in std::iter::from_fn(get_char_pressed) {
        if ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '+' || ch == 'e' || ch == 'E' {
            fields[*focused].push(ch);
        }
    }
    if is_key_pressed(KeyCode::Backspace) { fields[*focused].pop(); }
    let button_y = sh - 92.0;
    let save_rect = Rect::new(content_x, button_y, 150.0, 48.0);
    let reset_rect = Rect::new(content_x + 166.0, button_y, 150.0, 48.0);
    draw_rectangle(save_rect.x, save_rect.y, save_rect.w, save_rect.h, Color::from_rgba(42, 125, 76, 255));
    draw_text("Salvar", save_rect.x + 48.0, save_rect.y + 31.0, 21.0, WHITE);
    draw_rectangle(reset_rect.x, reset_rect.y, reset_rect.w, reset_rect.h, Color::from_rgba(125, 75, 48, 255));
    draw_text("Desfazer", reset_rect.x + 30.0, reset_rect.y + 31.0, 21.0, WHITE);
    if !status.is_empty() { draw_text(status, content_x, sh - 25.0, 15.0, YELLOW); }
    if clicked && save_rect.contains(vec2(mx, my)) { return MenuAction::Save; }
    if clicked && reset_rect.contains(vec2(mx, my)) { return MenuAction::Reset; }
    MenuAction::None
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut camera_center = Vec2::ZERO;
    let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
    let mut settings = load_generation_settings();
    let mut camera_settings = load_camera_settings();
    let initial_distance = CAMERA_HEIGHT;
    let initial_half_height = initial_distance * (48.0_f32.to_radians() * 0.5).tan();
    let initial_half_width = initial_half_height * (screen_width() / screen_height());
    update_loaded_chunks(camera_center, initial_half_width, initial_half_height, &mut chunks, &settings);
    let mut zoom = 1.0_f32.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
    let mut target_zoom = zoom;
    let mut paused = false;
    let mut show_grid = false;
    let mut draft_fields = [
        settings.broad.to_string(),
        settings.detail.to_string(),
        settings.island_threshold.to_string(),
        settings.rock_height.to_string(),
        camera_settings.move_speed.to_string(),
        camera_settings.min_zoom.to_string(),
        camera_settings.max_zoom.to_string(),
        camera_settings.zoom_step.to_string(),
    ];
    let mut focused_field = 0usize;
    let mut selected_page = 0usize;
    let mut menu_status = String::new();

    loop {
        let delta = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::Escape) { paused = !paused; }
        if !paused && is_key_pressed(KeyCode::Tab) { show_grid = !show_grid; }

        let (_, wheel_y) = mouse_wheel();
        if !paused && wheel_y != 0.0 {
            // Cada movimento do scroll altera o zoom em um passo pequeno e previsível.
            let steps = wheel_y.clamp(-3.0, 3.0);
            target_zoom = (target_zoom + steps * camera_settings.zoom_step).clamp(camera_settings.min_zoom, camera_settings.max_zoom);
        }
        let zoom_blend = 1.0 - (-ZOOM_SMOOTHING * delta).exp();
        zoom += (target_zoom - zoom) * zoom_blend;

        let camera_distance = CAMERA_HEIGHT / zoom;
        let half_view_height = camera_distance * (48.0_f32.to_radians() * 0.5).tan();
        let half_view_width = half_view_height * (screen_width() / screen_height());
        update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &settings);
        if !paused {
            let mut direction = Vec2::ZERO;
            if is_key_down(KeyCode::W) { direction.y -= 1.0; }
            if is_key_down(KeyCode::S) { direction.y += 1.0; }
            if is_key_down(KeyCode::A) { direction.x -= 1.0; }
            if is_key_down(KeyCode::D) { direction.x += 1.0; }
            if direction.length_squared() > 0.0 {
                camera_center += direction.normalize() * camera_settings.move_speed * delta / zoom;
            }
        }

        let camera = Camera3D {
            position: vec3(camera_center.x, camera_distance, camera_center.y),
            target: vec3(camera_center.x, 0.0, camera_center.y),
            up: vec3(0.0, 0.0, -1.0),
            fovy: 48.0_f32.to_radians(),
            z_near: 1.0,
            z_far: camera_distance + 1000.0,
            ..Default::default()
        };

        set_camera(&camera);
        clear_background(Color::from_rgba(65, 125, 65, 255));
        draw_plane(
            vec3(camera_center.x, -1.0, camera_center.y),
            vec2(40000.0, 40000.0),
            None,
            Color::from_rgba(65, 125, 65, 255),
        );
        // Culling pelo retângulo visível da câmera, não por distância ao jogador.
        // Como a câmera olha verticalmente para baixo, os limites no chão são
        // derivados do FOV, da altura da câmera e da proporção da janela.
        let view_left = camera_center.x - half_view_width;
        let view_right = camera_center.x + half_view_width;
        let view_top = camera_center.y - half_view_height;
        let view_bottom = camera_center.y + half_view_height;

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
            let min_x = (camera_center.x / ROCK_GRID).floor() * ROCK_GRID - ROCK_GRID * 20.0;
            let max_x = min_x + ROCK_GRID * 40.0;
            let min_y = (camera_center.y / ROCK_GRID).floor() * ROCK_GRID - ROCK_GRID * 20.0;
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

        set_default_camera();
        if paused {
            let action = draw_dev_menu(&mut draft_fields, &mut focused_field, &mut selected_page, &mut menu_status);
            match action {
                MenuAction::Save => {
                    let offset = selected_page * 4;
                    let parsed: Option<[f32; 4]> = (|| Some([
                        draft_fields[offset].parse().ok()?,
                        draft_fields[offset + 1].parse().ok()?,
                        draft_fields[offset + 2].parse().ok()?,
                        draft_fields[offset + 3].parse().ok()?,
                    ]))();
                    if let Some(v) = parsed {
                        if !v.iter().all(|x| x.is_finite()) {
                            menu_status = "Todos os campos precisam conter numeros validos.".to_owned();
                        } else if selected_page == 0 {
                            if v[0] > 0.0 && v[1] > 0.0 && (0.0..=1.0).contains(&v[2]) && v[3] > 0.0 && v[3] <= 10000.0 {
                                let updated = GenerationSettings { broad:v[0], detail:v[1], island_threshold:v[2], rock_height:v[3] };
                                match save_settings(&updated, &camera_settings) {
                                    Ok(()) => {
                                        settings = updated;
                                        chunks.clear();
                                        update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &settings);
                                        menu_status = "Parametros das formacoes salvos; mundo regenerado.".to_owned();
                                    }
                                    Err(e) => menu_status = format!("Nao foi possivel salvar: {}", e),
                                }
                            } else { menu_status = "Frequencias > 0, threshold entre 0 e 1 e altura entre 0 e 10000.".to_owned(); }
                        } else if v[0] > 0.0 && v[0] <= 10000.0 && v[1] > 0.0 && v[1] <= 10.0
                            && v[2] > v[1] && v[2] <= 10.0 && v[3] > 0.0 && v[3] <= 10.0 {
                            let updated = CameraSettings { move_speed:v[0], min_zoom:v[1], max_zoom:v[2], zoom_step:v[3] };
                            match save_settings(&settings, &updated) {
                                Ok(()) => {
                                    camera_settings = updated;
                                    zoom = zoom.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
                                    target_zoom = target_zoom.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
                                    menu_status = "Configuracoes da camera salvas.".to_owned();
                                }
                                Err(e) => menu_status = format!("Nao foi possivel salvar: {}", e),
                            }
                        } else { menu_status = "Velocidade > 0; zoom minimo > 0; maximo > minimo; avanco > 0. Limite de zoom: 10.".to_owned(); }
                    } else { menu_status = "Preencha os quatro campos com numeros validos.".to_owned(); }
                }
                MenuAction::Reset => {
                    if selected_page == 0 {
                        let defaults = GenerationSettings::default();
                        match save_settings(&defaults, &camera_settings) {
                            Ok(()) => {
                                settings = defaults;
                                draft_fields[0] = settings.broad.to_string();
                                draft_fields[1] = settings.detail.to_string();
                                draft_fields[2] = settings.island_threshold.to_string();
                                draft_fields[3] = settings.rock_height.to_string();
                                chunks.clear();
                                update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &settings);
                                menu_status = "Valores padrao das formacoes restaurados.".to_owned();
                            }
                            Err(e) => menu_status = format!("Nao foi possivel restaurar: {}", e),
                        }
                    } else {
                        let defaults = CameraSettings::default();
                        match save_settings(&settings, &defaults) {
                            Ok(()) => {
                                camera_settings = defaults;
                                draft_fields[4] = camera_settings.move_speed.to_string();
                                draft_fields[5] = camera_settings.min_zoom.to_string();
                                draft_fields[6] = camera_settings.max_zoom.to_string();
                                draft_fields[7] = camera_settings.zoom_step.to_string();
                                zoom = zoom.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
                                target_zoom = target_zoom.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
                                menu_status = "Valores padrao da camera restaurados.".to_owned();
                            }
                            Err(e) => menu_status = format!("Nao foi possivel restaurar: {}", e),
                        }
                    }
                }
                MenuAction::None => {}
            }
        }
        next_frame().await;
    }
}
