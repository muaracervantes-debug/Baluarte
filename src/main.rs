use macroquad::prelude::*;
mod biomes;
mod generation;
use generation::composition::ores::{OreSettings, SETTINGS as DEFAULT_ORES};
use generation::water::{water_settings_from_values, water_settings_section, water_values, valid_water_settings, WaterSettings};
use generation::rocks::{BiomeFormationSettings, CATEGORY_FIELDS, FORMATION_FIELDS};
use biomes::{sample_biome_weights, set_biome_size, set_scattered_stone_density, set_tree_density, set_biome_stone_density, set_biome_tree_density, Biome};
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

impl BiomeFormationSettings {
    fn from_generation(settings: &GenerationSettings) -> Self {
        Self::from_legacy([settings.mountain_size,settings.mountain_spacing,
            settings.small_group_frequency,settings.irregularity,settings.regional_concentration,
            settings.detail,settings.large_group_frequency,settings.medium_group_frequency,
            if settings.fill_mountain_holes {1.0} else {0.0}])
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

// Preserva a posição de campos inválidos; ignora apenas linhas vazias finais.
fn parse_settings_values(contents: &str) -> Vec<f32> {
    contents.trim_end_matches(|c: char| c == '\n' || c == '\r').lines()
        .map(|line| line.trim().parse::<f32>().unwrap_or(f32::NAN))
        .collect()
}

fn load_camera_settings() -> CameraSettings {
    let Ok(contents) = read_settings_section("generation") else {
        return CameraSettings::default();
    };
    let values: Vec<f32> = parse_settings_values(&contents);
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
    let values: Vec<f32> = parse_settings_values(&contents);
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


#[derive(Clone)]
struct Rock {
    position: Vec2,
    color: Color,
}

type MinedCells = HashMap<(i32, i32), HashSet<(i32, i32)>>;

struct Chunk {
    source: generation::composition::ComposedChunk,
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
    source: generation::composition::ComposedChunk,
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
    ore_settings: [OreSettings; 4],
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
            source: self.source,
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

fn load_water_settings_from_section(section: &str, fallback: WaterSettings) -> WaterSettings {
    let Ok(c) = read_settings_section(section) else { return fallback; };
    let v = parse_settings_values(&c);
    // Novo formato tem nove campos; versões antigas usavam frações e multiplicadores.
    let converted = match v.len() {
        9 => [v[0],v[1],v[2],v[3],v[4],v[5],v[6],v[7],v[8]],
        6 | 8 => [v[0]*100.0,v[1]*100.0,v[2]*3.4,v[3]*270.0,v[4]*128.0,
                  v[5],if v.len()==8 {v[6]*30.0} else {fallback.lake_size},
                  if v.len()==8 {v[7]} else {fallback.lake_sinuosity},v[4]*128.0],
        _ => { eprintln!("Configuracao de agua invalida: {section}"); return fallback; }
    };
    let updated = water_settings_from_values(converted);
    if valid_water_settings(updated) { updated } else {
        eprintln!("Configuracao de agua invalida ou custo excessivo: {section}");
        fallback
    }
}
fn load_water_settings()->WaterSettings { load_water_settings_from_section("water", WaterSettings::default()) }
fn save_water_settings_section(section:&str,v:&WaterSettings)->std::io::Result<()> {
    let contents = water_values(*v).iter().map(|x| format!("{x}\n")).collect::<String>();
    write_settings_section(section,&contents)
}
fn water_field_base(tab: usize) -> usize { 85 + tab * 9 }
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
    mined_cells: Option<&HashSet<(i32, i32)>>,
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

    // Somente blocos que contêm células mineradas precisam de geometria
    // individual. Os demais conservam exatamente a simplificação original.
    let mut damaged_counts: HashMap<(i32, i32), usize> = HashMap::new();
    if let Some(cells) = mined_cells {
        for &(gx, gy) in cells {
            let bx = (gx - chunk_x * CHUNK_CELLS).div_euclid(stride);
            let by = (gy - chunk_y * CHUNK_CELLS).div_euclid(stride);
            *damaged_counts.entry((bx, by)).or_insert(0) += 1;
        }
    }
    let minimum_cells = (stride * stride + 1) / 2;
    let mut detailed_blocks = HashSet::new();
    let mut blocks = HashMap::with_capacity(color_sums.len());
    for (key, (red, green, blue, count)) in color_sums {
        if let Some(&removed) = damaged_counts.get(&key) {
            if count + removed >= minimum_cells as usize {
                detailed_blocks.insert(key);
            }
            continue;
        }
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
    if !detailed_blocks.is_empty() {
        let mut detailed_cells = HashMap::new();
        for rock in rocks {
            let (gx, gy) = rock_cell(rock);
            let lx = gx - chunk_x * CHUNK_CELLS;
            let ly = gy - chunk_y * CHUNK_CELLS;
            if detailed_blocks.contains(&(lx / stride, ly / stride)) {
                detailed_cells.insert((lx, ly), rock.color);
            }
        }
        for (&(lx, ly), &color) in &detailed_cells {
            let x0 = (chunk_x * CHUNK_CELLS + lx) as f32 * ROCK_GRID;
            let z0 = (chunk_y * CHUNK_CELLS + ly) as f32 * ROCK_GRID;
            let x1 = x0 + ROCK_GRID;
            let z1 = z0 + ROCK_GRID;
            let top = settings.rock_height;
            add_quad(&mut mesh, [vec3(x0, top, z0), vec3(x0, top, z1),
                vec3(x1, top, z1), vec3(x1, top, z0)], color);
            let side = Color::new(color.r * 0.62, color.g * 0.62, color.b * 0.62, color.a);
            let occupied = |x: i32, y: i32| {
                detailed_cells.contains_key(&(x, y)) ||
                    blocks.contains_key(&(x.div_euclid(stride), y.div_euclid(stride)))
            };
            if !occupied(lx - 1, ly) {
                add_quad(&mut mesh, [vec3(x0, 0.0, z0), vec3(x0, 0.0, z1), vec3(x0, top, z1), vec3(x0, top, z0)], side);
            }
            if !occupied(lx + 1, ly) {
                add_quad(&mut mesh, [vec3(x1, 0.0, z1), vec3(x1, 0.0, z0), vec3(x1, top, z0), vec3(x1, top, z1)], side);
            }
            if !occupied(lx, ly - 1) {
                add_quad(&mut mesh, [vec3(x1, 0.0, z0), vec3(x0, 0.0, z0), vec3(x0, top, z0), vec3(x1, top, z0)], side);
            }
            if !occupied(lx, ly + 1) {
                add_quad(&mut mesh, [vec3(x0, 0.0, z1), vec3(x1, 0.0, z1), vec3(x1, top, z1), vec3(x0, top, z1)], side);
            }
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

fn generate_chunk(
    chunk_x: i32,
    chunk_y: i32,
    settings: &GenerationSettings,
    water_settings: &[WaterSettings; 5],
    biome_formations: &[BiomeFormationSettings; 5],
    ore_settings: &[OreSettings; 4],
    base_cell_cache: &mut generation::rocks::MountainCache,
) -> ChunkData {
    const MASK_WIDTH: usize = (CHUNK_CELLS + 2) as usize;
    let water_lakes = generation::lakes::features_for_chunk(chunk_x, chunk_y, water_settings);
    let water_rivers = generation::rivers::features_for_chunk(chunk_x, chunk_y, water_settings);

    let rock_mask = generation::rocks::mask_for_chunk(
        chunk_x, chunk_y, settings, biome_formations, base_cell_cache,
    );

    // Pré-calcula candidatos também na borda do chunk para manter
    // espaçamento determinístico sem repetir amostras de bioma por vizinho.
    let mut stone_candidate_mask = vec![false; MASK_WIDTH * MASK_WIDTH];
    for my in 0..MASK_WIDTH {
        for mx in 0..MASK_WIDTH {
            let gx = chunk_x * CHUNK_CELLS + mx as i32 - 1;
            let gy = chunk_y * CHUNK_CELLS + my as i32 - 1;
            stone_candidate_mask[my * MASK_WIDTH + mx] =
                generation::stones::is_candidate(gx, gy, ROCK_GRID, random01);
        }
    }

    let tree_candidates = generation::trees::candidates_for_chunk(
        chunk_x, chunk_y, CHUNK_CELLS, ROCK_GRID, random01,
    );
    let source =
        generation::composition::compose(chunk_x, chunk_y, rock_mask, &water_lakes,
            &water_rivers, &stone_candidate_mask, tree_candidates, ore_settings);

    build_composed_chunk(chunk_x, chunk_y, settings,
        source, &MinedCells::new())
}

fn cell_chunk(gx: i32, gy: i32) -> (i32, i32) {
    (gx.div_euclid(CHUNK_CELLS), gy.div_euclid(CHUNK_CELLS))
}

fn rock_cell(rock: &Rock) -> (i32, i32) {
    ((rock.position.x / ROCK_GRID).floor() as i32,
     (rock.position.y / ROCK_GRID).floor() as i32)
}

fn is_mined(mined: &MinedCells, gx: i32, gy: i32) -> bool {
    mined.get(&cell_chunk(gx, gy)).is_some_and(|cells| cells.contains(&(gx, gy)))
}

// A máscara de minérios usa a mesma grade local da composição original.
fn ore_at_cell(ores: &[Option<generation::composition::ores::Ore>], gx: i32, gy: i32)
    -> Option<generation::composition::ores::Ore>
{
    let index = (gy.rem_euclid(CHUNK_CELLS) * CHUNK_CELLS
        + gx.rem_euclid(CHUNK_CELLS)) as usize;
    ores.get(index).copied().flatten()
}

fn mined_ground_color(rock_color: Color, ore: Option<generation::composition::ores::Ore>) -> Color {
    if let Some(kind) = ore {
        if let Some(setting) = DEFAULT_ORES.iter().find(|setting| setting.ore == kind) {
            let [r, g, b] = setting.color;
            return Color::from_rgba(r, g, b, 255);
        }
    }
    let shade = rock_color.r * 0.88;
    Color::new(shade, shade, shade, 1.0)
}

fn build_composed_chunk(
    chunk_x: i32, chunk_y: i32, settings: &GenerationSettings,
    source: generation::composition::ComposedChunk, mined: &MinedCells,
) -> ChunkData {
    let mut ground_mesh = build_ground_mesh(chunk_x, chunk_y);
    let mut rock_mask = source.rock_mask.clone();
    let mut rocks = Vec::with_capacity(source.rocks.len());
    let mut removed_cells = HashSet::new();
    for rock in &source.rocks {
        let (gx, gy) = rock_cell(rock);
        if is_mined(mined, gx, gy) {
            removed_cells.insert((gx, gy));
            let x = gx as f32 * ROCK_GRID;
            let z = gy as f32 * ROCK_GRID;
            let color = mined_ground_color(rock.color, ore_at_cell(&source.ores, gx, gy));
            add_quad(&mut ground_mesh, [
                vec3(x, -0.9, z), vec3(x, -0.9, z + ROCK_GRID),
                vec3(x + ROCK_GRID, -0.9, z + ROCK_GRID), vec3(x + ROCK_GRID, -0.9, z),
            ], color);
        } else {
            rocks.push(rock.clone());
        }
    }
    if !mined.is_empty() {
        let width = (CHUNK_CELLS + 2) as usize;
        for y in 0..width {
            for x in 0..width {
                if is_mined(mined, chunk_x * CHUNK_CELLS + x as i32 - 1,
                    chunk_y * CHUNK_CELLS + y as i32 - 1) {
                    rock_mask[y * width + x] = false;
                }
            }
        }
    }
    let trees = &source.trees;
    let water_cells = &source.water_cells;
    let mut mesh = build_chunk_mesh(&rocks, chunk_x, chunk_y, settings, &rock_mask);
    mesh.append(build_tree_mesh(&trees, 0));
    let water_mesh = build_water_mesh(&water_cells);
    let mut medium_mesh = build_lod_rock_mesh(&rocks, chunk_x, chunk_y, settings, 2, Some(&removed_cells));
    medium_mesh.append(build_tree_mesh(&trees, 1));
    let medium_water_mesh = build_lod_water_mesh(&water_cells, chunk_x, chunk_y, 2);
    let mut far_mesh = build_lod_rock_mesh(&rocks, chunk_x, chunk_y, settings, 4, Some(&removed_cells));
    far_mesh.append(build_tree_mesh(&trees, 2));
    let far_water_mesh = build_lod_water_mesh(&water_cells, chunk_x, chunk_y, 4);
    ChunkData { source, ground_mesh, mesh, water_mesh, medium_mesh, medium_water_mesh, far_mesh, far_water_mesh }
}

// A geração roda em duas threads para aproveitar mais de um núcleo sem
// deixar a thread principal responsável pelo trabalho procedural.
#[derive(Clone, Copy)]
struct PerformanceSettings {
    chunks_per_frame: usize,
    chunks_in_flight: usize,
    cache_seconds: f64,
    lod_near: f32,
    lod_medium: f32,
    workers: usize,
}
impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {chunks_per_frame:8,chunks_in_flight:8,cache_seconds:5.0,lod_near:0.45,lod_medium:0.18,workers:2}
    }
}
impl PerformanceSettings {
    fn fields(self)->[String;6] {
        [self.chunks_per_frame.to_string(),self.chunks_in_flight.to_string(),
         self.cache_seconds.to_string(),self.lod_near.to_string(),self.lod_medium.to_string(),self.workers.to_string()]
    }
    fn parse(v:&[&str])->Option<Self> {
        if v.len()!=6 {return None;}
        let p=Self {chunks_per_frame:v[0].parse().ok()?,chunks_in_flight:v[1].parse().ok()?,
            cache_seconds:v[2].parse().ok()?,lod_near:v[3].parse().ok()?,lod_medium:v[4].parse().ok()?,workers:v[5].parse().ok()?};
        // Sem limites artificiais nos controles de chunks. O número de threads
        // não pode exceder os processadores lógicos disponíveis (ou o padrão 2).
        let available=std::thread::available_parallelism().map(|n|n.get()).unwrap_or(2).max(2);
        if p.chunks_per_frame==0 || p.chunks_in_flight==0 || p.workers==0 || p.workers>available
            || !p.cache_seconds.is_finite() || p.cache_seconds<0.0
            || !p.lod_near.is_finite() || !p.lod_medium.is_finite()
            || p.lod_medium<=0.0 || p.lod_near<=p.lod_medium {return None;}
        Some(p)
    }
}
fn load_performance_settings()->PerformanceSettings {
    if let Ok(contents)=read_settings_section("performance") {
        let values:Vec<_>=contents.lines().map(str::trim).collect();
        if let Some(p)=PerformanceSettings::parse(&values) {return p;}
        eprintln!("Configuracoes de desempenho invalidas; usando padroes.");
    }
    PerformanceSettings::default()
}
fn save_performance_settings(p:PerformanceSettings)->std::io::Result<()> {
    write_settings_section("performance",&(p.fields().join("\n")+"\n"))
}
fn sync_performance_fields(fields:&mut [String;DEV_FIELD_COUNT],p:PerformanceSettings) {
    for (j,value) in p.fields().into_iter().enumerate() {fields[PERFORMANCE_FIELD_BASE+j]=value;}
}

fn update_loaded_chunks(
    mined: &MinedCells,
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
    ore_settings: &[OreSettings; 4],
    performance: &PerformanceSettings,
) {
    // Recebe resultados sem bloquear o loop principal. A criação de Mesh fica
    // na thread principal; o worker só produz vetores CPU sem recursos gráficos.
    for _ in 0..performance.chunks_per_frame {
        let Ok(result) = completed_rx.try_recv() else { break };
        if result.epoch == generation_epoch {
            in_progress.remove(&(result.x, result.y));
            let affected = (-1..=1).any(|dy| (-1..=1).any(|dx|
                mined.contains_key(&(result.x + dx, result.y + dy))));
            let data = if affected {
                build_composed_chunk(result.x, result.y, settings, result.data.source, mined)
            } else { result.data };
            chunks.insert((result.x, result.y), data.into_chunk());
        }
    }

    let min_x = ((camera_center.x - half_view_width) / CHUNK_SIZE).floor() as i32;
    let max_x = ((camera_center.x + half_view_width) / CHUNK_SIZE).floor() as i32;
    let min_y = ((camera_center.y - half_view_height) / CHUNK_SIZE).floor() as i32;
    let max_y = ((camera_center.y + half_view_height) / CHUNK_SIZE).floor() as i32;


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
    while in_progress.len() < performance.chunks_in_flight {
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
            ore_settings: *ore_settings,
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
        visible || now.duration_since(chunk.last_visible).as_secs_f64() < performance.cache_seconds
    });
}


fn mine_cell(
    cell: (i32, i32), chunks: &mut HashMap<(i32, i32), Chunk>,
    mined: &mut MinedCells, settings: &GenerationSettings,
) {
    let key = cell_chunk(cell.0, cell.1);
    if is_mined(mined, cell.0, cell.1) || !chunks.get(&key)
        .is_some_and(|chunk| chunk.source.rocks.iter().any(|rock| rock_cell(rock) == cell)) {
        return;
    }
    mined.entry(key).or_default().insert(cell);
    let lx = cell.0.rem_euclid(CHUNK_CELLS);
    let ly = cell.1.rem_euclid(CHUNK_CELLS);
    let mut affected = vec![key];
    if lx == 0 { affected.push((key.0 - 1, key.1)); }
    if lx == CHUNK_CELLS - 1 { affected.push((key.0 + 1, key.1)); }
    if ly == 0 { affected.push((key.0, key.1 - 1)); }
    if ly == CHUNK_CELLS - 1 { affected.push((key.0, key.1 + 1)); }
    for (x, y) in affected {
        if let Some(old) = chunks.remove(&(x, y)) {
            let last_visible = old.last_visible;
            let mut updated = build_composed_chunk(x, y, settings, old.source, mined).into_chunk();
            updated.last_visible = last_visible;
            chunks.insert((x, y), updated);
        }
    }
}

#[cfg(test)]
mod mining_tests {
    use super::*;

    #[test]
    fn old_ore_settings_preserve_radius_and_frequency() {
        let settings=ore_settings_from_values(&[4.0,55.0,3.0,0.0,5.0,60.0,2.0,18.0]);
        assert_eq!(settings[0].radius_min,4.0);
        assert_eq!(settings[0].radius_max,4.0);
        assert_eq!(settings[1].frequency,0.0);
        assert!(!ore_values_valid(5.0,2.0,100.0));
        assert!(ore_values_valid(0.0,0.0,100.0));
    }

    #[test]
    fn ore_menu_saves_zero_frequency_in_every_tab() {
        let mut fields: [String; DEV_FIELD_COUNT] = std::array::from_fn(|_| String::new());
        sync_ore_fields(&mut fields, &DEFAULT_ORES);
        for i in 0..4 { fields[ORE_FIELD_BASE+i*ORE_FIELD_COUNT+2] = "0".to_owned(); }
        let updated = parse_ore_fields(&fields).expect("zero is valid for every ore");
        assert!(updated.iter().all(|ore| ore.frequency == 0.0));
        fields[ORE_FIELD_BASE+11] = "100".to_owned();
        let updated = parse_ore_fields(&fields).unwrap();
        assert_eq!(updated[3].frequency, 1.0);
        assert!(updated[..3].iter().all(|ore| ore.frequency == 0.0));
    }

    #[test]
    fn mined_ground_uses_ore_color_or_dark_gray() {
        use generation::composition::ores::Ore;
        let rock = Color::new(0.4, 0.4, 0.42, 1.0);
        let gray = mined_ground_color(rock, None);
        assert!((gray.r - 0.352).abs() < 0.00001);
        assert_eq!(gray.r, gray.g);
        assert_eq!(gray.g, gray.b);
        for setting in DEFAULT_ORES {
            let [r, g, b] = setting.color;
            assert!(same_color(mined_ground_color(rock, Some(setting.ore)),
                Color::from_rgba(r, g, b, 255)));
        }
        let mut ores = vec![None; (CHUNK_CELLS * CHUNK_CELLS) as usize];
        ores[(CHUNK_CELLS * CHUNK_CELLS - 1) as usize] = Some(Ore::Gold);
        assert_eq!(ore_at_cell(&ores, -1, -1), Some(Ore::Gold));
        assert_eq!(ore_at_cell(&ores, -2, -1), None);
    }

    #[test]
    fn lod_does_not_cover_mined_cell() {
        let settings = GenerationSettings::default();
        for stride in [2, 4] {
            let mut rocks = Vec::new();
            for y in 0..stride {
                for x in 0..stride {
                    if (x, y) == (0, 0) { continue; }
                    rocks.push(Rock {
                        position: vec2((x as f32 + 0.5) * ROCK_GRID, (y as f32 + 0.5) * ROCK_GRID),
                        color: GRAY,
                    });
                }
            }
            let removed = HashSet::from([(0, 0)]);
            let mesh = build_lod_rock_mesh(&rocks, 0, 0, &settings, stride, Some(&removed));
            let tops: Vec<_> = mesh.vertices.chunks_exact(4)
                .filter(|quad| quad.iter().all(|v| v.position.y == settings.rock_height))
                .collect();
            assert_eq!(tops.len(), (stride * stride - 1) as usize);
            for quad in tops {
                assert!(quad.iter().all(|v| v.position.x >= ROCK_GRID) ||
                        quad.iter().all(|v| v.position.z >= ROCK_GRID));
            }
        }
    }

    #[test]
    fn mined_cells_are_chunk_local_including_negative_coordinates() {
        let mut mined = MinedCells::new();
        let key = cell_chunk(-1, -17);
        assert_eq!(key, (-1, -2));
        mined.entry(key).or_default().insert((-1, -17));
        assert!(is_mined(&mined, -1, -17));
        assert!(!is_mined(&mined, -2, -17));
        assert!(!is_mined(&mined, 15, -17));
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


fn load_biome_size() -> f32 {
    read_settings_section("biomes").ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(2.0)
}

fn save_biome_size(size: f32) -> std::io::Result<()> {
    write_settings_section("biomes", &format!("{size}\n"))
}

fn load_scattered_stone_density() -> f32 {
    read_settings_section("legacy_stone_density").ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))
        .map(|value| value / 100.0)
        .unwrap_or(0.08)
}

fn save_scattered_stone_density(density: f32) -> std::io::Result<()> {
    write_settings_section("legacy_stone_density", &format!("{}\n", density * 100.0))
}

fn load_tree_density() -> f32 {
    read_settings_section("legacy_tree_density").ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))
        .map(|value| value / 100.0)
        .unwrap_or(0.08)
}

fn save_tree_density(density: f32) -> std::io::Result<()> {
    write_settings_section("legacy_tree_density", &format!("{}\n", density * 100.0))
}

fn load_biome_natural_densities() -> ([f32; 5], [f32; 5]) {
    let old_stone = load_scattered_stone_density();
    let old_tree = load_tree_density();
    let mut stones = [0.0, 0.0, 0.0, old_stone, 0.0];
    let mut trees = [old_tree; 5];
    if let Ok(contents) = read_settings_section("biome_natural_density") {
        let values: Vec<f32> = parse_settings_values(&contents);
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
        contents.push_str(&format!("{value}\n"));
    }
    write_settings_section("biome_natural_density", &contents)
}

fn load_biome_rock_settings() -> ([f32; 5], [f32; 5]) {
    let mut sizes = [1.0; 5];
    let mut frequencies = [1.0; 5];
    if let Ok(contents) = read_settings_section("biome_rock") {
        let values: Vec<f32> = parse_settings_values(&contents);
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
        contents.push_str(&format!("{value}\n"));
    }
    write_settings_section("biome_rock", &contents)
}

fn load_biome_formation_settings(settings: &GenerationSettings) -> [BiomeFormationSettings; 5] {
    let fallback = BiomeFormationSettings::from_generation(settings);
    let mut result = [fallback;5];
    let Ok(contents)=read_settings_section("biome_formations") else {return result;};
    let v=parse_settings_values(&contents);
    if v.len()==45 {
        for i in 0..5 {
            let old=std::array::from_fn(|j|v[i*9+j]);
            let converted=BiomeFormationSettings::from_legacy(old);
            if let Some(valid)=BiomeFormationSettings::from_values(converted.values()) {result[i]=valid;}
            else {eprintln!("Configuracao antiga de montanhas invalida: bioma {i}");}
        }
    } else {
        for i in 0..5 {
            let mut values=fallback.values();
            if v.len()==105 || v.len()==120 {
                let old_stride=if v.len()==105 {7} else {8};
                for category in 0..3 {
                    let old=(i*3+category)*old_stride;
                    let new=category*CATEGORY_FIELDS;
                    values[new..new+old_stride].copy_from_slice(&v[old..old+old_stride]);
                    if old_stride==7 { values[new+7]=100.0; }
                    let size=v[old];
                    if size.is_finite() && size>=0.0 {
                        let integer=size.round().max(1.0);
                        values[new]=integer;
                        values[new+8]=integer;
                        if size==0.0 {values[new+2]=0.0;}
                        if integer!=size {eprintln!("Tamanho antigo {size} migrado para {integer}: bioma {i}, categoria {category}");}
                    } else {values[new+8]=size;}
                }
            } else {
                for j in 0..FORMATION_FIELDS {
                    if let Some(&x)=v.get(i*FORMATION_FIELDS+j) {values[j]=x;}
                }
            }
            // Valida cada categoria independentemente para preservar as demais.
            for category in 0..3 {
                let mut one=result[i].values();
                let b=category*CATEGORY_FIELDS;
                one[b..b+CATEGORY_FIELDS].copy_from_slice(&values[b..b+CATEGORY_FIELDS]);
                if let Some(valid)=BiomeFormationSettings::from_values(one) {result[i]=valid;}
                else {eprintln!("Configuracao de montanhas invalida ou custo excessivo: bioma {i}, categoria {category}");}
            }
        }
    }
    result
}
fn save_biome_formation_settings(formations:&[BiomeFormationSettings;5])->std::io::Result<()> {
    let contents=formations.iter().flat_map(|f|f.values()).map(|v|format!("{v}\n")).collect::<String>();
    write_settings_section("biome_formations",&contents)
}
const BIOME_FIELD_COUNT:usize=FORMATION_FIELDS+2;
const PERFORMANCE_FIELD_BASE:usize=139+5*BIOME_FIELD_COUNT;
const ORE_FIELD_BASE:usize=PERFORMANCE_FIELD_BASE+6;
const ORE_FIELD_COUNT:usize=3;
const DEV_FIELD_COUNT:usize=ORE_FIELD_BASE+4*ORE_FIELD_COUNT;

fn ore_values_valid(min: f32, max: f32, frequency: f32) -> bool {
    min.is_finite() && max.is_finite() && min >= 0.0 && max >= min
        && frequency.is_finite() && (0.0..=100.0).contains(&frequency)
}

fn parse_ore_fields(fields: &[String; DEV_FIELD_COUNT]) -> Option<[OreSettings; 4]> {
    let mut settings = DEFAULT_ORES;
    for (i, setting) in settings.iter_mut().enumerate() {
        let base=ORE_FIELD_BASE+i*ORE_FIELD_COUNT;
        let min=fields[base].parse::<f32>().ok()?;
        let max=fields[base+1].parse::<f32>().ok()?;
        let frequency=fields[base+2].parse::<f32>().ok()?;
        if !ore_values_valid(min,max,frequency) { return None; }
        setting.radius_min=min;
        setting.radius_max=max;
        setting.frequency=frequency/100.0;
    }
    Some(settings)
}

fn ore_settings_from_values(values: &[f32]) -> [OreSettings; 4] {
    let mut settings=DEFAULT_ORES;
    for (i, setting) in settings.iter_mut().enumerate() {
        let (min,max,frequency)=match values.len() {
            8 => (values[i*2],values[i*2],values[i*2+1]),
            12 => (values[i*3],values[i*3+1],values[i*3+2]),
            _ => break,
        };
        if ore_values_valid(min,max,frequency) {
            setting.radius_min=min;
            setting.radius_max=max;
            setting.frequency=frequency/100.0;
        }
    }
    settings
}

fn load_ore_settings() -> [OreSettings; 4] {
    read_settings_section("ores").map(|contents| ore_settings_from_values(&parse_settings_values(&contents))).unwrap_or(DEFAULT_ORES)
}

fn save_ore_settings(settings: &[OreSettings; 4]) -> std::io::Result<()> {
    let contents=settings.iter().map(|v| format!("{}\n{}\n{}\n",v.radius_min,v.radius_max,v.frequency*100.0)).collect::<String>();
    write_settings_section("ores",&contents)
}

fn sync_ore_fields(fields: &mut [String; DEV_FIELD_COUNT], settings: &[OreSettings; 4]) {
    for (i,value) in settings.iter().enumerate() {
        let base=ORE_FIELD_BASE+i*ORE_FIELD_COUNT;
        fields[base]=value.radius_min.to_string();
        fields[base+1]=value.radius_max.to_string();
        fields[base+2]=(value.frequency*100.0).to_string();
    }
}
fn biome_field_base(i:usize)->usize {139+i*BIOME_FIELD_COUNT}

// Preferências do Debug, independentes da visibilidade temporária do Tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DebugSettings {
    indicators: [bool;10],
    visualize_biomes: bool,
    visualize_natural_elements: bool,
}
impl Default for DebugSettings {
    fn default()->Self {
        Self {indicators:[true,true,true,true,true,true,true,true,true,false],visualize_biomes:false,visualize_natural_elements:true}
    }
}
const DEBUG_INDICATOR_KEYS:[&str;10]=[
    "fps","cpu","gpu","ram","camera_x","camera_y","loaded_chunks","zoom","grid","chunk_borders"
];
impl DebugSettings {
    fn parse(contents:&str)->Self {
        let mut result=Self::default();
        for line in contents.lines() {
            let Some((key,value))=line.split_once('=') else {continue;};
            let value=match value.trim() {"1"|"true"=>true,"0"|"false"=>false,_=>continue};
            let key=key.trim();
            if let Some(index)=DEBUG_INDICATOR_KEYS.iter().position(|&name|name==key) {
                result.indicators[index]=value;
            } else if key=="visualize_biomes" {result.visualize_biomes=value;}
            else if key=="visualize_natural_elements" {result.visualize_natural_elements=value;}
        }
        result
    }
    fn serialize(self)->String {
        let mut out=String::new();
        for (key,value) in DEBUG_INDICATOR_KEYS.iter().zip(self.indicators) {
            out.push_str(&format!("{key}={}\n",u8::from(value)));
        }
        out.push_str(&format!("visualize_biomes={}\nvisualize_natural_elements={}\n",
            u8::from(self.visualize_biomes),u8::from(self.visualize_natural_elements)));
        out
    }
}
fn load_debug_settings()->DebugSettings {
    read_settings_section("debug").map(|contents|DebugSettings::parse(&contents)).unwrap_or_default()
}
fn save_debug_settings(settings:DebugSettings)->std::io::Result<()> {
    write_settings_section("debug",&settings.serialize())
}

enum MenuAction { None, Save, Reset }

fn draw_dev_menu(fields: &mut [String; DEV_FIELD_COUNT], focused: &mut usize, page: &mut usize, biome_tab: &mut usize, water_tab: &mut usize, debug_tab: &mut usize, ore_tab: &mut usize, visualize_biomes: &mut bool, visualize_natural_elements: &mut bool, scroll: &mut f32, status: &mut String, debug_options: &mut [bool; 10]) -> MenuAction {
    let sw = screen_width();
    let sh = screen_height();
    let (mx, my) = mouse_position();
    let clicked = is_mouse_button_pressed(MouseButton::Left);
    let sidebar_w = (sw * 0.24).clamp(210.0, 300.0);
    let content_x = sidebar_w + 42.0;
    let input_x = content_x + 350.0;
    let input_w = (sw - input_x - 48.0).max(120.0);
    let button_y = sh - 62.0;
    let list_top = if *page == 4 || *page == 3 || *page == 2 || *page == 6 { 174.0 } else { 112.0 };
    let list_bottom = button_y - 36.0;
    let list_height = (list_bottom - list_top).max(80.0);

    draw_rectangle(0.0, 0.0, sw, sh, Color::from_rgba(20, 23, 29, 255));
    draw_rectangle(0.0, 0.0, sidebar_w, sh, Color::from_rgba(30, 35, 44, 255));
    draw_text("MENU DE DESENVOLVEDOR", 28.0, 42.0, 25.0, WHITE);
    draw_text("FERRAMENTAS", 28.0, 94.0, 17.0, GRAY);

    for (i, (page_id, label)) in [(1usize, "Camera"), (2, "Corpos d'água"), (3, "Debug"), (4, "Formação de pedra"), (5, "Desempenho"), (6, "Minérios")].iter().enumerate() {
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
            *focused=match *page_id{1=>4,2=>water_field_base(*water_tab),4=>27,5=>PERFORMANCE_FIELD_BASE,6=>ORE_FIELD_BASE+*ore_tab*ORE_FIELD_COUNT,_=>0};
            *scroll = 0.0;
        }
    }

