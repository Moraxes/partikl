//! Deskryptory struktur (plan, 3.7, 3.11 i etap 3, punkty 1 i 2): obiekty opisane liczbami
//! (rozmiar, skład, kształt, dziury, topologia grafu, ruch), fazy opisane siecią i bazą.
//!
//! Pozycje cząstek struktury są rozwinięte tak jak w `pipeline`: środek jądra przesunięty o jego
//! obraz (`Structure::offsets`) plus najkrótsze przesunięcie cząstki od środka jądra. Dla struktur
//! z nawinięciem (`winding.rank() > 0`) takie rozwinięcie nie istnieje, więc miary kształtu
//! (Rg, anizotropia, dziury, profil radialny) są puste.

use crate::flocks::MotionKind;
use crate::order::Grain;
use crate::par::par_map;
use crate::pipeline::{Analysis, Structure, StructureKind};
use crate::snapshot::Snapshot;
use crate::torus::Torus;
use crate::types::{CoreClass, Edge, NONE};

/// Iteracje Weisfeilera–Lehmana (plan, sekcja 7: 2–3).
pub const WL_ITERATIONS: usize = 3;
/// Liczba pierścieni radialnego profilu składu.
pub const PROFILE_RINGS: usize = 3;
/// Domyślny bok komórki rastra dziur: ok. `Params::eps` (5), czyli rozmiar jądra. Mniejszy
/// raster zacząłby widzieć puste miejsca wewnątrz kropli, większy zamykałby szczeliny.
pub const HOLE_CELL: f64 = 5.0;
/// Środek zakresu jądra oddziaływania (j), do bezwymiarowej stałej sieci `a / KERNEL_MIDDLE`.
pub const KERNEL_MIDDLE: f64 = 30.0;
/// Największy raster dziur (komórek); większe struktury dostają proporcjonalnie grubsze komórki.
const MAX_RASTER_CELLS: f64 = 4.0e6;
/// Do tylu wierzchołków średnicę grafu liczymy dokładnie (BFS z każdego), powyżej przybliżamy
/// podwójnym przeglądem (dolne ograniczenie, dokładne dla drzew).
const EXACT_DIAMETER_MAX: usize = 1000;

/// Deskryptor struktury jako obiektu.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectDescriptor {
  /// Indeks w `Analysis::structures`.
  pub structure: u32,
  pub kind: StructureKind,
  pub particles: u32,
  pub cores: u32,
  /// Udział cząstek każdego gatunku (długość `Snapshot::types`, suma 1).
  pub species_share: Vec<f64>,
  /// Jądra mają co najmniej dwa różne gatunki dominujące.
  pub multispecies: bool,
  /// Promień bezwładności cząstek √(λ₁+λ₂); `None` przy nawinięciu.
  pub rg: Option<f64>,
  /// Rg/√N, N to liczba cząstek; `None` przy nawinięciu.
  pub rg_norm: Option<f64>,
  /// (λ₁−λ₂)/(λ₁+λ₂) tensora bezwładności: 0 koło, 1 odcinek; `None` przy nawinięciu.
  pub anisotropy: Option<f64>,
  /// Liczba dziur: puste obszary małego rastra nieosiągalne z zewnątrz. Komórka rastra ma bok
  /// `HOLE_CELL` (≈ eps); zajęte są komórki z cząstkami i komórki wzdłuż krawędzi RNG struktury
  /// (inaczej szczeliny między kroplami pierścienia łączyłyby wnętrze z zewnętrzem). `None`
  /// przy nawinięciu.
  pub holes: Option<u32>,
  /// Radialny profil składu: `PROFILE_RINGS` pierścieni o równej szerokości od środka (średnia
  /// położeń cząstek) do najdalszej cząstki; w każdym udziały gatunków (suma 1, pusty pierścień
  /// to zera). Pusty przy nawinięciu.
  pub radial_profile: Vec<Vec<f64>>,
  /// Średnica grafu RNG struktury (w krawędziach; największa ze składowych) / liczba jąder.
  /// Ścieżka z `n` jąder daje `(n−1)/n`. Dla grafów powyżej `EXACT_DIAMETER_MAX` wierzchołków
  /// średnica jest przybliżona od dołu.
  pub chainness: f64,
  /// Liczba liści: jąder o stopniu 1 w grafie RNG struktury.
  pub leaves: u32,
  /// Hash WL grafu RNG struktury (etykieta startowa: gatunek dominujący jądra).
  pub wl_hash: u64,
  /// Porządek polarny ruchu cząstek |V|/⟨|v|⟩.
  pub polar: f64,
  /// Prędkość kątowa bryły sztywnej (rad/s).
  pub omega: f64,
  pub motion_kind: MotionKind,
  /// Ranga nawinięcia: 0 obiekt, 1 pas, 2 wypełnia torus.
  pub winding_rank: usize,
  /// Anatomia radialna (`radial`); `None` bez dominującego jądra, przy nawinięciu albo za małej.
  pub radial: Option<crate::radial::Radial>,
}

