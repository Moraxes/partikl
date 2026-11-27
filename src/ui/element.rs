//! Elementy podglądu klikane lewym przyciskiem w widoku struktury (plan observability, 5.3):
//! trafienie (jądro > krawędź > cząstka), treść kart i wybrany element.

use bevy::prelude::*;
use partikl_analysis::grid::Grid;
use partikl_analysis::{Analysis, CoreClass, Torus};

use super::graph::{EDGE_WIDTH, GraphMode, NODE_RADIUS_PER_SQRT, edge_pieces};
use super::inspect::{CursorWorld, pick_on_right_click, track_cursor};
use super::view::{StructureView, drive_view};
use crate::observe::{Observation, Observed, Selection};

/// Promień trafienia w pikselach ekranu (plus rozmiar elementu).
pub const HIT_PIXELS: f32 = 6.0;
/// Promień, w którym liczymy sąsiadów cząstki (zasięg oddziaływania).
pub const NEIGHBOUR_RADIUS: f64 = 40.0;
/// Pierścień oddziaływania: krawędź z odległością w nim leży „na pierścieniu”.
pub const RING: (f64, f64) = (20.0, 40.0);

/// Klikalny element: indeks jądra, indeks wiązania w `Analysis::bonds` albo wiersz cząstki
/// w migawce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
  Core(u32),
  Edge(u32),
  Particle(u32),
}

/// Wybrany element (karta otwarta); `None`: brak karty.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked(pub Option<Element>);

pub struct ElementPlugin;

impl Plugin for ElementPlugin {
  fn build(&self, app: &mut App) {
    app.init_resource::<Picked>().add_systems(
      Update,
      (clear_stale, pick_on_left_click)
        .chain()
        .after(drive_view)
        .after(track_cursor)
        .after(pick_on_right_click),
    );
  }
}

/// Promień rysowanego jądra: większy z promienia bezwładności i węzła grafu.
pub fn core_radius(core: &partikl_analysis::Core) -> f32 {
  (core.radius as f32).max(NODE_RADIUS_PER_SQRT * (core.members.len() as f32).sqrt())
}

/// Odległość punktu `p` od odcinka `a`–`b`.
fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
  let ab = b - a;
  let len2 = ab.length_squared();
  let t = if len2 > 0.0 {
    ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
  } else {
    0.0
  };
  (p - (a + ab * t)).length()
}

/// Czy krawędź Gabriela jest rysowana w danym trybie grafu (i więc klikalna).
fn edge_visible(analysis: &Analysis, graph: GraphMode, index: usize) -> bool {
  let bond = &analysis.bonds[index];
  match graph {
    GraphMode::Off => false,
    GraphMode::Bonds => bond.bonded(),
    GraphMode::Skeleton => analysis
      .graphs
      .rng
      .binary_search_by_key(&(bond.edge.a, bond.edge.b), |e| (e.a, e.b))
      .is_ok(),
  }
}

/// Element pod punktem świata `point` (`per_pixel`: rozmiar piksela ekranu w jednostkach świata),
/// z priorytetem jądro > krawędź > cząstka; w każdej grupie najbliższy. Krawędzie tylko, gdy
/// graf je rysuje (`graph`).
pub fn pick_element(
  observation: &Observation,
  graph: GraphMode,
  point: Vec2,
  per_pixel: f32,
) -> Option<Element> {
  let analysis = &observation.analysis;
  let snapshot = &observation.snapshot;
  let torus = Torus::new(snapshot.world);
  let tolerance = HIT_PIXELS * per_pixel;
  let p = [f64::from(point.x), f64::from(point.y)];

  // Jądro: najbliższe, którego okrąg (plus tolerancja) obejmuje punkt.
  let core = analysis
    .cores
    .cores
    .iter()
    .enumerate()
    .filter_map(|(i, core)| {
      let d = torus.dist(p, core.center) as f32;
      (d <= core_radius(core) + tolerance).then_some((d, i))
    })
    .min_by(|a, b| a.0.total_cmp(&b.0));
  if let Some((_, i)) = core {
    return Some(Element::Core(i as u32));
  }

  // Krawędź: najbliższa w zasięgu połowy grubości plus tolerancja.
  let centers: Vec<[f64; 2]> = analysis.cores.cores.iter().map(|c| c.center).collect();
  let edge = (0..analysis.bonds.len())
    .filter(|&i| edge_visible(analysis, graph, i))
    .filter_map(|i| {
      let pieces = edge_pieces(torus, &centers, &analysis.bonds[i].edge);
      let d = pieces
        .iter()
        .map(|&(a, b)| {
          // Punkt względem początku kawałka po najkrótszym przesunięciu na torusie.
          let from = [f64::from(a.x), f64::from(a.y)];
          let rel = torus.delta(from, p);
          segment_distance(Vec2::new(rel[0] as f32, rel[1] as f32), Vec2::ZERO, b - a)
        })
        .fold(f32::INFINITY, f32::min);
      (d <= 0.5 * EDGE_WIDTH + tolerance).then_some((d, i))
    })
    .min_by(|a, b| a.0.total_cmp(&b.0));
  if let Some((_, i)) = edge {
    return Some(Element::Edge(i as u32));
  }

  // Cząstka: najbliższa w promieniu tolerancji.
  let points: Vec<[f64; 2]> = (0..snapshot.len()).map(|i| snapshot.pos_f64(i)).collect();
  let grid = Grid::new(torus, &points, f64::from(tolerance).max(1.0));
  let mut best: Option<(f64, usize)> = None;
  grid.for_each_within(p, f64::from(tolerance), |j, _, d2| {
    if best.is_none_or(|(b, _)| d2 < b) {
      best = Some((d2, j));
    }
  });
  best.map(|(_, j)| Element::Particle(j as u32))
}

