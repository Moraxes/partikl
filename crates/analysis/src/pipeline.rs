//! Analiza jednej migawki: jądra → grafy → wiązania → porządek i ziarna → struktury i klasy jąder
//! (plan, etapy 1 i 2).

use crate::bonds;
use crate::cores::find_cores;
use crate::flocks::{self, Motion, MotionKind};
use crate::graphs::build_graphs;
use crate::order::{self, CoreOrder, GrainSet};
use crate::params::Params;
use crate::snapshot::{History, Snapshot};
use crate::torus::Torus;
use crate::types::{Bond, CoreClass, CoreSet, Edge, Graphs, NONE};
use crate::union_find::{Component, UnionFind, Winding};

/// Rodzaj struktury: obiekt (ma brzeg), struktura trywialna (jedno jądro) albo faza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureKind {
  /// Składowa grafu wiązań z brzegiem: łańcuch, pierścień, lokalne stado, wir.
  Object,
  /// Jedno jądro bez wiązań z innymi, dość duże i trwałe (kula z halo, kometa, wir w jednym
  /// skupisku).
  Trivial,
  /// Ziarno siatki o symetrii `n`.
  Grain(u32),
  /// Składowa obiegająca torus (łańcuch, pas).
  Percolating,
  /// Globalne stado.
  GlobalFlock,
}