/// Deskryptor fazy (ziarna siatki, stada globalnego albo łańcucha obiegającego torus).
#[derive(Clone, Debug, PartialEq)]
pub struct PhaseDescriptor {
  /// Indeks w `Analysis::structures`.
  pub structure: u32,
  pub kind: StructureKind,
  /// Symetria `n` siatki (ziarno), inaczej `None`.
  pub n: Option<u32>,
  /// Nazwa wzorca: `chain`, `honeycomb`, `square`, `triangular` dla `n = 2, 3, 4, 6`, dla pozostałych
  /// faz `band` (łańcuch obiegający torus) albo `flock`.
  pub pattern: &'static str,
  /// Stała sieci `a` (mediana długości krawędzi w ziarnie); tylko ziarna.
  pub spacing: Option<f64>,
  /// `a / KERNEL_MIDDLE`; tylko ziarna.
  pub spacing_ratio: Option<f64>,
  /// Orientacja siatki w `[0, 2π/n)`; tylko ziarna.
  pub orientation: Option<f64>,
  /// Baza: udział każdego gatunku wśród gatunków dominujących jąder (suma 1).
  pub basis: Vec<f64>,
  /// Udział powierzchni świata: liczba jąder × pole komórki elementarnej na jądro (`n = 6`:
  /// `a²·√3/2`, `n = 4`: `a²`, `n = 3`: `a²·3√3/4`) / pole świata; tylko ziarna.
  pub area_share: Option<f64>,
  /// Udział cząstek: cząstki fazy / N.
  pub particle_share: f64,
  /// Rozmiar: liczba jąder i cząstek.
  pub cores: u32,
  pub particles: u32,
  /// Gęstość defektów: jądra granicy (klasa `Boundary`) sąsiadujące w grafie Gabriela z ziarnem
  /// / jądra ziarna; tylko ziarna.
  pub defect_density: Option<f64>,
  /// Porządek polarny i nematyczny ruchu cząstek.
  pub polar: f64,
  pub nematic: f64,
  pub motion_kind: MotionKind,
  /// Ranga nawinięcia.
  pub winding_rank: usize,
}

// ---------------------------------------------------------------------------------------------
// Wspólny kontekst
// ---------------------------------------------------------------------------------------------

/// Dane liczone raz dla wielu struktur jednej analizy.
struct Context<'a> {
  analysis: &'a Analysis,
  snapshot: &'a Snapshot,
  torus: Torus,
  /// Wiersz migawki po id cząstki.
  index: Vec<u32>,
  /// Krawędzie RNG wewnątrz każdej struktury (po indeksie struktury).
  edges: Vec<Vec<Edge>>,
}

fn structure_of(class: CoreClass) -> Option<usize> {
  match class {
    CoreClass::Object(s) | CoreClass::Grain(s) | CoreClass::Phase(s) => Some(s as usize),
    CoreClass::Isolated | CoreClass::Boundary => None,
  }
}