    let row_height = if *page == 1 { 105.0 } else if *page == 2 { 70.0 } else if *page == 4 || *page == 5 || *page == 6 { 66.0 } else { 54.0 };
    let row_count = if *page == 1 { 4 } else if *page == 2 { 9 } else if *page == 4 { if *biome_tab == 0 { 2 } else { BIOME_FIELD_COUNT } } else if *page == 3 { if *debug_tab == 0 { 10 } else { 1 } } else if *page == 5 { 6 } else if *page == 6 { 4 } else { 8 };
    // Rolagem em pequenos passos; inclui o espaço dos separadores no comprimento da lista.
    let grouped = *page == 4 && *biome_tab != 0;
    let separator_height = if grouped { 28.0 } else { 0.0 };
    let content_height = row_count as f32 * row_height + separator_height * 3.0;
    let max_scroll = (content_height - list_height).max(0.0);
    *scroll = (*scroll).clamp(0.0, max_scroll);
    if my >= list_top && my <= list_bottom && mx >= sidebar_w && is_mouse_button_down(MouseButton::Left) == false {
        let (_, wheel_y) = mouse_wheel();
        if wheel_y != 0.0 {
            *scroll = (*scroll - wheel_y.clamp(-1.0, 1.0) * 16.0).clamp(0.0, max_scroll);
        }
    }

