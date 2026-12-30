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
        self.size_max * 0.5 + self.concentration + 1.0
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
        let mask_side = (self.size_max / OCCUPANCY_SCALE).ceil() + 3.0;
        side * side <= 1024.0 && self.size_max * self.size_max <= SHAPE_CELL_BUDGET as f32
            && (self.occupancy == 100.0 || mask_side * mask_side <= 4096.0)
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
    let (left,top)=shape_origin(m);
    let min_x=left as f32/OCCUPANCY_SCALE;
    let max_x=(left as f32+m.size as f32)/OCCUPANCY_SCALE;
    let min_y=top as f32/OCCUPANCY_SCALE;
    let max_y=(top as f32+m.size as f32)/OCCUPANCY_SCALE;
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

// Orçamento explícito da máscara individual e do cache por worker.
const SHAPE_CELL_BUDGET: usize = 1_048_576;
const CACHE_CELL_BUDGET: usize = 2 * SHAPE_CELL_BUDGET;

fn shape_origin(m: Mountain) -> (i32,i32) {
    let half=(m.size as i32-1)/2;
    (m.x.floor() as i32-half,m.y.floor() as i32-half)
}

struct MountainShape {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    cells: Vec<bool>,
}

impl MountainShape {
    fn contains(&self,x:i32,y:i32)->bool {
        let ix=x as i64-self.left as i64;
        let iy=y as i64-self.top as i64;
        ix>=0 && iy>=0 && ix<self.width as i64 && iy<self.height as i64
            && self.cells[iy as usize*self.width+ix as usize]
    }
    fn touches_spawn(&self)->bool {
        for y in -9i32..=8 {for x in -9i32..=8 {
            let nx=if x>0 {x}else if x < -1 {-(x+1)}else{0};
            let ny=if y>0 {y}else if y < -1 {-(y+1)}else{0};
            if nx*nx+ny*ny<64 && self.contains(x,y) {return true;}
        }}
        false
    }
}

#[derive(Default)]
pub(crate) struct MountainCache {
    shapes: HashMap<(usize,usize,i32,i32),MountainShape>,
    cells: usize,
}

impl MountainCache {
    pub(crate) fn clear(&mut self) {self.shapes.clear();self.cells=0;}
    fn shape(&mut self,key:(usize,usize,i32,i32),m:Mountain)->&MountainShape {
        if !self.shapes.contains_key(&key) {
            let shape=build_shape(m);
            if self.cells+shape.cells.len()>CACHE_CELL_BUDGET {self.clear();}
            self.cells+=shape.cells.len();
            self.shapes.insert(key,shape);
        }
        self.shapes.get(&key).expect("mountain shape cached")
    }
}

// Forma orgânica local, com ruído de grandes escalas para os braços e
// ruído fino apenas para o contorno. Não há periodicidade angular fixa.
fn build_shape(m: Mountain) -> MountainShape {
    let n=m.size as usize;
    let radius=n as f32*0.5;
    let strength=m.config.irregularity/(m.config.irregularity+radius.max(1.0)*0.15);
    let fine=m.config.detail/(m.config.detail+radius.max(1.0));
    let offset=|salt:u32| random01(m.seed.wrapping_add(salt))*1024.0;
    let (a,b,c,d)=(offset(101),offset(103),offset(107),offset(109));
    let mut raw=vec![false;n*n];
    for y in 0..n {for x in 0..n {
        let px=(x as f32+0.5-radius)/radius;
        let py=(y as f32+0.5-radius)/radius;
        // Distorção espacial assimétrica: braços podem curvar, sem repetir
        // a antiga figura de três lóbulos.
        let warp=0.12+0.25*strength;
        let wx=px+(value_noise(px*1.8+a,py*1.8+b)-0.5)*warp;
        let wy=py+(value_noise(px*1.8+c,py*1.8+d)-0.5)*warp;
        let distance=(wx*wx+wy*wy).sqrt();
        if distance<=0.19 {raw[y*n+x]=true;continue;}
        let ux=wx/distance;
        let uy=wy/distance;
        let broad=2.0*value_noise(ux*1.7+a,uy*1.7+b)-1.0;
        let medium=2.0*value_noise(ux*3.8+c,uy*3.8+d)-1.0;
        let edge=0.63+broad*(0.22+0.43*strength)+medium*(0.12+0.23*strength);
        // Detalhe em escala de poucas células, limitado pelo tamanho da forma.
        let contour=(2.0*value_noise(x as f32*0.35+b,y as f32*0.35+c)-1.0)*fine*0.22;
        raw[y*n+x]=distance<=edge.max(0.20)+contour;
    }}
    // Preserva somente a componente 4-conectada ao núcleo. A operação é
    // feita na formação inteira, nunca por chunk.
    let center=(n/2)*n+n/2;
    raw[center]=true;
    let mut connected=vec![false;n*n];
    let mut queue=Vec::new();
    connected[center]=true;
    queue.push(center);
    let (mut min_x,mut max_x,mut min_y,mut max_y)=(n/2,n/2,n/2,n/2);
    let mut head=0;
    while head<queue.len() {
        let index=queue[head];head+=1;
        let x=index%n;let y=index/n;
        min_x=min_x.min(x);max_x=max_x.max(x);
        min_y=min_y.min(y);max_y=max_y.max(y);
        let mut visit=|j:usize| {
            if raw[j]&&!connected[j] {connected[j]=true;queue.push(j);}
        };
        if x>0 {visit(index-1);}
        if x+1<n {visit(index+1);}
        if y>0 {visit(index-n);}
        if y+1<n {visit(index+n);}
    }

    // A maior dimensão da máscara final é exatamente o tamanho sorteado.
    // Expandir por repetição de linhas/colunas preserva a conectividade,
    // sem truncar braços nem gerar ilhas por reamostragem.
    let w=max_x-min_x+1;
    let h=max_y-min_y+1;
    let span=w.max(h);
    let width=(w*n+span-1)/span;
    let height=(h*n+span-1)/span;
    let mut cells=vec![false;width*height];
    for y in 0..height {for x in 0..width {
        cells[y*width+x]=connected[(min_y+y*h/height)*n+min_x+x*w/width];
    }}
    if m.config.fill_holes && width>2 && height>2 {
        let original=cells.clone();
        for y in 1..height-1 {for x in 1..width-1 {
            let j=y*width+x;
            if !original[j] && (y-1..=y+1).all(|iy|
                (x-1..=x+1).all(|ix| (iy==y&&ix==x)||original[iy*width+ix])) {
                cells[j]=true;
            }
        }}
    }
    let (left,top)=shape_origin(m);
    MountainShape{left:left+((n-width)/2) as i32,top:top+((n-height)/2) as i32,width,height,cells}
}