impl<'a> Context<'a> {
  fn new(analysis: &'a Analysis, snapshot: &'a Snapshot) -> Self {
    let mut edges = vec![Vec::new(); analysis.structures.len()];
    for e in &analysis.graphs.rng {
      let a = structure_of(analysis.classes[e.a as usize]);
      if a.is_some() && a == structure_of(analysis.classes[e.b as usize]) {
        edges[a.unwrap_or(0)].push(*e);
      }
    }
    Context {
      analysis,
      snapshot,
      torus: snapshot.torus(),
      index: snapshot.index_by_id(),
      edges,
    }
  }

  /// Rozwinięte pozycje środków jąder struktury (jak `Structure::cores`).
  fn core_centers(&self, s: &Structure) -> Vec<[f64; 2]> {
    s.cores
      .iter()
      .zip(&s.offsets)
      .map(|(&c, off)| {
        let center = self.analysis.cores.cores[c as usize].center;
        std::array::from_fn(|k| center[k] + f64::from(off[k]) * self.torus.size[k])
      })
      .collect()
  }

  /// Rozwinięte pozycje i gatunki cząstek struktury.
  fn particles(&self, s: &Structure, centers: &[[f64; 2]]) -> Vec<([f64; 2], u32)> {
    let mut out = Vec::with_capacity(s.particles as usize);
    for (&c, center) in s.cores.iter().zip(centers) {
      let core = &self.analysis.cores.cores[c as usize];
      for &id in &core.members {
        let i = self.index[id as usize] as usize;
        let d = self.torus.delta(core.center, self.snapshot.pos_f64(i));
        out.push((
          [center[0] + d[0], center[1] + d[1]],
          self.snapshot.species[i],
        ));
      }
    }
    out
  }
}

// ---------------------------------------------------------------------------------------------
// Deskryptory obiektów
// ---------------------------------------------------------------------------------------------

/// Deskryptor struktury o indeksie `s` w `analysis.structures`; bok komórki dziur `HOLE_CELL`.
pub fn describe_structure(analysis: &Analysis, snapshot: &Snapshot, s: usize) -> ObjectDescriptor {
  describe_structure_with(analysis, snapshot, s, HOLE_CELL)
}

/// Jak `describe_structure` z własnym bokiem komórki rastra dziur.
pub fn describe_structure_with(
  analysis: &Analysis,
  snapshot: &Snapshot,
  s: usize,
  hole_cell: f64,
) -> ObjectDescriptor {
  describe(&Context::new(analysis, snapshot), s, hole_cell)
}

/// Deskryptory wszystkich struktur analizy (po indeksach `analysis.structures`), równolegle.
pub fn describe_structures(analysis: &Analysis, snapshot: &Snapshot) -> Vec<ObjectDescriptor> {
  let ctx = Context::new(analysis, snapshot);
  par_map(analysis.structures.len(), |s| describe(&ctx, s, HOLE_CELL))
}

