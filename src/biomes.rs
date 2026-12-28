//! Distribuição procedural e transições contínuas dos biomas do Baluarte.
//!
//! As coordenadas recebidas por `sample_biome_weights` são coordenadas do mundo,
//! não coordenadas locais de chunk. Assim, a mesma posição sempre produz o mesmo
//! resultado, independentemente da ordem em que os chunks forem gerados.

/// Ordem estável dos cinco biomas usados pelo gerador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Biome {
    Plains = 0,
    Mountainous = 1,
    Woodland = 2,
    Stonefield = 3,
    Swamp = 4,
}

/// Influência de cada bioma em uma posição do mundo.
/// Os pesos são normalizados e sempre somam aproximadamente 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeWeights {
    values: [f32; 5],
}

impl BiomeWeights {
    pub fn get(self, biome: Biome) -> f32 {
        self.values[biome as usize]
    }

    pub fn as_array(self) -> [f32; 5] {
        self.values
    }

    /// Bioma com maior influência na posição. Útil para diagnóstico e UI;
    /// a geração deve preferir os pesos completos para preservar transições.
    pub fn dominant(self) -> Biome {
        let mut best = 0;
        for index in 1..self.values.len() {
            if self.values[index] > self.values[best] {
                best = index;
            }
        }
        match best {
            0 => Biome::Plains,
            1 => Biome::Mountainous,
            2 => Biome::Woodland,
            3 => Biome::Stonefield,
            _ => Biome::Swamp,
        }
    }
}

fn hash(mut value: u32) -> u32 {
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb352d);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846ca68b);
    value ^ (value >> 16)
}

fn lattice_random(x: i32, y: i32, salt: u32) -> f32 {
    let seed = (x as u32).wrapping_mul(0x8da6b343)
        ^ (y as u32).wrapping_mul(0xd8163841)
        ^ salt;
    hash(seed) as f32 / u32::MAX as f32
}

fn smoothstep(value: f32) -> f32 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Ruído de valor contínuo, sem descontinuidades nas bordas da grade.
fn value_noise(x: f32, y: f32, salt: u32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let tx = smoothstep(x - x.floor());
    let ty = smoothstep(y - y.floor());

    let a = lattice_random(x0, y0, salt);
    let b = lattice_random(x0 + 1, y0, salt);
    let c = lattice_random(x0, y0 + 1, salt);
    let d = lattice_random(x0 + 1, y0 + 1, salt);

    let top = a + (b - a) * tx;
    let bottom = c + (d - c) * tx;
    top + (bottom - top) * ty
}

fn remap_band(value: f32, low: f32, high: f32) -> f32 {
    smoothstep((value - low) / (high - low))
}

fn normalize(mut values: [f32; 5]) -> BiomeWeights {
    let sum: f32 = values.iter().sum();
    if sum <= f32::EPSILON || !sum.is_finite() {
        values = [1.0, 0.0, 0.0, 0.0, 0.0];
    } else {
        for value in &mut values {
            *value = (*value / sum).clamp(0.0, 1.0);
        }
        // Corrige o pequeno erro de arredondamento para manter soma 1.
        let corrected_sum: f32 = values.iter().sum();
        values[0] += 1.0 - corrected_sum;
    }
    BiomeWeights { values }
}

