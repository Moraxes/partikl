//! Wiązania jąder (plan, 3.3): stała odległość w oknie historii (jak kryterium Lindemanna) i wspólny
//! ruch (boidy). Oceniane są krawędzie grafu Gabriela.
//!
//! Przeszłe położenie jądra to środek jego obecnych członków w danej migawce historii. Migawka się
//! liczy dla jądra tylko wtedy, gdy członkowie byli wtedy razem (RMS od środka najwyżej
//! `2·max(promień, eps)`): jądro młodsze niż okno nie udaje trwałego.

use crate::par::par_map;
use crate::params::Params;
use crate::snapshot::{Frame, History, Snapshot};
use crate::torus::Torus;
use crate::types::{Bond, Core, Edge};

/// Środek i średnia prędkość jądra w jednej migawce.
#[derive(Clone, Copy, Debug)]
struct CoreState {
  center: [f64; 2],
  vel: [f64; 2],
}

/// Stan jądra w migawce historii; `None`, gdy członkowie nie byli razem.
fn state_in_frame(core: &Core, frame: &Frame, torus: Torus, params: &Params) -> Option<CoreState> {
  let points: Vec<[f64; 2]> = core
    .members
    .iter()
    .map(|&id| frame.pos[id as usize].map(f64::from))
    .collect();
  let center = torus.circular_center(&points)?;
  let n = points.len() as f64;
  let spread = (points.iter().map(|&p| torus.dist2(center, p)).sum::<f64>() / n).sqrt();
  if spread > 2.0 * core.radius.max(params.eps) {
    return None;
  }
  let sum = core.members.iter().fold([0.0, 0.0], |acc, &id| {
    let v = frame.vel[id as usize];
    [acc[0] + f64::from(v[0]), acc[1] + f64::from(v[1])]
  });
  Some(CoreState {
    center,
    vel: [sum[0] / n, sum[1] / n],
  })
}

/// Czy dwa jądra o tych prędkościach lecą razem.
fn together(a: [f64; 2], b: [f64; 2], params: &Params) -> bool {
  let mean = 0.5 * (a[0].hypot(a[1]) + b[0].hypot(b[1]));
  mean >= params.comoving_min_speed
    && (a[0] - b[0]).hypot(a[1] - b[1]) < params.comoving_tolerance * mean
}

/// Wiązanie bez oceny w czasie: stała odległość z geometrii, wspólny ruch z chwilowych prędkości.
fn instant_bond(edge: Edge, a: &Core, b: &Core, params: &Params) -> Bond {
  let moving = edge.dist <= params.comoving_range && together(a.vel, b.vel, params);
  Bond {
    edge,
    stability: None,
    comoving: f64::from(moving),
    rigid: edge.dist <= params.edge_range,
    moving,
    forces: None,
  }
}

/// Wiązanie z okna: `states[t]` obu jąder.
fn window_bond(
  edge: Edge,
  a: &[Option<CoreState>],
  b: &[Option<CoreState>],
  torus: Torus,
  params: &Params,
) -> Bond {
  let pairs: Vec<(f64, bool)> = a
    .iter()
    .zip(b)
    .filter_map(|(a, b)| {
      let (a, b) = ((*a)?, (*b)?);
      let d = torus.dist(a.center, b.center);
      Some((
        d,
        d <= params.comoving_range && together(a.vel, b.vel, params),
      ))
    })
    .collect();
  let mut bond = Bond {
    edge,
    ..Bond::default()
  };
  if pairs.len() < params.min_window_frames {
    return bond;
  }
  let n = pairs.len() as f64;
  let mean = pairs.iter().map(|p| p.0).sum::<f64>() / n;
  let var = pairs.iter().map(|p| (p.0 - mean).powi(2)).sum::<f64>() / n;
  let stability = var.sqrt() / mean.max(f64::MIN_POSITIVE);
  bond.stability = Some(stability);
  bond.comoving = pairs.iter().filter(|p| p.1).count() as f64 / n;
  bond.rigid = stability <= params.stability_max && mean <= params.edge_range;
  bond.moving = bond.comoving >= params.comoving_fraction;
  bond
}

/// Wiązania krawędzi `edges` (w tej samej kolejności) i czy użyto historii. Liczą się migawki
/// historii nie późniejsze niż `snapshot`; sama migawka jest dokładana, jeśli historia jej nie ma.
/// Mniej niż `params.min_window_frames` migawek: wiązania „bez historii”.
pub fn evaluate(
  snapshot: &Snapshot,
  history: &History,
  cores: &[Core],
  edges: &[Edge],
  params: &Params,
) -> (Vec<Bond>, bool) {
  let torus = snapshot.torus();
  let mut frames: Vec<&Frame> = history
    .frames()
    .filter(|f| f.step <= snapshot.step && f.pos.len() == snapshot.len())
    .collect();
  let current;
  if frames.last().is_none_or(|f| f.step < snapshot.step) {
    current = Frame::from_snapshot(snapshot);
    frames.push(&current);
  }
  if frames.len() < params.min_window_frames {
    let bonds = edges
      .iter()
      .map(|&e| instant_bond(e, &cores[e.a as usize], &cores[e.b as usize], params))
      .collect();
    return (bonds, false);
  }
  let states: Vec<Vec<Option<CoreState>>> = par_map(cores.len(), |c| {
    frames
      .iter()
      .map(|f| state_in_frame(&cores[c], f, torus, params))
      .collect()
  });
  let bonds = edges
    .iter()
    .map(|&e| {
      window_bond(
        e,
        &states[e.a as usize],
        &states[e.b as usize],
        torus,
        params,
      )
    })
    .collect();
  (bonds, true)
}

#[cfg(test)]
mod tests;
