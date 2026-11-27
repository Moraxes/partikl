//! Ruch zbiorowy: porządek polarny, nematyczny i wirowy, stada i domeny kierunku (plan, 3.9).

use crate::params::Params;
use crate::torus::Torus;
use crate::types::{Bond, Core, Edge};
use crate::union_find::{Component, components};

/// Porządek ruchu zbioru cząstek (albo jąder).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
  /// |Σv| / Σ|v|.
  pub polar: f64,
  /// |⟨e^{2iθ}⟩|, θ to kierunek prędkości (ważony |v|).
  pub nematic: f64,
  /// |Σ(r − r_c) × v| / Σ|r − r_c|·|v|; prędkości względem średniej.
  pub vortex: f64,
  /// Średnia |v| (j/s).
  pub mean_speed: f64,
  /// Średnia prędkość (j/s).
  pub mean_vel: [f64; 2],
  /// Prędkość kątowa bryły sztywnej wokół środka (rad/s, dodatnia przeciwnie do zegara).
  pub omega: f64,
}

/// Rodzaj ruchu (stany Couzina).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MotionKind {
  /// Średnia |v| poniżej `params.comoving_min_speed`.
  #[default]
  Static,
  /// Ruch nieuporządkowany.
  Swarm,
  /// Krążenie wokół wspólnego środka.
  Vortex,
  /// Wszyscy w jedną stronę.
  Polar,
  /// W obie strony wzdłuż jednej osi.
  Nematic,
}

/// Porządek ruchu punktów w rozwiniętej płaszczyźnie (`pos` już bez zawinięć, np. przez
/// `Component::offsets`); `weight` to liczba cząstek za punktem (1 dla cząstek).
///
/// Środek r_c to średnia ważona położeń. Wir liczony jest z prędkości względem średniej, więc
/// stado lecące prosto nie daje wiru; `omega` to dopasowanie bryły sztywnej do tych prędkości:
/// Σw·(r×v_rel) / Σw·|r|². Puste wejście, zerowe prędkości i jeden punkt dają zera (bez NaN).
pub fn motion(pos: &[[f64; 2]], vel: &[[f64; 2]], weight: &[f64]) -> Motion {
  assert!(pos.len() == vel.len() && pos.len() == weight.len());
  let total: f64 = weight.iter().sum();
  if pos.is_empty() || total <= 0.0 {
    return Motion::default();
  }
  let (mut sum_v, mut sum_speed, mut sum_r) = ([0.0; 2], 0.0, [0.0; 2]);
  let mut nematic = [0.0; 2];
  for ((p, v), &w) in pos.iter().zip(vel).zip(weight) {
    let speed = v[0].hypot(v[1]);
    sum_v = [sum_v[0] + w * v[0], sum_v[1] + w * v[1]];
    sum_r = [sum_r[0] + w * p[0], sum_r[1] + w * p[1]];
    sum_speed += w * speed;
    if speed > 0.0 {
      // |v|·e^{2iθ} = ((vx² − vy²), 2·vx·vy) / |v|.
      nematic[0] += w * (v[0] * v[0] - v[1] * v[1]) / speed;
      nematic[1] += w * 2.0 * v[0] * v[1] / speed;
    }
  }
  let mean_vel = [sum_v[0] / total, sum_v[1] / total];
  let center = [sum_r[0] / total, sum_r[1] / total];
  let (mut cross, mut norm, mut inertia) = (0.0, 0.0, 0.0);
  for ((p, v), &w) in pos.iter().zip(vel).zip(weight) {
    let r = [p[0] - center[0], p[1] - center[1]];
    let u = [v[0] - mean_vel[0], v[1] - mean_vel[1]];
    cross += w * (r[0] * u[1] - r[1] * u[0]);
    norm += w * r[0].hypot(r[1]) * u[0].hypot(u[1]);
    inertia += w * (r[0] * r[0] + r[1] * r[1]);
  }
  let ratio = |num: f64, den: f64| if den > 0.0 { num / den } else { 0.0 };
  Motion {
    polar: ratio(sum_v[0].hypot(sum_v[1]), sum_speed),
    nematic: ratio(nematic[0].hypot(nematic[1]), sum_speed),
    vortex: ratio(cross.abs(), norm),
    mean_speed: sum_speed / total,
    mean_vel,
    omega: ratio(cross, inertia),
  }
}

/// Rodzaj ruchu. Kolejność sprawdzania (pierwszy spełniony wygrywa):
/// 1. `Static`: średnia |v| poniżej `comoving_min_speed`;
/// 2. `Vortex`: `vortex` co najmniej `vortex_min`;
/// 3. `Polar`: `polar` co najmniej `polar_min`;
/// 4. `Nematic`: `nematic` co najmniej `polar_min` (polarny jest wtedy niski);
/// 5. `Swarm`: reszta.
///
/// Wir przed polarnym jest bezpieczny, bo wir liczy prędkości względem średniej: czyste stado
/// leci prosto i ma wir bliski zeru.
pub fn classify(motion: &Motion, params: &Params) -> MotionKind {
  if motion.mean_speed < params.comoving_min_speed {
    MotionKind::Static
  } else if motion.vortex >= params.vortex_min {
    MotionKind::Vortex
  } else if motion.polar >= params.polar_min {
    MotionKind::Polar
  } else if motion.nematic >= params.polar_min {
    MotionKind::Nematic
  } else {
    MotionKind::Swarm
  }
}

/// Stada: spójne składowe wiązań ruchowych, co najmniej dwa jądra.
pub fn flocks(cores: usize, bonds: &[Bond]) -> Vec<Component> {
  let edges = bonds
    .iter()
    .filter(|b| b.moving)
    .map(|b| (b.edge.a, b.edge.b, b.edge.image));
  let mut all = components(cores, edges);
  all.retain(|c| c.members.len() >= 2);
  all
}

/// Domeny kierunku jak ziarna, tylko z ψ₁ prędkości: krawędź łączy jądra o kierunkach prędkości
/// różniących się najwyżej o `params.orientation_tolerance`, przy |v| od `comoving_min_speed`.
/// Co najmniej dwa jądra; jądra wolniejsze od progu nie należą do żadnej domeny.
pub fn velocity_domains(
  cores: &[Core],
  edges: &[Edge],
  _torus: Torus,
  params: &Params,
) -> Vec<Component> {
  let fast = |c: &Core| c.vel[0].hypot(c.vel[1]) >= params.comoving_min_speed;
  let angle = |c: &Core| c.vel[1].atan2(c.vel[0]);
  let linked = edges.iter().filter(|e| {
    let (a, b) = (&cores[e.a as usize], &cores[e.b as usize]);
    if !fast(a) || !fast(b) {
      return false;
    }
    // Różnica kątów zawinięta do [-π, π].
    let d = (angle(a) - angle(b)).rem_euclid(std::f64::consts::TAU);
    d.min(std::f64::consts::TAU - d) <= params.orientation_tolerance
  });
  let mut all = components(cores.len(), linked.map(|e| (e.a, e.b, e.image)));
  all.retain(|c| c.members.len() >= 2);
  all
}

#[cfg(test)]
mod tests;