/// Calcula a mistura espacial dos cinco biomas em coordenadas globais do mundo.
///
/// O campo usa ruídos de baixa frequência para criar regiões grandes e mudanças
/// graduais. Não existe seleção rígida por chunk: pontos próximos recebem pesos
/// próximos e podem combinar vários biomas.
/// 
/// Retorno: [planícies, montanhoso, bosque, campo de pedra, pântano].
pub fn sample_biome_weights(world_x: f32, world_y: f32) -> BiomeWeights {
    if !world_x.is_finite() || !world_y.is_finite() {
        return normalize([1.0, 0.0, 0.0, 0.0, 0.0]);
    }

    // Distorção muito suave para evitar regiões com aparência de grade.
    let warp_x = (value_noise(world_x * 0.00011 + 17.2, world_y * 0.00011 - 8.4, 0x1A2B3C4D) - 0.5) * 520.0;
    let warp_y = (value_noise(world_x * 0.00011 - 31.7, world_y * 0.00011 + 12.6, 0x5E6F7788) - 0.5) * 520.0;
    let x = world_x + warp_x;
    let y = world_y + warp_y;

    // Cada característica combina duas escalas para evitar manchas uniformes.
    let mountain_field = value_noise(x * 0.00020 + 4.1, y * 0.00020 - 9.7, 0xA341316C) * 0.72
        + value_noise(x * 0.00043 - 21.0, y * 0.00043 + 6.2, 0xC8013EA4) * 0.28;
    let moisture_field = value_noise(x * 0.00017 - 42.0, y * 0.00017 + 18.0, 0xAD90777D) * 0.75
        + value_noise(x * 0.00036 + 11.0, y * 0.00036 + 33.0, 0x7E95761E) * 0.25;
    let woodland_field = value_noise(x * 0.00024 + 61.0, y * 0.00024 - 27.0, 0xB5297A4D) * 0.70
        + value_noise(x * 0.00049 - 13.0, y * 0.00049 - 54.0, 0xD3A2646C) * 0.30;
    let stone_field = value_noise(x * 0.00029 - 73.0, y * 0.00029 + 39.0, 0x9E3779B9) * 0.68
        + value_noise(x * 0.00058 + 29.0, y * 0.00058 + 14.0, 0x85EBCA6B) * 0.32;

    let mountain = remap_band(mountain_field, 0.43, 0.72);
    let moisture = remap_band(moisture_field, 0.38, 0.70);
    let woodland = remap_band(woodland_field, 0.39, 0.73);
    let stone = remap_band(stone_field, 0.43, 0.74);

    // Os fatores são afinidades, não categorias exclusivas. A normalização
    // transforma as afinidades em pesos que podem ser interpolados no terreno.
    let plains_affinity = (1.0 - mountain * 0.92)
        * (1.0 - woodland * 0.48)
        * (1.0 - moisture * 0.58)
        * (1.0 - stone * 0.48)
        + 0.025;
    let mountain_affinity = 0.035 + mountain * 1.65;
    let woodland_affinity = 0.025 + woodland * (1.0 - mountain * 0.78) * (0.55 + moisture * 0.45);
    let stonefield_affinity = 0.025 + stone * (1.0 - mountain * 0.42) * (1.0 - moisture * 0.55);
    let swamp_affinity = 0.02 + moisture * (1.0 - mountain * 0.88) * (0.48 + woodland * 0.52);

    normalize([
        plains_affinity,
        mountain_affinity,
        woodland_affinity,
        stonefield_affinity,
        swamp_affinity,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biome_weights_are_deterministic() {
        let first = sample_biome_weights(12_345.0, -67_890.0);
        let second = sample_biome_weights(12_345.0, -67_890.0);
        assert_eq!(first, second);
    }

    #[test]
    fn biome_weights_are_normalized_and_bounded() {
        for x in (-20..=20).step_by(2) {
            for y in (-20..=20).step_by(2) {
                let weights = sample_biome_weights(x as f32 * 1_000.0, y as f32 * 1_000.0);
                let values = weights.as_array();
                assert!(values.iter().all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
                let sum: f32 = values.iter().sum();
                assert!((sum - 1.0).abs() < 0.0001, "sum was {sum}");
            }
        }
    }

    #[test]
    fn nearby_positions_have_smooth_transitions() {
        let a = sample_biome_weights(8_000.0, -12_000.0).as_array();
        let b = sample_biome_weights(8_001.0, -12_000.0).as_array();
        let largest_change = a.iter().zip(b.iter())
            .map(|(left, right)| (left - right).abs())
            .fold(0.0_f32, f32::max);
        assert!(largest_change < 0.01, "largest change was {largest_change}");
    }

    #[test]
    fn non_finite_coordinates_fall_back_safely() {
        let weights = sample_biome_weights(f32::NAN, 0.0);
        assert_eq!(weights.dominant(), Biome::Plains);
        assert!((weights.as_array().iter().sum::<f32>() - 1.0).abs() < 0.0001);
    }
}