impl StructureKind {
  pub fn is_phase(self) -> bool {
    matches!(
      self,
      StructureKind::Grain(_) | StructureKind::Percolating | StructureKind::GlobalFlock
    )
  }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Structure {
  pub kind: StructureKind,
  /// Jądra rosnąco.
  pub cores: Vec<u32>,
  pub winding: Winding,
  /// Przesunięcie każdego jądra (jak `cores`) w obrazach świata, żeby struktura bez nawinięcia
  /// leżała w jednym kawałku.
  pub offsets: Vec<[i32; 2]>,
  /// Ruch cząstek struktury.
  pub motion: Motion,
  pub motion_kind: MotionKind,
  /// Liczba cząstek.
  pub particles: u32,
}

/// Wynik analizy migawki.
#[derive(Clone, Debug, Default)]
pub struct Analysis {
  pub step: u64,
  pub cores: CoreSet,
  pub graphs: Graphs,
  /// Po jednym na krawędź `graphs.gabriel`, w tej samej kolejności.
  pub bonds: Vec<Bond>,
  /// Po jednym na jądro.
  pub orders: Vec<CoreOrder>,
  pub grains: GrainSet,
  /// Malejąco po liczbie cząstek (remis: rosnąco po pierwszym jądrze).
  pub structures: Vec<Structure>,
  /// Po jednej na jądro.
  pub classes: Vec<CoreClass>,
  /// Czy stabilność wiązań policzono z historii (inaczej „bez historii”).
  pub has_history: bool,
  /// Trwałość przynależności po id cząstki (`persistence`); `None` bez historii.
  pub persistence: Option<Vec<f32>>,
  /// Drzewo gęstości (`hierarchy`), gdy jądra pochodzą z hierarchii.
  pub hierarchy: Option<crate::hierarchy::DensityTree>,
}

impl Analysis {
  /// Indeks struktury cząstki o danym id albo `NONE`.
  pub fn particle_structure(&self, id: u32) -> u32 {
    let core = self.cores.labels[id as usize];
    if core == NONE {
      return NONE;
    }
    match self.classes[core as usize] {
      CoreClass::Object(s) | CoreClass::Grain(s) | CoreClass::Phase(s) => s,
      CoreClass::Isolated | CoreClass::Boundary => NONE,
    }
  }
}

/// Analiza migawki. `history` to wcześniejsze migawki (mogą zawierać bieżącą); bez nich wiązania są
/// liczone z geometrii i chwilowej prędkości.
///
/// Kolejność wydzielania struktur:
/// 1. ziarna siatki (`order::find_grains`); jądra spoza ziaren sąsiadujące z nimi to granice;
/// 2. z pozostałych jąder stada (składowe wiązań ruchowych): globalne, gdy obiegają torus albo mają
///    co najmniej `params.global_flock_fraction` wszystkich cząstek;
/// 3. z reszty składowe wszystkich wiązań (co najmniej dwa jądra): obiegające torus to fazy
///    (`Percolating`), pozostałe to obiekty;
/// 4. pozostałe pojedyncze jądra (nie granice) o co najmniej `params.trivial_min_particles`
///    cząstkach i (z historią) trwałości co najmniej `params.trivial_persistence` to struktury
///    trywialne.
pub fn analyze(snapshot: &Snapshot, history: &History, params: &Params) -> Analysis {
  let torus = snapshot.torus();
  let smoothed;
  let source = if params.velocity_tau > 0.0 {
    smoothed = window_mean_velocity(snapshot, history, params);
    &smoothed
  } else {
    snapshot
  };
  let (cores, hierarchy) = if params.hierarchy {
    let (cores, tree) = crate::hierarchy::density_cores(source, params);
    (cores, Some(tree))
  } else {
    (find_cores(source, params), None)
  };
  let persistence = crate::persistence::particle_persistence(snapshot, history, &cores, params);
  let n = cores.cores.len();
  let centers: Vec<[f64; 2]> = cores.cores.iter().map(|c| c.center).collect();
  // W małym świecie zasięg krawędzi musi być mniejszy niż pół krótszego boku.
  let max_len = params
    .edge_range
    .min(0.499 * torus.size[0].min(torus.size[1]));
  let graphs = build_graphs(&centers, torus, max_len);
  let bonds::Evaluation {
    bonds,
    has_history,
    persistence: together,
  } = bonds::evaluate_all(snapshot, history, &cores.cores, &graphs.gabriel, params);
  let orders = order::core_orders(&cores.cores, &graphs.gabriel, torus, params);
  let grains = order::find_grains(&graphs.gabriel, &orders, torus, params);

  // Jądra jeszcze nieprzydzielone do żadnej struktury.
  let mut free = vec![true; n];
  let mut found: Vec<(StructureKind, Component)> = Vec::new();
  // Wszystkie ziarna naraz: krawędzie Gabriela o obu końcach w tym samym ziarnie. Offsety i
  // nawinięcie z tego samego zbioru krawędzi, więc są spójne.
  let in_grain = |e: &&Edge| {
    let g = grains.grain_of[e.a as usize];
    g != NONE && g == grains.grain_of[e.b as usize]
  };
  let grain_mask: Vec<bool> = grains.grain_of.iter().map(|&g| g != NONE).collect();
  let mut grain_parts = subset_components(n, &grain_mask, graphs.gabriel.iter().filter(in_grain));
  // Gdyby ziarno rozpadło się w grafie na kawałki (nie powinno), zostaje największy.
  grain_parts.sort_by_key(|c| std::cmp::Reverse(c.members.len()));
  let mut taken = vec![false; grains.grains.len()];
  for part in grain_parts {
    let g = grains.grain_of[part.members[0] as usize] as usize;
    if !std::mem::replace(&mut taken[g], true) {
      found.push((StructureKind::Grain(grains.grains[g].n), part));
    }
  }
  for (c, &g) in grains.grain_of.iter().enumerate() {
    if g != NONE {
      free[c] = false;
    }
  }
  let boundary = order::boundary_cores(&graphs.gabriel, &grains);
  for &c in &boundary {
    free[c as usize] = false;
  }

  let moving: Vec<Bond> = bonds.iter().copied().filter(|b| b.moving).collect();
  let flock_edges = moving.iter().map(|b| &b.edge);
  for flock in subset_components(n, &free, flock_edges) {
    let particles: usize = flock
      .members
      .iter()
      .map(|&c| cores.cores[c as usize].members.len())
      .sum();
    let global = !flock.winding.is_trivial()
      || particles as f64 >= params.global_flock_fraction * snapshot.len() as f64;
    if global && flock.members.len() >= 2 {
      for &c in &flock.members {
        free[c as usize] = false;
      }
      found.push((StructureKind::GlobalFlock, flock));
    }
  }

  let bonded = bonds.iter().filter(|b| b.bonded()).map(|b| &b.edge);
  for part in subset_components(n, &free, bonded) {
    let kind = if part.winding.is_trivial() {
      StructureKind::Object
    } else {
      StructureKind::Percolating
    };
    for &c in &part.members {
      free[c as usize] = false;
    }
    found.push((kind, part));
  }

  for (c, core) in cores.cores.iter().enumerate() {
    let persistent = together
      .as_ref()
      .is_none_or(|p| p[c] >= params.trivial_persistence);
    if free[c] && core.members.len() >= params.trivial_min_particles && persistent {
      found.push((
        StructureKind::Trivial,
        Component {
          members: vec![c as u32],
          winding: Winding::default(),
          offsets: vec![[0, 0]],
        },
      ));
    }
  }

  let index = snapshot.index_by_id();
  let mut structures: Vec<Structure> = found
    .into_iter()
    .map(|(kind, part)| structure(snapshot, &index, &cores, torus, params, kind, part))
    .collect();
  structures.sort_by(|x, y| {
    y.particles
      .cmp(&x.particles)
      .then(x.cores.first().cmp(&y.cores.first()))
  });

  let mut classes = vec![CoreClass::Isolated; n];
  for &c in &boundary {
    classes[c as usize] = CoreClass::Boundary;
  }
  for (s, structure) in structures.iter().enumerate() {
    let s = s as u32;
    let class = match structure.kind {
      StructureKind::Object | StructureKind::Trivial => CoreClass::Object(s),
      StructureKind::Grain(_) => CoreClass::Grain(s),
      StructureKind::Percolating | StructureKind::GlobalFlock => CoreClass::Phase(s),
    };
    for &c in &structure.cores {
      classes[c as usize] = class;
    }
  }

  Analysis {
    step: snapshot.step,
    cores,
    graphs,
    bonds,
    orders,
    grains,
    structures,
    classes,
    has_history,
    persistence,
    hierarchy,
  }
}

/// Migawka z prędkościami uśrednionymi po migawkach okna historii (ze sobą); bez historii kopia.
fn window_mean_velocity(snapshot: &Snapshot, history: &History, params: &Params) -> Snapshot {
  let span = (params.window_frames.max(1) as u64 - 1) * params.window_stride;
  let frames: Vec<&crate::snapshot::Frame> = history
    .frames()
    .filter(|f| {
      f.step < snapshot.step && f.step + span >= snapshot.step && f.pos.len() == snapshot.len()
    })
    .collect();
  let mut out = snapshot.clone();
  if frames.is_empty() {
    return out;
  }
  let k = (frames.len() + 1) as f32;
  for (i, &id) in snapshot.id.iter().enumerate() {
    let mut v = snapshot.vel[i];
    for f in &frames {
      let u = f.vel[id as usize];
      v = [v[0] + u[0], v[1] + u[1]];
    }
    out.vel[i] = [v[0] / k, v[1] / k];
  }
  out
}

/// Składowe (co najmniej dwa jądra) grafu na jądrach z `mask` po krawędziach o obu końcach w `mask`.
fn subset_components<'a>(
  n: usize,
  mask: &[bool],
  edges: impl Iterator<Item = &'a Edge>,
) -> Vec<Component> {
  let mut uf = UnionFind::new(n);
  for e in edges {
    if mask[e.a as usize] && mask[e.b as usize] {
      uf.union(e.a as usize, e.b as usize, e.image);
    }
  }
  uf.components()
    .into_iter()
    .filter(|c| c.members.len() >= 2 && mask[c.members[0] as usize])
    .collect()
}

