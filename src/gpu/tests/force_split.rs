//! Rozkład sił na jądra (plan `docs/observability/plan.md`, 3.6): ile do przyspieszenia jądra A
//! wnosi każde sąsiednie jądro B, osobno dla typów oddziaływania. Rozszerzenie lustra z
//! `force_scales` w dwóch przejściach: najpierw mianowniki cząstki (`Σh + 2`, nasycenie separacji,
//! liczba sąsiadów stada), potem wkład każdego sąsiada. Wkłady sumują się do siły z lustra, a lustro
//! sprawdza się względem GPU (`check_mirror`).
//!
//! Lustro liczy po wszystkich sąsiadach, więc w gęstych jądrach (gdzie GPU próbkuje) daje wartość
//! oczekiwaną, nie chwilową. Rozsuwanie nakładających się to poprawka prędkości, nie siła: pominięte.

use std::collections::HashMap;

use super::default_rules::quantize_f16;
use super::force_scales::{V, add, check_mirror, forces, norm, scale};
use super::macro_stats::{Grid, MS_N, MS_WORLD, matrices, par_rows};
use super::*;
use partikl_analysis::{Analysis, EdgeForces, ForceByType};

fn sum(a: ForceByType, b: ForceByType) -> ForceByType {
  let add2 = |x: [f64; 2], y: [f64; 2]| [x[0] + y[0], x[1] + y[1]];
  ForceByType {
    matrix: add2(a.matrix, b.matrix),
    cohesion: add2(a.cohesion, b.cohesion),
    alignment: add2(a.alignment, b.alignment),
    separation: add2(a.separation, b.separation),
  }
}

fn arr(v: V) -> [f64; 2] {
  [v.0, v.1]
}

/// Wkład każdego sąsiada `j` w siłę cząstki `i`: `f(j, wkład)`. Suma wkładów to siła z lustra
/// (`forces`) bez poprawki rozsuwania.
pub(super) fn particle_terms(
  spec: &ParticleSpec,
  particles: &[GpuParticle],
  grid: &Grid,
  i: usize,
  mut f: impl FnMut(usize, ForceByType),
) {
  let u = &spec.params;
  let me = &particles[i];
  let vel = (me.vel[0] as f64, me.vel[1] as f64);
  let h_of = |d: f64| (1.0 - ((d - u.kernel_middle as f64) / u.kernel_width as f64).abs()).max(0.0);
  let sep_r = u.separation_radius as f64;
  let vision = u.vision_radius as f64;
  // Przejście 1: mianowniki.
  let (mut kernel_w, mut n_sep, mut n_flock) = (0.0, 0.0, 0.0);
  grid.for_neighbours(particles, i, |j, _, _, d| {
    kernel_w += h_of(d);
    n_sep += f64::from(d < sep_r);
    n_flock += f64::from(particles[j].species == me.species && d < vision);
  });
  let att_k = u.attraction_scale as f64 / (kernel_w + 2.0);
  let sep_k = u.separation_stiffness as f64 / (1.0 + n_sep / u.separation_saturation as f64);
  // Przejście 2: wkłady.
  grid.for_neighbours(particles, i, |j, dx, dy, d| {
    let other = &particles[j];
    let dir = (dx / d, dy / d);
    let coeff = spec.interactions[other.species as usize].force_coeffs[me.species as usize] as f64;
    let mut term = ForceByType {
      matrix: arr(scale(att_k * coeff * h_of(d), dir)),
      ..ForceByType::default()
    };
    if d < sep_r {
      term.separation = arr(scale(sep_k * (d - sep_r), dir));
    }
    if other.species == me.species && d < vision {
      let ov = (
        quantize_f16(other.vel[0].clamp(-65504.0, 65504.0)),
        quantize_f16(other.vel[1].clamp(-65504.0, 65504.0)),
      );
      term.alignment = arr(scale(
        u.alignment_rate as f64 / n_flock,
        add(ov, scale(-1.0, vel)),
      ));
      term.cohesion = arr(scale(u.cohesion_stiffness as f64 / n_flock, (dx, dy)));
    }
    f(j, term);
  });
}

