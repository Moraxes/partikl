//! Wiązania jąder (plan, 3.3): stała odległość w oknie historii (jak kryterium Lindemanna) i wspólny
//! ruch (boidy). Oceniane są krawędzie grafu Gabriela.
//!
//! Przeszłe położenie jądra to środek jego obecnych członków w danej migawce historii, odporny na
//! pojedynczych przybyszów (cząstki gazu, które dopiero co wpadły do jądra): mediana przesunięć na
//! każdej osi, potem średnia członków bliższych niż `2·max(promień, eps)`. Migawka się liczy dla
//! jądra tylko wtedy, gdy blisko była większość członków: jądro młodsze niż okno nie udaje
//! trwałego.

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

/// Stan jądra w migawce historii; `None`, gdy większość członków nie była razem.
fn state_in_frame(core: &Core, frame: &Frame, torus: Torus, params: &Params) -> Option<CoreState> {
  let first = frame.pos[*core.members.first()? as usize].map(f64::from);
  // Przesunięcia od pierwszego członka: zwarta większość ma je spójne, nawet gdy pierwszy jest
  // przybyszem.
  let deltas: Vec<[f64; 2]> = core
    .members
    .iter()
    .map(|&id| torus.delta(first, frame.pos[id as usize].map(f64::from)))
    .collect();
  let median: [f64; 2] = std::array::from_fn(|k| {
    let mut axis: Vec<f64> = deltas.iter().map(|d| d[k]).collect();
    let mid = axis.len() / 2;
    *axis.select_nth_unstable_by(mid, f64::total_cmp).1
  });
  let reach = 2.0 * core.radius.max(params.eps);
  let (mut sum, mut vel, mut kept) = ([0.0; 2], [0.0; 2], 0usize);
  for (&id, d) in core.members.iter().zip(&deltas) {
    if (d[0] - median[0]).hypot(d[1] - median[1]) <= reach {
      let v = frame.vel[id as usize];
      for k in 0..2 {
        sum[k] += d[k];
        vel[k] += f64::from(v[k]);
      }
      kept += 1;
    }
  }
  if 2 * kept <= core.members.len() {
    return None;
  }
  let n = kept as f64;
  Some(CoreState {
    center: torus.wrap([first[0] + sum[0] / n, first[1] + sum[1] / n]),
    vel: [vel[0] / n, vel[1] / n],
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
    rigid: edge.dist <= params.instant_rigid_max,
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

/// Wynik oceny wiązań.
#[derive(Clone, Debug, Default)]
pub struct Evaluation {
  /// Po jednym na krawędź, w kolejności krawędzi.
  pub bonds: Vec<Bond>,
  /// Czy użyto historii (inaczej wiązania „bez historii”).
  pub has_history: bool,
  /// Po jednym na jądro (tylko z historią): udział migawek okna, w których większość obecnych
  /// członków jądra była razem (trwałość jądra jako zbioru cząstek).
  pub persistence: Option<Vec<f64>>,
}

/// Wiązania krawędzi `edges` (w tej samej kolejności) i czy użyto historii. Liczą się migawki
/// historii z okna `(window_frames − 1)·window_stride` kroków przed `snapshot` (włącznie); sama
/// migawka jest dokładana, jeśli historia jej nie ma. Mniej niż `params.min_window_frames` migawek:
/// wiązania „bez historii”.
pub fn evaluate(
  snapshot: &Snapshot,
  history: &History,
  cores: &[Core],
  edges: &[Edge],
  params: &Params,
) -> (Vec<Bond>, bool) {
  let e = evaluate_all(snapshot, history, cores, edges, params);
  (e.bonds, e.has_history)
}

/// Jak `evaluate`, razem z trwałością jąder.
pub fn evaluate_all(
  snapshot: &Snapshot,
  history: &History,
  cores: &[Core],
  edges: &[Edge],
  params: &Params,
) -> Evaluation {
  let torus = snapshot.torus();
  let span = (params.window_frames.max(1) as u64 - 1) * params.window_stride;
  let mut frames: Vec<&Frame> = history
    .frames()
    .filter(|f| {
      f.step <= snapshot.step && f.step + span >= snapshot.step && f.pos.len() == snapshot.len()
    })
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
    return Evaluation {
      bonds,
      has_history: false,
      persistence: None,
    };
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
  let persistence = states
    .iter()
    .map(|s| s.iter().filter(|x| x.is_some()).count() as f64 / frames.len() as f64)
    .collect();
  Evaluation {
    bonds,
    has_history: true,
    persistence: Some(persistence),
  }
}

#[cfg(test)]
mod tests;