    if *page==1 {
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
    } else if *page == 5 {
        draw_text("Desempenho",content_x,58.0,30.0,WHITE);
        draw_text("Ajuste a geração, memória e nível de detalhe.",content_x,88.0,17.0,LIGHTGRAY);
        let labels=["Chunks carregados por frame","Chunks em geração simultânea","Tempo de cache (segundos)",
            "Zoom para LOD completo","Zoom para LOD médio","Threads de geração"];
        let descriptions=["Máximo de chunks prontos integrados por frame.",
            "Limite de tarefas pendentes ou em processamento.",
            "Tempo fora da tela antes de descarregar; 0 desativa.",
            "Acima deste zoom: geometria completa.",
            "Abaixo deste zoom: geometria distante simplificada.",
            "Processamento paralelo; alteração exige reiniciar."];
        let viewport_height=(list_bottom-list_top).max(1.0);
        unsafe {get_internal_gl().quad_gl.scissor(Some((content_x as i32,list_top as i32,
            (sw-content_x-30.0).max(1.0) as i32,viewport_height as i32)));}
        for j in 0..6 {
            let index=PERFORMANCE_FIELD_BASE+j;
            let y=list_top+j as f32*row_height-*scroll;
            if y+row_height<=list_top || y>=list_bottom {continue;}
            let rect=Rect::new(input_x,y+5.0,input_w,38.0);
            let hover=my>=list_top && my<list_bottom && rect.contains(vec2(mx,my));
            draw_text(labels[j],content_x,y+19.0,19.0,WHITE);
            draw_text(descriptions[j],content_x,y+43.0,14.0,GRAY);
            draw_rectangle(rect.x,rect.y,rect.w,rect.h,
                if *focused==index {Color::from_rgba(55,76,101,255)}
                else if hover {Color::from_rgba(55,61,72,255)} else {Color::from_rgba(39,44,54,255)});
            draw_rectangle_lines(rect.x,rect.y,rect.w,rect.h,1.5,if *focused==index {SKYBLUE}else{GRAY});
            draw_text(&fields[index],rect.x+10.0,rect.y+27.0,22.0,WHITE);
            if clicked && hover {*focused=index;}
        }
        unsafe {get_internal_gl().quad_gl.scissor(None);}
    } else if *page == 6 {
        draw_text("Minérios",content_x,58.0,30.0,WHITE);
        draw_text("Edite cada minério; Salvar aplica todas as abas.",content_x,88.0,17.0,LIGHTGRAY);
        let tabs = ["Ferro","Cobre","Carvão","Ouro"];
        let gap=7.0;
        let tab_width=((sw-content_x-42.0)-gap*3.0)/4.0;
        for (i,label) in tabs.iter().enumerate() {
            let rect=Rect::new(content_x+i as f32*(tab_width+gap),112.0,tab_width,42.0);
            let hover=rect.contains(vec2(mx,my));
            draw_rectangle(rect.x,rect.y,rect.w,rect.h,if *ore_tab==i {Color::from_rgba(66,83,105,255)} else if hover {Color::from_rgba(55,61,72,255)} else {Color::from_rgba(39,44,54,255)});
            draw_rectangle_lines(rect.x,rect.y,rect.w,rect.h,1.0,if *ore_tab==i {SKYBLUE}else{GRAY});
            let tw=measure_text(label,None,19,1.0).width;
            draw_text(label,rect.x+(rect.w-tw)*0.5,rect.y+27.0,19.0,WHITE);
            if clicked && hover {*ore_tab=i; *scroll=0.0; *focused=ORE_FIELD_BASE+i*ORE_FIELD_COUNT;}
        }
        // A amostra usa a mesma cor do chão revelado pela mineração.
        let [r, g, b] = DEFAULT_ORES[*ore_tab].color;
        let swatch_y = list_top + 3.0 * row_height - *scroll;
        if swatch_y >= list_top && swatch_y + row_height <= list_bottom {
            draw_text("Cor do minério", content_x, swatch_y + 24.0, 21.0, WHITE);
            draw_rectangle(input_x, swatch_y + 5.0, 40.0, 40.0, Color::from_rgba(r, g, b, 255));
            draw_rectangle_lines(input_x, swatch_y + 5.0, 40.0, 40.0, 1.5, GRAY);
        }
        let labels=["Raio mínimo","Raio máximo","Frequência (%)"];
        let descriptions=["Menor raio sorteado, em células.","Maior raio sorteado; 0 desativa o minério.","Chance por região de 16x16 células; 0 desativa."];
        for i in 0..ORE_FIELD_COUNT {
            let index=ORE_FIELD_BASE+*ore_tab*ORE_FIELD_COUNT+i;
            let y=list_top+i as f32*row_height-*scroll;
            if y < list_top || y+row_height>list_bottom {continue;}
            let rect=Rect::new(input_x,y+5.0,input_w,38.0);
            let hover=rect.contains(vec2(mx,my));
            draw_text(labels[i],content_x,y+19.0,21.0,WHITE);
            draw_text(descriptions[i],content_x,y+43.0,14.0,GRAY);
            draw_rectangle(rect.x,rect.y,rect.w,rect.h,if *focused==index {Color::from_rgba(55,76,101,255)} else if hover {Color::from_rgba(55,61,72,255)} else {Color::from_rgba(39,44,54,255)});
            draw_rectangle_lines(rect.x,rect.y,rect.w,rect.h,1.5,if *focused==index {SKYBLUE}else{GRAY});
            draw_text(&fields[index],rect.x+10.0,rect.y+27.0,22.0,WHITE);
            if clicked && hover {*focused=index;}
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
            if clicked&&rect.contains(vec2(mx,my)){*water_tab=i;*scroll=0.0;*focused=water_field_base(i);}
        }
        let labels=["Chance de lago (%)","Chance de rio (%)","Largura do rio","Comprimento do rio","Distância entre lagos","Sinuosidade do rio","Diâmetro do lago","Sinuosidade do lago","Distância entre rios"];
        let descriptions=["Chance por região (0 a 100%).","Chance por região (0 a 100%).","Largura em células.","Comprimento da trajetória-base em células.","Espaçamento regional em células.","Amplitude das curvas (0 = reto).","Diâmetro-base em células.","Deformação das margens (0 = circular).","Espaçamento regional em células."];
        for i in 0..9 { let index=water_field_base(*water_tab)+i; let y=list_top+i as f32*row_height-*scroll; if y < list_top || y + row_height > list_bottom { continue; } let rect=Rect::new(input_x,y+5.0,input_w,38.0);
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
                *focused = if i == 0 { 27 } else { biome_field_base(i - 1) };
            }
        }