/// Punkt zaczepienia karty (świat) i promień elementu (świat): jądro: środek i promień; krawędź:
/// środek dłuższego kawałka i jego połowa długości; cząstka: jej położenie i 0.
pub fn element_anchor(observation: &Observation, element: Element) -> Option<(Vec2, f32)> {
  let analysis = &observation.analysis;
  match element {
    Element::Core(i) => {
      let core = analysis.cores.cores.get(i as usize)?;
      Some((
        Vec2::new(core.center[0] as f32, core.center[1] as f32),
        core_radius(core),
      ))
    }
    Element::Edge(i) => {
      let bond = analysis.bonds.get(i as usize)?;
      let torus = observation.snapshot.torus();
      let centers: Vec<[f64; 2]> = analysis.cores.cores.iter().map(|c| c.center).collect();
      let (a, b) = edge_pieces(torus, &centers, &bond.edge)
        .into_iter()
        .max_by(|x, y| (x.1 - x.0).length().total_cmp(&(y.1 - y.0).length()))?;
      Some(((a + b) * 0.5, (b - a).length() * 0.5))
    }
    Element::Particle(row) => {
      let p = *observation.snapshot.pos.get(row as usize)?;
      Some((Vec2::from(p), 0.0))
    }
  }
}

/// Lewy przycisk w widoku struktury: wybiera element pod kursorem, a w pustym miejscu zamyka kartę.
pub(super) fn pick_on_left_click(
  mouse: Res<ButtonInput<MouseButton>>,
  cursor: Res<CursorWorld>,
  observed: Res<Observed>,
  selection: Res<Selection>,
  graph: Res<GraphMode>,
  view: Option<Res<StructureView>>,
  mut picked: ResMut<Picked>,
) {
  if !mouse.just_pressed(MouseButton::Left)
    || selection.0.is_none()
    || !view.is_some_and(|v| v.active())
  {
    return;
  }
  let (Some(observation), Some((point, per_pixel))) = (&observed.0, cursor.0) else {
    return;
  };
  let found = pick_element(observation, *graph, point, per_pixel);
  if found != picked.0 {
    picked.0 = found;
  }
}

/// Zamyka kartę, gdy zmienia się wybór struktury albo wynik analizy (indeksy elementów
/// przestają znaczyć to samo).
pub(super) fn clear_stale(
  selection: Res<Selection>,
  observed: Res<Observed>,
  mut picked: ResMut<Picked>,
  mut last: Local<Option<u32>>,
) {
  let changed = selection.0 != *last || observed.is_changed();
  *last = selection.0;
  if changed && picked.0.is_some() {
    picked.0 = None;
  }
}

/// Opis klasy jądra.
fn class_label(class: CoreClass) -> String {
  match class {
    CoreClass::Isolated => "isolated".to_string(),
    CoreClass::Object(s) => format!("object (structure #{s})"),
    CoreClass::Grain(s) => format!("grain (structure #{s})"),
    CoreClass::Boundary => "boundary".to_string(),
    CoreClass::Phase(s) => format!("phase (structure #{s})"),
  }
}

/// Udziały gatunków jądra (tylko niezerowe): para (gatunek, ułamek 0..=1).
pub fn composition_shares(composition: &[u32]) -> Vec<(usize, f32)> {
  let total = composition.iter().sum::<u32>().max(1) as f32;
  composition
    .iter()
    .enumerate()
    .filter(|(_, n)| **n > 0)
    .map(|(s, &n)| (s, n as f32 / total))
    .collect()
}

fn stability_text(stability: Option<f64>) -> String {
  stability.map_or("no history".to_string(), |s| format!("{s:.3}"))
}

