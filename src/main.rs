use macroquad::prelude::*;
mod biomes;
use biomes::{sample_biome_weights, set_biome_size, set_scattered_stone_density, set_tree_density, set_biome_stone_density, biome_stone_density, set_biome_tree_density, biome_tree_density, Biome};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{mpsc, Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}};
use std::time::{Duration, Instant};

static VISUALIZE_BIOMES: AtomicBool = AtomicBool::new(false);
static VISUALIZE_NATURAL_ELEMENTS: AtomicBool = AtomicBool::new(true);

#[cfg(target_os = "windows")]
mod gpu_usage {
    use std::ffi::c_void;
    use std::mem::size_of;

    type PdhStatus = u32;
    type PdhQuery = *mut c_void;
    type PdhCounter = *mut c_void;

    #[repr(C)]
    union CounterValueUnion {
        long_value: i32,
        large_value: i64,
        double_value: f64,
        ansi_string_value: *mut i8,
        wide_string_value: *mut u16,
    }

    #[repr(C)]
    struct CounterValue {
        status: u32,
        value: CounterValueUnion,
    }

    #[repr(C)]
    struct CounterValueItemW {
        name: *mut u16,
        value: CounterValue,
    }

    #[link(name = "Pdh")]
    extern "system" {
        fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut PdhQuery) -> PdhStatus;
        fn PdhAddEnglishCounterW(query: PdhQuery, path: *const u16, user_data: usize, counter: *mut PdhCounter) -> PdhStatus;
        fn PdhCollectQueryData(query: PdhQuery) -> PdhStatus;
        fn PdhGetFormattedCounterArrayW(
            counter: PdhCounter,
            format: u32,
            buffer_size: *mut u32,
            item_count: *mut u32,
            items: *mut CounterValueItemW,
        ) -> PdhStatus;
        fn PdhCloseQuery(query: PdhQuery) -> PdhStatus;
    }

    const ERROR_SUCCESS: u32 = 0;
    const PDH_MORE_DATA: u32 = 0x800007D2;
    const PDH_FMT_DOUBLE: u32 = 0x00000200;

    pub struct GpuUsageCounter {
        query: PdhQuery,
        counter: PdhCounter,
    }

    impl GpuUsageCounter {
        pub fn new() -> Option<Self> {
            let mut query = std::ptr::null_mut();
            let mut counter = std::ptr::null_mut();
            let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage"
                .encode_utf16().chain(std::iter::once(0)).collect();

            unsafe {
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != ERROR_SUCCESS {
                    return None;
                }
                if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != ERROR_SUCCESS {
                    PdhCloseQuery(query);
                    return None;
                }
                // A primeira coleta inicializa os valores do contador.
                PdhCollectQueryData(query);
            }

            Some(Self { query, counter })
        }

        pub fn refresh(&mut self) -> Option<f32> {
            unsafe {
                if PdhCollectQueryData(self.query) != ERROR_SUCCESS {
                    return None;
                }

                let mut buffer_bytes = 0_u32;
                let mut item_count = 0_u32;
                let first = PdhGetFormattedCounterArrayW(
                    self.counter, PDH_FMT_DOUBLE, &mut buffer_bytes, &mut item_count,
                    std::ptr::null_mut(),
                );
                if first != PDH_MORE_DATA || buffer_bytes == 0 {
                    return None;
                }

                // Vec<usize> garante alinhamento adequado para as estruturas PDH.
                let words = (buffer_bytes as usize + size_of::<usize>() - 1) / size_of::<usize>();
                let mut buffer = vec![0_usize; words];
                let result = PdhGetFormattedCounterArrayW(
                    self.counter, PDH_FMT_DOUBLE, &mut buffer_bytes, &mut item_count,
                    buffer.as_mut_ptr().cast::<CounterValueItemW>(),
                );
                if result != ERROR_SUCCESS {
                    return None;
                }

                let items = std::slice::from_raw_parts(
                    buffer.as_ptr().cast::<CounterValueItemW>(), item_count as usize,
                );
                let current_pid = std::process::id();
                let mut total = 0.0_f64;
                let mut found = false;

                for item in items {
                    if item.name.is_null() || item.value.status > 1 {
                        continue;
                    }
                    let name = String::from_utf16_lossy({
                        let mut length = 0;
                        while *item.name.add(length) != 0 { length += 1; }
                        std::slice::from_raw_parts(item.name, length)
                    });
                    let belongs_to_process = name.split("pid_").nth(1)
                        .and_then(|tail| tail.split('_').next())
                        .and_then(|value| value.parse::<u32>().ok())
                        == Some(current_pid);
                    let is_3d_engine = name.to_ascii_lowercase().contains("engtype_3d");
                    if belongs_to_process && is_3d_engine {
                        total += item.value.value.double_value.max(0.0);
                        found = true;
                    }
                }

                if found { Some(total.min(100.0) as f32) } else { Some(0.0) }
            }
        }
    }

    impl Drop for GpuUsageCounter {
        fn drop(&mut self) {
            unsafe { PdhCloseQuery(self.query); }
        }
    }
}

#[cfg(target_os = "windows")]
use gpu_usage::GpuUsageCounter;

#[cfg(not(target_os = "windows"))]
struct GpuUsageCounter;

#[cfg(not(target_os = "windows"))]
impl GpuUsageCounter {
    fn new() -> Option<Self> { None }
    fn refresh(&mut self) -> Option<f32> { None }
}


const DEFAULT_CAMERA_MOVE_SPEED: f32 = 1024.0;
const DEFAULT_MIN_ZOOM: f32 = 0.05;
const DEFAULT_MAX_ZOOM: f32 = 1.0;
const DEFAULT_ZOOM_STEP: f32 = 0.10;
const ZOOM_SMOOTHING: f32 = 7.0;
const CHUNK_CELLS: i32 = 16;
const CHUNK_SIZE: f32 = ROCK_GRID * CHUNK_CELLS as f32;
const ROCK_GRID: f32 = 32.0;
const WATER_SURFACE_HEIGHT: f32 = 1.0;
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
    mountain_size: f32,
    mountain_spacing: f32,
    small_group_frequency: f32,
    irregularity: f32,
    regional_concentration: f32,
    warp_amount: f32,
    region_scale: f32,
    broad_weight: f32,
    medium_weight: f32,
    detail_weight: f32,
    cellular_neighbors: f32,
    large_group_frequency: f32,
    medium_group_frequency: f32,
    fill_mountain_holes: bool,
}

#[derive(Clone, Copy)]
struct BiomeFormationSettings {
    mountain_occupancy: f32,
    large_group_frequency: f32,
    medium_group_frequency: f32,
    small_group_frequency: f32,
    large_mountain_size: f32,
    medium_mountain_size: f32,
    small_mountain_size: f32,
    mountain_spacing: f32,
    irregularity: f32,
    regional_concentration: f32,
    detail: f32,
    fill_mountain_holes: bool,
}

impl BiomeFormationSettings {
    fn from_generation(settings: &GenerationSettings) -> Self {
        Self {
            mountain_occupancy: 35.0,
            large_group_frequency: 30.0,
            medium_group_frequency: 30.0,
            small_group_frequency: 40.0,
            large_mountain_size: settings.mountain_size * 2.0,
            medium_mountain_size: settings.mountain_size,
            small_mountain_size: settings.mountain_size * 0.5,
            mountain_spacing: settings.mountain_spacing,
            irregularity: settings.irregularity,
            regional_concentration: settings.regional_concentration,
            detail: settings.detail,
            fill_mountain_holes: settings.fill_mountain_holes,
        }
    }
}

fn blend_biome_formations(
    weights: biomes::BiomeWeights,
    formations: &[BiomeFormationSettings; 5],
) -> BiomeFormationSettings {
    let w = weights.as_array();
    let blend = |field: fn(&BiomeFormationSettings) -> f32| {
        formations.iter().zip(w.iter()).map(|(settings, weight)| field(settings) * weight).sum()
    };
    let fill_weight: f32 = formations.iter().zip(w.iter())
        .filter(|(settings, _)| settings.fill_mountain_holes)
        .map(|(_, weight)| *weight).sum();
    BiomeFormationSettings {
        mountain_occupancy: blend(|v| v.mountain_occupancy),
        large_group_frequency: blend(|v| v.large_group_frequency),
        medium_group_frequency: blend(|v| v.medium_group_frequency),
        small_group_frequency: blend(|v| v.small_group_frequency),
        large_mountain_size: blend(|v| v.large_mountain_size),
        medium_mountain_size: blend(|v| v.medium_mountain_size),
        small_mountain_size: blend(|v| v.small_mountain_size),
        mountain_spacing: blend(|v| v.mountain_spacing),
        irregularity: blend(|v| v.irregularity),
        regional_concentration: blend(|v| v.regional_concentration),
        detail: blend(|v| v.detail),
        fill_mountain_holes: fill_weight >= 0.5,
    }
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

const DEVELOPER_SETTINGS_FILE: &str = "developer_settings.cfg";

// Cada categoria do menu do desenvolvedor fica em uma seção do mesmo arquivo.
fn read_settings_section(section: &str) -> std::io::Result<String> {
    let contents = std::fs::read_to_string(DEVELOPER_SETTINGS_FILE)?;
    let mut inside_section = false;
    let mut result = String::new();
    for line in contents.lines() {
        if line.starts_with('[') && line.ends_with(']') {
            if inside_section { break; }
            inside_section = &line[1..line.len() - 1] == section;
        } else if inside_section {
            result.push_str(line);
            result.push('\n');
        }
    }
    if inside_section { Ok(result) } else {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, "Secao de configuracoes ausente"))
    }
}

fn write_settings_section(section: &str, section_contents: &str) -> std::io::Result<()> {
    let existing = std::fs::read_to_string(DEVELOPER_SETTINGS_FILE).unwrap_or_default();
    let mut output = String::new();
    let mut found = false;
    let mut replacing = false;

    for line in existing.lines() {
        if line.starts_with('[') && line.ends_with(']') {
            replacing = false;
            if &line[1..line.len() - 1] == section {
                if !found {
                    output.push_str(&format!("[{section}]\n"));
                    output.push_str(section_contents.trim_end());
                    output.push('\n');
                    found = true;
                }
                replacing = true;
                continue;
            }
        }
        if !replacing {
            output.push_str(line);
            output.push('\n');
        }
    }

    if !found {
        if !output.is_empty() && !output.ends_with("\n\n") { output.push('\n'); }
        output.push_str(&format!("[{section}]\n"));
        output.push_str(section_contents.trim_end());
        output.push('\n');
    }

    std::fs::write(DEVELOPER_SETTINGS_FILE, output)
}

// Migra arquivos antigos sem sobrescrever valores já existentes no arquivo unificado.
fn migrate_legacy_settings() -> std::io::Result<()> {
    const LEGACY_FILES: [(&str, &str); 8] = [
        ("generation_settings.cfg", "generation"),
        ("water_settings.cfg", "water"),
        ("biome_settings.cfg", "biomes"),
        ("stone_density.cfg", "legacy_stone_density"),
        ("tree_density.cfg", "legacy_tree_density"),
        ("biome_natural_density.cfg", "biome_natural_density"),
        ("biome_rock_settings.cfg", "biome_rock"),
        ("biome_formation_settings.cfg", "biome_formations"),
    ];

    for (legacy_file, section) in LEGACY_FILES {
        if let Ok(legacy_contents) = std::fs::read_to_string(legacy_file) {
            if read_settings_section(section).is_err() {
                write_settings_section(section, &legacy_contents)?;
            }
            std::fs::remove_file(legacy_file)?;
        }
    }
    Ok(())
}

fn load_camera_settings() -> CameraSettings {
    let Ok(contents) = read_settings_section("generation") else {
        return CameraSettings::default();
    };
    let values: Vec<f32> = contents.lines().filter_map(|line| line.trim().parse().ok()).collect();
    if values.len() >= 8
        && values[4].is_finite() && values[4] > 0.0
        && values[5].is_finite() && values[5] > 0.0
        && values[6].is_finite() && values[6] > values[5]
        && values[7].is_finite() && values[7] > 0.0
    {
        CameraSettings { move_speed: values[4], min_zoom: values[5], max_zoom: values[6], zoom_step: values[7] }
    } else { CameraSettings::default() }
}


impl Default for GenerationSettings {
    fn default() -> Self {
        Self {
            broad: 0.02,
            detail: 0.1,
            island_threshold: 0.7,
            rock_height: DEFAULT_ROCK_HEIGHT,
            mountain_size: 1.0,
            mountain_spacing: 0.5,
            small_group_frequency: 0.35,
            irregularity: 1.0,
            regional_concentration: 0.34,
            warp_amount: 20.0, region_scale: 0.0024,
            broad_weight: 0.55, medium_weight: 0.3, detail_weight: 0.15,
            cellular_neighbors: 5.0,
            large_group_frequency: 1.0,
            medium_group_frequency: 1.0,
            fill_mountain_holes: true,
        }
    }
}

fn load_generation_settings() -> GenerationSettings {
    let Ok(contents) = read_settings_section("generation") else {
        return GenerationSettings::default();
    };
    let values: Vec<f32> = contents.lines().filter_map(|line| line.trim().parse().ok()).collect();
    if values.len() < 4 || !values.iter().take(4).all(|v| v.is_finite())
        || values[0] <= 0.0 || values[1] <= 0.0
        || !(0.0..=1.0).contains(&values[2]) || values[3] <= 0.0
    {
        return GenerationSettings::default();
    }
    let d = GenerationSettings::default();
    let read = |i: usize, fallback: f32| values.get(i).copied().filter(|v| v.is_finite()).unwrap_or(fallback);
    let v = [read(8,d.mountain_size),read(9,d.mountain_spacing),read(10,d.small_group_frequency),
        read(11,d.irregularity),read(12,d.regional_concentration),read(13,d.warp_amount),
        read(14,d.region_scale),read(15,d.broad_weight),read(16,d.medium_weight),
        read(17,d.detail_weight),read(18,d.cellular_neighbors),
        read(19,d.large_group_frequency),read(20,d.medium_group_frequency),read(21,if d.fill_mountain_holes {1.0} else {0.0})];
    GenerationSettings {
        broad:values[0],detail:values[1],island_threshold:values[2],rock_height:values[3],
        mountain_size:if v[0]>0.0 {v[0]} else {d.mountain_size},
        mountain_spacing:if v[1]>0.0 {v[1]} else {d.mountain_spacing},
        small_group_frequency:if (0.0..=1.0).contains(&v[2]) {v[2]} else {d.small_group_frequency},
        irregularity:v[3],
        regional_concentration:if (0.0..=1.0).contains(&v[4]) {v[4]} else {d.regional_concentration},
        warp_amount:v[5],
        region_scale:if v[6]>0.0 {v[6]} else {d.region_scale},
        broad_weight:v[7],medium_weight:v[8],detail_weight:v[9],cellular_neighbors:v[10],
        large_group_frequency:if (0.0..=3.0).contains(&v[11]) {v[11]} else {d.large_group_frequency},
        medium_group_frequency:if (0.0..=3.0).contains(&v[12]) {v[12]} else {d.medium_group_frequency},
        fill_mountain_holes:v[13] >= 0.5,
    }
}

fn save_settings(settings: &GenerationSettings, camera: &CameraSettings) -> std::io::Result<()> {
    write_settings_section("generation", &format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
        settings.broad, settings.detail, settings.island_threshold, settings.rock_height,
        camera.move_speed, camera.min_zoom, camera.max_zoom, camera.zoom_step,
        settings.mountain_size, settings.mountain_spacing, settings.small_group_frequency,
        settings.irregularity, settings.regional_concentration, settings.warp_amount, settings.region_scale,
        settings.broad_weight, settings.medium_weight, settings.detail_weight, settings.cellular_neighbors,
        settings.large_group_frequency, settings.medium_group_frequency, if settings.fill_mountain_holes {1.0} else {0.0}))
}
const CAMERA_HEIGHT: f32 = 2048.0;


struct Rock {
    position: Vec2,
    color: Color,
}

struct Chunk {
    // O chão é independente das formações rochosas e recebe as cores dos biomas.
    ground_mesh: Mesh,
    // Uma malha por nível de detalhe: terreno elevado e água compartilham o mesmo draw call.
    mesh: Mesh,
    medium_mesh: Mesh,
    far_mesh: Mesh,
    last_visible: Instant,
}

struct CpuMesh {
    vertices: Vec<Vertex>,
    indices: Vec<u16>,
}

impl CpuMesh {
    fn into_mesh(self) -> Mesh {
        Mesh { vertices: self.vertices, indices: self.indices, texture: None }
    }

    fn append(&mut self, other: CpuMesh) {
        let base = u16::try_from(self.vertices.len())
            .expect("Malha combinada excedeu o limite de índices u16");
        assert!(
            other.indices.iter().all(|index| index.checked_add(base).is_some()),
            "Malha combinada excedeu o limite de índices u16"
        );
        self.vertices.reserve(other.vertices.len());
        self.indices.reserve(other.indices.len());
        self.vertices.extend(other.vertices);
        self.indices.extend(other.indices.into_iter().map(|index| index + base));
    }
}

struct ChunkData {
    ground_mesh: CpuMesh,
    mesh: CpuMesh,
    water_mesh: CpuMesh,
    medium_mesh: CpuMesh,
    medium_water_mesh: CpuMesh,
    far_mesh: CpuMesh,
    far_water_mesh: CpuMesh,
}

