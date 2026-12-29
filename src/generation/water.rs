//! Tipos e conversões de configuração dos sistemas de água.
//!
//! A persistência ainda é integrada ao arquivo de configurações principal;
//! este módulo mantém os dados e o mapeamento dos biomas em um único lugar.

pub(crate) const WATER_REGION_CELLS: f32 = 128.0;
#[derive(Clone, Copy)]
pub(crate) struct WaterSettings { pub(crate) lake_rarity:f32, pub(crate) river_rarity:f32, pub(crate) river_width:f32, pub(crate) river_length:f32, pub(crate) distance:f32, pub(crate) river_sinuosity:f32, pub(crate) lake_size:f32, pub(crate) lake_sinuosity:f32 }
impl Default for WaterSettings { fn default()->Self { Self { pub(crate) lake_rarity:0.24, pub(crate) river_rarity:0.19, pub(crate) river_width:1.0, pub(crate) river_length:1.0, pub(crate) distance:1.0, pub(crate) river_sinuosity:1.0, pub(crate) lake_size:1.0, pub(crate) lake_sinuosity:1.0 } } }
fn save_water_settings_section(section:&str,v:&WaterSettings)->std::io::Result<()> { write_settings_section(section,&format!("{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",v.lake_rarity,v.river_rarity,v.river_width,v.river_length,v.distance,v.river_sinuosity,v.lake_size,v.lake_sinuosity)) }
pub(crate) fn water_settings_section(i:usize)->&'static str { ["water_plains","water_mountainous","water_woodland","water_stonefield","water_swamp"][i] }
pub(crate) fn water_values(v:WaterSettings)->[f32;8] { [v.lake_rarity,v.river_rarity,v.river_width,v.river_length,v.distance,v.river_sinuosity,v.lake_size,v.lake_sinuosity] }
pub(crate) fn water_settings_from_values(v:[f32;8])->WaterSettings { WaterSettings { pub(crate) lake_rarity:v[0],pub(crate) river_rarity:v[1],pub(crate) river_width:v[2],pub(crate) river_length:v[3],pub(crate) distance:v[4],pub(crate) river_sinuosity:v[5],pub(crate) lake_size:v[6],pub(crate) lake_sinuosity:v[7] } }