/// Karta jądra.
pub fn core_text(observation: &Observation, index: u32) -> String {
  let analysis = &observation.analysis;
  let Some(core) = analysis.cores.cores.get(index as usize) else {
    return String::new();
  };
  let order = analysis.orders.get(index as usize);
  let species: Vec<String> = composition_shares(&core.composition)
    .iter()
    .map(|(s, share)| format!("{s}: {:.0}%", 100.0 * share))
    .collect();
  let pattern = order
    .and_then(|o| o.pattern.as_ref().map(|p| (p.n, o.psi_polar(p.n).0)))
    .map_or("no pattern".to_string(), |(n, psi)| {
      format!("best n {n}  |psi{n}| {psi:.2}")
    });
  let speed = core.vel[0].hypot(core.vel[1]);
  // Stabilność wiązań z sąsiadami: średnia σ_d/⟨d⟩ po incydentnych wiązaniach z historią.
  let stabilities: Vec<f64> = analysis
    .bonds
    .iter()
    .filter(|b| b.edge.a == index || b.edge.b == index)
    .filter_map(|b| b.stability)
    .collect();
  let stability = if stabilities.is_empty() {
    "no history".to_string()
  } else {
    format!(
      "{:.3} ({} bonds)",
      stabilities.iter().sum::<f64>() / stabilities.len() as f64,
      stabilities.len()
    )
  };
  // Poziom hierarchii gęstości: promienie, przy których skupisko istnieje jako osobne.
  let level = analysis
    .hierarchy
    .as_ref()
    .and_then(|tree| {
      let cluster = tree
        .clusters
        .get(*tree.core_cluster.get(index as usize)? as usize)?;
      Some(format!(
        "\ndensity level eps {:.1}..{:.1}",
        tree.eps[cluster.birth], tree.eps[cluster.death]
      ))
    })
    .unwrap_or_default();
  format!(
    "core #{index}\nparticles {}\nspecies {}\nradius {:.1}  |v| {speed:.1}\nneighbours {}\n{pattern}\nclass {}\nbond stability {stability}{level}",
    core.members.len(),
    species.join("  "),
    core.radius,
    order.map_or(0, |o| o.neighbours),
    analysis
      .classes
      .get(index as usize)
      .map_or(String::new(), |c| class_label(*c)),
  )
}

/// Karta krawędzi (wiązania o indeksie `index` w `Analysis::bonds`).
pub fn bond_text(observation: &Observation, index: u32) -> String {
  let Some(bond) = observation.analysis.bonds.get(index as usize) else {
    return String::new();
  };
  let kind = match (bond.rigid, bond.moving) {
    (true, true) => "rigid and moving",
    (true, false) => "rigid",
    (false, true) => "moving",
    (false, false) => "none",
  };
  let d = bond.edge.dist;
  let ring = if (RING.0..=RING.1).contains(&d) {
    "in ring 20-40"
  } else {
    "outside ring 20-40"
  };
  format!(
    "bond #{} - #{}\ndistance {d:.1}  ({ring})\ntype {kind}\nsigma_d/<d> {}\ncomoving {:.0}%",
    bond.edge.a,
    bond.edge.b,
    stability_text(bond.stability),
    100.0 * bond.comoving,
  )
}

/// Karta cząstki (wiersz `row` migawki).
pub fn particle_text(observation: &Observation, row: u32) -> String {
  let snapshot = &observation.snapshot;
  let i = row as usize;
  if i >= snapshot.len() {
    return String::new();
  }
  let id = snapshot.id[i];
  let core = observation
    .analysis
    .cores
    .labels
    .get(id as usize)
    .copied()
    .filter(|&c| c != partikl_analysis::NONE)
    .map_or("none (gas)".to_string(), |c| format!("#{c}"));
  let v = snapshot.vel_f64(i);
  let points: Vec<[f64; 2]> = (0..snapshot.len()).map(|j| snapshot.pos_f64(j)).collect();
  let grid = Grid::new(snapshot.torus(), &points, NEIGHBOUR_RADIUS);
  let mut neighbours = 0;
  grid.for_each_within(points[i], NEIGHBOUR_RADIUS, |_, _, _| neighbours += 1);
  format!(
    "particle {id}\nspecies {}\n|v| {:.1}\ncore {core}\nneighbours in {NEIGHBOUR_RADIUS:.0}: {}",
    snapshot.species[i],
    v[0].hypot(v[1]),
    neighbours - 1,
  )
}

/// Treść karty elementu.
pub fn element_text(observation: &Observation, element: Element) -> String {
  match element {
    Element::Core(i) => core_text(observation, i),
    Element::Edge(i) => bond_text(observation, i),
    Element::Particle(i) => particle_text(observation, i),
  }
}

#[cfg(test)]
mod tests;