struct ChunkGenerationTask {
    x: i32,
    y: i32,
    epoch: u64,
    settings: GenerationSettings,
    water_settings: [WaterSettings; 5],
    biome_formations: [BiomeFormationSettings; 5],
}

struct GeneratedChunk {
    x: i32,
    y: i32,
    epoch: u64,
    data: ChunkData,
}

impl ChunkData {
    fn into_chunk(self) -> Chunk {
        let mut near_mesh = self.mesh;
        near_mesh.append(self.water_mesh);
        let mut medium_mesh = self.medium_mesh;
        medium_mesh.append(self.medium_water_mesh);
        let mut far_mesh = self.far_mesh;
        far_mesh.append(self.far_water_mesh);

        Chunk {
            ground_mesh: self.ground_mesh.into_mesh(),
            mesh: near_mesh.into_mesh(),
            medium_mesh: medium_mesh.into_mesh(),
            far_mesh: far_mesh.into_mesh(),
            last_visible: Instant::now(),
        }
    }
}

fn add_quad(mesh: &mut CpuMesh, corners: [Vec3; 4], color: Color) {
    add_colored_quad(mesh, corners, [color; 4]);
}

// Adiciona um bloco fechado, usado na construção das árvores cúbicas.
fn add_box(mesh: &mut CpuMesh, x: f32, z: f32, y: f32, width: f32, depth: f32, height: f32, color: Color) {
    let x0 = x - width * 0.5;
    let x1 = x + width * 0.5;
    let z0 = z - depth * 0.5;
    let z1 = z + depth * 0.5;
    let y0 = y;
    let y1 = y + height;
    add_quad(mesh, [vec3(x0,y1,z0),vec3(x0,y1,z1),vec3(x1,y1,z1),vec3(x1,y1,z0)], color);
    add_quad(mesh, [vec3(x0,y0,z1),vec3(x0,y1,z1),vec3(x1,y1,z1),vec3(x1,y0,z1)], color);
    add_quad(mesh, [vec3(x1,y0,z0),vec3(x1,y1,z0),vec3(x0,y1,z0),vec3(x0,y0,z0)], color);
    add_quad(mesh, [vec3(x0,y0,z0),vec3(x0,y1,z0),vec3(x0,y1,z1),vec3(x0,y0,z1)], color);
    add_quad(mesh, [vec3(x1,y0,z1),vec3(x1,y1,z1),vec3(x1,y1,z0),vec3(x1,y0,z0)], color);
    add_quad(mesh, [vec3(x0,y0,z0),vec3(x0,y0,z1),vec3(x1,y0,z1),vec3(x1,y0,z0)], color);
}

// Árvores são compostas por tronco e três copas em blocos, no mesmo estilo
// geométrico do terreno. O LOD distante usa uma copa única para reduzir faces.
fn build_tree_mesh(trees: &[(f32, f32, f32)], lod: u8) -> CpuMesh {
    let mut mesh = CpuMesh {
        vertices: Vec::with_capacity(trees.len() * if lod == 0 { 120 } else { 36 }),
        indices: Vec::with_capacity(trees.len() * if lod == 0 { 180 } else { 54 }),
    };
    for &(x, z, scale) in trees {
        let trunk = Color::from_rgba(104, 72, 43, 255);
        let foliage = Color::from_rgba(43, 112, 48, 255);
        if lod == 0 {
            add_box(&mut mesh, x, z, 0.0, 7.0*scale, 7.0*scale, 31.0*scale, trunk);
            add_box(&mut mesh, x, z, 20.0*scale, 34.0*scale, 34.0*scale, 22.0*scale, foliage);
            add_box(&mut mesh, x, z, 37.0*scale, 27.0*scale, 27.0*scale, 22.0*scale, foliage);
            add_box(&mut mesh, x, z, 54.0*scale, 18.0*scale, 18.0*scale, 19.0*scale, foliage);
        } else {
            add_box(&mut mesh, x, z, 0.0, 6.0*scale, 6.0*scale, 27.0*scale, trunk);
            add_box(&mut mesh, x, z, 22.0*scale, 30.0*scale, 30.0*scale, 42.0*scale, foliage);
        }
    }
    mesh
}