        let visible_count = if *biome_tab == 0 { 2 } else { BIOME_FIELD_COUNT };
        // Recalcula após trocar de aba no mesmo frame.
        let grouped = *biome_tab != 0;
        let separator_height = if grouped { 28.0 } else { 0.0 };
        let content_height = visible_count as f32 * row_height + separator_height * 3.0;
        let viewport_height = (list_bottom - list_top).max(1.0);
        let max_scroll = (content_height - viewport_height).max(0.0);
        *scroll = (*scroll).clamp(0.0, max_scroll);
        let track = Rect::new(sw - 24.0, list_top, 12.0, viewport_height);
        if max_scroll > 0.0 {
            let thumb_height = (viewport_height * viewport_height / content_height).max(24.0).min(viewport_height);
            let travel = viewport_height - thumb_height;
            if travel > 0.0 && is_mouse_button_down(MouseButton::Left) && track.contains(vec2(mx,my)) {
                *scroll = ((my - track.y - thumb_height * 0.5) / travel).clamp(0.0,1.0) * max_scroll;
            }
        }
        // Scissor recorta inclusive texto e campos parcialmente visíveis.
        // Macroquad usa coordenadas de tela para o scissor.
        unsafe {
            get_internal_gl().quad_gl.scissor(Some((content_x as i32, list_top as i32,
                (sw - content_x - 30.0).max(1.0) as i32, viewport_height as i32)));
        }
        for row in 0..visible_count {
            let (field_index, label, description) = if *biome_tab == 0 {
                if row == 0 {
                    (27, "Tamanho dos biomas", "Multiplicador global do tamanho das regiões.")
                } else {
                    (3, "Altura das pedras", "Altura global das formações rochosas.")
                }
            } else {
                let biome_index = *biome_tab - 1;
                let base = biome_field_base(biome_index);
                let labels = [
                    "Tamanho mínimo (Pequena)", "Distância (Pequena)", "Chance (Pequena, %)", "Irregularidade (Pequena)", "Concentração (Pequena)", "Detalhamento (Pequena)", "Preencher buracos (Pequena)", "Ocupação (Pequena, %)", "Tamanho máximo (Pequena)",
                    "Tamanho mínimo (Média)", "Distância (Média)", "Chance (Média, %)", "Irregularidade (Média)", "Concentração (Média)", "Detalhamento (Média)", "Preencher buracos (Média)", "Ocupação (Média, %)", "Tamanho máximo (Média)",
                    "Tamanho mínimo (Grande)", "Distância (Grande)", "Chance (Grande, %)", "Irregularidade (Grande)", "Concentração (Grande)", "Detalhamento (Grande)", "Preencher buracos (Grande)", "Ocupação (Grande, %)", "Tamanho máximo (Grande)",
                    "Chance de pedra isolada (%)", "Chance de árvore (%)"];
                let descriptions = ["Menor extensão inteira em células.","Espaçamento regional em células.","Chance por região (0 a 100%).",
                    "Intensidade das ramificações.","Deslocamento regional em células.","Intensidade dos recortes nas bordas.","1 fecha cavidades de uma célula; 0 não fecha.", "Percentual de território permitido (0 a 100%).", "Maior extensão inteira em células."];
                let field = if row < FORMATION_FIELDS {
                    let order=[0,8,1,2,3,4,5,6,7];
                    (row / CATEGORY_FIELDS)*CATEGORY_FIELDS + order[row % CATEGORY_FIELDS]
                } else {row};
                let description = if field < FORMATION_FIELDS {descriptions[field % CATEGORY_FIELDS]}
                    else {"Chance por oportunidade (0 a 100%), antes das colisões."};
                (base+field,labels[field],description)
            };
            let group = if grouped { row / CATEGORY_FIELDS } else { 0 };
            let y = list_top + row as f32 * row_height + group as f32 * separator_height - *scroll;
            if grouped && row > 0 && row % CATEGORY_FIELDS == 0 {
                let line_y = y - separator_height * 0.5;
                if line_y >= list_top && line_y <= list_bottom {
                    draw_line(content_x, line_y, sw - 42.0, line_y, 1.5, Color::from_rgba(100, 112, 130, 255));
                }
            }
            // Exibe o campo sempre que seu conteúdo real couber, não a margem vazia da linha.
            if y + row_height <= list_top || y >= list_bottom {continue;}
            let rect = Rect::new(input_x, y + 5.0, input_w, 38.0);
            draw_text(label, content_x, y + 19.0, 19.0, WHITE);
            draw_text(description, content_x, y + 43.0, 14.0, GRAY);
            let hover = my >= list_top && my < list_bottom && mx < sw - 30.0 && rect.contains(vec2(mx, my));
            draw_rectangle(rect.x, rect.y, rect.w, rect.h,
                if *focused == field_index { Color::from_rgba(55, 76, 101, 255) }
                else if hover { Color::from_rgba(55, 61, 72, 255) }
                else { Color::from_rgba(39, 44, 54, 255) });
            draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.5,
                if *focused == field_index { SKYBLUE } else { GRAY });
            draw_text(&fields[field_index], rect.x + 10.0, rect.y + 27.0, 22.0, WHITE);
            if clicked && hover { *focused = field_index; }
        }
        unsafe { get_internal_gl().quad_gl.scissor(None); }
        if max_scroll > 0.0 {
            let thumb_height = (viewport_height * viewport_height / content_height).max(24.0).min(viewport_height);
            let thumb_y = track.y + (viewport_height - thumb_height) * (*scroll / max_scroll);
            draw_rectangle(track.x, track.y, track.w, track.h, Color::from_rgba(39,44,54,255));
            draw_rectangle(track.x, thumb_y, track.w, thumb_height, Color::from_rgba(110,130,154,255));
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
                "Posicao da camera X", "Posicao da camera Y", "Chunks carregados", "Zoom atual", "Grid", "Visualização de chunk"];
            let descriptions = ["Quadros por segundo.", "Percentual de uso do processador.",
                "Percentual de uso 3D da placa de video.", "Percentual e memoria utilizada/total.",
                "Coordenada horizontal da camera.", "Coordenada vertical da camera.",
                "Quantidade de chunks mantidos na memoria.", "Nivel atual de zoom da camera.",
                "Exibe a grade do mundo alinhada às células de geração; acompanha o zoom da câmera.",
                "Mostra linhas pretas nas bordas dos chunks."];
            for i in 0..labels.len() {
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

    if *page == 3 && !status.is_empty() {
        draw_text(status.as_str(),content_x,sh-12.0,14.0,YELLOW);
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
    if !status.is_empty() { draw_text(status.as_str(), content_x, sh - 12.0, 14.0, YELLOW); }
    if clicked && save_rect.contains(vec2(mx, my)) { return MenuAction::Save; }
    if clicked && reset_rect.contains(vec2(mx, my)) { return MenuAction::Reset; }
    }
    MenuAction::None
}

