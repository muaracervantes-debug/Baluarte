//! Configurações compartilhadas das formações rochosas por bioma.

#[derive(Clone, Copy)]
pub(crate) struct BiomeFormationSettings {
    pub(crate) mountain_size: f32,
    pub(crate) mountain_spacing: f32,
    pub(crate) small_group_frequency: f32,
    pub(crate) irregularity: f32,
    pub(crate) regional_concentration: f32,
    pub(crate) detail: f32,
    pub(crate) large_group_frequency: f32,
    pub(crate) medium_group_frequency: f32,
    pub(crate) fill_mountain_holes: bool,
}


pub(crate) fn blend_biome_formations(
    weights: crate::biomes::BiomeWeights,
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