fn add_colored_quad(mesh: &mut CpuMesh, corners: [Vec3; 4], colors: [Color; 4]) {
    let base = mesh.vertices.len() as u16;
    let edge_a = corners[1] - corners[0];
    let edge_b = corners[2] - corners[0];
    let face_normal = edge_a.cross(edge_b).normalize_or_zero();
    for (position, color) in corners.into_iter().zip(colors) {
        mesh.vertices.push(Vertex { position, uv: Vec2::ZERO, color: color.into(), normal: face_normal.extend(0.0) });
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

// Chão contínuo em uma grade compartilhada. Cada vértice calcula a cor
// uma única vez, em vez de recalcular os quatro cantos de cada quad.
fn build_ground_mesh(chunk_x: i32, chunk_y: i32) -> CpuMesh {
    let visualize_biomes = VISUALIZE_BIOMES.load(Ordering::Relaxed);
    const SUBDIVISIONS: usize = 8;
    const ROW_WIDTH: usize = SUBDIVISIONS + 1;
    let vertex_count = ROW_WIDTH * ROW_WIDTH;
    let quad_count = SUBDIVISIONS * SUBDIVISIONS;
    let mut mesh = CpuMesh {
        vertices: Vec::with_capacity(vertex_count),
        indices: Vec::with_capacity(quad_count * 6),
    };

    let cell_size = CHUNK_SIZE / SUBDIVISIONS as f32;
    let left = chunk_x as f32 * CHUNK_SIZE;
    let top = chunk_y as f32 * CHUNK_SIZE;

    // A grade reduz o custo de amostragem dos biomas para 81 pontos por chunk.
    // A escala dos biomas é ampla, então a interpolação mantém transições suaves.
    for y in 0..=SUBDIVISIONS {
        for x in 0..=SUBDIVISIONS {
            let world_x = left + x as f32 * cell_size;
            let world_z = top + y as f32 * cell_size;
            let color = biome_ground_color(world_x, world_z, 96, visualize_biomes);
            mesh.vertices.push(Vertex {
                position: vec3(world_x, -1.0, world_z),
                uv: Vec2::ZERO,
                color: color.into(),
                normal: vec4(0.0, 1.0, 0.0, 0.0),
            });
        }
    }

    // Mantém a mesma orientação dos triângulos da malha anterior.
    for y in 0..SUBDIVISIONS {
        for x in 0..SUBDIVISIONS {
            let top_left = (y * ROW_WIDTH + x) as u16;
            let bottom_left = top_left + ROW_WIDTH as u16;
            let bottom_right = bottom_left + 1;
            let top_right = top_left + 1;
            mesh.indices.extend_from_slice(&[
                top_left, bottom_left, bottom_right,
                top_left, bottom_right, top_right,
            ]);
        }
    }

    mesh
}

fn same_color(a: Color, b: Color) -> bool {
    a.r == b.r && a.g == b.g && a.b == b.b && a.a == b.a
}

// Greedy meshing por células: combina superfícies superiores adjacentes
// somente quando possuem a mesma cor. As bordas individuais são preservadas.
fn build_chunk_mesh(
    rocks: &[Rock],
    chunk_x: i32,
    chunk_y: i32,
    settings: &GenerationSettings,
    rock_mask: &[bool],
) -> CpuMesh {
    const MASK_WIDTH: usize = (CHUNK_CELLS + 2) as usize;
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
    let mut mesh = CpuMesh {
        vertices: Vec::with_capacity(rocks.len() * 18),
        indices: Vec::with_capacity(rocks.len() * 27),
    };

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
            add_quad(&mut mesh, [
                vec3(x0, settings.rock_height, z0), vec3(x0, settings.rock_height, z1),
                vec3(x1, settings.rock_height, z1), vec3(x1, settings.rock_height, z0),
            ], color);
        }
    }

    // Coleta as faces laterais expostas e combina segmentos consecutivos
    // coplanares com a mesma cor em um único retângulo.
    // A máscara inclui uma borda de uma célula ao redor do chunk.
    let mut side_faces: Vec<(u8, i32, i32, Color)> = Vec::with_capacity(rocks.len() * 2);
    for rock in rocks {
        let gx = (rock.position.x / ROCK_GRID).floor() as i32;
        let gy = (rock.position.y / ROCK_GRID).floor() as i32;
        let lx = gx - chunk_x * CHUNK_CELLS + 1;
        let ly = gy - chunk_y * CHUNK_CELLS + 1;
        let side = Color::new(rock.color.r * 0.62, rock.color.g * 0.62, rock.color.b * 0.62, rock.color.a);

        if !rock_mask[ly as usize * MASK_WIDTH + (lx - 1) as usize] {
            side_faces.push((0, gx, gy, side));
        }
        if !rock_mask[ly as usize * MASK_WIDTH + (lx + 1) as usize] {
            side_faces.push((1, gx + 1, gy, side));
        }
        if !rock_mask[(ly - 1) as usize * MASK_WIDTH + lx as usize] {
            side_faces.push((2, gy, gx, side));
        }
        if !rock_mask[(ly + 1) as usize * MASK_WIDTH + lx as usize] {
            side_faces.push((3, gy + 1, gx, side));
        }
    }

    side_faces.sort_unstable_by_key(|(orientation, plane, segment, _)| (*orientation, *plane, *segment));
    let mut face_index = 0;
    while face_index < side_faces.len() {
        let (orientation, plane, first_segment, color) = side_faces[face_index];
        let mut end_segment = first_segment + 1;
        face_index += 1;

        while face_index < side_faces.len() {
            let (next_orientation, next_plane, next_segment, next_color) = side_faces[face_index];
            if next_orientation != orientation || next_plane != plane
                || next_segment != end_segment || !same_color(next_color, color) {
                break;
            }
            end_segment += 1;
            face_index += 1;
        }

        let p = plane as f32 * ROCK_GRID;
        let a = first_segment as f32 * ROCK_GRID;
        let b = end_segment as f32 * ROCK_GRID;
        let bottom = 0.0;
        let top = settings.rock_height;
        let quad = match orientation {
            0 => [vec3(p,bottom,a), vec3(p,bottom,b), vec3(p,top,b), vec3(p,top,a)],
            1 => [vec3(p,bottom,b), vec3(p,bottom,a), vec3(p,top,a), vec3(p,top,b)],
            2 => [vec3(b,bottom,p), vec3(a,bottom,p), vec3(a,top,p), vec3(b,top,p)],
            _ => [vec3(a,bottom,p), vec3(b,bottom,p), vec3(b,top,p), vec3(a,top,p)],
        };
        add_quad(&mut mesh, quad, color);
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

// Mistura as cores-base pelos pesos dos biomas usando coordenadas globais.
// A variação de luminosidade mantém a textura visual que o terreno já possuía.
fn biome_ground_color(world_x: f32, world_y: f32, shade: u8, visualize_biomes: bool) -> Color {
    let weights = sample_biome_weights(world_x, world_y);
    let palettes = if visualize_biomes {
        [
            (Biome::Plains, Color::from_rgba(25, 220, 65, 255)),
            (Biome::Mountainous, Color::from_rgba(255, 220, 0, 255)),
            (Biome::Woodland, Color::from_rgba(240, 35, 35, 255)),
            (Biome::Stonefield, Color::from_rgba(25, 105, 255, 255)),
            (Biome::Swamp, Color::from_rgba(185, 45, 230, 255)),
        ]
    } else {
        [
            (Biome::Plains, Color::from_rgba(78, 137, 67, 255)),
            (Biome::Mountainous, Color::from_rgba(65, 112, 59, 255)),
            (Biome::Woodland, Color::from_rgba(72, 133, 61, 255)),
            (Biome::Stonefield, Color::from_rgba(151, 143, 83, 255)),
            (Biome::Swamp, Color::from_rgba(48, 91, 54, 255)),
        ]
    };

    let mut red = 0.0;
    let mut green = 0.0;
    let mut blue = 0.0;
    for (biome, color) in palettes {
        let weight = weights.get(biome);
        red += color.r * weight;
        green += color.g * weight;
        blue += color.b * weight;
    }

    let brightness = (shade as f32 / 96.0).clamp(0.82, 1.18);
    Color::new(
        (red * brightness).clamp(0.0, 1.0),
        (green * brightness).clamp(0.0, 1.0),
        (blue * brightness).clamp(0.0, 1.0),
        1.0,
    )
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

// Aproxima o quantil da distribuição normal padrão (algoritmo de Acklam).
// Converte percentuais em limiares compatíveis com value_noise, cuja
// distribuição se concentra em torno de 0.5 em vez de ser uniforme.
fn normal_quantile(p: f32) -> f32 {
    let p = p.clamp(0.001, 0.999);
    let a = [-39.696830f32, 220.9461, -275.9285, 138.35775, -30.664799, 2.5066283];
    let b = [-54.476097f32, 161.58583, -155.69897, 66.80131, -13.280682];
    let c = [-0.007784894f32, -0.32239646, -2.4007583, -2.5497324, 4.3746643, 2.938164];
    let d = [0.007784696f32, 0.32246712, 2.4451342, 3.7544086];
    let low = 0.02425f32;
    let high = 1.0 - low;
    if p < low {
        let q = (-2.0 * p.ln()).sqrt();
        (((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5])
            / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0)
    } else if p > high {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5])
            / ((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0)
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q
            / (((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1.0)
    }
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

// Campo-base multiescala: as massas rochosas emergem do terreno,
// em vez de serem posicionadas como montanhas individuais.
// Gera formações como agrupamentos inteiros posicionados numa malha global
// determinística. A categoria é sorteada uma vez por agrupamento, nunca por célula.
fn mountain_group_seed(gx: i32, gy: i32) -> u32 {
    (gx as u32).wrapping_mul(0x9E3779B9)
        ^ (gy as u32).wrapping_mul(0x85EBCA6B)
        ^ 0x6D2B79F5
}

fn base_rock_cell(gx: i32, gy: i32, settings: &GenerationSettings, formations: &[BiomeFormationSettings; 5]) -> bool {
    let x = gx as f32;
    let y = gy as f32;
    let biome = sample_biome_weights(x * ROCK_GRID, y * ROCK_GRID);
    let formation = blend_biome_formations(biome, formations);

    let large_weight = if formation.large_mountain_size > 0.0 { formation.large_group_frequency.max(0.0) } else { 0.0 };
    let medium_weight = if formation.medium_mountain_size > 0.0 { formation.medium_group_frequency.max(0.0) } else { 0.0 };
    let small_weight = if formation.small_mountain_size > 0.0 { formation.small_group_frequency.max(0.0) } else { 0.0 };
    let total_frequency = large_weight + medium_weight + small_weight;
    let occupancy = (formation.mountain_occupancy / 100.0).clamp(0.0, 1.0);

    if occupancy <= 0.0 || total_frequency <= 0.0 { return false; }
    if occupancy >= 1.0 { return true; }

    // A área média considera a proporção de cada categoria pelo quadrado
    // do tamanho. Assim, a distância entre centros acompanha a ocupação pedida.
    let mean_size_squared = (
        large_weight * formation.large_mountain_size.powi(2)
        + medium_weight * formation.medium_mountain_size.powi(2)
        + small_weight * formation.small_mountain_size.powi(2)
    ) / total_frequency;
    if mean_size_squared <= 0.0 { return false; }

    let mean_group_area = std::f32::consts::PI * mean_size_squared * 0.25;
    let spacing = (mean_group_area / -(-occupancy).ln_1p()).sqrt().max(1.0);

    // Cada ponto da malha recebe uma categoria e uma posição estáveis.
    // Os deslocamentos são limitados para evitar lacunas e sobreposições excessivas.
    let base_ix = (x / spacing).floor() as i32;
    let base_iy = (y / spacing).floor() as i32;
    let max_size = formation.large_mountain_size
        .max(formation.medium_mountain_size)
        .max(formation.small_mountain_size);
    let reach = ((max_size * 0.5 + spacing * 0.2) / spacing).ceil() as i32 + 1;
    let reach = reach.clamp(1, 8);

    let mut inside_any_group = false;
    for iy in (base_iy - reach)..=(base_iy + reach) {
        for ix in (base_ix - reach)..=(base_ix + reach) {
            let seed = mountain_group_seed(ix, iy);
            let category_roll = random01(seed.wrapping_add(1)) * total_frequency;

            let (size, category_offset) = if category_roll < large_weight {
                (formation.large_mountain_size, 11.7)
            } else if category_roll < large_weight + medium_weight {
                (formation.medium_mountain_size, 47.3)
            } else {
                (formation.small_mountain_size, 83.9)
            };
            if size <= 0.0 { continue; }

            let jitter_limit = spacing * 0.18;
            let center_x = (ix as f32 + 0.5) * spacing
                + (random01(seed.wrapping_add(2)) - 0.5) * 2.0 * jitter_limit;
            let center_y = (iy as f32 + 0.5) * spacing
                + (random01(seed.wrapping_add(3)) - 0.5) * 2.0 * jitter_limit;

            // Irregularidade desloca levemente o centro; detalhamento e ruído
            // alteram somente o contorno, nunca criam furos no interior.
            let center_warp = settings.warp_amount * formation.irregularity * 0.015;
            let warped_x = center_x + (value_noise(center_x * 0.08 + 17.2, center_y * 0.08 - 8.4) - 0.5) * center_warp;
            let warped_y = center_y + (value_noise(center_x * 0.08 - 31.7, center_y * 0.08 + 12.6) - 0.5) * center_warp;

            let dx = x - warped_x;
            let dy = y - warped_y;
            let distance = (dx * dx + dy * dy).sqrt();
            let radius = size * 0.5;
            let edge_noise = value_noise(
                x * 0.22 + category_offset,
                y * 0.22 - category_offset * 0.7,
            );
            let edge_strength = (0.08 + formation.irregularity * 0.16
                + (formation.detail / 2.0).clamp(0.0, 1.0) * 0.08).clamp(0.0, 0.32);
            let varied_radius = radius * (1.0 + (edge_noise - 0.5) * 2.0 * edge_strength);

            if distance <= varied_radius {
                inside_any_group = true;
                break;
            }
        }
        if inside_any_group { break; }
    }

    inside_any_group
}

// Uma etapa determinística de autômato celular remove pontos isolados,
// fecha pequenos buracos e dá continuidade às massas rochosas.
fn is_rock_cell(gx: i32, gy: i32, settings: &GenerationSettings, formations: &[BiomeFormationSettings; 5]) -> bool {
    const SPAWN_CLEAR_RADIUS: f32 = 8.0;
    let nx = if gx > 0 { gx as f32 } else if gx < -1 { -(gx + 1) as f32 } else { 0.0 };
    let ny = if gy > 0 { gy as f32 } else if gy < -1 { -(gy + 1) as f32 } else { 0.0 };
    if nx * nx + ny * ny < SPAWN_CLEAR_RADIUS * SPAWN_CLEAR_RADIUS {
        return false;
    }

    let mut neighbors = 0;
    for oy in -1..=1 {
        for ox in -1..=1 {
            if base_rock_cell(gx + ox, gy + oy, settings, formations) {
                neighbors += 1;
            }
        }
    }

    // Regra de maioria suaviza o campo em escala de uma célula.
    // Em empate, preserva o estado original para evitar expansão excessiva.
    let required_neighbors = settings.cellular_neighbors;
    (neighbors as f32) >= required_neighbors ||
        ((neighbors as f32) >= required_neighbors - 1.0 && base_rock_cell(gx, gy, settings, formations))
}


const WATER_REGION_CELLS: f32 = 128.0;
#[derive(Clone, Copy)]
struct WaterSettings { lake_rarity:f32, river_rarity:f32, river_width:f32, river_length:f32, distance:f32, river_sinuosity:f32, lake_size:f32, lake_sinuosity:f32 }
impl Default for WaterSettings { fn default()->Self { Self { lake_rarity:0.24, river_rarity:0.19, river_width:1.0, river_length:1.0, distance:1.0, river_sinuosity:1.0, lake_size:1.0, lake_sinuosity:1.0 } } }
fn load_water_settings_from_section(section: &str, fallback: WaterSettings)->WaterSettings {
 let Ok(c)=read_settings_section(section) else { return fallback; };
 let v:Vec<f32>=c.lines().filter_map(|l|l.trim().parse().ok()).collect();
 let d=fallback;
 if v.len()==8 && v.iter().all(|x|x.is_finite()) && (0.0..=1.0).contains(&v[0]) && (0.0..=1.0).contains(&v[1]) {
  return WaterSettings {
   lake_rarity:v[0],river_rarity:v[1],
   river_width:if v[2]>0.0 {v[2]} else {d.river_width},
   river_length:if v[3]>0.0 {v[3]} else {d.river_length},
   distance:if v[4]>0.0 {v[4]} else {d.distance},
   river_sinuosity:v[5],lake_size:if v[6]>0.0 {v[6]} else {d.lake_size},
   lake_sinuosity:v[7],
  };
 } else if v.len()==6 && v.iter().all(|x|x.is_finite()) && (0.0..=1.0).contains(&v[0]) && (0.0..=1.0).contains(&v[1]) {
  return WaterSettings {
   lake_rarity:v[0],river_rarity:v[1],
   river_width:if v[2]>0.0 {v[2]} else {d.river_width},
   river_length:if v[3]>0.0 {v[3]} else {d.river_length},
   distance:if v[4]>0.0 {v[4]} else {d.distance},
   river_sinuosity:v[5],lake_size:d.lake_size,lake_sinuosity:d.lake_sinuosity,
  };
 }
 fallback
}
fn load_water_settings()->WaterSettings { load_water_settings_from_section("water", WaterSettings::default()) }
fn save_water_settings_section(section:&str,v:&WaterSettings)->std::io::Result<()> { write_settings_section(section,&format!("{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",v.lake_rarity,v.river_rarity,v.river_width,v.river_length,v.distance,v.river_sinuosity,v.lake_size,v.lake_sinuosity)) }
fn water_settings_section(i:usize)->&'static str { ["water_plains","water_mountainous","water_woodland","water_stonefield","water_swamp"][i] }
fn water_values(v:WaterSettings)->[f32;8] { [v.lake_rarity,v.river_rarity,v.river_width,v.river_length,v.distance,v.river_sinuosity,v.lake_size,v.lake_sinuosity] }
fn water_settings_from_values(v:[f32;8])->WaterSettings { WaterSettings { lake_rarity:v[0],river_rarity:v[1],river_width:v[2],river_length:v[3],distance:v[4],river_sinuosity:v[5],lake_size:v[6],lake_sinuosity:v[7] } }

#[derive(Clone, Copy)]
struct RiverRoute {
    start: Vec2,
    end: Vec2,
    direction: Vec2,
    phase: f32,
    meander: f32,
    width_start: f32,
    width_end: f32,
    seed: u32,
}

fn water_region_seed(rx: i32, ry: i32) -> u32 {
    (rx as u32).wrapping_mul(0x9E3779B9)
        ^ (ry as u32).wrapping_mul(0x85EBCA6B)
        ^ 0x51A7E123
}

// Calcula a influência média dos biomas em vários pontos da região. Isso evita
// que uma única amostra no centro determine a distribuição de água de toda a área.
fn regional_water_biome_factor(rx: i32, ry: i32, settings: &WaterSettings, for_rivers: bool, biome_index: usize) -> f32 {
    let region_size = WATER_REGION_CELLS * settings.distance;
    let origin = vec2(rx as f32 * region_size, ry as f32 * region_size);
    let offsets = [-0.35_f32, 0.0, 0.35];
    let mut total = 0.0;
    for oy in offsets {
        for ox in offsets {
            let point = origin + vec2(region_size * (0.5 + ox), region_size * (0.5 + oy));
            let biome = sample_biome_weights(point.x * ROCK_GRID, point.y * ROCK_GRID);
            let kind = [Biome::Plains, Biome::Mountainous, Biome::Woodland, Biome::Stonefield, Biome::Swamp][biome_index];
            let preference = if for_rivers {
                [0.35, 0.90, 1.15, 0.45, 1.80][biome_index]
            } else {
                [0.12, 0.55, 0.70, 0.45, 1.80][biome_index]
            };
            total += biome.get(kind) * preference;
        }
    }
    total / 9.0
}

// Ajuste local suave: cursos d'água ficam mais largos em pântanos e mais
// estreitos em planícies/campos de pedra, sem serem interrompidos nas bordas.
fn local_water_shape_scale(gx: i32, gy: i32, for_rivers: bool) -> f32 {
    let biome = sample_biome_weights(
        (gx as f32 + 0.5) * ROCK_GRID,
        (gy as f32 + 0.5) * ROCK_GRID,
    );
    if for_rivers {
        0.55 * biome.get(Biome::Plains)
            + 0.90 * biome.get(Biome::Mountainous)
            + 1.05 * biome.get(Biome::Woodland)
            + 0.65 * biome.get(Biome::Stonefield)
            + 1.35 * biome.get(Biome::Swamp)
    } else {
        0.45 * biome.get(Biome::Plains)
            + 0.70 * biome.get(Biome::Mountainous)
            + 0.85 * biome.get(Biome::Woodland)
            + 0.70 * biome.get(Biome::Stonefield)
            + 1.45 * biome.get(Biome::Swamp)
    }
}

// Lagos são elementos independentes: cada região decide deterministicamente
// se terá um lago, sua posição e suas dimensões.
fn lake_for_region(rx:i32,ry:i32,settings:&WaterSettings,biome_index:usize)->Option<(Vec2,f32,f32,f32)>{
    let seed=water_region_seed(rx,ry) ^ ((biome_index as u32 + 1).wrapping_mul(0x27D4EB2D)); let region_size=WATER_REGION_CELLS*settings.distance;
    let region_origin=vec2(rx as f32*region_size,ry as f32*region_size);
    let margin=region_size*0.14;
    let center=region_origin+vec2(margin+random01(seed.wrapping_add(11))*(region_size-margin*2.0),margin+random01(seed.wrapping_add(23))*(region_size-margin*2.0));
    // A frequência considera nove amostras, cobrindo a região e suas transições.
    let biome_factor = regional_water_biome_factor(rx, ry, settings, false, biome_index);
    let regional_chance = (settings.lake_rarity * biome_factor).clamp(0.0, 1.0);
    if random01(seed)>regional_chance {
        return None;
    }
    // Distribuicao assimetrica: muitos lagos pequenos, alguns medios e poucos grandes.
    let size_roll = random01(seed.wrapping_add(31));
    let size_factor = 0.45 + size_roll * size_roll * 2.15;
    let radius_x = (7.0 + random01(seed.wrapping_add(37)) * 15.0) * size_factor * settings.lake_size;
    let radius_y = (6.0 + random01(seed.wrapping_add(53)) * 13.0) * size_factor * settings.lake_size;
    Some((center, radius_x, radius_y, settings.lake_sinuosity))
}

fn lake_contains(gx: i32, gy: i32, center: Vec2, radius_x: f32, radius_y: f32, sinuosity: f32) -> bool {
    let local_x = gx as f32 + 0.5 - center.x;
    let local_y = gy as f32 + 0.5 - center.y;

    // Distorcao espacial suave desloca a massa inteira do lago; nao cria
    // apenas pequenas ondulacoes na borda de uma elipse.
    let warp_scale = 0.035;
    let warp_x = (value_noise(
        local_x * warp_scale + center.x * 0.013,
        local_y * warp_scale - center.y * 0.017,
    ) - 0.5) * radius_x * (0.35 + sinuosity * 0.30);
    let warp_y = (value_noise(
        local_x * warp_scale - center.x * 0.019 + 41.0,
        local_y * warp_scale + center.y * 0.011 - 23.0,
    ) - 0.5) * radius_y * (0.35 + sinuosity * 0.30);
    let dx = (local_x + warp_x) / radius_x;
    let dy = (local_y + warp_y) / radius_y;

    // Um campo de baixa frequencia cria enseadas e saliencias largas.
    let broad_edge = value_noise(
        local_x * 0.045 + center.x * 0.009,
        local_y * 0.045 - center.y * 0.012,
    );
    let edge = 1.0 + (broad_edge - 0.5) * (0.42 + sinuosity * 0.38);
    dx * dx + dy * dy <= edge * edge
}

fn segment_distance_squared(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let length_squared = ab.length_squared();
    if length_squared <= 0.0001 {
        return point.distance_squared(a);
    }
    let t = ((point - a).dot(ab) / length_squared).clamp(0.0, 1.0);
    point.distance_squared(a + ab * t)
}

// Cada região pode gerar uma nascente ou fazer um lago alimentar um rio.
// O destino procura um lago adiante; quando não encontra, o curso termina
// em um exutório independente. Tudo depende apenas das coordenadas da região.
fn river_for_region(rx:i32,ry:i32,settings:&WaterSettings,biome_index:usize)->Option<RiverRoute>{
    let seed=water_region_seed(rx,ry).wrapping_add(0x6D2B79F5) ^ ((biome_index as u32 + 1).wrapping_mul(0x165667B1)); let region_size=WATER_REGION_CELLS*settings.distance;
    let region_origin=vec2(rx as f32*region_size,ry as f32*region_size);
    // A média regional evita decisões baseadas somente no centro. A rota
    // continua contínua; sua largura será ajustada suavemente em cada bioma.
    let biome_factor = regional_water_biome_factor(rx, ry, settings, true, biome_index);
    let regional_chance = (settings.river_rarity * biome_factor).clamp(0.0, 1.0);
    if random01(seed)>regional_chance {
        return None;
    }
    let source_lake=lake_for_region(rx,ry,settings,biome_index);
    let starts_in_lake = source_lake.is_some() && random01(seed.wrapping_add(3)) > 0.30;
    let start = if starts_in_lake {
        source_lake.unwrap().0
    } else {
        region_origin + vec2(
            region_size*0.12+random01(seed.wrapping_add(5))*region_size*0.76,
            region_size*0.12+random01(seed.wrapping_add(7))*region_size*0.76,
        )
    };

    let angle = random01(seed.wrapping_add(13)) * std::f32::consts::TAU;
    let direction = vec2(angle.cos(), angle.sin());
    let mut end=start+direction*(180.0+random01(seed.wrapping_add(17))*180.0)*settings.river_length;
    let mut ends_in_lake = false;

    // Procura lagos na direção do fluxo. O primeiro encontrado vira destino.
    for distance in 1..=4 {
        let target_rx = rx + (direction.x * distance as f32).round() as i32;
        let target_ry = ry + (direction.y * distance as f32).round() as i32;
        if let Some((center, _, _, _)) = lake_for_region(target_rx,target_ry,settings,biome_index) {
            if center.distance_squared(start) > 18.0 * 18.0 {
                end = center;
                ends_in_lake = true;
                break;
            }
        }
    }

    let length = (end - start).length().max(1.0);
    Some(RiverRoute {
        start,
        end,
        direction: (end - start) / length,
        phase: random01(seed.wrapping_add(29)) * std::f32::consts::TAU,
        meander:(10.0+random01(seed.wrapping_add(31))*20.0)*settings.river_sinuosity,
        width_start:(if starts_in_lake{2.8}else{1.4})*settings.river_width,
        width_end:(if ends_in_lake{3.8}else{2.0})*settings.river_width,
        seed,
    })
}

fn river_point(route: RiverRoute, t: f32) -> Vec2 {
    let t = t.clamp(0.0, 1.0);
    let base = route.start + (route.end - route.start) * t;
    let perpendicular = vec2(-route.direction.y, route.direction.x);
    let envelope = (t * std::f32::consts::PI).sin();
    let broad_curve = (t * std::f32::consts::TAU + route.phase).sin();
    let small_curve = (t * std::f32::consts::TAU * 2.7 + route.phase * 1.7).sin();
    base + perpendicular * envelope * (
        broad_curve * route.meander + small_curve * route.meander * 0.22
    )
}

fn river_contains(gx: i32, gy: i32, route: RiverRoute) -> bool {
    let point = vec2(gx as f32 + 0.5, gy as f32 + 0.5);
    let amplitude = route.meander * 1.22 + 4.0;

    // Rejeita rapidamente células fora da caixa do rio antes de medir a curva.
    let min_x = route.start.x.min(route.end.x) - amplitude - 3.0;
    let max_x = route.start.x.max(route.end.x) + amplitude + 3.0;
    let min_y = route.start.y.min(route.end.y) - amplitude - 3.0;
    let max_y = route.start.y.max(route.end.y) + amplitude + 3.0;
    if point.x < min_x || point.x > max_x || point.y < min_y || point.y > max_y {
        return false;
    }

    // A amostragem local só acontece depois do teste da caixa delimitadora,
    // reduzindo o custo para células distantes do curso.
    let biome_width_scale = local_water_shape_scale(gx, gy, true);
    let mut previous = route.start;
    for step in 1..=20 {
        let t = step as f32 / 20.0;
        let current = river_point(route, t);
        let width = (route.width_start
            + (route.width_end - route.width_start) * t
            + (random01(route.seed.wrapping_add(step * 19)) - 0.5) * 0.30)
            * biome_width_scale;
        if segment_distance_squared(point, previous, current) <= width * width {
            return true;
        }
        previous = current;
    }
    false
}

// Prepara os elementos hidrográficos uma única vez por chunk, em vez de
// recalcular as mesmas regiões para cada célula. A margem cobre rios que
// começam fora do chunk e atravessam sua área.
fn river_segments_cross(a: RiverRoute, b: RiverRoute) -> bool {
    let margin_a = a.meander.abs() * 1.3 + a.width_start.max(a.width_end);
    let margin_b = b.meander.abs() * 1.3 + b.width_start.max(b.width_end);
    if a.start.x.min(a.end.x) - margin_a > b.start.x.max(b.end.x) + margin_b
        || b.start.x.min(b.end.x) - margin_b > a.start.x.max(a.end.x) + margin_a
        || a.start.y.min(a.end.y) - margin_a > b.start.y.max(b.end.y) + margin_b
        || b.start.y.min(b.end.y) - margin_b > a.start.y.max(a.end.y) + margin_a
    {
        return false;
    }
    fn orientation(p: Vec2, q: Vec2, r: Vec2) -> f32 {
        (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x)
    }
    let mut a0 = river_point(a, 0.0);
    let b0 = river_point(b, 0.0);
    for i in 1..=16 {
        let a1 = river_point(a, i as f32 / 16.0);
        let mut previous_b = b0;
        for j in 1..=16 {
            let b1 = river_point(b, j as f32 / 16.0);
            let o1 = orientation(a0, a1, previous_b);
            let o2 = orientation(a0, a1, b1);
            let o3 = orientation(previous_b, b1, a0);
            let o4 = orientation(previous_b, b1, a1);
            if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
                // Cruzamentos muito perto das pontas sao tratados como juncoes.
                let ta = i as f32 / 16.0;
                let tb = j as f32 / 16.0;
                if (ta > 0.10 && ta < 0.90) || (tb > 0.10 && tb < 0.90) {
                    return true;
                }
            }
            previous_b = b1;
        }
        a0 = a1;
    }
    false
}

fn water_features_for_chunk(
    chunk_x: i32,
    chunk_y:i32,
    settings_by_biome:&[WaterSettings; 5],
)->(Vec<(Vec2,f32,f32,f32)>,Vec<RiverRoute>){
    let first_gx = chunk_x * CHUNK_CELLS;
    let last_gx = first_gx + CHUNK_CELLS - 1;
    let first_gy = chunk_y * CHUNK_CELLS;
    let last_gy = first_gy + CHUNK_CELLS - 1;
    let mut lakes = Vec::new();
    let mut candidates = Vec::new();

    // Cada bioma possui sua própria malha regional e, portanto, sua própria
    // distância entre regiões. A influência do bioma filtra as regiões nas
    // transições; os deslocamentos de semente mantêm as malhas independentes.
    for (biome_index, settings) in settings_by_biome.iter().enumerate() {
        let region_cells=(WATER_REGION_CELLS*settings.distance).max(16.0);
        let min_rx=(first_gx as f32/region_cells).floor() as i32;
        let max_rx=(last_gx as f32/region_cells).floor() as i32;
        let min_ry=(first_gy as f32/region_cells).floor() as i32;
        let max_ry=(last_gy as f32/region_cells).floor() as i32;
        for ry in (min_ry - 1)..=(max_ry + 1) {
            for rx in (min_rx - 1)..=(max_rx + 1) {
                if let Some(lake) = lake_for_region(rx,ry,settings,biome_index) { lakes.push(lake); }
            }
        }
        let river_margin = ((360.0 * settings.river_length + 90.0) / region_cells).ceil() as i32 + 1;
        for ry in (min_ry - river_margin)..=(max_ry + river_margin) {
            for rx in (min_rx - river_margin)..=(max_rx + river_margin) {
                if let Some(route) = river_for_region(rx, ry, settings,biome_index) { candidates.push(route); }
            }
        }
    }

    candidates.sort_by_key(|route| route.seed);
    let mut rivers: Vec<RiverRoute> = Vec::new();
    for candidate in candidates {
        if !rivers.iter().any(|accepted| river_segments_cross(candidate, *accepted)) { rivers.push(candidate); }
    }
    (lakes, rivers)
}

fn is_water_shape_cell(
    gx: i32,
    gy: i32,
    lakes: &[(Vec2, f32, f32, f32)],
    rivers: &[RiverRoute],
) -> bool {
    for &(center, radius_x, radius_y, lake_sinuosity) in lakes {
        // Evita amostrar o bioma para células muito distantes do lago.
        let dx = (gx as f32 + 0.5 - center.x).abs();
        let dy = (gy as f32 + 0.5 - center.y).abs();
        if dx > radius_x * 1.6 || dy > radius_y * 1.6 {
            continue;
        }
        let lake_scale = local_water_shape_scale(gx, gy, false);
        if lake_contains(gx, gy, center, radius_x * lake_scale, radius_y * lake_scale, lake_sinuosity) {
            return true;
        }
    }
    for &route in rivers {
        if river_contains(gx, gy, route) {
            return true;
        }
    }
    false
}

// Combina células de água adjacentes em retângulos maiores.
// A superfície continua cobrindo exatamente as mesmas células, mas usa
// menos vértices e índices do que um quad independente por célula.
fn build_water_mesh(water_cells: &[(i32, i32)]) -> CpuMesh {
    let mut remaining: HashSet<(i32, i32)> = water_cells.iter().copied().collect();
    let mut mesh = CpuMesh {
        vertices: Vec::with_capacity(water_cells.len().min(256) * 4),
        indices: Vec::with_capacity(water_cells.len().min(256) * 6),
    };
    let water_color = Color::from_rgba(48, 132, 176, 255);

    while let Some(&(gx, gy)) = remaining.iter().next() {
        let mut width = 1;
        while remaining.contains(&(gx + width, gy)) {
            width += 1;
        }

        let mut height = 1;
        'expand: loop {
            for dx in 0..width {
                if !remaining.contains(&(gx + dx, gy + height)) {
                    break 'expand;
                }
            }
            height += 1;
        }

        for dy in 0..height {
            for dx in 0..width {
                remaining.remove(&(gx + dx, gy + dy));
            }
        }

        let x0 = gx as f32 * ROCK_GRID;
        let x1 = x0 + width as f32 * ROCK_GRID;
        let z0 = gy as f32 * ROCK_GRID;
        let z1 = z0 + height as f32 * ROCK_GRID;
        add_quad(&mut mesh, [
            vec3(x0, WATER_SURFACE_HEIGHT, z0),
            vec3(x0, WATER_SURFACE_HEIGHT, z1),
            vec3(x1, WATER_SURFACE_HEIGHT, z1),
            vec3(x1, WATER_SURFACE_HEIGHT, z0),
        ], water_color);
    }
    mesh
}

// Malhas de menor detalhe: agrupam células em blocos maiores e eliminam
// detalhes pequenos e faces internas que deixam de ser perceptíveis à distância.
fn build_lod_rock_mesh(
    rocks: &[Rock],
    chunk_x: i32,
    chunk_y: i32,
    settings: &GenerationSettings,
    stride: i32,
) -> CpuMesh {
    // Acumula as cores diretamente por bloco. A versão anterior criava
    // um Vec<Color> para cada bloco, gerando muitas alocações pequenas em
    // cada chunk e repetindo isso separadamente para os dois níveis de LOD.
    let mut color_sums: HashMap<(i32, i32), (f32, f32, f32, usize)> = HashMap::new();
    for rock in rocks {
        let gx = (rock.position.x / ROCK_GRID).floor() as i32 - chunk_x * CHUNK_CELLS;
        let gy = (rock.position.y / ROCK_GRID).floor() as i32 - chunk_y * CHUNK_CELLS;
        let sums = color_sums.entry((gx / stride, gy / stride)).or_insert((0.0, 0.0, 0.0, 0));
        sums.0 += rock.color.r;
        sums.1 += rock.color.g;
        sums.2 += rock.color.b;
        sums.3 += 1;
    }

    let minimum_cells = (stride * stride + 1) / 2;
    let mut blocks = HashMap::with_capacity(color_sums.len());
    for (key, (red, green, blue, count)) in color_sums {
        if count < minimum_cells as usize { continue; }
        let count = count as f32;
        blocks.insert(key, Color::new(red / count, green / count, blue / count, 1.0));
    }

    let mut mesh = CpuMesh {
        vertices: Vec::with_capacity(blocks.len() * 24),
        indices: Vec::with_capacity(blocks.len() * 36),
    };
    for (&(bx, by), &color) in &blocks {
        let x0 = (chunk_x * CHUNK_CELLS + bx * stride) as f32 * ROCK_GRID;
        let x1 = x0 + stride as f32 * ROCK_GRID;
        let z0 = (chunk_y * CHUNK_CELLS + by * stride) as f32 * ROCK_GRID;
        let z1 = z0 + stride as f32 * ROCK_GRID;
        let top = settings.rock_height;
        add_quad(&mut mesh, [
            vec3(x0, top, z0), vec3(x0, top, z1),
            vec3(x1, top, z1), vec3(x1, top, z0),
        ], color);

        let side = Color::new(color.r * 0.62, color.g * 0.62, color.b * 0.62, color.a);
        if !blocks.contains_key(&(bx - 1, by)) {
            add_quad(&mut mesh, [vec3(x0, 0.0, z0), vec3(x0, 0.0, z1), vec3(x0, top, z1), vec3(x0, top, z0)], side);
        }
        if !blocks.contains_key(&(bx + 1, by)) {
            add_quad(&mut mesh, [vec3(x1, 0.0, z1), vec3(x1, 0.0, z0), vec3(x1, top, z0), vec3(x1, top, z1)], side);
        }
        if !blocks.contains_key(&(bx, by - 1)) {
            add_quad(&mut mesh, [vec3(x1, 0.0, z0), vec3(x0, 0.0, z0), vec3(x0, top, z0), vec3(x1, top, z0)], side);
        }
        if !blocks.contains_key(&(bx, by + 1)) {
            add_quad(&mut mesh, [vec3(x0, 0.0, z1), vec3(x1, 0.0, z1), vec3(x1, top, z1), vec3(x0, top, z1)], side);
        }
    }
    mesh
}

fn build_lod_water_mesh(water_cells: &[(i32, i32)], chunk_x: i32, chunk_y: i32, stride: i32) -> CpuMesh {
    let mut counts: HashMap<(i32, i32), usize> = HashMap::new();
    for &(gx, gy) in water_cells {
        let lx = gx - chunk_x * CHUNK_CELLS;
        let ly = gy - chunk_y * CHUNK_CELLS;
        *counts.entry((lx / stride, ly / stride)).or_insert(0) += 1;
    }
    let minimum_cells = ((stride * stride + 1) / 2) as usize;
    let water_color = Color::from_rgba(48, 132, 176, 255);
    let mut mesh = CpuMesh {
        vertices: Vec::with_capacity(counts.len() * 4),
        indices: Vec::with_capacity(counts.len() * 6),
    };
    for ((bx, by), count) in counts {
        if count < minimum_cells { continue; }
        let x0 = (chunk_x * CHUNK_CELLS + bx * stride) as f32 * ROCK_GRID;
        let x1 = x0 + stride as f32 * ROCK_GRID;
        let z0 = (chunk_y * CHUNK_CELLS + by * stride) as f32 * ROCK_GRID;
        let z1 = z0 + stride as f32 * ROCK_GRID;
        add_quad(&mut mesh, [
            vec3(x0, WATER_SURFACE_HEIGHT, z0), vec3(x0, WATER_SURFACE_HEIGHT, z1),
            vec3(x1, WATER_SURFACE_HEIGHT, z1), vec3(x1, WATER_SURFACE_HEIGHT, z0),
        ], water_color);
    }
    mesh
}

// Candidatos determinísticos para pedras cúbicas isoladas no Campo de pedra.
fn scattered_stone_seed(gx: i32, gy: i32) -> u32 {
    (gx as u32).wrapping_mul(0x9E3779B9)
        ^ (gy as u32).wrapping_mul(0x85EBCA6B)
        ^ 0x51A11E
}

fn is_isolated_stone_candidate(gx: i32, gy: i32) -> bool {
    let biome = sample_biome_weights(
        (gx as f32 + 0.5) * ROCK_GRID,
        (gy as f32 + 0.5) * ROCK_GRID,
    );
    random01(scattered_stone_seed(gx, gy)) < biome.as_array().iter().enumerate().map(|(i, weight)| {
        let kind = [Biome::Plains, Biome::Mountainous, Biome::Woodland, Biome::Stonefield, Biome::Swamp][i];
        weight * biome_stone_density(kind)
    }).sum::<f32>()
}

fn scattered_stone_priority(gx: i32, gy: i32) -> f32 {
    random01(scattered_stone_seed(gx, gy).wrapping_add(23))
}

fn generate_chunk(
    chunk_x: i32,
    chunk_y: i32,
    settings: &GenerationSettings,
    water_settings: &[WaterSettings; 5],
    biome_formations: &[BiomeFormationSettings; 5],
    base_cell_cache: &mut HashMap<(i32, i32), bool>,
) -> ChunkData {
    const MASK_WIDTH: usize = (CHUNK_CELLS + 2) as usize;
    const BASE_WIDTH: usize = (CHUNK_CELLS + 4) as usize;
    let mut rocks = Vec::new();
    let mut water_cells = Vec::new();
    let (water_lakes, water_rivers) = water_features_for_chunk(chunk_x,chunk_y,water_settings);

    // Calcula o campo-base uma vez por célula, incluindo margem para o
    // autômato celular e para as faces nas bordas do chunk.
    let mut base_mask = vec![false; BASE_WIDTH * BASE_WIDTH];
    for my in 0..BASE_WIDTH {
        for mx in 0..BASE_WIDTH {
            let gx = chunk_x * CHUNK_CELLS + mx as i32 - 2;
            let gy = chunk_y * CHUNK_CELLS + my as i32 - 2;
            let is_rock = *base_cell_cache
                .entry((gx, gy))
                .or_insert_with(|| base_rock_cell(gx, gy, settings, biome_formations));
            base_mask[my * BASE_WIDTH + mx] = is_rock;
        }
    }

    // Preserva a máscara das formações: o filtro de maioria anterior
    // apagava bordas e grupos pequenos, fragmentando as montanhas.
    let mut rock_mask = vec![false; MASK_WIDTH * MASK_WIDTH];
    for my in 0..MASK_WIDTH {
        for mx in 0..MASK_WIDTH {
            let gx = chunk_x * CHUNK_CELLS + mx as i32 - 1;
            let gy = chunk_y * CHUNK_CELLS + my as i32 - 1;
            let nx = if gx > 0 { gx as f32 } else if gx < -1 { -(gx + 1) as f32 } else { 0.0 };
            let ny = if gy > 0 { gy as f32 } else if gy < -1 { -(gy + 1) as f32 } else { 0.0 };
            if nx * nx + ny * ny < 8.0 * 8.0 { continue; }
            rock_mask[my * MASK_WIDTH + mx] = base_mask[(my + 1) * BASE_WIDTH + mx + 1];
        }
    }

    // Quando ativado, fecha cavidades de uma célula totalmente cercadas por rocha.
    // A leitura usa a máscara original para evitar que o preenchimento se propague.
    {
        let mut filled_mask = rock_mask.clone();
        for my in 1..(MASK_WIDTH - 1) {
            for mx in 1..(MASK_WIDTH - 1) {
                let index = my * MASK_WIDTH + mx;
                if rock_mask[index] { continue; }
                let gx = chunk_x * CHUNK_CELLS + mx as i32 - 1;
                let gy = chunk_y * CHUNK_CELLS + my as i32 - 1;
                let fill = blend_biome_formations(
                    sample_biome_weights(gx as f32 * ROCK_GRID, gy as f32 * ROCK_GRID),
                    biome_formations,
                ).fill_mountain_holes;
                if !fill { continue; }
                let mut enclosed = true;
                for oy in -1..=1 {
                    for ox in -1..=1 {
                        if ox == 0 && oy == 0 { continue; }
                        let neighbor = (my as isize + oy) as usize * MASK_WIDTH
                            + (mx as isize + ox) as usize;
                        enclosed &= rock_mask[neighbor];
                    }
                }
                if enclosed { filled_mask[index] = true; }
            }
        }
        rock_mask = filled_mask;
    }

    // Pré-calcula candidatos também na borda do chunk para manter
    // espaçamento determinístico sem repetir amostras de bioma por vizinho.
    let mut stone_candidate_mask = vec![false; MASK_WIDTH * MASK_WIDTH];
    for my in 0..MASK_WIDTH {
        for mx in 0..MASK_WIDTH {
            let gx = chunk_x * CHUNK_CELLS + mx as i32 - 1;
            let gy = chunk_y * CHUNK_CELLS + my as i32 - 1;
            stone_candidate_mask[my * MASK_WIDTH + mx] =
                is_isolated_stone_candidate(gx, gy);
        }
    }

    let mut scattered_stones = Vec::new();
    for ly in 0..CHUNK_CELLS {
        for lx in 0..CHUNK_CELLS {
            let gx = chunk_x * CHUNK_CELLS + lx;
            let gy = chunk_y * CHUNK_CELLS + ly;
            let mask_index = ((ly + 1) as usize) * MASK_WIDTH + (lx + 1) as usize;
            if !rock_mask[mask_index] {
                if is_water_shape_cell(gx, gy, &water_lakes, &water_rivers) {
                    water_cells.push((gx, gy));
                } else if stone_candidate_mask[mask_index] {
                    // Só aceita células sem montanhas vizinhas e elimina
                    // candidatos adjacentes para manter cada cubo isolado.
                    let mut touches_rock = false;
                    let mut beaten_by_neighbor = false;
                    let own_priority = scattered_stone_priority(gx, gy);
                    for oy in -1..=1 {
                        for ox in -1..=1 {
                            if ox == 0 && oy == 0 { continue; }
                            let neighbor_index = (ly + 1 + oy) as usize * MASK_WIDTH
                                + (lx + 1 + ox) as usize;
                            if rock_mask[neighbor_index] {
                                touches_rock = true;
                                continue;
                            }
                            let nx = gx + ox;
                            let ny = gy + oy;
                            if stone_candidate_mask[neighbor_index]
                                && scattered_stone_priority(nx, ny) < own_priority
                            {
                                beaten_by_neighbor = true;
                            }
                        }
                    }
                    if !touches_rock && !beaten_by_neighbor {
                        scattered_stones.push((gx, gy));
                    }
                }
                continue;
            }
            let seed = (gx as u32).wrapping_mul(73856093)
                ^ (gy as u32).wrapping_mul(19349663) ^ 0xBADA55;
            let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;
            rocks.push(Rock {
                position: vec2((gx as f32 + 0.5) * ROCK_GRID, (gy as f32 + 0.5) * ROCK_GRID),
                color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
            });
        }
    }

    // Pedras isoladas usam exatamente a mesma célula cúbica e a mesma
    // construção de malha das rochas que compõem as montanhas.
    for (gx, gy) in scattered_stones {
        let mask_index = ((gy - chunk_y * CHUNK_CELLS + 1) as usize) * MASK_WIDTH
            + (gx - chunk_x * CHUNK_CELLS + 1) as usize;
        rock_mask[mask_index] = true;
        let seed = (gx as u32).wrapping_mul(73856093)
            ^ (gy as u32).wrapping_mul(19349663) ^ 0xBADA55;
        let shade = (78.0 + random01(seed.wrapping_add(3)) * 35.0) as u8;
        rocks.push(Rock {
            position: vec2((gx as f32 + 0.5) * ROCK_GRID, (gy as f32 + 0.5) * ROCK_GRID),
            color: Color::from_rgba(shade, shade, shade.saturating_add(4), 255),
        });
    }
    // Árvores usam uma grade global de quatro células: a posição e a chance
    // dependem apenas das coordenadas do mundo, mantendo bordas de chunks estáveis.
    let water_lookup: HashSet<(i32, i32)> = water_cells.iter().copied().collect();
    let mut trees = Vec::new();
    // Uma árvore a cada 8 células no máximo, reduzindo bastante a densidade
    // e mantendo a grade global alinhada entre chunks.
    let start_gx = (chunk_x * CHUNK_CELLS).div_euclid(8) * 8;
    let start_gy = (chunk_y * CHUNK_CELLS).div_euclid(8) * 8;
    for gy in (start_gy..start_gy + CHUNK_CELLS).step_by(8) {
        for gx in (start_gx..start_gx + CHUNK_CELLS).step_by(8) {
            let seed = (gx as u32).wrapping_mul(0x9E3779B9)
                ^ (gy as u32).wrapping_mul(0x85EBCA6B) ^ 0x7AEE_2026;
            let jitter_x = (random01(seed) - 0.5) * ROCK_GRID * 1.2;
            let jitter_z = (random01(seed.wrapping_add(1)) - 0.5) * ROCK_GRID * 1.2;
            let x = (gx as f32 + 0.5) * ROCK_GRID + jitter_x;
            let z = (gy as f32 + 0.5) * ROCK_GRID + jitter_z;
            let biome = sample_biome_weights(x, z);
            let chance = biome.as_array().iter().enumerate().map(|(i, weight)| {
                let kind = [Biome::Plains, Biome::Mountainous, Biome::Woodland, Biome::Stonefield, Biome::Swamp][i];
                let base_chance = match kind {
                    Biome::Woodland => 0.28,
                    Biome::Swamp => 0.20,
                    Biome::Plains | Biome::Mountainous => 0.001,
                    Biome::Stonefield => 0.002,
                };
                weight * base_chance * (biome_tree_density(kind) / 0.08).clamp(0.0, 12.5)
            }).sum::<f32>();
            let local_x = gx - chunk_x * CHUNK_CELLS + 1;
            let local_y = gy - chunk_y * CHUNK_CELLS + 1;
            let mut blocked = false;
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let index = ((local_y + oy) as usize) * MASK_WIDTH + (local_x + ox) as usize;
                    if rock_mask[index] { blocked = true; }
                }
            }
            if blocked || water_lookup.contains(&(gx, gy))
                || random01(seed.wrapping_add(2)) >= chance {
                continue;
            }
            let scale = 0.82 + random01(seed.wrapping_add(3)) * 0.42;
            trees.push((x, z, scale));
        }
    }

    let ground_mesh = build_ground_mesh(chunk_x, chunk_y);
    let mut mesh = build_chunk_mesh(&rocks, chunk_x, chunk_y, settings, &rock_mask);
    mesh.append(build_tree_mesh(&trees, 0));
    let water_mesh = build_water_mesh(&water_cells);
    let mut medium_mesh = build_lod_rock_mesh(&rocks, chunk_x, chunk_y, settings, 2);
    medium_mesh.append(build_tree_mesh(&trees, 1));
    let medium_water_mesh = build_lod_water_mesh(&water_cells, chunk_x, chunk_y, 2);
    let mut far_mesh = build_lod_rock_mesh(&rocks, chunk_x, chunk_y, settings, 4);
    far_mesh.append(build_tree_mesh(&trees, 2));
    let far_water_mesh = build_lod_water_mesh(&water_cells, chunk_x, chunk_y, 4);
    ChunkData { ground_mesh, mesh, water_mesh, medium_mesh, medium_water_mesh, far_mesh, far_water_mesh }
}

// A geração roda em duas threads para aproveitar mais de um núcleo sem
// deixar a thread principal responsável pelo trabalho procedural.
const CHUNK_WORKERS: usize = 2;
const MAX_CHUNKS_IN_FLIGHT: usize = 8;
const MAX_CHUNKS_LOADED_PER_FRAME: usize = 8;
fn update_loaded_chunks(
    camera_center: Vec2,
    half_view_width: f32,
    half_view_height: f32,
    chunks: &mut HashMap<(i32, i32), Chunk>,
    pending: &mut VecDeque<(i32, i32)>,
    queued: &mut HashSet<(i32, i32)>,
    in_progress: &mut HashSet<(i32, i32)>,
    generation_tx: &mpsc::Sender<ChunkGenerationTask>,
    completed_rx: &mpsc::Receiver<GeneratedChunk>,
    generation_epoch: u64,
    settings: &GenerationSettings,
    water_settings: &[WaterSettings; 5],
    biome_formations: &[BiomeFormationSettings; 5],
) {
    // Recebe resultados sem bloquear o loop principal. A criação de Mesh fica
    // na thread principal; o worker só produz vetores CPU sem recursos gráficos.
    for _ in 0..MAX_CHUNKS_LOADED_PER_FRAME {
        let Ok(result) = completed_rx.try_recv() else { break };
        if result.epoch == generation_epoch {
            in_progress.remove(&(result.x, result.y));
            chunks.insert((result.x, result.y), result.data.into_chunk());
        }
    }

    let min_x = ((camera_center.x - half_view_width) / CHUNK_SIZE).floor() as i32;
    let max_x = ((camera_center.x + half_view_width) / CHUNK_SIZE).floor() as i32;
    let min_y = ((camera_center.y - half_view_height) / CHUNK_SIZE).floor() as i32;
    let max_y = ((camera_center.y + half_view_height) / CHUNK_SIZE).floor() as i32;

    let visible_count = ((max_x - min_x + 1) as usize)
        .saturating_mul((max_y - min_y + 1) as usize);

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let key = (x, y);
            if !chunks.contains_key(&key)
                && !in_progress.contains(&key)
                && queued.insert(key)
            {
                pending.push_back(key);
            }
        }
    }

    // Atualiza a prioridade conforme a câmera se move.
    pending.make_contiguous().sort_by(|a, b| {
        let distance = |&(x, y): &(i32, i32)| {
            let center = vec2(
                (x as f32 + 0.5) * CHUNK_SIZE,
                (y as f32 + 0.5) * CHUNK_SIZE,
            );
            center.distance_squared(camera_center)
        };
        distance(a).total_cmp(&distance(b))
    });

    // Mantém uma quantidade limitada de trabalho pendente no worker.
    while in_progress.len() < MAX_CHUNKS_IN_FLIGHT {
        let Some((x, y)) = pending.pop_front() else { break };
        queued.remove(&(x, y));

        if x < min_x || x > max_x || y < min_y || y > max_y
            || chunks.contains_key(&(x, y))
            || in_progress.contains(&(x, y))
        {
            continue;
        }

        let task = ChunkGenerationTask {
            x,
            y,
            epoch: generation_epoch,
            settings: *settings,
            water_settings: *water_settings,
            biome_formations: *biome_formations,
        };
        if generation_tx.send(task).is_ok() {
            in_progress.insert((x, y));
        } else {
            break;
        }
    }

    // Mantém chunks fora da tela em cache por alguns segundos para evitar
    // regeneração imediata ao alternar o zoom ou retornar a uma região.
    let now = Instant::now();
    for (&(x, y), chunk) in chunks.iter_mut() {
        let visible = x >= min_x && x <= max_x && y >= min_y && y <= max_y;
        if visible {
            chunk.last_visible = now;
        }
    }
    chunks.retain(|&(x, y), chunk| {
        let visible = x >= min_x && x <= max_x && y >= min_y && y <= max_y;
        visible || now.duration_since(chunk.last_visible) < Duration::from_secs(5)
    });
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