fn describe(ctx: &Context, index: usize, hole_cell: f64) -> ObjectDescriptor {
  let analysis = ctx.analysis;
  let s = &analysis.structures[index];
  let types = ctx.snapshot.types;
  let cores = &analysis.cores.cores;

  let mut counts = vec![0u64; types];
  let mut dominant = std::collections::BTreeSet::new();
  for &c in &s.cores {
    let core = &cores[c as usize];
    for (k, &n) in core.composition.iter().enumerate() {
      counts[k] += u64::from(n);
    }
    dominant.insert(core.dominant_species());
  }
  let total: u64 = counts.iter().sum();
  let species_share = counts
    .iter()
    .map(|&n| n as f64 / total.max(1) as f64)
    .collect();

  // Graf RNG struktury na lokalnych indeksach jąder.
  let local = |c: u32| s.cores.binary_search(&c).ok();
  let mut adjacency: Vec<Vec<u32>> = vec![Vec::new(); s.cores.len()];
  let edges = &ctx.edges[index];
  for e in edges {
    if let (Some(a), Some(b)) = (local(e.a), local(e.b)) {
      adjacency[a].push(b as u32);
      adjacency[b].push(a as u32);
    }
  }
  let labels: Vec<u64> = s
    .cores
    .iter()
    .map(|&c| u64::from(cores[c as usize].dominant_species()))
    .collect();
  let leaves = adjacency.iter().filter(|a| a.len() == 1).count() as u32;
  let diameter = graph_diameter(&adjacency);

  let mut d = ObjectDescriptor {
    structure: index as u32,
    kind: s.kind,
    particles: s.particles,
    cores: s.cores.len() as u32,
    species_share,
    multispecies: dominant.len() >= 2,
    rg: None,
    rg_norm: None,
    anisotropy: None,
    holes: None,
    radial_profile: Vec::new(),
    chainness: f64::from(diameter) / s.cores.len().max(1) as f64,
    leaves,
    wl_hash: crate::diversity::wl_hash(&labels, &adjacency, WL_ITERATIONS),
    polar: s.motion.polar,
    omega: s.motion.omega,
    motion_kind: s.motion_kind,
    winding_rank: s.winding.rank(),
    radial: crate::radial::structure_anatomy_with(analysis, ctx.snapshot, &ctx.index, index),
  };
  if !s.winding.is_trivial() || s.particles == 0 {
    return d;
  }

  let centers = ctx.core_centers(s);
  let points = ctx.particles(s, &centers);
  let n = points.len() as f64;
  let mean = points
    .iter()
    .fold([0.0, 0.0], |m, (p, _)| [m[0] + p[0] / n, m[1] + p[1] / n]);
  let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
  for (p, _) in &points {
    let (x, y) = (p[0] - mean[0], p[1] - mean[1]);
    sxx += x * x / n;
    syy += y * y / n;
    sxy += x * y / n;
  }
  let half = 0.5 * (sxx + syy);
  let spread = (0.25 * (sxx - syy) * (sxx - syy) + sxy * sxy).sqrt();
  let (l1, l2) = (half + spread, (half - spread).max(0.0));
  let rg = (l1 + l2).sqrt();
  d.rg = Some(rg);
  d.rg_norm = Some(rg / n.sqrt());
  d.anisotropy = Some(if l1 + l2 > 0.0 {
    (l1 - l2) / (l1 + l2)
  } else {
    0.0
  });

  // Profil radialny.
  let r_max = points
    .iter()
    .map(|(p, _)| (p[0] - mean[0]).hypot(p[1] - mean[1]))
    .fold(0.0, f64::max);
  let mut profile = vec![vec![0.0; types]; PROFILE_RINGS];
  for (p, sp) in &points {
    let r = (p[0] - mean[0]).hypot(p[1] - mean[1]);
    let ring = if r_max > 0.0 {
      ((r / r_max * PROFILE_RINGS as f64) as usize).min(PROFILE_RINGS - 1)
    } else {
      0
    };
    profile[ring][*sp as usize] += 1.0;
  }
  for ring in &mut profile {
    let sum: f64 = ring.iter().sum();
    if sum > 0.0 {
      ring.iter_mut().for_each(|x| *x /= sum);
    }
  }
  d.radial_profile = profile;

  // Dziury: odcinki krawędzi RNG od środka jądra `a` o przesunięcie przez obraz krawędzi.
  let segments: Vec<([f64; 2], [f64; 2])> = edges
    .iter()
    .filter_map(|e| {
      let (a, _) = (local(e.a)?, local(e.b)?);
      let delta = ctx.torus.delta_through(
        cores[e.a as usize].center,
        cores[e.b as usize].center,
        e.image,
      );
      let from = centers[a];
      Some((from, [from[0] + delta[0], from[1] + delta[1]]))
    })
    .collect();
  d.holes = Some(count_holes(
    points.iter().map(|(p, _)| *p),
    &segments,
    hole_cell,
  ));
  d
}