const CONSTRUCTION_HEIGHT: f32 = ROCK_GRID;
struct ConstructionDefinition {
    name: &'static str,
    width: i32,
    depth: i32,
    color: [u8; 3],
}
const CONSTRUCTIONS: &[ConstructionDefinition] = &[
    ConstructionDefinition { name: "Muro", width: 1, depth: 1, color: [120, 72, 40] },
];
type ConstructionCells = HashMap<(i32, i32), HashMap<(i32, i32), usize>>;
fn construction_color(id: usize) -> Color {
    let [r,g,b] = CONSTRUCTIONS[id].color;
    Color::from_rgba(r,g,b,255)
}
fn construction_valid(id: usize, cell: (i32,i32), placed: &ConstructionCells,
    chunks: &HashMap<(i32,i32), Chunk>, mined: &MinedCells) -> bool {
    let def = &CONSTRUCTIONS[id];
    for y in cell.1..cell.1+def.depth {
        for x in cell.0..cell.0+def.width {
            let key = cell_chunk(x,y);
            let Some(chunk) = chunks.get(&key) else { return false; };
            if placed.get(&key).is_some_and(|cells| cells.contains_key(&(x,y)))
                || chunk.source.water_cells.contains(&(x,y))
                || (!is_mined(mined,x,y) && chunk.source.rocks.iter().any(|r| rock_cell(r)==(x,y)))
                || chunk.source.trees.iter().any(|&(tx,tz,_)|
                    ((tx/ROCK_GRID).floor() as i32,(tz/ROCK_GRID).floor() as i32)==(x,y)) {
                return false;
            }
        }
    }
    true
}
fn draw_construction(id: usize, cell: (i32,i32), color: Color) {
    let def = &CONSTRUCTIONS[id];
    let w = def.width as f32 * ROCK_GRID;
    let d = def.depth as f32 * ROCK_GRID;
    draw_cube(vec3(cell.0 as f32 * ROCK_GRID+w*0.5,CONSTRUCTION_HEIGHT*0.5,
        cell.1 as f32 * ROCK_GRID+d*0.5),vec3(w,CONSTRUCTION_HEIGHT,d),None,color);
}
fn draw_construction_menu(scroll: &mut f32) -> Option<usize> {
    let mut selected = None;
    let sw = screen_width();
    let sh = screen_height();
    let sidebar_w = (sw * 0.24).clamp(210.0, 300.0).min(sw * 0.45);
    let content_x = sidebar_w + 24.0;
    let top = 112.0;
    let bottom = (sh - 24.0).max(top);
    let viewport = bottom - top;
    let entries = CONSTRUCTIONS;
    let content_height = entries.len() as f32 * 54.0;
    let max_scroll = (content_height - viewport).max(0.0);
    let (mx, my) = mouse_position();
    let (_, wheel) = mouse_wheel();
    if mx >= sidebar_w && my >= top && my < bottom {
        *scroll -= wheel * 32.0;
    }
    *scroll = (*scroll).clamp(0.0, max_scroll);

    draw_rectangle(0.0, 0.0, sw, sh, Color::from_rgba(20, 23, 29, 255));
    draw_rectangle(0.0, 0.0, sidebar_w, sh, Color::from_rgba(30, 35, 44, 255));
    draw_text("Construções", 16.0, 42.0, 25.0, WHITE);
    draw_text("CATEGORIAS", 16.0, 94.0, 17.0, GRAY);
    draw_rectangle(12.0, 112.0, (sidebar_w - 24.0).max(0.0), 48.0,
        Color::from_rgba(66, 83, 105, 255));
    draw_text("Geral", 24.0, 143.0, 20.0, WHITE);
    draw_text("E / Esc: fechar", 16.0, sh - 20.0, 16.0, LIGHTGRAY);
    draw_text("Geral", content_x, 58.0, 30.0, WHITE);

    if viewport > 0.0 && sw > content_x + 24.0 {
        let track = Rect::new(sw - 18.0, top, 8.0, viewport);
        if max_scroll > 0.0 {
            let thumb_h = (viewport * viewport / content_height).max(24.0).min(viewport);
            let travel = viewport - thumb_h;
            if travel > 0.0 && is_mouse_button_down(MouseButton::Left)
                && track.contains(vec2(mx, my)) {
                *scroll = ((my - top - thumb_h * 0.5) / travel).clamp(0.0, 1.0) * max_scroll;
            }
            draw_rectangle(track.x, track.y, track.w, track.h, Color::from_rgba(39, 44, 54, 255));
            draw_rectangle(track.x, top + travel * (*scroll / max_scroll), track.w, thumb_h,
                Color::from_rgba(110, 130, 154, 255));
        }
        unsafe { get_internal_gl().quad_gl.scissor(Some((content_x as i32, top as i32,
            (sw - content_x - 24.0) as i32, viewport as i32))); }
        for (i, entry) in entries.iter().enumerate() {
            let y = top + i as f32 * 54.0 - *scroll;
            if y + 54.0 > top && y < bottom {
                let rect = Rect::new(content_x,y,(sw-content_x-30.0).max(0.0),48.0);
                let hover = my >= top && my < bottom && rect.contains(vec2(mx,my));
                draw_rectangle(rect.x,rect.y,rect.w,rect.h,if hover { Color::from_rgba(66,83,105,255) } else { Color::from_rgba(38,45,56,255) });
                draw_rectangle(content_x+8.0,y+9.0,30.0,30.0,construction_color(i));
                draw_text(entry.name,content_x+48.0,y+30.0,20.0,WHITE);
                draw_text(&format!("{}x{}",entry.width,entry.depth),content_x+150.0,y+30.0,18.0,LIGHTGRAY);
                if hover && is_mouse_button_pressed(MouseButton::Left) { selected=Some(i); }
            }
        }
        unsafe { get_internal_gl().quad_gl.scissor(None); }
    }
    selected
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
    let mut saved_debug=load_debug_settings();
    // Inicializa as flags antes de iniciar os workers ou solicitar chunks.
    VISUALIZE_BIOMES.store(saved_debug.visualize_biomes,Ordering::Relaxed);
    VISUALIZE_NATURAL_ELEMENTS.store(saved_debug.visualize_natural_elements,Ordering::Relaxed);
    // Cria a seção inclusive na primeira execução, preservando as demais.
    if let Err(error)=save_debug_settings(saved_debug) {
        eprintln!("Nao foi possivel salvar as preferencias do Debug: {error}");
    }
    let mut camera_center = Vec2::ZERO;
    let mut chunks: HashMap<(i32, i32), Chunk> = HashMap::new();
    let mut mined_cells = MinedCells::new();
    let mut pending_chunks: VecDeque<(i32, i32)> = VecDeque::new();
    let mut queued_chunks: HashSet<(i32, i32)> = HashSet::new();
    let mut in_progress_chunks: HashSet<(i32, i32)> = HashSet::new();
    let mut generation_epoch = 0_u64;
    let generation_epoch_shared = Arc::new(AtomicU64::new(generation_epoch));
    let (generation_tx, generation_rx) = mpsc::channel::<ChunkGenerationTask>();
    let (completed_tx, completed_rx) = mpsc::channel::<GeneratedChunk>();
    let generation_rx = Arc::new(Mutex::new(generation_rx));
    let mut performance=load_performance_settings();
    let active_workers=performance.workers;
    for worker_index in 0..active_workers {
        let worker_epoch = Arc::clone(&generation_epoch_shared);
        let worker_rx = Arc::clone(&generation_rx);
        let worker_tx = completed_tx.clone();
        std::thread::Builder::new()
            .name(format!("chunk-generation-{worker_index}"))
            .spawn(move || {
                // Cada worker mantém seu próprio cache para evitar contenção
                // durante a geração paralela de chunks.
                let mut base_cell_cache = generation::rocks::MountainCache::default();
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
                        &task.ore_settings,
                        &mut base_cell_cache,
                    );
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
    let mut ore_settings = load_ore_settings();
    let mut camera_settings=load_camera_settings();
    let initial_water_settings=load_water_settings();
    let mut water_settings=std::array::from_fn(|i| load_water_settings_from_section(water_settings_section(i), initial_water_settings));
    let mut biome_size = load_biome_size();
    set_biome_size(biome_size);
    let stone_density = load_scattered_stone_density();
    set_scattered_stone_density(stone_density);
    let trees_density = load_tree_density();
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
    update_loaded_chunks(&mined_cells, camera_center, initial_half_width, initial_half_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations, &ore_settings, &performance);
    let mut zoom = 1.0_f32.clamp(camera_settings.min_zoom, camera_settings.max_zoom);
    let mut target_zoom = zoom;
    let mut paused = false;
    let mut construction_open = false;
    let mut construction_scroll = 0.0_f32;
    let mut selected_construction: Option<usize> = None;
    let mut placed_constructions = ConstructionCells::new();
    let mut construction_anchors = ConstructionCells::new();
    let mut show_performance = false;
    let mut debug_options = saved_debug.indicators;
    let mut system_info = sysinfo::System::new();
    let mut gpu_counter = GpuUsageCounter::new();
    let mut gpu_usage = None;
    let mut last_system_refresh = Instant::now();
    let mut cpu_usage = 0.0_f32;
    let mut memory_used_mb = 0.0_f64;
    let mut memory_total_mb = 0.0_f64;
    let mut draft_fields: [String; DEV_FIELD_COUNT] = std::array::from_fn(|_| String::new());
    sync_performance_fields(&mut draft_fields,performance);
    sync_ore_fields(&mut draft_fields,&ore_settings);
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
    for (i,value) in water_values(initial_water_settings).iter().enumerate() { draft_fields[water_field_base(0)+i]=value.to_string(); }
    for i in 0..5 { for (offset,value) in water_values(water_settings[i]).iter().enumerate() { draft_fields[water_field_base(i+1)+offset]=value.to_string(); } }
    draft_fields[27] = load_biome_size().to_string();
    draft_fields[28] = (load_scattered_stone_density() * 100.0).to_string();
    draft_fields[29] = (load_tree_density() * 100.0).to_string();
    for i in 0..5 {
        let base = biome_field_base(i);
        let f = biome_formations[i];
        for (offset,value) in f.values().iter().enumerate() {draft_fields[base+offset]=value.to_string();}
        draft_fields[base+FORMATION_FIELDS]=(initial_stone_densities[i]*100.0).to_string();
        draft_fields[base+FORMATION_FIELDS+1]=(initial_tree_densities[i]*100.0).to_string();
    }
    let mut focused_field = 0usize;
    let mut selected_page = 4usize;
    let mut menu_scroll = 0.0f32;
    let mut biome_tab = 0usize;
    let mut ore_tab = 0usize;
    let mut water_tab = 0usize;
    let mut debug_tab = 0usize;
    let mut visualize_biomes = saved_debug.visualize_biomes;
    let mut visualize_natural_elements = saved_debug.visualize_natural_elements;
    let mut menu_status = String::new();

    loop {
        let delta = get_frame_time().min(0.05);
        if is_key_pressed(KeyCode::Escape) {
            if construction_open { construction_open = false; }
            else if selected_construction.is_some() { selected_construction = None; }
            else { paused = !paused; }
        } else if !paused && is_key_pressed(KeyCode::E) {
            selected_construction = None;
            construction_open = !construction_open;
        }
        if is_mouse_button_pressed(MouseButton::Right) { selected_construction = None; }
        if is_key_pressed(KeyCode::Tab) { show_performance = !show_performance; }

        let (_, wheel_y) = mouse_wheel();
        if !paused && !construction_open && wheel_y != 0.0 {
            // Cada movimento do scroll altera o zoom em um passo pequeno e previsível.
            let steps = wheel_y.clamp(-3.0, 3.0);
            target_zoom = (target_zoom + steps * camera_settings.zoom_step).clamp(camera_settings.min_zoom, camera_settings.max_zoom);
        }
        let zoom_blend = 1.0 - (-ZOOM_SMOOTHING * delta).exp();
        zoom += (target_zoom - zoom) * zoom_blend;

        let camera_distance = CAMERA_HEIGHT / zoom;
        let half_view_height = camera_distance * (48.0_f32.to_radians() * 0.5).tan();
        let half_view_width = half_view_height * (screen_width() / screen_height());
        update_loaded_chunks(&mined_cells, camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations, &ore_settings, &performance);
        if !paused && !construction_open {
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

        if !paused && !construction_open && selected_construction.is_none() && VISUALIZE_NATURAL_ELEMENTS.load(Ordering::Relaxed)
            && is_mouse_button_pressed(MouseButton::Left) {
            let (mx, my) = mouse_position();
            let scale = (camera_distance - settings.rock_height)
                * (48.0_f32.to_radians() * 0.5).tan() * 2.0 / screen_height();
            if scale > 0.0 {
                let point = camera_center + vec2(mx - screen_width() * 0.5,
                    my - screen_height() * 0.5) * scale;
                let cell = ((point.x / ROCK_GRID).floor() as i32,
                    (point.y / ROCK_GRID).floor() as i32);
                mine_cell(cell, &mut chunks, &mut mined_cells, &settings);
            }
        }

        let mut construction_preview = None;
        if !paused && !construction_open {
            if let Some(id) = selected_construction {
                let (mx,my) = mouse_position();
                let scale = 2.0 * half_view_height / screen_height();
                let p = camera_center + vec2(mx-screen_width()*0.5,my-screen_height()*0.5)*scale;
                let cell = ((p.x/ROCK_GRID).floor() as i32,(p.y/ROCK_GRID).floor() as i32);
                let valid = construction_valid(id,cell,&placed_constructions,&chunks,&mined_cells);
                if valid && is_mouse_button_pressed(MouseButton::Left) {
                    let def = &CONSTRUCTIONS[id];
                    for y in cell.1..cell.1+def.depth {
                        for x in cell.0..cell.0+def.width {
                            placed_constructions.entry(cell_chunk(x,y)).or_default().insert((x,y),id);
                        }
                    }
                    construction_anchors.entry(cell_chunk(cell.0,cell.1)).or_default().insert(cell,id);
                    selected_construction = None;
                } else {
                    construction_preview = Some((id,cell,valid));
                }
            }
        }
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
                    let mesh = if zoom >= performance.lod_near {
                        &chunk.mesh
                    } else if zoom >= performance.lod_medium {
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

        for cy in min_chunk_y..=max_chunk_y {
            for cx in min_chunk_x..=max_chunk_x {
                if let Some(cells) = construction_anchors.get(&(cx,cy)) {
                    for (&cell,&id) in cells {
                        draw_construction(id,cell,construction_color(id));
                    }
                }
            }
        }
        if let Some((id,cell,valid)) = construction_preview {
            draw_construction(id,cell,if valid { Color::from_rgba(50,180,80,140) } else { Color::from_rgba(180,50,50,140) });
        }
        set_default_camera();
        // Grade 15x15 projetada do plano do chão para a tela, sem teste de
        // profundidade. A projeção usa a mesma câmera vertical e o mesmo
        // FOV do mundo: mantém a escala real e não depende da altura das pedras.
        // Uma linha por fronteira visível, sem reconstruir malhas ou duplicar arestas.
        if show_performance && debug_options[9] {
            let pixels_per_unit = screen_height() / (2.0 * half_view_height);
            let first_x = (view_left / CHUNK_SIZE).ceil() as i32;
            let last_x = (view_right / CHUNK_SIZE).floor() as i32;
            let first_y = (view_top / CHUNK_SIZE).ceil() as i32;
            let last_y = (view_bottom / CHUNK_SIZE).floor() as i32;
            for cx in first_x..=last_x {
                let x = screen_width() * 0.5 + (cx as f32 * CHUNK_SIZE - camera_center.x) * pixels_per_unit;
                draw_line(x, 0.0, x, screen_height(), 1.0, BLACK);
            }
            for cy in first_y..=last_y {
                let y = screen_height() * 0.5 + (cy as f32 * CHUNK_SIZE - camera_center.y) * pixels_per_unit;
                draw_line(0.0, y, screen_width(), y, 1.0, BLACK);
            }
        }
        if show_performance && debug_options[8] {
            let line_color = Color::from_rgba(0, 0, 0, 220);
            let center_cell_x = (camera_center.x / ROCK_GRID).floor() * ROCK_GRID;
            let center_cell_y = (camera_center.y / ROCK_GRID).floor() * ROCK_GRID;
            let min_x = center_cell_x - ROCK_GRID * 7.0;
            let max_x = min_x + ROCK_GRID * 15.0;
            let min_y = center_cell_y - ROCK_GRID * 7.0;
            let max_y = min_y + ROCK_GRID * 15.0;
            let pixels_per_unit = screen_height() / (2.0 * half_view_height);
            let project = |x: f32, z: f32| {
                vec2(
                    screen_width() * 0.5 + (x - camera_center.x) * pixels_per_unit,
                    screen_height() * 0.5 + (z - camera_center.y) * pixels_per_unit,
                )
            };
            for i in 0..=15 {
                let x = min_x + i as f32 * ROCK_GRID;
                let y = min_y + i as f32 * ROCK_GRID;
                let a = project(x, min_y);
                let b = project(x, max_y);
                let c = project(min_x, y);
                let d = project(max_x, y);
                draw_line(a.x, a.y, b.x, b.y, 1.0, line_color);
                draw_line(c.x, c.y, d.x, d.y, 1.0, line_color);
            }
        }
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
        if construction_open {
            if let Some(id) = draw_construction_menu(&mut construction_scroll) {
                selected_construction = Some(id);
                construction_open = false;
            }
        }
        if paused {
            let action = draw_dev_menu(&mut draft_fields, &mut focused_field, &mut selected_page, &mut biome_tab, &mut water_tab, &mut debug_tab, &mut ore_tab, &mut visualize_biomes, &mut visualize_natural_elements, &mut menu_scroll, &mut menu_status, &mut debug_options);
            let current_debug=DebugSettings{indicators:debug_options,visualize_biomes,visualize_natural_elements};
            if current_debug!=saved_debug {
                match save_debug_settings(current_debug) {
                    Ok(())=>{saved_debug=current_debug;}
                    Err(error)=>{
                        eprintln!("Nao foi possivel salvar as preferencias do Debug: {error}");
                        menu_status=format!("Falha ao salvar Debug: {error}");
                        // Não confirma uma alteração que não foi gravada.
                        debug_options=saved_debug.indicators;
                        visualize_biomes=saved_debug.visualize_biomes;
                        visualize_natural_elements=saved_debug.visualize_natural_elements;
                        VISUALIZE_BIOMES.store(visualize_biomes,Ordering::Relaxed);
                        VISUALIZE_NATURAL_ELEMENTS.store(visualize_natural_elements,Ordering::Relaxed);
                    }
                }
            }
            match action {
                MenuAction::Save => {
                    if selected_page == 6 {
                        if let Some(updated)=parse_ore_fields(&draft_fields) {
                            match save_ore_settings(&updated) {
                                Ok(())=>{
                                    ore_settings=updated;
                                    sync_ore_fields(&mut draft_fields,&ore_settings);
                                    generation_epoch=generation_epoch.wrapping_add(1);
                                    generation_epoch_shared.store(generation_epoch,Ordering::Relaxed);
                                    in_progress_chunks.clear(); chunks.clear(); pending_chunks.clear(); queued_chunks.clear();
                                    menu_status="Todos os minérios salvos; mundo regenerado.".to_owned();
                                }
                                Err(e)=>menu_status=format!("Não foi possível salvar: {e}"),
                            }
                        } else {menu_status="Confira todas as abas: 0 <= raio mínimo <= máximo; frequência de 0 a 100.".to_owned();}
                    } else if selected_page == 5 {
                        let values:Vec<_>=draft_fields[PERFORMANCE_FIELD_BASE..ORE_FIELD_BASE].iter().map(String::as_str).collect();
                        if let Some(updated)=PerformanceSettings::parse(&values) {
                            match save_performance_settings(updated) {
                                Ok(())=>{
                                    performance=updated;
                                    menu_status=if updated.workers!=active_workers {
                                        "Desempenho salvo. Reinicie para alterar o numero de threads."
                                    } else {"Desempenho salvo e aplicado."}.to_owned();
                                }
                                Err(e)=>menu_status=format!("Nao foi possivel salvar: {e}"),
                            }
                        } else {
                            let available=std::thread::available_parallelism().map(|n|n.get()).unwrap_or(2).max(2);
                            menu_status=format!("Confira inteiros positivos, cache >= 0, LOD completo > medio > 0 e threads de 1 a {available}.");
                        }
                    } else if selected_page == 2 {
                        let base=water_field_base(water_tab);
                        let parsed: Option<[f32;9]>=(|| Some(std::array::from_fn(|i| draft_fields[base+i].parse::<f32>().unwrap_or(f32::NAN))))();
                        if let Some(v)=parsed {
                            let valid=valid_water_settings(water_settings_from_values(v));
                            if valid {
                                let updated=water_settings_from_values(v);
                                let section=if water_tab==0 {"water"} else {water_settings_section(water_tab-1)};
                                match save_water_settings_section(section,&updated) {
                                    Ok(())=>{
                                        if water_tab>0 {water_settings[water_tab-1]=updated;} else {
                                            for i in 0..5 {
                                                water_settings[i]=load_water_settings_from_section(water_settings_section(i),updated);
                                                for (j,value) in water_values(water_settings[i]).iter().enumerate() { draft_fields[water_field_base(i+1)+j]=value.to_string(); }
                                            }
                                         }
                                        generation_epoch=generation_epoch.wrapping_add(1);
                                        generation_epoch_shared.store(generation_epoch,Ordering::Relaxed);
                                        in_progress_chunks.clear();chunks.clear();pending_chunks.clear();queued_chunks.clear();
                                        update_loaded_chunks(&mined_cells, camera_center,half_view_width,half_view_height,&mut chunks,&mut pending_chunks,&mut queued_chunks,&mut in_progress_chunks,&generation_tx,&completed_rx,generation_epoch,&settings,&water_settings,&biome_formations, &ore_settings, &performance);
                                        menu_status="Configuracoes dos corpos d'agua salvas; mundo regenerado.".to_owned();
                                    },
                                    Err(e)=>menu_status=format!("Nao foi possivel salvar: {}",e),
                                }
                            } else {menu_status="Valores invalidos ou custo excessivo: chances 0-100, distancias >= 1; ajuste dimensoes/distancias.".to_owned();}
                        }
                    } else if selected_page == 4 {
                        let size = draft_fields[27].parse::<f32>().ok();
                        let rock_height = draft_fields[3].parse::<f32>().ok();
                        let parsed: Option<([BiomeFormationSettings; 5], [f32; 5], [f32; 5])> = (|| {
                            let mut parsed_formations = biome_formations;
                            let mut stone_densities = [0.0; 5];
                            let mut tree_densities = [0.0; 5];
                            for i in 0..5 {
                                let base = biome_field_base(i);
                                let values=std::array::from_fn(|j|draft_fields[base+j].parse::<f32>().unwrap_or(f32::NAN));
                                parsed_formations[i]=BiomeFormationSettings::from_values(values)?;
                                stone_densities[i]=draft_fields[base+FORMATION_FIELDS].parse::<f32>().ok()? / 100.0;
                                tree_densities[i]=draft_fields[base+FORMATION_FIELDS+1].parse::<f32>().ok()? / 100.0;
                            }
                            Some((parsed_formations, stone_densities, tree_densities))
                        })();
                        if let (Some(size), Some(rock_height), Some((formations, stone_densities, tree_densities))) = (size, rock_height, parsed) {
                            let valid = size.is_finite() && size > 0.0 && rock_height.is_finite() && rock_height > 0.0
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
                                        update_loaded_chunks(&mined_cells, camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations, &ore_settings, &performance);
                                        menu_status = "Configuracoes dos biomas salvas; mundo regenerado.".to_owned();
                                    }
                                    Err(error) => menu_status = format!("Nao foi possivel salvar: {}", error),
                                }
                            } else {
                                menu_status = "Valores invalidos: tamanho dos biomas > 0; altura > 0; confira os limites dos parametros e densidades (0-100%).".to_owned();
                            }
                        } else {
                            menu_status = "Confira tamanhos inteiros positivos (min <= max), chances/ocupacoes 0-100 e custo de busca.".to_owned();
                        }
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
                    if selected_page == 6 {
                        let mut updated=ore_settings;
                        updated[ore_tab]=DEFAULT_ORES[ore_tab];
                        match save_ore_settings(&updated) {
                            Ok(())=>{
                                ore_settings=updated;
                                let base=ORE_FIELD_BASE+ore_tab*ORE_FIELD_COUNT;
                                draft_fields[base]=updated[ore_tab].radius_min.to_string();
                                draft_fields[base+1]=updated[ore_tab].radius_max.to_string();
                                draft_fields[base+2]=(updated[ore_tab].frequency*100.0).to_string();
                                generation_epoch=generation_epoch.wrapping_add(1);
                                generation_epoch_shared.store(generation_epoch,Ordering::Relaxed);
                                in_progress_chunks.clear(); chunks.clear(); pending_chunks.clear(); queued_chunks.clear();
                                menu_status="Padrões do minério restaurados.".to_owned();
                            }
                            Err(e)=>menu_status=format!("Não foi possível restaurar: {e}"),
                        }
                    } else if selected_page == 5 {
                        let defaults=PerformanceSettings::default();
                        match save_performance_settings(defaults) {
                            Ok(())=>{
                                performance=defaults;
                                sync_performance_fields(&mut draft_fields,defaults);
                                menu_status=if defaults.workers!=active_workers {
                                    "Padroes restaurados. Reinicie para alterar o numero de threads."
                                } else {"Padroes de desempenho restaurados."}.to_owned();
                            }
                            Err(e)=>menu_status=format!("Nao foi possivel restaurar: {e}"),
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
                                    let base = biome_field_base(i);
                                    for (offset,value) in default_formation.values().iter().enumerate() {draft_fields[base+offset]=value.to_string();}
                                    draft_fields[base+FORMATION_FIELDS]=(default_stone_densities[i]*100.0).to_string();
                                    draft_fields[base+FORMATION_FIELDS+1]=(default_tree_densities[i]*100.0).to_string();
                                }
                                generation_epoch = generation_epoch.wrapping_add(1);
                                generation_epoch_shared.store(generation_epoch, Ordering::Relaxed);
                                in_progress_chunks.clear();
                                chunks.clear(); pending_chunks.clear(); queued_chunks.clear();
                                update_loaded_chunks(&mined_cells, camera_center, half_view_width, half_view_height, &mut chunks, &mut pending_chunks, &mut queued_chunks, &mut in_progress_chunks, &generation_tx, &completed_rx, generation_epoch, &settings, &water_settings, &biome_formations, &ore_settings, &performance);
                                menu_status = "Valores padrao dos biomas restaurados.".to_owned();
                            }
                            Err(error) => menu_status = format!("Nao foi possivel restaurar: {}", error),
                        }
                    } else if selected_page==2 {
                        let defaults=WaterSettings::default();
                        let section=if water_tab==0 {"water"} else {water_settings_section(water_tab-1)};
                        match save_water_settings_section(section,&defaults){Ok(())=>{
                            if water_tab==0 {
                                for (offset,value) in water_values(defaults).iter().enumerate(){draft_fields[water_field_base(0)+offset]=value.to_string();}
                                 for i in 0..5 { water_settings[i]=load_water_settings_from_section(water_settings_section(i),defaults); for (j,value) in water_values(water_settings[i]).iter().enumerate() { draft_fields[water_field_base(i+1)+j]=value.to_string(); } }
                            } else {
                                water_settings[water_tab-1]=defaults;
                                for (offset,value) in water_values(defaults).iter().enumerate(){draft_fields[water_field_base(water_tab)+offset]=value.to_string();}
                            }
                            generation_epoch=generation_epoch.wrapping_add(1);
                            generation_epoch_shared.store(generation_epoch,Ordering::Relaxed);
                            in_progress_chunks.clear();
                            chunks.clear();pending_chunks.clear();queued_chunks.clear();
                            update_loaded_chunks(&mined_cells, camera_center,half_view_width,half_view_height,&mut chunks,&mut pending_chunks,&mut queued_chunks,&mut in_progress_chunks,&generation_tx,&completed_rx,generation_epoch,&settings,&water_settings,&biome_formations, &ore_settings, &performance);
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
#[cfg(test)]
mod performance_settings_tests {
    use super::*;
    #[test]
    fn defaults_round_trip() {
        let fields=PerformanceSettings::default().fields();
        let values:Vec<_>=fields.iter().map(String::as_str).collect();
        assert_eq!(PerformanceSettings::parse(&values).unwrap().fields(),fields);
    }
    #[test]
    fn invalid_values_are_rejected() {
        assert!(PerformanceSettings::parse(&["0","8","5","0.45","0.18","2"]).is_none());
        assert!(PerformanceSettings::parse(&["8","8","-1","0.45","0.18","2"]).is_none());
        assert!(PerformanceSettings::parse(&["8","8","5","0.18","0.45","2"]).is_none());
    }
}

#[cfg(test)]
mod debug_settings_tests {
    use super::*;
    #[test]
    fn all_toggles_round_trip() {
        let value=DebugSettings{indicators:[false,true,false,true,false,true,false,true,false,true],visualize_biomes:true,visualize_natural_elements:false};
        assert_eq!(DebugSettings::parse(&value.serialize()),value);
    }
    #[test]
    fn missing_and_invalid_keys_keep_defaults() {
        let value=DebugSettings::parse("grid=0\nfps=invalid\nvisualize_biomes=1\nunknown=0\n");
        assert!(!value.indicators[8]);
        assert!(value.indicators[0]);
        assert!(value.visualize_biomes);
        assert!(value.visualize_natural_elements);
    }
}
