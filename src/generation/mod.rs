//! Núcleo compartilhado dos geradores procedurais do mundo.
//!
//! Cada sistema recebe um espaço de sementes próprio. Assim, adicionar ou
//! alterar sorteios em um gerador não muda os resultados aleatórios dos demais.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum GenerationSystem {
    Rocks = 0xBADA_5501,
    ScatteredStones = 0x0051_A11E,
    Trees = 0x7AEE_2026,
    WaterRegions = 0x51A7_E123,
}

fn hash(mut value: u32) -> u32 {
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846c_a68b);
    value ^ (value >> 16)
}

/// Semente estável por sistema e coordenadas globais; não depende da ordem
/// em que chunks ou outros geradores são processados.
pub fn seed_for(system: GenerationSystem, x: i32, y: i32) -> u32 {
    hash((x as u32).wrapping_mul(0x9E37_79B9)
        ^ (y as u32).wrapping_mul(0x85EB_CA6B)
        ^ system as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_are_deterministic_and_system_independent() {
        let trees = seed_for(GenerationSystem::Trees, 12, -7);
        assert_eq!(trees, seed_for(GenerationSystem::Trees, 12, -7));
        assert_ne!(trees, seed_for(GenerationSystem::Rocks, 12, -7));
        assert_ne!(trees, seed_for(GenerationSystem::WaterRegions, 12, -7));
    }

    #[test]
    fn coordinates_change_the_seed() {
        assert_ne!(seed_for(GenerationSystem::Trees, 12, -7),
                   seed_for(GenerationSystem::Trees, 13, -7));
    }
}