/// Średnica grafu (w krawędziach): największa po składowych. Dokładna do `EXACT_DIAMETER_MAX`
/// wierzchołków składowej, powyżej podwójny przegląd BFS z kilku punktów startowych.
fn graph_diameter(adjacency: &[Vec<u32>]) -> u32 {
  let n = adjacency.len();
  let mut dist = vec![u32::MAX; n];
  let mut queue: Vec<u32> = Vec::with_capacity(n);
  let mut seen = vec![false; n];
  let mut diameter = 0;
  for start in 0..n {
    if seen[start] {
      continue;
    }
    // Składowa: wierzchołki osiągalne z `start`.
    bfs(adjacency, start as u32, &mut dist, &mut queue);
    let component = queue.clone();
    for &v in &component {
      seen[v as usize] = true;
    }
    reset(&mut dist, &component);
    if component.len() <= EXACT_DIAMETER_MAX {
      for &v in &component {
        let (_, ecc) = bfs(adjacency, v, &mut dist, &mut queue);
        diameter = diameter.max(ecc);
        reset(&mut dist, &queue);
      }
    } else {
      let mut from = start as u32;
      for _ in 0..4 {
        let (far, ecc) = bfs(adjacency, from, &mut dist, &mut queue);
        diameter = diameter.max(ecc);
        reset(&mut dist, &queue);
        from = far;
      }
    }
  }
  diameter
}

/// BFS od `src`; po powrocie `queue` zawiera osiągnięte wierzchołki, `dist` ich odległości.
/// Zwraca najdalszy wierzchołek i jego odległość.
fn bfs(adjacency: &[Vec<u32>], src: u32, dist: &mut [u32], queue: &mut Vec<u32>) -> (u32, u32) {
  queue.clear();
  queue.push(src);
  dist[src as usize] = 0;
  let mut head = 0;
  let mut far = (src, 0);
  while head < queue.len() {
    let v = queue[head];
    head += 1;
    let dv = dist[v as usize];
    if dv > far.1 {
      far = (v, dv);
    }
    for &w in &adjacency[v as usize] {
      if dist[w as usize] == u32::MAX {
        dist[w as usize] = dv + 1;
        queue.push(w);
      }
    }
  }
  far
}

fn reset(dist: &mut [u32], visited: &[u32]) {
  for &v in visited {
    dist[v as usize] = u32::MAX;
  }
}

/// Dziury: raster o boku komórki `cell` (powiększanym, gdy raster przekroczyłby
/// `MAX_RASTER_CELLS`), z marginesem jednej komórki. Zajęte są komórki z punktami i komórki
/// wzdłuż odcinków `segments`; dziura to 4-spójny obszar pustych komórek nieosiągalny z rogu.
fn count_holes(
  points: impl Iterator<Item = [f64; 2]> + Clone,
  segments: &[([f64; 2], [f64; 2])],
  cell: f64,
) -> u32 {
  let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
  let ends = segments.iter().flat_map(|(a, b)| [*a, *b]);
  for p in points.clone().chain(ends) {
    for k in 0..2 {
      lo[k] = lo[k].min(p[k]);
      hi[k] = hi[k].max(p[k]);
    }
  }
  if lo[0] > hi[0] {
    return 0;
  }
  let mut cell = cell.max(1e-9);
  while ((hi[0] - lo[0]) / cell + 3.0) * ((hi[1] - lo[1]) / cell + 3.0) > MAX_RASTER_CELLS {
    cell *= 1.5;
  }
  let w = ((hi[0] - lo[0]) / cell) as usize + 3;
  let h = ((hi[1] - lo[1]) / cell) as usize + 3;
  let at = |p: [f64; 2]| -> usize {
    let x = ((p[0] - lo[0]) / cell) as usize + 1;
    let y = ((p[1] - lo[1]) / cell) as usize + 1;
    y * w + x
  };
  let mut full = vec![false; w * h];
  for p in points {
    full[at(p)] = true;
  }
  for &(a, b) in segments {
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    let steps = (len / (0.5 * cell)).ceil().max(1.0) as usize;
    for i in 0..=steps {
      let t = i as f64 / steps as f64;
      full[at([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])] = true;
    }
  }
  let mut stack: Vec<usize> = Vec::new();
  let mut fill = |from: usize, full: &mut Vec<bool>| {
    stack.push(from);
    full[from] = true;
    while let Some(i) = stack.pop() {
      let (x, y) = (i % w, i / w);
      let mut push = |j: usize| {
        if !full[j] {
          full[j] = true;
          stack.push(j);
        }
      };
      if x > 0 {
        push(i - 1);
      }
      if x + 1 < w {
        push(i + 1);
      }
      if y > 0 {
        push(i - w);
      }
      if y + 1 < h {
        push(i + w);
      }
    }
  };
  // Zewnętrze: róg (0, 0) leży w marginesie, więc jest pusty.
  fill(0, &mut full);
  let mut holes = 0;
  for i in 0..w * h {
    if !full[i] {
      holes += 1;
      fill(i, &mut full);
    }
  }
  holes
}