pub(crate) fn mask_for_chunk(
    chunk_x:i32,chunk_y:i32,_settings:&GenerationSettings,
    formations:&[BiomeFormationSettings;5],
    cache:&mut MountainCache,
) -> Vec<bool> {
    const W:usize=(CHUNK_CELLS+2) as usize;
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
            for ry in min_y..=max_y {for rx in min_x..=max_x {
                let Some(m)=candidate(rx,ry,biome,category,c) else {continue;};
                let (left,top)=shape_origin(m);
                let size=m.size as i32;
                if left as i64+size as i64<=ox as i64-1 || left>ox+CHUNK_CELLS
                    || top as i64+size as i64<=oy as i64-1 || top>oy+CHUNK_CELLS {continue;}
                let shape=cache.shape((biome,category,rx,ry),m);
                // Rejeita a formação inteira se invadir o spawn, em vez de
                // cortar seu interior e produzir fragmentos.
                if left<=8 && top<=8 && left as i64+size as i64>=-9 && top as i64+size as i64>=-9
                    && shape.touches_spawn() {continue;}
                for y in 0..W {for x in 0..W {
                    if shape.contains(ox+x as i32-1,oy+y as i32-1) {mask[y*W+x]=true;}
                }}
            }}
        }
    }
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
        for (m,expected) in [(small,10),(large,5)] {
            let shape=build_shape(m);
            assert_eq!(shape.width.max(shape.height),expected);
        }
    }
    #[test]
    fn organic_shapes_are_connected_bounded_and_deterministic() {
        for size in [1,2,5,15,40,80] {
            for seed in 0..12 {
                for irregularity in [0.0,5.0,100.0] {
                    let mut c=config(size as f32);
                    c.irregularity=irregularity;
                    c.detail=8.0;
                    c.fill_holes=seed%2==0;
                    let m=Mountain{x:50.3,y:-120.7,seed,size,config:c};
                    let shape=build_shape(m);
                    let repeat=build_shape(m);
                    assert_eq!(shape.cells,repeat.cells);
                    assert_eq!(shape.width.max(shape.height),size as usize);
                    let start=shape.cells.iter().position(|v|*v).unwrap();
                    let mut seen=vec![false;shape.cells.len()];
                    let mut q=vec![start];seen[start]=true;
                    let mut head=0;
                    while head<q.len() {
                        let j=q[head];head+=1;
                        let x=j%shape.width;let y=j/shape.width;
                        let mut visit=|k:usize| {if shape.cells[k]&&!seen[k] {seen[k]=true;q.push(k);}};
                        if x>0 {visit(j-1);}
                        if x+1<shape.width {visit(j+1);}
                        if y>0 {visit(j-shape.width);}
                        if y+1<shape.height {visit(j+shape.width);}
                    }
                    assert_eq!(q.len(),shape.cells.iter().filter(|v|**v).count());
                }
            }
        }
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
