//! Tipos e conversões de configuração dos sistemas de água.

pub(crate) const WATER_REGION_CELLS: f32 = 128.0;

#[derive(Clone, Copy)]
pub(crate) struct WaterSettings {
    pub(crate) lake_rarity: f32,
    pub(crate) river_rarity: f32,
    pub(crate) river_width: f32,
    pub(crate) river_length: f32,
    pub(crate) distance: f32,
    pub(crate) river_sinuosity: f32,
    pub(crate) lake_size: f32,
    pub(crate) lake_sinuosity: f32,
}

impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            lake_rarity: 0.24,
            river_rarity: 0.19,
            river_width: 1.0,
            river_length: 1.0,
            distance: 1.0,
            river_sinuosity: 1.0,
            lake_size: 1.0,
            lake_sinuosity: 1.0,
        }
    }
}

pub(crate) fn water_settings_section(index: usize) -> &'static str {
    ["water_plains", "water_mountainous", "water_woodland", "water_stonefield", "water_swamp"][index]
}

pub(crate) fn water_values(settings: WaterSettings) -> [f32; 8] {
    [
        settings.lake_rarity,
        settings.river_rarity,
        settings.river_width,
        settings.river_length,
        settings.distance,
        settings.river_sinuosity,
        settings.lake_size,
        settings.lake_sinuosity,
    ]
}

pub(crate) fn water_settings_from_values(values: [f32; 8]) -> WaterSettings {
    WaterSettings {
        lake_rarity: values[0],
        river_rarity: values[1],
        river_width: values[2],
        river_length: values[3],
        distance: values[4],
        river_sinuosity: values[5],
        lake_size: values[6],
        lake_sinuosity: values[7],
    }
}