// ---------------------------------------------------------------------------------------------
// Deskryptory faz
// ---------------------------------------------------------------------------------------------

/// Deskryptor fazy `analysis.structures[s]`; `None` dla obiektu.
pub fn describe_phase(
  analysis: &Analysis,
  snapshot: &Snapshot,
  s: usize,
) -> Option<PhaseDescriptor> {
  let st = &analysis.structures[s];
  if !st.kind.is_phase() {
    return None;
  }
  let cores = &analysis.cores.cores;
  let types = snapshot.types;
  let n_total = snapshot.len().max(1) as f64;

  let mut basis = vec![0.0; types];
  for &c in &st.cores {
    basis[cores[c as usize].dominant_species() as usize] += 1.0 / st.cores.len() as f64;
  }
  let mut d = PhaseDescriptor {
    structure: s as u32,
    kind: st.kind,
    n: None,
    pattern: match st.kind {
      StructureKind::GlobalFlock => "flock",
      _ => "band",
    },
    spacing: None,
    spacing_ratio: None,
    orientation: None,
    basis,
    area_share: None,
    particle_share: f64::from(st.particles) / n_total,
    cores: st.cores.len() as u32,
    particles: st.particles,
    defect_density: None,
    polar: st.motion.polar,
    nematic: st.motion.nematic,
    motion_kind: st.motion_kind,
    winding_rank: st.winding.rank(),
  };
  if let StructureKind::Grain(n) = st.kind {
    let grain: Option<&Grain> = st
      .cores
      .first()
      .map(|&c| analysis.grains.grain_of[c as usize])
      .filter(|&g| g != NONE)
      .map(|g| &analysis.grains.grains[g as usize]);
    d.n = Some(n);
    d.pattern = match n {
      2 => "chain",
      3 => "honeycomb",
      4 => "square",
      _ => "triangular",
    };
    if let Some(g) = grain {
      let a = g.spacing;
      d.spacing = Some(a);
      d.spacing_ratio = Some(a / KERNEL_MIDDLE);
      d.orientation = Some(g.orientation);
      // Pole przypadające na jedno jądro: trójkątna a²·√3/2, kwadratowa a², plaster miodu
      // (dwa węzły na komórkę 3√3/2·a²) a²·3√3/4.
      let per_core = match n {
        6 => a * a * 3f64.sqrt() / 2.0,
        4 => a * a,
        3 => a * a * 3.0 * 3f64.sqrt() / 4.0,
        _ => 0.0,
      };
      d.area_share =
        (per_core > 0.0).then_some(st.cores.len() as f64 * per_core / snapshot.torus().area());
    }
    // Jądra granicy przylegające do ziarna.
    let mut border = std::collections::BTreeSet::new();
    for e in &analysis.graphs.gabriel {
      for (x, y) in [(e.a, e.b), (e.b, e.a)] {
        if st.cores.binary_search(&x).is_ok() && analysis.classes[y as usize] == CoreClass::Boundary
        {
          border.insert(y);
        }
      }
    }
    d.defect_density = Some(border.len() as f64 / st.cores.len() as f64);
  }
  Some(d)
}

/// Deskryptory wszystkich faz analizy (kolejność jak w `analysis.structures`).
pub fn describe_phases(analysis: &Analysis, snapshot: &Snapshot) -> Vec<PhaseDescriptor> {
  (0..analysis.structures.len())
    .filter_map(|s| describe_phase(analysis, snapshot, s))
    .collect()
}

#[cfg(test)]
mod tests;