fn load_biome_size() -> f32 {
    read_settings_section("biomes").ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(2.0)
}

fn save_biome_size(size: f32) -> std::io::Result<()> {
    write_settings_section("biomes", &format!("{size:.2}\n"))
}

fn load_scattered_stone_density() -> f32 {
    read_settings_section("legacy_stone_density").ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))
        .map(|value| value / 100.0)
        .unwrap_or(0.08)
}

fn save_scattered_stone_density(density: f32) -> std::io::Result<()> {
    write_settings_section("legacy_stone_density", &format!("{:.1}\n", density * 100.0))
}

fn load_tree_density() -> f32 {
    read_settings_section("legacy_tree_density").ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))
        .map(|value| value / 100.0)
        .unwrap_or(0.08)
}

fn save_tree_density(density: f32) -> std::io::Result<()> {
    write_settings_section("legacy_tree_density", &format!("{:.1}\n", density * 100.0))
}

fn load_biome_natural_densities() -> ([f32; 5], [f32; 5]) {
    let old_stone = load_scattered_stone_density();
    let old_tree = load_tree_density();
    let mut stones = [0.0, 0.0, 0.0, old_stone, 0.0];
    let mut trees = [old_tree; 5];
    if let Ok(contents) = read_settings_section("biome_natural_density") {
        let values: Vec<f32> = contents.lines().filter_map(|line| line.trim().parse().ok()).collect();
        for i in 0..5 {
            if let Some(v) = values.get(i).copied().filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) { stones[i] = v; }
            if let Some(v) = values.get(i + 5).copied().filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) { trees[i] = v; }
        }
    }
    (stones, trees)
}

