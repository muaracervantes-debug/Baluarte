//! Configurações compartilhadas das formações rochosas por bioma.

use crate::biomes::BiomeWeights;

#[derive(Clone, Copy)]
pub(super) struct BiomeFormationSettings {
    pub(super) mountain_size: f32,
    pub(super) mountain_spacing: f32,
    pub(super) small_group_frequency: f32,
    pub(super) irregularity: f32,
    pub(super) regional_concentration: f32,
    pub(super) detail: f32,
    pub(super) large_group_frequency: f32,
    pub(super) medium_group_frequency: f32,
    pub(super) fill_mountain_holes: bool,
}


pub(super) fn blend_biome_formations(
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
        mountain_size: blend(|v| v.mountain_size),
        mountain_spacing: blend(|v| v.mountain_spacing),
        small_group_frequency: blend(|v| v.small_group_frequency),
        irregularity: blend(|v| v.irregularity),
        regional_concentration: blend(|v| v.regional_concentration),
        detail: blend(|v| v.detail),
        large_group_frequency: blend(|v| v.large_group_frequency),
        medium_group_frequency: blend(|v| v.medium_group_frequency),
        fill_mountain_holes: fill_weight >= 0.5,
    }
}

