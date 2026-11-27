//! Ruch zbiorowy: porządek polarny, nematyczny i wirowy, stada i domeny kierunku (plan, 3.9).

use crate::params::Params;
use crate::torus::Torus;
use crate::types::{Bond, Core, Edge};
use crate::union_find::Component;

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
pub fn motion(pos: &[[f64; 2]], vel: &[[f64; 2]], weight: &[f64]) -> Motion {
  let _ = (pos, vel, weight);
  todo!("etap 2")
}

pub fn classify(motion: &Motion, params: &Params) -> MotionKind {
  let _ = (motion, params);
  todo!("etap 2")
}

/// Stada: spójne składowe wiązań ruchowych, co najmniej dwa jądra.
pub fn flocks(cores: usize, bonds: &[Bond]) -> Vec<Component> {
  let _ = (cores, bonds);
  todo!("etap 2")
}

/// Domeny kierunku jak ziarna, tylko z ψ₁ prędkości: krawędź łączy jądra o kierunkach prędkości
/// różniących się najwyżej o `params.orientation_tolerance`, przy |v| od `comoving_min_speed`.
pub fn velocity_domains(
  cores: &[Core],
  edges: &[Edge],
  torus: Torus,
  params: &Params,
) -> Vec<Component> {
  let _ = (cores, edges, torus, params);
  todo!("etap 2")
}