fn save_biome_natural_densities(stones: &[f32; 5], trees: &[f32; 5]) -> std::io::Result<()> {
    let mut contents = String::new();
    for value in stones.iter().chain(trees.iter()) {
        contents.push_str(&format!("{value:.4}\n"));
    }
    write_settings_section("biome_natural_density", &contents)
}

fn load_biome_rock_settings() -> ([f32; 5], [f32; 5]) {
    let mut sizes = [1.0; 5];
    let mut frequencies = [1.0; 5];
    if let Ok(contents) = read_settings_section("biome_rock") {
        let values: Vec<f32> = contents.lines().filter_map(|line| line.trim().parse().ok()).collect();
        for i in 0..5 {
            if let Some(value) = values.get(i).copied().filter(|v| v.is_finite() && (0.1..=5.0).contains(v)) { sizes[i] = value; }
            if let Some(value) = values.get(i + 5).copied().filter(|v| v.is_finite() && (0.0..=3.0).contains(v)) { frequencies[i] = value; }
        }
    }
    (sizes, frequencies)
}

fn save_biome_rock_settings(sizes: &[f32; 5], frequencies: &[f32; 5]) -> std::io::Result<()> {
    let mut contents = String::new();
    for value in sizes.iter().chain(frequencies.iter()) {
        contents.push_str(&format!("{value:.3}\n"));
    }
    write_settings_section("biome_rock", &contents)
}

fn load_biome_formation_settings(settings: &GenerationSettings) -> [BiomeFormationSettings; 5] {
    let fallback = BiomeFormationSettings::from_generation(settings);
    let mut result = [fallback; 5];
    let Ok(contents) = read_settings_section("biome_formations") else { return result; };
    let mut values: Vec<f32> = contents.lines().filter_map(|line| line.trim().parse().ok()).collect();
    if values.iter().any(|value| !value.is_finite()) { return result; }

    // Migra o formato antigo (9 valores por bioma) para o novo formato.
    if values.len() == 45 {
        let old = values;
        values = Vec::with_capacity(60);
        for i in 0..5 {
            let v = &old[i * 9..i * 9 + 9];
            let raw = [v[6].max(0.0), v[7].max(0.0), v[2].max(0.0)];
            let sum = raw.iter().sum::<f32>();
            let shares = if sum > 0.0 {
                [raw[0] * 100.0 / sum, raw[1] * 100.0 / sum, raw[2] * 100.0 / sum]
            } else { [30.0, 30.0, 40.0] };
            values.extend_from_slice(&[
                35.0, shares[0], shares[1], shares[2],
                v[0] * 2.0, v[0], v[0] * 0.5,
                v[1], v[3], v[4], v[5], v[8],
            ]);
        }
    }
    if values.len() != 60 { return result; }

    for i in 0..5 {
        let base = i * 12;
        let v = &values[base..base + 12];
        let sum = v[1] + v[2] + v[3];
        if !(0.0..=100.0).contains(&v[0])
            || v[1..=3].iter().any(|value| !(0.0..=100.0).contains(value))
            || (sum - 100.0).abs() > 0.001
            || v[4..=6].iter().any(|value| *value < 0.0)
            || !(0.1..=5.0).contains(&v[7]) || !(0.0..=5.0).contains(&v[8])
            || !(0.0..=1.0).contains(&v[9]) || !(0.01..=2.0).contains(&v[10])
            || (v[11] != 0.0 && v[11] != 1.0) {
            return [fallback; 5];
        }
        result[i] = BiomeFormationSettings {
            mountain_occupancy: v[0],
            large_group_frequency: v[1],
            medium_group_frequency: v[2],
            small_group_frequency: v[3],
            large_mountain_size: v[4],
            medium_mountain_size: v[5],
            small_mountain_size: v[6],
            mountain_spacing: v[7],
            irregularity: v[8],
            regional_concentration: v[9],
            detail: v[10],
            fill_mountain_holes: v[11] >= 0.5,
        };
    }
    result
}

fn save_biome_formation_settings(formations: &[BiomeFormationSettings; 5]) -> std::io::Result<()> {
    let mut contents = String::new();
    for f in formations {
        for value in [f.mountain_occupancy, f.large_group_frequency, f.medium_group_frequency,
            f.small_group_frequency, f.large_mountain_size, f.medium_mountain_size,
            f.small_mountain_size, f.mountain_spacing, f.irregularity,
            f.regional_concentration, f.detail, if f.fill_mountain_holes { 1.0 } else { 0.0 }] {
            contents.push_str(&format!("{value:.4}\n"));
        }
    }
    write_settings_section("biome_formations", &contents)
}

enum MenuAction { None, Save, Reset }

