//! Núcleo compartilhado dos geradores procedurais do mundo.
//!
//! Cada sistema recebe um espaço de sementes próprio. Assim, sorteios novos
//! em um gerador não alteram a sequência aleatória dos demais.

pub mod rocks;
pub mod stones;
pub mod trees;
pub mod water;
pub mod lakes;
pub mod rivers;
pub mod composition;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum GenerationSystem {
    Rocks = 0x00BA_DA55,
    ScatteredStones = 0x0051_A11E,
    Trees = 0x7AEE_2026,
    WaterRegions = 0x51A7_E123,
}

/// Semente estável por sistema e coordenadas globais, independente da ordem
/// em que chunks ou geradores são processados.
pub fn seed_for(system: GenerationSystem, x: i32, y: i32) -> u32 {
    (x as u32).wrapping_mul(0x9E37_79B9)
        ^ (y as u32).wrapping_mul(0x85EB_CA6B)
        ^ system as u32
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

/// Chance em fração interna: 0 nunca aceita, 1 sempre aceita, inclusive nos extremos do sorteio.
pub(crate) fn probability_accepts(chance: f32, roll: f32) -> bool {
    chance >= 1.0 || (chance > 0.0 && roll < chance)
}

#[cfg(test)]
mod probability_tests {
    use super::probability_accepts;
    #[test]
    fn probability_endpoints_and_threshold() {
        assert!(!probability_accepts(0.0, 0.0));
        assert!(probability_accepts(1.0, 1.0));
        assert!(probability_accepts(0.08, 0.079));
        assert!(!probability_accepts(0.08, 0.08));
    }
}
