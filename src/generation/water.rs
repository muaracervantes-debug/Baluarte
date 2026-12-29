//! Configurações independentes de rios e lagos. Dimensões em células do mundo.
#[derive(Clone, Copy)]
pub(crate) struct WaterSettings {
    pub(crate) lake_rarity: f32,
    pub(crate) river_rarity: f32,
    pub(crate) river_width: f32,
    pub(crate) river_length: f32,
    pub(crate) lake_distance: f32,
    pub(crate) river_sinuosity: f32,
    pub(crate) lake_size: f32,
    pub(crate) lake_sinuosity: f32,
    pub(crate) river_distance: f32,
}
impl Default for WaterSettings {
    fn default() -> Self {
        Self { lake_rarity: 24.0, river_rarity: 19.0, river_width: 3.4,
            river_length: 270.0, lake_distance: 128.0, river_sinuosity: 1.0,
            lake_size: 30.0, lake_sinuosity: 1.0, river_distance: 128.0 }
    }
}
pub(crate) fn water_settings_section(index: usize) -> &'static str {
    ["water_plains", "water_mountainous", "water_woodland", "water_stonefield", "water_swamp"][index]
}
pub(crate) fn water_values(s: WaterSettings) -> [f32; 9] {
    [s.lake_rarity,s.river_rarity,s.river_width,s.river_length,s.lake_distance,
     s.river_sinuosity,s.lake_size,s.lake_sinuosity,s.river_distance]
}
pub(crate) fn water_settings_from_values(v: [f32; 9]) -> WaterSettings {
    WaterSettings { lake_rarity:v[0],river_rarity:v[1],river_width:v[2],
        river_length:v[3],lake_distance:v[4],river_sinuosity:v[5],lake_size:v[6],
        lake_sinuosity:v[7],river_distance:v[8] }
}
pub(crate) fn valid_water_settings(s: WaterSettings) -> bool {
    let v = water_values(s);
    if !v.iter().all(|x| x.is_finite() && *x >= 0.0) || v[0]>100.0 || v[1]>100.0
        || s.lake_distance < 1.0 || s.river_distance < 1.0 { return false; }
    // Limita trabalho por chunk, não o valor absoluto de uma dimensão.
    let lake_reach = s.lake_size * 0.5 * (1.0 + s.lake_sinuosity * 0.34);
    let river_reach = s.river_length + s.river_width * 0.5 + 24.4 * s.river_sinuosity;
    let budget = |reach: f32, distance: f32| {
        let side = (crate::CHUNK_CELLS as f32 / distance).ceil() + 2.0 * (reach / distance).ceil() + 5.0;
        side * side <= 4096.0
    };
    (s.lake_rarity == 0.0 || s.lake_size == 0.0 || budget(lake_reach,s.lake_distance))
        && (s.river_rarity == 0.0 || s.river_width == 0.0 || s.river_length == 0.0 || budget(river_reach,s.river_distance))
}
pub(super) fn water_region_seed(rx:i32,ry:i32)->u32 {
    super::seed_for(super::GenerationSystem::WaterRegions,rx,ry)
}
pub(super) fn belongs_to_biome(point: macroquad::prelude::Vec2, index: usize) -> bool {
    crate::biomes::sample_biome_weights(point.x * crate::ROCK_GRID, point.y * crate::ROCK_GRID).dominant() as usize == index
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_round_trip_and_independent_distances() {
        let mut s = WaterSettings::default();
        s.lake_distance = 400.0; s.river_distance = 800.0;
        assert!(valid_water_settings(s));
        assert_eq!(water_values(water_settings_from_values(water_values(s))),water_values(s));
    }
}