/// Siły między jądrami: `(A, B) → Σ` wkładów cząstek jądra B w siły cząstek jądra A (siła całkowita
/// na A, masa 1 na cząstkę; przyspieszenie jądra to to podzielone przez liczbę członków). Klucz
/// `B = NONE` zbiera wkład gazu, `B = A` wewnętrzny.
pub(super) fn core_forces(
  spec: &ParticleSpec,
  state: &[GpuParticle],
  grid: &Grid,
  analysis: &Analysis,
) -> HashMap<(u32, u32), ForceByType> {
  // `state` jest po id (`Harness::run`), więc indeks cząstki to jej id.
  let labels = &analysis.cores.labels;
  let cores: Vec<usize> = (0..analysis.cores.cores.len()).collect();
  let rows = par_rows(&cores, |a| {
    let mut out: HashMap<u32, ForceByType> = HashMap::new();
    for &id in &analysis.cores.cores[a].members {
      particle_terms(spec, state, grid, id as usize, |j, term| {
        let entry = out.entry(labels[j]).or_default();
        *entry = sum(*entry, term);
      });
    }
    out.into_iter().collect::<Vec<_>>()
  });
  let mut all = HashMap::new();
  for (a, row) in rows.into_iter().enumerate() {
    for (b, f) in row {
      all.insert((a as u32, b), f);
    }
  }
  all
}

/// Wpisuje rozkład sił do wiązań analizy (`Bond::forces`).
pub(super) fn attach_forces(
  spec: &ParticleSpec,
  state: &[GpuParticle],
  grid: &Grid,
  analysis: &mut Analysis,
) {
  let split = core_forces(spec, state, grid, analysis);
  for bond in &mut analysis.bonds {
    let (a, b) = (bond.edge.a, bond.edge.b);
    bond.forces = Some(EdgeForces {
      on_a: split.get(&(a, b)).copied().unwrap_or_default(),
      on_b: split.get(&(b, a)).copied().unwrap_or_default(),
    });
  }
}

/// Wkłady sumują się do siły z lustra (dla cząstek i dla jąder), a lustro zgadza się z GPU.
#[test]
#[ignore = "GPU, kilka sekund: uruchamiany ręcznie"]
fn force_split_sums_to_the_mirror() {
  let (name, types, spec) = matrices().swap_remove(2);
  let mut rng = StdRng::seed_from_u64(5);
  let particles = initial_particles(MS_N, types, MS_WORLD, &mut rng);
  let Some(mut harness) = Harness::new(SimOptions::default(), spec.clone(), particles, MS_WORLD)
  else {
    return;
  };
  let state = harness.run(1500);
  let grid = Grid::new(&state);
  check_mirror(&mut harness, &spec, &state, &mut rng, &name);
  // Cząstki: suma wkładów = siła z lustra.
  for i in (0..MS_N).step_by(97) {
    let mut total = ForceByType::default();
    particle_terms(&spec, &state, &grid, i, |_, t| total = sum(total, t));
    let f = forces(&spec, &state, &grid, i);
    let got = add(
      add(
        (total.matrix[0], total.matrix[1]),
        (total.separation[0], total.separation[1]),
      ),
      add(
        (total.alignment[0], total.alignment[1]),
        (total.cohesion[0], total.cohesion[1]),
      ),
    );
    let err = norm(add(got, scale(-1.0, f.total)));
    assert!(
      err <= 1e-6 * (1.0 + norm(f.total)),
      "cząstka {i}: {got:?} vs {:?}",
      f.total
    );
  }
  // Jądra: suma po wszystkich źródłach (jądra, gaz, własne) = suma sił członków.
  let snapshot = crate::observe::snapshot(&state, MS_WORLD, types, 1500);
  let params = partikl_analysis::Params::default();
  let mut analysis =
    partikl_analysis::analyze(&snapshot, &partikl_analysis::History::new(0), &params);
  let split = core_forces(&spec, &state, &grid, &analysis);
  for (a, core) in analysis.cores.cores.iter().enumerate().step_by(7) {
    let mut want = (0.0, 0.0);
    for &id in &core.members {
      let f = forces(&spec, &state, &grid, id as usize);
      want = add(
        want,
        add(
          add(f.attraction, f.separation),
          add(f.alignment, f.cohesion),
        ),
      );
    }
    let got = split
      .iter()
      .filter(|((x, _), _)| *x == a as u32)
      .fold((0.0, 0.0), |acc, (_, t)| {
        let s = *t;
        add(
          acc,
          add(
            add(
              (s.matrix[0], s.matrix[1]),
              (s.separation[0], s.separation[1]),
            ),
            add(
              (s.alignment[0], s.alignment[1]),
              (s.cohesion[0], s.cohesion[1]),
            ),
          ),
        )
      });
    let err = norm(add(got, scale(-1.0, want)));
    assert!(
      err <= 1e-6 * (1.0 + norm(want)),
      "jądro {a}: {got:?} vs {want:?}"
    );
  }
  attach_forces(&spec, &state, &grid, &mut analysis);
  assert!(analysis.bonds.iter().all(|b| b.forces.is_some()));
  eprintln!(
    "{name}: rozkład sił zgodny ({} wiązań)",
    analysis.bonds.len()
  );
}