/// Struktura ze składowej: ruch cząstek w rozwiniętej płaszczyźnie (środek jądra przesunięty o jego
/// obraz, cząstka najkrótszym przesunięciem od środka swojego jądra).
fn structure(
  snapshot: &Snapshot,
  index: &[u32],
  cores: &CoreSet,
  torus: Torus,
  params: &Params,
  kind: StructureKind,
  part: Component,
) -> Structure {
  let (mut pos, mut vel) = (Vec::new(), Vec::new());
  for (&c, offset) in part.members.iter().zip(&part.offsets) {
    let core = &cores.cores[c as usize];
    let center: [f64; 2] =
      std::array::from_fn(|k| core.center[k] + f64::from(offset[k]) * torus.size[k]);
    for &id in &core.members {
      let i = index[id as usize] as usize;
      let d = torus.delta(core.center, snapshot.pos_f64(i));
      pos.push([center[0] + d[0], center[1] + d[1]]);
      vel.push(snapshot.vel_f64(i));
    }
  }
  let weight = vec![1.0; pos.len()];
  let mut motion = flocks::motion(&pos, &vel, &weight);
  if !part.winding.is_trivial() {
    // Struktura bez brzegu: rozwinięcie jest określone tylko modulo krata nawinięć, więc wir i
    // prędkość kątowa wokół środka nie mają sensu.
    motion.vortex = 0.0;
    motion.omega = 0.0;
  }
  Structure {
    kind,
    particles: pos.len() as u32,
    motion_kind: flocks::classify(&motion, params),
    motion,
    cores: part.members,
    winding: part.winding,
    offsets: part.offsets,
  }
}

#[cfg(test)]
mod tests;
