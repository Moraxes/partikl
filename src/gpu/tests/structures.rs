//! Struktury w prawdziwej symulacji (headless GPU) przez bibliotekę `partikl-analysis`: jądra,
//! wiązania z historii, fazy i obiekty. Na razie przegląd (stdout); pomiar z deskryptorami to etap 3
//! planu `docs/observability/plan.md`.
//!
//! Zmienne jak w `macro_stats` (`MACRO_RUNS`, `MACRO_OPTIONS`, `MACRO_PARAMS`), `STRUCT_STEPS`
//! (domyślnie 3000, krok ostatniej migawki).
//! `gate-run --resource cargo --resource gpu -- cargo test --release --quiet inspect_structures -- --ignored --nocapture`

use super::macro_stats::{MS_N, MS_WORLD, env_setup, matrices, selected};
use super::*;
use crate::observe;
use partikl_analysis::{Frame, History, Params, analyze};

/// Przebieg do kroku `last` z historią migawek w oknie przed nim; zwraca stan końcowy i historię.
pub(super) fn run_with_history(
  harness: &mut Harness,
  types: usize,
  last: u64,
  params: &Params,
) -> (partikl_analysis::Snapshot, History) {
  let span = (params.window_frames as u64 - 1) * params.window_stride;
  let mut history = History::new(params.window_frames);
  let mut step = last - span;
  let mut state = harness.run(step);
  loop {
    let snapshot = observe::snapshot(&state, MS_WORLD, types, step);
    history.push(Frame::from_snapshot(&snapshot));
    if step == last {
      return (snapshot, history);
    }
    state = harness.run(params.window_stride);
    step += params.window_stride;
  }
}

#[test]
#[ignore = "przegląd: uruchamiany ręcznie"]
fn inspect_structures() {
  let last: u64 = std::env::var("STRUCT_STEPS").map_or(3000, |s| s.parse().unwrap());
  let params = Params::default();
  for (k, (name, types, spec)) in matrices().into_iter().enumerate() {
    if !selected(&name) {
      continue;
    }
    let (options, spec) = env_setup(spec);
    let mut rng = StdRng::seed_from_u64(1000 + k as u64);
    let particles = initial_particles(MS_N, types, MS_WORLD, &mut rng);
    let Some(mut harness) = Harness::new(options, spec, particles, MS_WORLD) else {
      return;
    };
    let (snapshot, history) = run_with_history(&mut harness, types, last, &params);
    let started = std::time::Instant::now();
    let a = analyze(&snapshot, &history, &params);
    let elapsed = started.elapsed();
    let in_cores: usize = a.cores.cores.iter().map(|c| c.members.len()).sum();
    let mut sizes: Vec<usize> = a.cores.cores.iter().map(|c| c.members.len()).collect();
    sizes.sort_unstable();
    let median = sizes.get(sizes.len() / 2).copied().unwrap_or(0);
    let rigid = a.bonds.iter().filter(|b| b.rigid).count();
    let moving = a.bonds.iter().filter(|b| b.moving).count();
    println!(
      "{name}: {:.0?}, jąder {} (w jądrach {:.0}%, mediana {median}, max {}), krawędzi Gabriela {}, \
       sztywnych {rigid}, ruchowych {moving}, ziaren {}",
      elapsed,
      a.cores.cores.len(),
      100.0 * in_cores as f64 / MS_N as f64,
      sizes.last().copied().unwrap_or(0),
      a.bonds.len(),
      a.grains.grains.len(),
    );
    for kind in ["Object", "Grain", "Percolating", "GlobalFlock"] {
      let of: Vec<_> = a
        .structures
        .iter()
        .filter(|s| format!("{:?}", s.kind).starts_with(kind))
        .collect();
      if of.is_empty() {
        continue;
      }
      let particles: u32 = of.iter().map(|s| s.particles).sum();
      let big = of[0];
      println!(
        "  {kind}: {} (cząstek {:.0}%), największa: {} jąder, {} cząstek, {:?}, ruch {:?} \
         (polar {:.2}, wir {:.2}, |v| {:.1})",
        of.len(),
        100.0 * f64::from(particles) / MS_N as f64,
        big.cores.len(),
        big.particles,
        big.winding.basis(),
        big.motion_kind,
        big.motion.polar,
        big.motion.vortex,
        big.motion.mean_speed,
      );
    }
  }
}
