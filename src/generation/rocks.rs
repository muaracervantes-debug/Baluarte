//! Formações independentes, com uma única fórmula para todos os biomas e categorias.
use crate::{GenerationSettings, ROCK_GRID, CHUNK_CELLS, value_noise, random01, hash};
use crate::biomes::sample_biome_weights;
use std::collections::HashMap;
use super::{seed_for, GenerationSystem, probability_accepts};

pub(crate) const CATEGORY_FIELDS: usize = 9;
pub(crate) const FORMATION_FIELDS: usize = 3 * CATEGORY_FIELDS;

#[derive(Clone, Copy, Debug)]
pub(crate) struct MountainSettings {
    pub(crate) size_min: f32,
    pub(crate) size_max: f32,
    pub(crate) spacing: f32,
    pub(crate) chance: f32,
    pub(crate) irregularity: f32,
    pub(crate) concentration: f32,
    pub(crate) detail: f32,
    pub(crate) fill_holes: bool,
    pub(crate) occupancy: f32,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct BiomeFormationSettings {
    pub(crate) categories: [MountainSettings; 3],
}

impl MountainSettings {
    fn values(self) -> [f32; CATEGORY_FIELDS] {
        [self.size_min,self.spacing,self.chance,self.irregularity,self.concentration,self.detail,
         if self.fill_holes {1.0} else {0.0}, self.occupancy,self.size_max]
    }
    fn reach(self) -> f32 {
        self.size_max * 0.5 + self.irregularity + self.detail + self.concentration
    }
    fn valid(self) -> bool {
        if !self.values().iter().all(|v| v.is_finite() && *v >= 0.0)
            || self.size_min < 1.0 || self.size_max < self.size_min
            || self.size_min.fract() != 0.0 || self.size_max.fract() != 0.0
            || self.size_max > 16_777_216.0
            || self.chance > 100.0 || self.occupancy > 100.0 || self.spacing < 1.0 { return false; }
        // Orçamento de busca por categoria e bioma, sem alterar o valor fornecido.
        let side = (CHUNK_CELLS as f32 / self.spacing).ceil()
            + 2.0 * (self.reach() / self.spacing).ceil() + 5.0;
        if self.chance == 0.0 || self.occupancy == 0.0 {return true;}
        // A máscara é verificada em blocos; rejeita configurações de custo excessivo
        // sem reduzir silenciosamente as dimensões ou a ocupação informadas.
        let mask_side = (2.0 * (self.size_max * 0.5 + self.irregularity + self.detail) / OCCUPANCY_SCALE).ceil() + 3.0;
        side * side <= 1024.0 && (self.occupancy == 100.0 || mask_side * mask_side <= 4096.0)
    }
}
impl BiomeFormationSettings {
    pub(crate) fn values(self) -> [f32; FORMATION_FIELDS] {
        std::array::from_fn(|i| self.categories[i / CATEGORY_FIELDS].values()[i % CATEGORY_FIELDS])
    }
    pub(crate) fn from_values(v: [f32; FORMATION_FIELDS]) -> Option<Self> {
        let categories = std::array::from_fn(|i| {
            let b = i * CATEGORY_FIELDS;
            MountainSettings { size_min:v[b],size_max:v[b+8],spacing:v[b+1],chance:v[b+2],irregularity:v[b+3],
                concentration:v[b+4],detail:v[b+5],fill_holes:v[b+6] == 1.0,occupancy:v[b+7] }
        });
        if (0..3).any(|i| {let x=v[i*CATEGORY_FIELDS+6]; x != 0.0 && x != 1.0})
            || !categories.iter().all(|c: &MountainSettings| c.valid()) { return None; }
        Some(Self {categories})
    }
    // Conversão aproximada: o gerador antigo não possuía dimensões por categoria.
    pub(crate) fn from_legacy(v: [f32; 9]) -> Self {
        let categories = std::array::from_fn(|i| MountainSettings {
            size_min: (v[0] * [8.0, 24.0, 56.0][i]).round().max(1.0),
            size_max: (v[0] * [8.0, 24.0, 56.0][i]).round().max(1.0),
            spacing: v[1] * 128.0,
            chance: [v[2]*100.0,v[7]*100.0/3.0,v[6]*100.0/3.0][i],
            irregularity: v[3], concentration: v[4]*8.0, detail:v[5],
            fill_holes: v[8] == 1.0, occupancy:100.0,
        });
        Self {categories}
    }
}

// Escala territorial comum a todos os biomas e categorias, em células.
// A distribuição do ruído bilinear é calibrada uma única vez; não é uniforme.
const OCCUPANCY_SCALE: f32 = 128.0;
fn occupancy_node(x:i32,y:i32,biome:usize,category:usize)->f32 {
    random01(seed_for(GenerationSystem::Rocks,x,y)
        ^ 0xB6D3_8A91
        ^ ((biome as u32+1).wrapping_mul(0xA24B_AED5))
        ^ ((category as u32+1).wrapping_mul(0x9FB2_1C65)))
}
fn bilinear(a:f32,b:f32,c:f32,d:f32,u:f32,v:f32)->f32 {
    let top=a+(b-a)*u;
    let bottom=c+(d-c)*u;
    top+(bottom-top)*v
}
fn occupancy_threshold(percent:f32)->f32 {
    // Estimativa determinística dos quantis do campo (a área é aproximada).
    static DISTRIBUTION: std::sync::OnceLock<Vec<f32>>=std::sync::OnceLock::new();
    let sorted=DISTRIBUTION.get_or_init(|| {
        let mut values=Vec::with_capacity(32768);
        for k in 0u32..32768 {
            let seed=k.wrapping_mul(0x9E37_79B9)^0x723A_5F19;
            let sample=|j:u32| random01(seed.wrapping_add(j.wrapping_mul(0x85EB_CA6B)));
            values.push(bilinear(sample(1),sample(2),sample(3),sample(4),sample(5),sample(6)));
        }
        values.sort_unstable_by(|a,b|a.total_cmp(b));
        values
    });
    sorted[((percent/100.0)*(sorted.len()-1) as f32) as usize]
}
fn occupancy_allows(m:Mountain,biome:usize,category:usize)->bool {
    let c=m.config;
    if c.occupancy==0.0 {return false;}
    if c.occupancy==100.0 {return true;}
    let limit=occupancy_threshold(c.occupancy);
    // O quadrado envolvente é conservador: aceita a montanha inteira ou rejeita.
    // Dentro de cada bloco bilinear, os extremos estão nos quatro cantos
    // do retângulo de interseção. Não é necessário testar cada célula rochosa.
    let radius=m.size as f32*0.5+c.irregularity+c.detail;
    let min_x=(m.x-radius)/OCCUPANCY_SCALE;
    let max_x=(m.x+radius)/OCCUPANCY_SCALE;
    let min_y=(m.y-radius)/OCCUPANCY_SCALE;
    let max_y=(m.y+radius)/OCCUPANCY_SCALE;
    for y in min_y.floor() as i32..=max_y.floor() as i32 {
        for x in min_x.floor() as i32..=max_x.floor() as i32 {
            let u0=(min_x-x as f32).max(0.0);
            let u1=(max_x-x as f32).min(1.0);
            let v0=(min_y-y as f32).max(0.0);
            let v1=(max_y-y as f32).min(1.0);
            let a=occupancy_node(x,y,biome,category);
            let b=occupancy_node(x.wrapping_add(1),y,biome,category);
            let c=occupancy_node(x,y.wrapping_add(1),biome,category);
            let d=occupancy_node(x.wrapping_add(1),y.wrapping_add(1),biome,category);
            for u in [u0,u1] {for v in [v0,v1] {
                if bilinear(a,b,c,d,u,v)>limit {return false;}
            }}
        }
    }
    true
}

#[derive(Clone, Copy)]
struct Mountain {
    x: f32, y: f32, seed: u32, size: u32, config: MountainSettings,
}

// Sorteio inclusivo, com rejeição para evitar viés do módulo.
fn choose_size(c: MountainSettings, seed: u32) -> u32 {
    let min = c.size_min as u32;
    let max = c.size_max as u32;
    let span = (max - min) as u64 + 1;
    let domain = 1u64 << 32;
    let limit = domain - domain % span;
    let mut state = seed ^ 0xC59D_7A31;
    loop {
        let roll = hash(state) as u64;
        if roll < limit { return min + (roll % span) as u32; }
        state = state.wrapping_add(0x9E37_79B9);
    }
}
fn candidate(rx:i32,ry:i32,biome:usize,category:usize,c:MountainSettings) -> Option<Mountain> {
    let seed = seed_for(GenerationSystem::Rocks,rx,ry)
        ^ ((category as u32 + 1).wrapping_mul(0x27D4EB2D))
        ^ ((biome as u32 + 1).wrapping_mul(0x165667B1));
    if !probability_accepts(c.chance / 100.0,random01(seed)) { return None; }
    let x0 = (rx as f32 + random01(seed.wrapping_add(1))) * c.spacing;
    let y0 = (ry as f32 + random01(seed.wrapping_add(2))) * c.spacing;
    // Campo regional comum desloca centros, aproximando-os em regiões de concentração.
    let x = x0 + (value_noise(x0*0.01+13.0,y0*0.01)-0.5)*2.0*c.concentration;
    let y = y0 + (value_noise(x0*0.01,y0*0.01+71.0)-0.5)*2.0*c.concentration;
    if sample_biome_weights(x*ROCK_GRID,y*ROCK_GRID).dominant() as usize != biome { return None; }
    let mountain=Mountain {x,y,seed,size:choose_size(c,seed),config:c};
    occupancy_allows(mountain,biome,category).then_some(mountain)
}

fn contains(m:Mountain,gx:i32,gy:i32) -> bool {
    let dx=gx as f32+0.5-m.x;
    let dy=gy as f32+0.5-m.y;
    let c=m.config;
    let radius=m.size as f32*0.5;
    let reach=radius+c.irregularity+c.detail;
    if dx.abs()>reach || dy.abs()>reach {return false;}
    let d2=dx*dx+dy*dy;
    if d2>reach*reach {return false;}
    let core=(radius-c.irregularity-c.detail).max(0.0);
    if d2<=core*core {return true;}
    let angle=dy.atan2(dx);
    let phase=random01(m.seed.wrapping_add(3))*std::f32::consts::TAU;
    let outline=(angle*3.0+phase).sin()*c.irregularity;
    let detail=(value_noise(dx*0.35+phase,dy*0.35-phase)-0.5)*2.0*c.detail;
    let edge=(radius+outline+detail).max(0.0);
    d2<=edge*edge
}

pub(crate) fn mask_for_chunk(
    chunk_x:i32,chunk_y:i32,_settings:&GenerationSettings,
    formations:&[BiomeFormationSettings;5],
    _base_cell_cache:&mut HashMap<(i32,i32),bool>,
) -> Vec<bool> {
    const W:usize=(CHUNK_CELLS+2) as usize;
    const H:usize=(CHUNK_CELLS+4) as usize;
    let ox=chunk_x*CHUNK_CELLS;
    let oy=chunk_y*CHUNK_CELLS;
    let mut mask=vec![false;W*W];
    for (biome,f) in formations.iter().enumerate() {
        for (category,&c) in f.categories.iter().enumerate() {
            if c.chance==0.0 || c.occupancy==0.0 {continue;}
            let margin=c.reach()+2.0;
            let min_x=((ox as f32-margin)/c.spacing).floor() as i32;
            let max_x=((ox as f32+CHUNK_CELLS as f32+margin)/c.spacing).floor() as i32;
            let min_y=((oy as f32-margin)/c.spacing).floor() as i32;
            let max_y=((oy as f32+CHUNK_CELLS as f32+margin)/c.spacing).floor() as i32;
            for ry in min_y..=max_y {
                for rx in min_x..=max_x {
                    let Some(m)=candidate(rx,ry,biome,category,c) else {continue;};
                    let reach=m.size as f32*0.5+c.irregularity+c.detail;
                    if m.x+reach<ox as f32-2.0 || m.x-reach>ox as f32+CHUNK_CELLS as f32+2.0
                        || m.y+reach<oy as f32-2.0 || m.y-reach>oy as f32+CHUNK_CELLS as f32+2.0 {continue;}
                    // Preenchimento individual, com halo para manter consistência entre chunks.
                    let mut local=[false;H*H];
                    for y in 0..H {for x in 0..H {
                        local[y*H+x]=contains(m,ox+x as i32-2,oy+y as i32-2);
                    }}
                    for y in 0..W {for x in 0..W {
                        let ix=x+1;let iy=y+1;
                        let enclosed=c.fill_holes && (iy-1..=iy+1).all(|j|
                            (ix-1..=ix+1).all(|k| (j==iy && k==ix)||local[j*H+k]));
                        if local[iy*H+ix] || enclosed {mask[y*W+x]=true;}
                    }}
                }
            }
        }
    }
    // Mantém a área inicial livre de montanhas.
    for y in 0..W {for x in 0..W {
        let gx=ox+x as i32-1;let gy=oy+y as i32-1;
        let nx=if gx>0 {gx as f32}else if gx < -1 {-(gx+1) as f32}else{0.0};
        let ny=if gy>0 {gy as f32}else if gy < -1 {-(gy+1) as f32}else{0.0};
        if nx*nx+ny*ny<64.0 {mask[y*W+x]=false;}
    }}
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config(size:f32)->MountainSettings {
        MountainSettings{size_min:size,size_max:size,spacing:100.0,chance:100.0,irregularity:0.0,concentration:0.0,detail:0.0,fill_holes:true,occupancy:100.0}
    }
    #[test]
    fn size_is_absolute_and_category_independent() {
        let small=Mountain{x:0.5,y:0.5,seed:1,size:10,config:config(10.0)};
        let large=Mountain{size:5,config:config(5.0),..small};
        assert!(contains(small,4,0));
        assert!(!contains(large,4,0));
    }
    #[test]
    fn zero_probability_disables_candidate() {
        let mut c=config(10.0);c.chance=0.0;
        assert!(candidate(1,2,0,0,c).is_none());
    }
    #[test]
    fn occupancy_endpoints_and_monotonicity() {
        let mut m=Mountain{x:100.0,y:200.0,seed:1,size:10,config:config(10.0)};
        m.config.occupancy=0.0;
        assert!(!occupancy_allows(m,0,0));
        let mut accepted=false;
        for percent in 1..=100 {
            m.config.occupancy=percent as f32;
            let current=occupancy_allows(m,0,0);
            assert!(!accepted || current);
            accepted=current;
        }
        assert!(accepted);
    }
    #[test]
    fn occupation_fields_have_independent_round_trip() {
        let mut f=BiomeFormationSettings{categories:[config(10.0);3]};
        for (i,category) in f.categories.iter_mut().enumerate() {category.occupancy=20.0+i as f32*30.0;}
        let restored=BiomeFormationSettings::from_values(f.values()).unwrap();
        assert_eq!(restored.categories.map(|c|c.occupancy),[20.0,50.0,80.0]);
        let mut invalid=f.values();
        invalid[7]=101.0;
        assert!(BiomeFormationSettings::from_values(invalid).is_none());
    }
    #[test]
    fn size_range_is_inclusive_deterministic_and_varied() {
        let mut c=config(40.0);
        c.size_max=80.0;
        let mut seen=[false;41];
        for seed in 0..10000 {
            let size=choose_size(c,seed);
            assert!((40..=80).contains(&size));
            assert_eq!(size,choose_size(c,seed));
            seen[(size-40) as usize]=true;
        }
        assert!(seen.iter().all(|v|*v));
        c.size_max=40.0;
        assert_eq!(choose_size(c,123),40);
    }
    #[test]
    fn invalid_size_ranges_are_rejected() {
        let f=BiomeFormationSettings{categories:[config(40.0);3]};
        for (min,max) in [(0.0,80.0),(-1.0,80.0),(40.5,80.0),(40.0,80.5),(80.0,40.0)] {
            let mut values=f.values();
            values[0]=min;
            values[8]=max;
            assert!(BiomeFormationSettings::from_values(values).is_none());
        }
    }
    #[test]
    fn settings_round_trip() {
        let f=BiomeFormationSettings{categories:[config(10.0),config(7.0),config(5.0)]};
        assert_eq!(BiomeFormationSettings::from_values(f.values()).unwrap().values(),f.values());
    }
}