fn draw_dev_menu(fields: &mut [String; 140], focused: &mut usize, page: &mut usize, biome_tab: &mut usize, water_tab: &mut usize, debug_tab: &mut usize, visualize_biomes: &mut bool, visualize_natural_elements: &mut bool, scroll: &mut f32, status: &mut String, debug_options: &mut [bool; 9]) -> MenuAction {
    let sw = screen_width();
    let sh = screen_height();
    let (mx, my) = mouse_position();
    let clicked = is_mouse_button_pressed(MouseButton::Left);
    let sidebar_w = (sw * 0.24).clamp(210.0, 300.0);
    let content_x = sidebar_w + 42.0;
    let input_x = content_x + 350.0;
    let input_w = (sw - input_x - 48.0).max(120.0);
    let button_y = sh - 62.0;
    let list_top = if *page == 4 || *page == 3 || *page == 2 { 174.0 } else { 112.0 };
    let list_bottom = button_y - 36.0;
    let list_height = (list_bottom - list_top).max(80.0);

    draw_rectangle(0.0, 0.0, sw, sh, Color::from_rgba(20, 23, 29, 255));
    draw_rectangle(0.0, 0.0, sidebar_w, sh, Color::from_rgba(30, 35, 44, 255));
    draw_text("MENU DE DESENVOLVEDOR", 28.0, 42.0, 25.0, WHITE);
    draw_text("FERRAMENTAS", 28.0, 94.0, 17.0, GRAY);

    for (i, (page_id, label)) in [(1usize, "Camera"), (2, "Corpos d'água"), (3, "Debug"), (4, "Formação de pedra")].iter().enumerate() {
        let rect = Rect::new(12.0, 112.0 + i as f32 * 58.0, sidebar_w - 24.0, 48.0);
        let active = *page == *page_id;
        let hover = rect.contains(vec2(mx, my));
        draw_rectangle(rect.x, rect.y, rect.w, rect.h,
            if active { Color::from_rgba(66, 83, 105, 255) }
            else if hover { Color::from_rgba(52, 61, 74, 255) }
            else { Color::from_rgba(38, 45, 56, 255) });
        draw_text(label, 27.0, rect.y + 31.0, 20.0, WHITE);
        if clicked && rect.contains(vec2(mx, my)) {
            *page = *page_id;
            *focused=match *page_id{1=>4,2=>if *water_tab==0 {19} else {100+(*water_tab-1)*8},4=>27,_=>0};
            *scroll = 0.0;
        }
    }

    let row_height = if *page == 1 { 105.0 } else if *page == 2 { 70.0 } else if *page == 4 { 66.0 } else { 54.0 };
    let row_count = if *page == 1 { 4 } else if *page == 2 { 8 } else if *page == 4 { if *biome_tab == 0 { 2 } else { 14 } } else if *page == 3 { if *debug_tab == 0 { 9 } else { 1 } } else { 8 };
    let max_scroll = (row_count as f32 * row_height - list_height).max(0.0);
    *scroll = (*scroll).clamp(0.0, max_scroll);
    if my >= list_top && my <= list_bottom && mx >= sidebar_w && is_mouse_button_down(MouseButton::Left) == false {
        let (_, wheel_y) = mouse_wheel();
        if wheel_y != 0.0 {
            *scroll = (*scroll - wheel_y * row_height * 2.0).clamp(0.0, max_scroll);
        }
    }

    if *page == 0 {
        draw_text("Formacoes de pedras", content_x, 43.0, 30.0, WHITE);
        draw_text("Ajuste a escala, distribuicao e formato das massas rochosas.", content_x, 75.0, 17.0, LIGHTGRAY);
        let labels = ["Tamanho das montanhas", "Distância entre montanhas",
            "Quantidade de grupos pequenos", "Irregularidade", "Intensidade da concentração regional",
            "Altura das pedras", "Detalhamento das formações", "Quantidade de grupos grandes",
            "Quantidade de grupos médios", "Buracos dentro das montanhas"];
        let descriptions = ["Aumenta ou reduz o tamanho das formações.", "Afasta ou aproxima as regiões de concentração rochosa.",
            "Controla a frequência de agrupamentos pequenos.", "Aumenta ou suaviza as deformações dos contornos.",
            "Aumenta a diferença entre regiões abertas e rochosas.", "Altera a altura vertical das pedras.",
            "Controla os recortes e detalhes menores.", "Controla a frequência das grandes formações (0 a 3; padrão 1).",
            "Controla a frequência das formações médias (0 a 3; padrão 1).",
            "1 preenche cavidades de uma célula cercadas por montanha; 0 mantém os buracos."];
        const FIELD_MAP: [usize; 10] = [8, 9, 10, 11, 12, 3, 1, 50, 51, 52];
        for i in 0..10 {
            let y = list_top + i as f32 * row_height - *scroll;
            if y < list_top || y + row_height > list_bottom { continue; }
            let field = FIELD_MAP[i];
            let rect = Rect::new(input_x, y + 5.0, input_w, 38.0);
            draw_text(labels[i], content_x, y + 23.0, 21.0, WHITE);
            draw_text(descriptions[i], content_x, y + 48.0, 15.0, GRAY);
            let hover = rect.contains(vec2(mx, my));
            draw_rectangle(rect.x, rect.y, rect.w, rect.h,
                if *focused == field { Color::from_rgba(55, 76, 101, 255) }
                else if hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.5,
                if *focused == field { SKYBLUE } else { GRAY });
            draw_text(&fields[field], rect.x + 10.0, rect.y + 27.0, 22.0, WHITE);
            if clicked && rect.contains(vec2(mx, my)) { *focused = field; }
        }
        draw_text("Role para ver todos os parametros e suas descricoes", content_x, button_y - 15.0, 15.0, LIGHTGRAY);
    } else if *page==1 {
        draw_text("Camera",content_x,58.0,30.0,WHITE);
        draw_text("Configure a movimentacao e os limites de zoom.", content_x, 88.0, 17.0, LIGHTGRAY);
        let labels = ["Velocidade de movimento", "Zoom minimo", "Zoom maximo", "Avanco do zoom"];
        let descriptions = ["Velocidade de deslocamento da camera.", "Menor nivel de zoom permitido.",
            "Maior nivel de zoom permitido.", "Variacao do zoom a cada passo do scroll."];
        for i in 0..4 {
            let index = 4 + i;
            let y = list_top + i as f32 * row_height - *scroll;
            if y < list_top || y + row_height > list_bottom { continue; }
            draw_text(labels[i], content_x, y + 8.0, 23.0, WHITE);
            draw_text(descriptions[i], content_x, y + 35.0, 17.0, GRAY);
            let rect = Rect::new(input_x, y - 14.0, input_w, 48.0);
            let hover = rect.contains(vec2(mx, my));
            draw_rectangle(rect.x, rect.y, rect.w, rect.h,
                if *focused == index { Color::from_rgba(55, 76, 101, 255) }
                else if hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.5,
                if *focused == index { SKYBLUE } else { GRAY });
            draw_text(&fields[index], rect.x + 12.0, rect.y + 32.0, 22.0, WHITE);
            if clicked && rect.contains(vec2(mx, my)) { *focused = index; }
        }
    } else if *page == 2 {
        draw_text("Corpos d'água",content_x,58.0,30.0,WHITE);
        draw_text("Configure rios e lagos de forma independente em cada bioma.",content_x,88.0,17.0,LIGHTGRAY);
        let tabs=["Geral","Planícies","Regiões montanhosas","Bosque","Campo de pedra","Pântano"];
        let gap=7.0; let tab_width=((sw-content_x-42.0)-gap*5.0)/6.0;
        for (i,label) in tabs.iter().enumerate() {
            let rect=Rect::new(content_x+i as f32*(tab_width+gap),112.0,tab_width,42.0);
            let hover=rect.contains(vec2(mx,my));
            draw_rectangle(rect.x,rect.y,rect.w,rect.h,if *water_tab==i {Color::from_rgba(66,83,105,255)} else if hover {Color::from_rgba(55,61,72,255)} else {Color::from_rgba(39,44,54,255)});
            draw_rectangle_lines(rect.x,rect.y,rect.w,rect.h,1.0,if *water_tab==i {SKYBLUE}else{GRAY});
            let fs=if i==2||i==4 {15.0}else{17.0}; let tw=measure_text(label,None,fs as u16,1.0).width;
            draw_text(label,rect.x+(rect.w-tw)*0.5,rect.y+27.0,fs,WHITE);
            if clicked&&rect.contains(vec2(mx,my)){*water_tab=i;*scroll=0.0;*focused=if i==0 {19}else{100+(i-1)*8};}
        }
        let labels=["Raridade dos lagos","Raridade dos rios","Largura do rio","Comprimento do rio","Distância","Sinuosidade do rio","Tamanho do lago","Sinuosidade do lago"];
        let descriptions=["Chance de uma região gerar um lago (0 a 1).","Chance de uma região gerar um rio (0 a 1).","Controla apenas a largura dos rios.","Controla apenas o comprimento dos rios.","Distância entre regiões que podem gerar água.","Aumenta ou suaviza as curvas dos rios.","Aumenta ou reduz o tamanho geral dos lagos.","Deforma a margem dos lagos, criando contornos mais sinuosos."];
        for i in 0..8 { let index=if *water_tab==0 {19+i} else {100+(*water_tab-1)*8+i}; let y=list_top+i as f32*row_height-*scroll; if y < list_top || y + row_height > list_bottom { continue; } let rect=Rect::new(input_x,y+5.0,input_w,38.0);
            draw_text(labels[i],content_x,y+20.0,21.0,WHITE); draw_text(descriptions[i],content_x,y+43.0,14.0,GRAY);
            let hover=rect.contains(vec2(mx,my)); draw_rectangle(rect.x,rect.y,rect.w,rect.h,if *focused==index{Color::from_rgba(55,76,101,255)}else if hover{Color::from_rgba(55,61,72,255)}else{Color::from_rgba(39,44,54,255)});
            draw_rectangle_lines(rect.x,rect.y,rect.w,rect.h,1.5,if *focused==index{SKYBLUE}else{GRAY}); draw_text(&fields[index],rect.x+10.0,rect.y+27.0,22.0,WHITE);
            if clicked&&rect.contains(vec2(mx,my)){*focused=index;}
        }
    } else if *page == 4 {
        draw_text("Formação de pedra", content_x, 58.0, 30.0, WHITE);
        draw_text("Selecione um bioma para visualizar e editar suas configurações.", content_x, 88.0, 17.0, LIGHTGRAY);

        let tabs = ["Geral", "Planícies", "Regiões montanhosas", "Bosque", "Campo de pedra", "Pântano"];
        let gap = 7.0;
        let tab_width = ((sw - content_x - 42.0) - gap * 5.0) / 6.0;
        for (i, label) in tabs.iter().enumerate() {
            let rect = Rect::new(content_x + i as f32 * (tab_width + gap), 112.0, tab_width, 42.0);
            let hover = rect.contains(vec2(mx, my));
            draw_rectangle(rect.x, rect.y, rect.w, rect.h,
                if *biome_tab == i { Color::from_rgba(66, 83, 105, 255) }
                else if hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.0,
                if *biome_tab == i { SKYBLUE } else { GRAY });
            let font_size = if i == 2 || i == 4 { 15.0 } else { 17.0 };
            let text_width = measure_text(label, None, font_size as u16, 1.0).width;
            draw_text(label, rect.x + (rect.w - text_width) * 0.5, rect.y + 27.0, font_size, WHITE);
            if clicked && rect.contains(vec2(mx, my)) {
                *biome_tab = i;
                *scroll = 0.0;
                *focused = if i == 0 { 27 } else { 30 + (i - 1) * 14 };
            }
        }

        let visible_count = if *biome_tab == 0 { 2 } else { 14 };
        for row in 0..visible_count {
            let (field_index, label, description) = if *biome_tab == 0 {
                if row == 0 {
                    (27, "Tamanho dos biomas", "Multiplicador global do tamanho das regiões.")
                } else {
                    (3, "Altura das pedras", "Altura global das formações rochosas.")
                }
            } else {
                let biome_index = *biome_tab - 1;
                let base = 30 + biome_index * 14;
                let labels = ["Ocupação de montanhas", "Frequência de montanhas grandes",
                    "Frequência de montanhas médias", "Frequência de montanhas pequenas",
                    "Tamanho de montanhas grandes", "Tamanho de montanhas médias",
                    "Tamanho de montanhas pequenas", "Distância entre montanhas",
                    "Irregularidade", "Intensidade da concentração regional",
                    "Detalhamento das formações", "Preencher buracos nas montanhas",
                    "Quantidade de pedras", "Quantidade de árvores"];
                let descriptions = ["Área do bioma ocupada por montanhas (0 a 100%).",
                    "Participação das formações grandes na distribuição (0 a 100%).",
                    "Participação das formações médias na distribuição (0 a 100%).",
                    "Participação das formações pequenas na distribuição (0 a 100%).",
                    "Dimensão das formações grandes; 0 desativa esse tipo.",
                    "Dimensão das formações médias; 0 desativa esse tipo.",
                    "Dimensão das formações pequenas; 0 desativa esse tipo.",
                    "Distância entre regiões de concentração.",
                    "Intensidade das deformações dos contornos.",
                    "Variação regional da concentração.",
                    "Detalhes dos contornos das formações.",
                    "1 preenche cavidades cercadas; 0 mantém os buracos.",
                    "Quantidade de pedras isoladas neste bioma (0 a 100%).",
                    "Quantidade de árvores neste bioma (0 a 100%)."];
                let index = base + row;
                (index, labels[row], descriptions[row])
            };
            let y = list_top + row as f32 * row_height - *scroll;
            let rect = Rect::new(input_x, y + 5.0, input_w, 38.0);
            draw_text(label, content_x, y + 19.0, 19.0, WHITE);
            draw_text(description, content_x, y + 43.0, 14.0, GRAY);
            let hover = rect.contains(vec2(mx, my));
            draw_rectangle(rect.x, rect.y, rect.w, rect.h,
                if *focused == field_index { Color::from_rgba(55, 76, 101, 255) }
                else if hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.5,
                if *focused == field_index { SKYBLUE } else { GRAY });
            draw_text(&fields[field_index], rect.x + 10.0, rect.y + 27.0, 22.0, WHITE);
            if clicked && rect.contains(vec2(mx, my)) { *focused = field_index; }
        }
    } else {
        draw_text("Debug", content_x, 58.0, 30.0, WHITE);
        draw_text("Configure os parametros de depuracao e a visualizacao dos biomas.", content_x, 88.0, 17.0, LIGHTGRAY);
        let tabs = ["Parametros", "Geral"];
        let gap = 10.0;
        let tab_width = ((sw - content_x - 42.0) - gap) / 2.0;
        for (i, label) in tabs.iter().enumerate() {
            let rect = Rect::new(content_x + i as f32 * (tab_width + gap), 112.0, tab_width, 42.0);
            let hover = rect.contains(vec2(mx, my));
            draw_rectangle(rect.x, rect.y, rect.w, rect.h,
                if *debug_tab == i { Color::from_rgba(66, 83, 105, 255) }
                else if hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.0,
                if *debug_tab == i { SKYBLUE } else { GRAY });
            let text_width = measure_text(label, None, 19, 1.0).width;
            draw_text(label, rect.x + (rect.w - text_width) * 0.5, rect.y + 27.0, 19.0, WHITE);
            if clicked && rect.contains(vec2(mx, my)) {
                *debug_tab = i;
                *scroll = 0.0;
            }
        }

        if *debug_tab == 0 {
            draw_text("Escolha individualmente quais dados aparecem ao pressionar Tab.", content_x, 166.0, 16.0, LIGHTGRAY);
            let labels = ["FPS", "Uso da CPU", "Uso da GPU 3D", "Uso da RAM",
                "Posicao da camera X", "Posicao da camera Y", "Chunks carregados", "Zoom atual", "Grid"];
            let descriptions = ["Quadros por segundo.", "Percentual de uso do processador.",
                "Percentual de uso 3D da placa de video.", "Percentual e memoria utilizada/total.",
                "Coordenada horizontal da camera.", "Coordenada vertical da camera.",
                "Quantidade de chunks mantidos na memoria.", "Nivel atual de zoom da camera.",
                "Exibe a grade do mundo alinhada às células de geração; acompanha o zoom da câmera."];
            for i in 0..9 {
                let y = list_top + i as f32 * row_height - *scroll;
                if y < list_top || y + row_height > list_bottom { continue; }
                draw_text(labels[i], content_x, y + 19.0, 21.0, WHITE);
                draw_text(descriptions[i], content_x, y + 42.0, 15.0, GRAY);
                let rect = Rect::new(input_x, y + 3.0, 42.0, 34.0);
                let hover = rect.contains(vec2(mx, my));
                draw_rectangle(rect.x, rect.y, rect.w, rect.h,
                    if debug_options[i] { Color::from_rgba(42, 125, 76, 255) }
                    else if hover { Color::from_rgba(55, 61, 72, 255) }
                    else { Color::from_rgba(39, 44, 54, 255) });
                draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.5, GRAY);
                draw_text(if debug_options[i] { "ON" } else { "OFF" }, rect.x + 7.0, rect.y + 24.0, 17.0, WHITE);
                if clicked && rect.contains(vec2(mx, my)) { debug_options[i] = !debug_options[i]; }
            }
        } else {
            draw_text("Visualizacao de biomas", content_x, list_top + 22.0, 23.0, WHITE);
            draw_text("Aplica cores fortes ao chao para identificar cada regiao.", content_x, list_top + 48.0, 16.0, GRAY);
            let toggle = Rect::new(input_x, list_top + 5.0, 64.0, 38.0);
            let hover = toggle.contains(vec2(mx, my));
            draw_rectangle(toggle.x, toggle.y, toggle.w, toggle.h,
                if *visualize_biomes { Color::from_rgba(42, 125, 76, 255) }
                else if hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(toggle.x, toggle.y, toggle.w, toggle.h, 1.5, GRAY);
            draw_text(if *visualize_biomes { "ON" } else { "OFF" }, toggle.x + 15.0, toggle.y + 25.0, 18.0, WHITE);
            if clicked && toggle.contains(vec2(mx, my)) {
                *visualize_biomes = !*visualize_biomes;
                VISUALIZE_BIOMES.store(*visualize_biomes, Ordering::Relaxed);
            }

            draw_text("Visualizacao de elementos naturais", content_x, list_top + 91.0, 23.0, WHITE);
            draw_text("Exibe ou oculta pedras, agua e arvores.", content_x, list_top + 117.0, 16.0, GRAY);
            let natural_toggle = Rect::new(input_x, list_top + 74.0, 64.0, 38.0);
            let natural_hover = natural_toggle.contains(vec2(mx, my));
            draw_rectangle(natural_toggle.x, natural_toggle.y, natural_toggle.w, natural_toggle.h,
                if *visualize_natural_elements { Color::from_rgba(42, 125, 76, 255) }
                else if natural_hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(natural_toggle.x, natural_toggle.y, natural_toggle.w, natural_toggle.h, 1.5, GRAY);
            draw_text(if *visualize_natural_elements { "ON" } else { "OFF" }, natural_toggle.x + 15.0, natural_toggle.y + 25.0, 18.0, WHITE);
            if clicked && natural_toggle.contains(vec2(mx, my)) {
                *visualize_natural_elements = !*visualize_natural_elements;
                VISUALIZE_NATURAL_ELEMENTS.store(*visualize_natural_elements, Ordering::Relaxed);
            }

            let legend = [
                ("Planicies", Color::from_rgba(25, 220, 65, 255)),
                ("Regioes montanhosas", Color::from_rgba(255, 220, 0, 255)),
                ("Bosque", Color::from_rgba(240, 35, 35, 255)),
                ("Campo de pedra", Color::from_rgba(25, 105, 255, 255)),
                ("Pantano", Color::from_rgba(185, 45, 230, 255)),
            ];
            for (i, (label, color)) in legend.iter().enumerate() {
                let y = list_top + 142.0 + i as f32 * 43.0;
                draw_rectangle(content_x, y, 28.0, 28.0, *color);
                draw_rectangle_lines(content_x, y, 28.0, 28.0, 1.0, WHITE);
                draw_text(label, content_x + 42.0, y + 21.0, 19.0, WHITE);
            }
        }
    }

    if *page != 3 {
    for ch in std::iter::from_fn(get_char_pressed) {
        if ch.is_ascii_digit() || ch == '.' || ch == '-' || ch == '+' || ch == 'e' || ch == 'E' {
            fields[*focused].push(ch);
        }
    }
    if is_key_pressed(KeyCode::Backspace) { fields[*focused].pop(); }
    let save_rect = Rect::new(content_x, button_y, 150.0, 42.0);    let reset_rect = Rect::new(content_x + 166.0, button_y, 150.0, 42.0);
    draw_rectangle(save_rect.x, save_rect.y, save_rect.w, save_rect.h, Color::from_rgba(42, 125, 76, 255));
    draw_text("Salvar", save_rect.x + 48.0, save_rect.y + 29.0, 21.0, WHITE);
    draw_rectangle(reset_rect.x, reset_rect.y, reset_rect.w, reset_rect.h, Color::from_rgba(125, 75, 48, 255));
    draw_text("Desfazer", reset_rect.x + 30.0, reset_rect.y + 29.0, 21.0, WHITE);
    if !status.is_empty() { draw_text(status, content_x, sh - 12.0, 14.0, YELLOW); }
    if clicked && save_rect.contains(vec2(mx, my)) { return MenuAction::Save; }
    if clicked && reset_rect.contains(vec2(mx, my)) { return MenuAction::Reset; }
    }
    MenuAction::None
}

fn draw_performance_overlay(
    fps: f32,
    cpu_usage: f32,
    gpu_usage: Option<f32>,
    memory_used_mb: f64,
    memory_total_mb: f64,
    camera_center: Vec2,
    loaded_chunks: usize,
    zoom: f32,
    debug_options: &[bool; 8],
) {
    let left = 12.0;
    let top = 12.0;
    let line_height = 21.0;
    let ram_percentage = if memory_total_mb > 0.0 {
        (memory_used_mb / memory_total_mb * 100.0).clamp(0.0, 100.0)
    } else { 0.0 };
    let left_values = [
        format!("FPS: {:.0}", fps),
        format!("CPU: {:.1}%", cpu_usage),
        gpu_usage.map(|value| format!("GPU 3D: {:.1}%", value))
            .unwrap_or_else(|| "GPU 3D: N/D".to_owned()),
        format!("RAM: {:.1}% ({:.0}/{:.0} MB)", ram_percentage, memory_used_mb, memory_total_mb),
    ];
    let right_values = [
        format!("Camera X: {:.1}", camera_center.x),
        format!("Camera Y: {:.1}", camera_center.y),
        format!("Chunks carregados: {}", loaded_chunks),
        format!("Zoom: {:.2}x", zoom),
    ];
    let left_visible: Vec<&String> = left_values.iter().enumerate()
        .filter_map(|(i, value)| if debug_options[i] { Some(value) } else { None }).collect();
    let right_visible: Vec<&String> = right_values.iter().enumerate()
        .filter_map(|(i, value)| if debug_options[i + 4] { Some(value) } else { None }).collect();

    let panel_padding = 16.0;
    if !left_visible.is_empty() {
        let panel_height = line_height * left_visible.len() as f32 + panel_padding;
        draw_rectangle(12.0, 12.0, 300.0, panel_height, Color::from_rgba(10, 14, 20, 190));
        for (index, value) in left_visible.iter().enumerate() {
            draw_text(value, 22.0, 35.0 + index as f32 * line_height, 18.0, WHITE);
        }
    }
    if !right_visible.is_empty() {
        let right_width = 245.0;
        let panel_height = line_height * right_visible.len() as f32 + panel_padding;
        let right = screen_width() - right_width - 12.0;
        draw_rectangle(right, 12.0, right_width, panel_height, Color::from_rgba(10, 14, 20, 190));
        for (index, value) in right_visible.iter().enumerate() {
            draw_text(value, right + 10.0, 35.0 + index as f32 * line_height, 18.0, WHITE);
        }
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    if let Err(error) = migrate_legacy_settings() {
        eprintln!("Nao foi possivel migrar as configuracoes antigas: {error}");
    }
    let mut camera_center = Vec2::ZERO;
    let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
    let mut pending_chunks: VecDeque<(i32, i32)> = VecDeque::new();
    let mut queued_chunks: HashSet<(i32, i32)> = HashSet::new();
    let mut in_progress_chunks: HashSet<(i32, i32)> = HashSet::new();
    let mut generation_epoch = 0_u64;
    let generation_epoch_shared = Arc::new(AtomicU64::new(generation_epoch));
    let (generation_tx, generation_rx) = mpsc::channel::<ChunkGenerationTask>();
    let (completed_tx, completed_rx) = mpsc::channel::<GeneratedChunk>();
    let generation_rx = Arc::new(Mutex::new(generation_rx));
    for worker_index in 0..CHUNK_WORKERS {
        let worker_epoch = Arc::clone(&generation_epoch_shared);
        let worker_rx = Arc::clone(&generation_rx);
        let worker_tx = completed_tx.clone();
        std::thread::Builder::new()
            .name(format!("chunk-generation-{worker_index}"))
            .spawn(move || {
                // Cada worker mantém seu próprio cache para evitar contenção
                // durante a geração paralela de chunks.
                let mut base_cell_cache: HashMap<(i32, i32), bool> = HashMap::new();
                let mut cache_epoch = 0_u64;
                loop {
                    // O mutex é liberado imediatamente após receber a tarefa;
                    // a geração em si acontece fora do lock.
                    let task_result = {
                        let receiver = worker_rx.lock().unwrap();
                        receiver.recv()
                    };
                    let Ok(task) = task_result else { break };

                    if task.epoch != worker_epoch.load(Ordering::Relaxed) {
                        continue;
                    }
                    if task.epoch != cache_epoch {
                        base_cell_cache.clear();
                        cache_epoch = task.epoch;
                    }
                    let data = generate_chunk(
                        task.x,
                        task.y,
                        &task.settings,
                        &task.water_settings,
                        &task.biome_formations,
                        &mut base_cell_cache,
                    );
                    if base_cell_cache.len() > 131_072 {
                        base_cell_cache.clear();
                    }
                    if task.epoch != worker_epoch.load(Ordering::Relaxed) {
                        continue;
                    }
                    if worker_tx.send(GeneratedChunk {
                        x: task.x,
                        y: task.y,
                        epoch: task.epoch,
                        data,
                    }).is_err() {
                        break;
                    }
                }
            })
            .expect("Nao foi possivel iniciar uma thread de geracao de chunks");
    }
    drop(completed_tx);
    let mut settings=load_generation_settings();
    let mut biome_formations = load_biome_formation_settings(&settings);
    let mut camera_settings=load_camera_settings();
    let initial_water_settings=load_water_settings();
    let mut water_settings=std::array::from_fn(|i| load_water_settings_from_section(water_settings_section(i), initial_water_settings));
    let mut biome_size = load_biome_size();
    set_biome_size(biome_size);
    let mut stone_density = load_scattered_stone_density();
    set_scattered_stone_density(stone_density);
    let mut trees_density = load_tree_density();
    set_tree_density(trees_density);
    let (initial_stone_densities, initial_tree_densities) = load_biome_natural_densities();
    for i in 0..5 {
        let biome = [Biome::Plains, Biome::Mountainous, Biome::Woodland, Biome::Stonefield, Biome::Swamp][i];
        set_biome_stone_density(biome, initial_stone_densities[i]);
        set_biome_tree_density(biome, initial_tree_densities[i]);
    }
    let initial_distance = CAMERA_HEIGHT;
    let initial_half_height = initial_distance * (48.0_f32.to_radians() * 0.5).tan();
    let initial_half_width = initial_half_height * (screen_width() / screen_height());
    update_loaded_chunks(camera_center, initial_half_width, initial_half_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations);
    let mut zoom = 1.0_f32.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
    let mut target_zoom = zoom;
    let mut paused = false;
    let mut show_performance = false;
    let mut debug_options = [true; 9];
    let mut system_info = sysinfo::System::new();
    let mut gpu_counter = GpuUsageCounter::new();
    let mut gpu_usage = None;
    let mut last_system_refresh = Instant::now();
    let mut cpu_usage = 0.0_f32;
    let mut memory_used_mb = 0.0_f64;
    let mut memory_total_mb = 0.0_f64;
    let mut draft_fields: [String; 140] = std::array::from_fn(|_| String::new());
    draft_fields[0] = settings.broad.to_string();
    draft_fields[1] = settings.detail.to_string();
    draft_fields[2] = settings.island_threshold.to_string();
    draft_fields[3] = settings.rock_height.to_string();
    draft_fields[4] = camera_settings.move_speed.to_string();
    draft_fields[5] = camera_settings.min_zoom.to_string();
    draft_fields[6] = camera_settings.max_zoom.to_string();
    draft_fields[7] = camera_settings.zoom_step.to_string();
    draft_fields[8] = settings.mountain_size.to_string();
    draft_fields[9] = settings.mountain_spacing.to_string();
    draft_fields[10] = settings.small_group_frequency.to_string();
    draft_fields[11] = settings.irregularity.to_string();
    draft_fields[12] = settings.regional_concentration.to_string();
    draft_fields[13] = settings.warp_amount.to_string();
    draft_fields[14] = settings.region_scale.to_string();
    draft_fields[15] = settings.broad_weight.to_string();
    draft_fields[16] = settings.medium_weight.to_string();
    draft_fields[17] = settings.detail_weight.to_string();
    draft_fields[18] = settings.cellular_neighbors.to_string();
    for (i, value) in [initial_water_settings.lake_rarity, initial_water_settings.river_rarity, initial_water_settings.river_width,
        initial_water_settings.river_length, initial_water_settings.distance, initial_water_settings.river_sinuosity,
        initial_water_settings.lake_size, initial_water_settings.lake_sinuosity].iter().enumerate() {
        draft_fields[19 + i] = value.to_string();
    }
    for i in 0..5 { for (offset,value) in water_values(water_settings[i]).iter().enumerate() { draft_fields[100+i*8+offset]=value.to_string(); } }
    draft_fields[27] = load_biome_size().to_string();
    draft_fields[28] = (load_scattered_stone_density() * 100.0).to_string();
    draft_fields[29] = (load_tree_density() * 100.0).to_string();
    for i in 0..5 {
        let base = 30 + i * 14;
        let f = biome_formations[i];
        for (offset, value) in [f.mountain_occupancy, f.large_group_frequency, f.medium_group_frequency,
            f.small_group_frequency, f.large_mountain_size, f.medium_mountain_size,
            f.small_mountain_size, f.mountain_spacing, f.irregularity,
            f.regional_concentration, f.detail].iter().enumerate() {
            draft_fields[base + offset] = value.to_string();
        }
        draft_fields[base + 11] = if f.fill_mountain_holes { "1" } else { "0" }.to_owned();
        draft_fields[base + 12] = (initial_stone_densities[i] * 100.0).to_string();
        draft_fields[base + 13] = (initial_tree_densities[i] * 100.0).to_string();
    }
    let mut focused_field = 0usize;
    let mut selected_page = 4usize;
    let mut menu_scroll = 0.0f32;
    let mut biome_tab = 0usize;
    let mut water_tab = 0usize;
    let mut debug_tab = 0usize;
    let mut visualize_biomes = false;
    let mut visualize_natural_elements = true;
    let mut menu_status = String::new();

    loop {
        let delta = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::Escape) { paused = !paused; }
        if is_key_pressed(KeyCode::Tab) { show_performance = !show_performance; }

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
        update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations);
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
        // Culling pelo retângulo visível da câmera, não por distância ao jogador.
        // Como a câmera olha verticalmente para baixo, os limites no chão são
        // derivados do FOV, da altura da câmera e da proporção da janela.
        let view_left = camera_center.x - half_view_width;
        let view_right = camera_center.x + half_view_width;
        let view_top = camera_center.y - half_view_height;
        let view_bottom = camera_center.y + half_view_height;

        // Calcula a faixa de chunks que pode cruzar a área visível.
        // O chunk imediatamente anterior também é incluído para preservar
        // a condição de interseção quando a câmera toca exatamente sua borda.
        let min_chunk_x = ((view_left / CHUNK_SIZE).floor() as i32).saturating_sub(1);
        let max_chunk_x = (view_right / CHUNK_SIZE).floor() as i32;
        let min_chunk_y = ((view_top / CHUNK_SIZE).floor() as i32).saturating_sub(1);
        let max_chunk_y = (view_bottom / CHUNK_SIZE).floor() as i32;

        // Consulta somente os chunks da região visível, em vez de percorrer
        // todo o HashMap, que também mantém chunks temporariamente em cache.
        for chunk_y in min_chunk_y..=max_chunk_y {
            for chunk_x in min_chunk_x..=max_chunk_x {
                let Some(chunk) = chunks.get(&(chunk_x, chunk_y)) else { continue };
                let left = chunk_x as f32 * CHUNK_SIZE;
                let top = chunk_y as f32 * CHUNK_SIZE;
                let visible = left + CHUNK_SIZE >= view_left && left <= view_right
                    && top + CHUNK_SIZE >= view_top && top <= view_bottom;
                if !visible { continue; }

                // O chão recebe as cores dos biomas independentemente das pedras.
                if !chunk.ground_mesh.indices.is_empty() {
                    draw_mesh(&chunk.ground_mesh);
                }

                // Perto: malha completa. Distância média: blocos 2x2.
                // Longe: blocos 4x4, com bem menos geometria.
                if VISUALIZE_NATURAL_ELEMENTS.load(Ordering::Relaxed) {
                    let mesh = if zoom >= 0.45 {
                        &chunk.mesh
                    } else if zoom >= 0.18 {
                        &chunk.medium_mesh
                    } else {
                        &chunk.far_mesh
                    };
                    // Pedras, arvores e agua ficam ocultas juntas nesta visualizacao.
                    if !mesh.indices.is_empty() {
                        draw_mesh(mesh);
                    }
                }
            }
        }

        // Grade 15x15 em coordenadas do mundo, alinhada às células de geração.
        // O centro acompanha a câmera; o tamanho visual muda com o zoom.
        if show_performance && debug_options[8] {
            let line_color = Color::from_rgba(0, 0, 0, 150);
            let center_cell_x = (camera_center.x / ROCK_GRID).floor() * ROCK_GRID;
            let center_cell_y = (camera_center.y / ROCK_GRID).floor() * ROCK_GRID;
            let min_x = center_cell_x - ROCK_GRID * 7.0;
            let max_x = min_x + ROCK_GRID * 15.0;
            let min_y = center_cell_y - ROCK_GRID * 7.0;
            let max_y = min_y + ROCK_GRID * 15.0;
            for i in 0..=15 {
                let x = min_x + i as f32 * ROCK_GRID;
                let y = min_y + i as f32 * ROCK_GRID;
                draw_line_3d(vec3(x, 0.5, min_y), vec3(x, 0.5, max_y), line_color);
                draw_line_3d(vec3(min_x, 0.5, y), vec3(max_x, 0.5, y), line_color);
            }
        }

        set_default_camera();
        if show_performance {
            if last_system_refresh.elapsed() >= Duration::from_millis(500) {
                system_info.refresh_cpu();
                system_info.refresh_memory();
                cpu_usage = system_info.global_cpu_info().cpu_usage();
                gpu_usage = gpu_counter.as_mut().and_then(GpuUsageCounter::refresh);
                memory_used_mb = system_info.used_memory() as f64 / 1_048_576.0;
                memory_total_mb = system_info.total_memory() as f64 / 1_048_576.0;
                last_system_refresh = Instant::now();
            }
            draw_performance_overlay(
                1.0 / get_frame_time().max(0.0001),
                cpu_usage,
                gpu_usage,
                memory_used_mb,
                memory_total_mb,
                camera_center,
                chunks.len(),
                zoom,
                &<[bool; 8]>::try_from(&debug_options[..8]).expect("o painel usa oito indicadores"),
            );
        }
        if paused {
            let action = draw_dev_menu(&mut draft_fields, &mut focused_field, &mut selected_page, &mut biome_tab, &mut water_tab, &mut debug_tab, &mut visualize_biomes, &mut visualize_natural_elements, &mut menu_scroll, &mut menu_status, &mut debug_options);
            match action {
                MenuAction::Save => {
                    if selected_page == 0 {
                        let parsed: Option<[f32; 10]> = (|| Some([
                            draft_fields[8].parse().ok()?, draft_fields[9].parse().ok()?,
                            draft_fields[10].parse().ok()?, draft_fields[11].parse().ok()?,
                            draft_fields[12].parse().ok()?, draft_fields[3].parse().ok()?,
                            draft_fields[1].parse().ok()?, draft_fields[50].parse().ok()?,
                            draft_fields[51].parse().ok()?, draft_fields[52].parse().ok()?,
                        ]))();
                        if let Some(v) = parsed {
                            let valid = v.iter().all(|x| x.is_finite())
                                && v[0] > 0.0 && v[1] > 0.0 && (0.0..=1.0).contains(&v[2])
                                && v[3] >= 0.0 && v[4] >= 0.0 && v[5] > 0.0
                                && v[6] > 0.0 && (0.0..=3.0).contains(&v[7])
                                && (0.0..=3.0).contains(&v[8]) && (v[9] == 0.0 || v[9] == 1.0);
                            if valid {
                                let updated = GenerationSettings {
                                    mountain_size:v[0], mountain_spacing:v[1], small_group_frequency:v[2],
                                    irregularity:v[3], regional_concentration:v[4], rock_height:v[5],
                                    detail:v[6], large_group_frequency:v[7], medium_group_frequency:v[8],
                                    fill_mountain_holes:v[9] >= 0.5, ..settings
                                };
                                match save_settings(&updated, &camera_settings) {
                                    Ok(()) => {
                                        settings = updated;
                                        generation_epoch = generation_epoch.wrapping_add(1);
                                        generation_epoch_shared.store(generation_epoch, Ordering::Relaxed);
                                        in_progress_chunks.clear();
                                        chunks.clear();
                                        pending_chunks.clear(); queued_chunks.clear();
                                        update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations);
                                        menu_status = "Parametros das formacoes salvos; mundo regenerado.".to_owned();
                                    }
                                    Err(e) => menu_status = format!("Nao foi possivel salvar: {}", e),
                                }
                            } else { menu_status = "Verifique os limites dos parametros; valores invalidos ou fora da faixa.".to_owned(); }
                        } else { menu_status = "Preencha todos os campos com numeros validos.".to_owned(); }
                    } else if selected_page == 2 {
                        let base=if water_tab==0 {19} else {100+(water_tab-1)*8};
                        let parsed: Option<[f32;8]>=(|| Some(std::array::from_fn(|i| draft_fields[base+i].parse::<f32>().unwrap_or(f32::NAN))))();
                        if let Some(v)=parsed {
                            let valid=v.iter().all(|x|x.is_finite())&&(0.0..=1.0).contains(&v[0])&&(0.0..=1.0).contains(&v[1])&&v[2]>0.0&&v[3]>0.0&&v[4]>0.0&&v[5]>=0.0&&v[6]>0.0&&v[7]>=0.0;
                            if valid {
                                let updated=water_settings_from_values(v);
                                let section=if water_tab==0 {"water"} else {water_settings_section(water_tab-1)};
                                match save_water_settings_section(section,&updated) {
                                    Ok(())=>{
                                        if water_tab>0 {water_settings[water_tab-1]=updated;}
                                        generation_epoch=generation_epoch.wrapping_add(1);
                                        generation_epoch_shared.store(generation_epoch,Ordering::Relaxed);
                                        in_progress_chunks.clear();chunks.clear();pending_chunks.clear();queued_chunks.clear();
                                        update_loaded_chunks(camera_center,half_view_width,half_view_height,&mut chunks,&mut pending_chunks,&mut queued_chunks,&mut in_progress_chunks,&generation_tx,&completed_rx,generation_epoch,&settings,&water_settings,&biome_formations);
                                        menu_status="Configuracoes dos corpos d'agua salvas; mundo regenerado.".to_owned();
                                    },
                                    Err(e)=>menu_status=format!("Nao foi possivel salvar: {}",e),
                                }
                            } else {menu_status="Valores invalidos: raridades entre 0 e 1; dimensoes e distancia maiores que zero.".to_owned();}
                        }
                    } else if selected_page == 4 {
                        let size = draft_fields[27].parse::<f32>().ok();
                        let rock_height = draft_fields[3].parse::<f32>().ok();
                        let parsed: Option<([BiomeFormationSettings; 5], [f32; 5], [f32; 5])> = (|| {
                            let mut parsed_formations = biome_formations;
                            let mut stone_densities = [0.0; 5];
                            let mut tree_densities = [0.0; 5];
                            for i in 0..5 {
                                let base = 30 + i * 14;
                                parsed_formations[i] = BiomeFormationSettings {
                                    mountain_occupancy: draft_fields[base].parse().ok()?,
                                    large_group_frequency: draft_fields[base + 1].parse().ok()?,
                                    medium_group_frequency: draft_fields[base + 2].parse().ok()?,
                                    small_group_frequency: draft_fields[base + 3].parse().ok()?,
                                    large_mountain_size: draft_fields[base + 4].parse().ok()?,
                                    medium_mountain_size: draft_fields[base + 5].parse().ok()?,
                                    small_mountain_size: draft_fields[base + 6].parse().ok()?,
                                    mountain_spacing: draft_fields[base + 7].parse().ok()?,
                                    irregularity: draft_fields[base + 8].parse().ok()?,
                                    regional_concentration: draft_fields[base + 9].parse().ok()?,
                                    detail: draft_fields[base + 10].parse().ok()?,
                                    fill_mountain_holes: {
                                        let value = draft_fields[base + 11].parse::<f32>().ok()?;
                                        if value != 0.0 && value != 1.0 { return None; }
                                        value >= 0.5
                                    },
                                };
                                stone_densities[i] = draft_fields[base + 12].parse::<f32>().ok()? / 100.0;
                                tree_densities[i] = draft_fields[base + 13].parse::<f32>().ok()? / 100.0;
                            }
                            Some((parsed_formations, stone_densities, tree_densities))
                        })();
                        if let (Some(size), Some(rock_height), Some((formations, stone_densities, tree_densities))) = (size, rock_height, parsed) {
                            let formation_values_valid = formations.iter().all(|f|
                                f.mountain_occupancy.is_finite() && (0.0..=100.0).contains(&f.mountain_occupancy)
                                && f.large_group_frequency.is_finite() && (0.0..=100.0).contains(&f.large_group_frequency)
                                && f.medium_group_frequency.is_finite() && (0.0..=100.0).contains(&f.medium_group_frequency)
                                && f.small_group_frequency.is_finite() && (0.0..=100.0).contains(&f.small_group_frequency)
                                && (f.large_group_frequency + f.medium_group_frequency + f.small_group_frequency - 100.0).abs() <= 0.001
                                && f.large_mountain_size.is_finite() && f.large_mountain_size >= 0.0
                                && f.medium_mountain_size.is_finite() && f.medium_mountain_size >= 0.0
                                && f.small_mountain_size.is_finite() && f.small_mountain_size >= 0.0
                                && f.mountain_spacing.is_finite() && (0.1..=5.0).contains(&f.mountain_spacing)
                                && f.irregularity.is_finite() && (0.0..=5.0).contains(&f.irregularity)
                                && f.regional_concentration.is_finite() && (0.0..=1.0).contains(&f.regional_concentration)
                                && f.detail.is_finite() && (0.01..=2.0).contains(&f.detail));
                            let valid = size.is_finite() && size > 0.0 && rock_height.is_finite() && rock_height > 0.0
                                && formation_values_valid
                                && stone_densities.iter().chain(tree_densities.iter()).all(|v| v.is_finite() && (0.0..=1.0).contains(v));
                            if valid {
                                let updated_settings = GenerationSettings { rock_height, ..settings };
                                match save_biome_size(size)
                                    .and_then(|_| save_biome_formation_settings(&formations))
                                    .and_then(|_| save_biome_natural_densities(&stone_densities, &tree_densities))
                                    .and_then(|_| save_settings(&updated_settings, &camera_settings)) {
                                    Ok(()) => {
                                        biome_size = size;
                                        settings = updated_settings;
                                        biome_formations = formations;
                                        draft_fields[3] = settings.rock_height.to_string();
                                        set_biome_size(biome_size);
                                        for i in 0..5 {
                                            let biome = [Biome::Plains, Biome::Mountainous, Biome::Woodland, Biome::Stonefield, Biome::Swamp][i];
                                            set_biome_stone_density(biome, stone_densities[i]);
                                            set_biome_tree_density(biome, tree_densities[i]);
                                        }
                                        generation_epoch = generation_epoch.wrapping_add(1);
                                        generation_epoch_shared.store(generation_epoch, Ordering::Relaxed);
                                        in_progress_chunks.clear(); chunks.clear(); pending_chunks.clear(); queued_chunks.clear();
                                        update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations);
                                        menu_status = "Configuracoes dos biomas salvas; mundo regenerado.".to_owned();
                                    }
                                    Err(error) => menu_status = format!("Nao foi possivel salvar: {}", error),
                                }
                            } else {
                                menu_status = "Valores invalidos: frequencias de montanhas devem somar 100; ocupacao entre 0 e 100; tamanhos >= 0; confira os demais parametros e densidades.".to_owned();
                            }
                        } else {
                            menu_status = "Preencha todos os campos dos biomas com numeros validos.".to_owned();
                        }
                    } else if selected_page==2 {
                        let parsed:Option<[f32;8]>=(||Some([draft_fields[19].parse().ok()?,draft_fields[20].parse().ok()?,draft_fields[21].parse().ok()?,draft_fields[22].parse().ok()?,draft_fields[23].parse().ok()?,draft_fields[24].parse().ok()?,draft_fields[25].parse().ok()?,draft_fields[26].parse().ok()?]))();
                        if let Some(v)=parsed {
                            let valid=v.iter().all(|x|x.is_finite())&&(0.0..=1.0).contains(&v[0])&&(0.0..=1.0).contains(&v[1])&&v[2]>0.0&&v[3]>0.0&&v[4]>0.0&&v[6]>0.0;
                            if valid { let updated=WaterSettings{lake_rarity:v[0],river_rarity:v[1],river_width:v[2],river_length:v[3],distance:v[4],river_sinuosity:v[5],lake_size:v[6],lake_sinuosity:v[7]};
                                match save_water_settings_section("water",&updated){Ok(())=>{
                                    for i in 0..5 {
                                        water_settings[i]=load_water_settings_from_section(water_settings_section(i),updated);
                                    }
                                    generation_epoch=generation_epoch.wrapping_add(1);
                                    generation_epoch_shared.store(generation_epoch,Ordering::Relaxed);
                                    in_progress_chunks.clear();
                                    chunks.clear();pending_chunks.clear();queued_chunks.clear();
                                    update_loaded_chunks(camera_center,half_view_width,half_view_height,&mut chunks,&mut pending_chunks,&mut queued_chunks,&mut in_progress_chunks,&generation_tx,&completed_rx,generation_epoch,&settings,&water_settings,&biome_formations);
                                    menu_status="Parametros dos corpos d'agua salvos; mundo regenerado.".to_owned();
                                },Err(e)=>menu_status=format!("Nao foi possivel salvar: {}",e)}
                            } else {menu_status="Valores invalidos. Confira as faixas indicadas.".to_owned();}
                        } else {menu_status="Preencha os seis campos com numeros validos.".to_owned();}
                    } else {
                        let parsed: Option<[f32; 4]> = (|| Some([
                            draft_fields[4].parse().ok()?, draft_fields[5].parse().ok()?,
                            draft_fields[6].parse().ok()?, draft_fields[7].parse().ok()?,
                        ]))();
                        if let Some(v) = parsed {
                            if v.iter().all(|x| x.is_finite()) && v[0] > 0.0
                                && v[1] > 0.0 && v[2] > v[1] && v[3] > 0.0 {
                                let updated = CameraSettings { move_speed:v[0], min_zoom:v[1], max_zoom:v[2], zoom_step:v[3] };
                                match save_settings(&settings, &updated) {                                    Ok(()) => {
                                        camera_settings = updated;
                                        zoom = zoom.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
                                        target_zoom = target_zoom.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
                                        menu_status = "Configuracoes da camera salvas.".to_owned();
                                    }
                                    Err(e) => menu_status = format!("Nao foi possivel salvar: {}", e),
                                }
                            } else { menu_status = "Valores invalidos para a camera.".to_owned(); }
                        } else { menu_status = "Preencha os quatro campos com numeros validos.".to_owned(); }
                    }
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
                                draft_fields[8] = settings.mountain_size.to_string();
                                draft_fields[9] = settings.mountain_spacing.to_string();
                                draft_fields[10] = settings.small_group_frequency.to_string();
                                draft_fields[11] = settings.irregularity.to_string();
                                draft_fields[12] = settings.regional_concentration.to_string();
                                draft_fields[13] = settings.warp_amount.to_string();
                                draft_fields[14] = settings.region_scale.to_string();
                                draft_fields[15] = settings.broad_weight.to_string();
                                draft_fields[16] = settings.medium_weight.to_string();
                                draft_fields[17] = settings.detail_weight.to_string();
                                draft_fields[18] = settings.cellular_neighbors.to_string();
                                draft_fields[50] = settings.large_group_frequency.to_string();
                                draft_fields[51] = settings.medium_group_frequency.to_string();
                                draft_fields[52] = if settings.fill_mountain_holes { "1".to_owned() } else { "0".to_owned() };
                                generation_epoch = generation_epoch.wrapping_add(1);
                                generation_epoch_shared.store(generation_epoch, Ordering::Relaxed);
                                in_progress_chunks.clear();
                                chunks.clear();
                                pending_chunks.clear(); queued_chunks.clear();
                                update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations);
                                menu_status = "Valores padrao das formacoes restaurados.".to_owned();
                            }
                            Err(e) => menu_status = format!("Nao foi possivel restaurar: {}", e),
                        }
                    } else if selected_page == 4 {
                        let default_size = 2.0;
                        let default_settings = GenerationSettings::default();
                        let default_formation = BiomeFormationSettings::from_generation(&default_settings);
                        let default_formations = [default_formation; 5];
                        let default_stone_densities = [0.0, 0.0, 0.0, 0.08, 0.0];
                        let default_tree_densities = [0.08; 5];
                        match save_biome_size(default_size)
                            .and_then(|_| save_biome_formation_settings(&default_formations))
                            .and_then(|_| save_biome_natural_densities(&default_stone_densities, &default_tree_densities))
                            .and_then(|_| save_settings(&GenerationSettings { rock_height: default_settings.rock_height, ..settings }, &camera_settings)) {
                            Ok(()) => {
                                biome_size = default_size;
                                settings = GenerationSettings { rock_height: default_settings.rock_height, ..settings };
                                biome_formations = default_formations;
                                draft_fields[27] = biome_size.to_string();
                                draft_fields[3] = settings.rock_height.to_string();
                                set_biome_size(biome_size);
                                for i in 0..5 {
                                    let biome = [Biome::Plains, Biome::Mountainous, Biome::Woodland, Biome::Stonefield, Biome::Swamp][i];
                                    set_biome_stone_density(biome, default_stone_densities[i]);
                                    set_biome_tree_density(biome, default_tree_densities[i]);
                                    let base = 30 + i * 14;
                                    for (offset, value) in [default_formation.mountain_occupancy,
                                        default_formation.large_group_frequency, default_formation.medium_group_frequency,
                                        default_formation.small_group_frequency, default_formation.large_mountain_size,
                                        default_formation.medium_mountain_size, default_formation.small_mountain_size,
                                        default_formation.mountain_spacing, default_formation.irregularity,
                                        default_formation.regional_concentration, default_formation.detail].iter().enumerate() {
                                        draft_fields[base + offset] = value.to_string();
                                    }
                                    draft_fields[base + 11] = if default_formation.fill_mountain_holes { "1" } else { "0" }.to_owned();
                                    draft_fields[base + 12] = (default_stone_densities[i] * 100.0).to_string();
                                    draft_fields[base + 13] = (default_tree_densities[i] * 100.0).to_string();
                                }
                                generation_epoch = generation_epoch.wrapping_add(1);
                                generation_epoch_shared.store(generation_epoch, Ordering::Relaxed);
                                in_progress_chunks.clear();
                                chunks.clear(); pending_chunks.clear(); queued_chunks.clear();
                                update_loaded_chunks(camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations);
                                menu_status = "Valores padrao dos biomas restaurados.".to_owned();
                            }
                            Err(error) => menu_status = format!("Nao foi possivel restaurar: {}", error),
                        }
                    } else if selected_page==2 {
                        let defaults=WaterSettings::default();
                        let section=if water_tab==0 {"water"} else {water_settings_section(water_tab-1)};
                        match save_water_settings_section(section,&defaults){Ok(())=>{
                            if water_tab==0 {
                                for (offset,value) in water_values(defaults).iter().enumerate(){draft_fields[19+offset]=value.to_string();}
                            } else {
                                water_settings[water_tab-1]=defaults;
                                for (offset,value) in water_values(defaults).iter().enumerate(){draft_fields[100+(water_tab-1)*8+offset]=value.to_string();}
                            }
                            generation_epoch=generation_epoch.wrapping_add(1);
                            generation_epoch_shared.store(generation_epoch,Ordering::Relaxed);
                            in_progress_chunks.clear();
                            chunks.clear();pending_chunks.clear();queued_chunks.clear();
                            update_loaded_chunks(camera_center,half_view_width,half_view_height,&mut chunks,&mut pending_chunks,&mut queued_chunks,&mut in_progress_chunks,&generation_tx,&completed_rx,generation_epoch,&settings,&water_settings,&biome_formations);
                            menu_status="Valores padrao da aba de corpos d'agua restaurados.".to_owned();
                        },Err(e)=>menu_status=format!("Nao foi possivel restaurar: {}",e)}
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