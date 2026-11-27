//! Struktury w prawdziwej symulacji (headless GPU) przez bibliotekę `partikl-analysis`: jądra,
//! wiązania z historii, fazy i obiekty (plan `docs/observability/plan.md`, etap 3).
//!
//! - `inspect_structures`: przegląd na stdout.
//! - `measure_structures`: pomiar do `.artifacts/<STRUCT_OUT>` (domyślnie `structures/run`):
//!   `objects.csv`, `phases.csv`, `summary.csv`. Analizy w krokach `STRUCT_STEPS − 1000`, `− 500`
//!   i `STRUCT_STEPS` (każda z historią w oknie przed nią); skłonność i różnorodność z ostatniej,
//!   trwałość przez wszystkie trzy. `STRUCT_SEEDS` liczba ziaren cząstek na macierz (1).
//! - Warianty do testów hipotez: `STRUCT_N_SCALE` mnożnik liczby cząstek (1), `STRUCT_WORLD_X`,
//!   `STRUCT_WORLD_Y` mnożniki boków świata (1), `STRUCT_NO_SAMPLING=1` bez próbkowania sąsiadów.
//! - Wrażliwość na progi analizy: `STRUCT_ANALYSIS=eps=7.5,min_pts=12,…` (pola `Params`: eps,
//!   min_pts, edge_range, window_stride, stability_max, instant_rigid_max, comoving_tolerance,
//!   psi_min, orientation_deg, velocity_tau, min_pts_background, hierarchy (0/1), hierarchy_eps_max,
//!   hierarchy_levels, hierarchy_min_cluster, hierarchy_membership,
//!   hierarchy_contrast, trivial_min_particles, trivial_persistence).
//!
//! Zmienne jak w `macro_stats` (`MACRO_RUNS`, `MACRO_OPTIONS`, `MACRO_PARAMS`), `STRUCT_STEPS`
//! (domyślnie 3000 w przeglądzie, 4000 w pomiarze).
//! `gate-run --resource cargo --resource gpu -- cargo test --release --quiet measure_structures -- --ignored --nocapture`

use std::fmt::Write as _;

use super::macro_stats::{MS_N, artifacts_dir, env_setup, matrices, selected};
use super::*;
use crate::observe;
use partikl_analysis::descriptors::{describe_phases, describe_structures};
use partikl_analysis::diversity::{morphotype_hill, persistent, propensity, vendi};
use partikl_analysis::{Analysis, Frame, History, Params, Snapshot, analyze};

/// Świat pomiarów struktur: ekran laptopa w punktach logicznych, jak w aplikacji (decyzja
/// z 2026-11-27: progi analizy kalibrujemy przy gęstości z aplikacji, nie przy 3840×2160 z
/// `macro_stats`).
pub(super) const APP_WORLD: Vec2 = Vec2::new(1512.0, 982.0);

/// Przebieg od kroku `now` do `last` z historią migawek w oknie przed `last`; zwraca stan końcowy
/// (ostatni zwrócony stan to `last`) i historię.
pub(super) fn run_with_history(
  harness: &mut Harness,
  types: usize,
  world: Vec2,
  now: u64,
  last: u64,
  params: &Params,
) -> (Snapshot, History) {
  let span = (params.window_frames as u64 - 1) * params.window_stride;
  let mut history = History::new(params.window_frames);
  let mut step = last - span;
  assert!(step > now, "okno historii przed bieżącym krokiem");
  let mut state = harness.run(step - now);
  loop {
    let snapshot = observe::snapshot(&state, world, types, step);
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
    let particles = initial_particles(MS_N, types, APP_WORLD, &mut rng);
    let Some(mut harness) = Harness::new(options, spec, particles, APP_WORLD) else {
      return;
    };
    let (snapshot, history) = run_with_history(&mut harness, types, APP_WORLD, 0, last, &params);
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

/// Liczba cząstek, świat i próbkowanie pomiaru (zmienne `STRUCT_*`).
pub(super) struct Variant {
  pub n: usize,
  pub world: Vec2,
  pub no_sampling: bool,
}

impl Variant {
  pub(super) fn from_env() -> Self {
    let f = |name: &str| std::env::var(name).map_or(1.0, |s| s.parse::<f32>().unwrap());
    Variant {
      n: (MS_N as f32 * f("STRUCT_N_SCALE")).round() as usize,
      world: APP_WORLD * Vec2::new(f("STRUCT_WORLD_X"), f("STRUCT_WORLD_Y")),
      no_sampling: std::env::var("STRUCT_NO_SAMPLING").is_ok_and(|s| s == "1"),
    }
  }

  pub(super) fn harness(
    &self,
    options: SimOptions,
    spec: ParticleSpec,
    types: usize,
    rng: &mut StdRng,
  ) -> Option<Harness> {
    let particles = initial_particles(self.n, types, self.world, rng);
    let mut harness = Harness::new(options, spec, particles, self.world)?;
    if self.no_sampling {
      harness.set_max_candidates(u32::MAX / 2);
    }
    Some(harness)
  }
}

/// Progi analizy z `STRUCT_ANALYSIS` (nadpisania domyślnych).
pub(super) fn analysis_params() -> Params {
  let mut p = Params::default();
  for pair in super::macro_stats::env_list("STRUCT_ANALYSIS") {
    let (name, value) = pair
      .split_once('=')
      .expect("STRUCT_ANALYSIS: nazwa=wartość");
    let x: f64 = value.parse().expect("STRUCT_ANALYSIS: liczba");
    match name {
      "eps" => p.eps = x,
      "min_pts" => p.min_pts = x as usize,
      "edge_range" => p.edge_range = x,
      "window_stride" => p.window_stride = x as u64,
      "stability_max" => p.stability_max = x,
      "instant_rigid_max" => p.instant_rigid_max = x,
      "comoving_tolerance" => p.comoving_tolerance = x,
      "psi_min" => p.psi_min = x,
      "orientation_deg" => p.orientation_tolerance = x.to_radians(),
      "velocity_tau" => p.velocity_tau = x,
      "min_pts_background" => p.min_pts_background = x,
      "hierarchy" => p.hierarchy = x != 0.0,
      "hierarchy_eps_max" => p.hierarchy_eps_max = x,
      "hierarchy_levels" => p.hierarchy_levels = x as usize,
      "hierarchy_min_cluster" => p.hierarchy_min_cluster = x as usize,
      "hierarchy_membership" => p.hierarchy_membership = x,
      "hierarchy_contrast" => p.hierarchy_contrast = x,
      "trivial_min_particles" => p.trivial_min_particles = x as usize,
      "trivial_persistence" => p.trivial_persistence = x,
      other => panic!("STRUCT_ANALYSIS: nieznany próg `{other}`"),
    }
  }
  p
}

/// Najmniejsza liczność struktury trwałej w skłonności.
const S_MIN: usize = 100;

fn opt(x: Option<f64>) -> String {
  x.map_or(String::new(), |v| format!("{v:.4}"))
}

#[test]
#[ignore = "pomiar: uruchamiany ręcznie, zapisuje do .artifacts/"]
fn measure_structures() {
  let out = std::env::var("STRUCT_OUT").unwrap_or_else(|_| "structures/run".into());
  let dir = artifacts_dir(&out);
  std::fs::create_dir_all(&dir).unwrap();
  let last: u64 = std::env::var("STRUCT_STEPS").map_or(4000, |s| s.parse().unwrap());
  let seeds: u64 = std::env::var("STRUCT_SEEDS").map_or(1, |s| s.parse().unwrap());
  let params = analysis_params();
  let variant = Variant::from_env();
  let n = variant.n;
  let mut objects = String::from(
    "matrix,seed,structure,kind,particles,cores,multispecies,rg,rg_norm,anisotropy,holes,\
     chainness,leaves,wl_hash,polar,omega,motion,winding,persistent\n",
  );
  let mut phases = String::from(
    "matrix,seed,structure,kind,n,pattern,spacing,spacing_ratio,area_share,particle_share,cores,\
     particles,defect_density,polar,nematic,motion,winding\n",
  );
  let mut summary = String::from(
    "matrix,seed,cores,in_cores,structures,objects,phases,persistent,phi_bound,phi_objects,\
     mean_size_w,s_max_frac,multispecies,assort_r,assort_z,morph_richness,morph_hill,vendi,\
     has_history,analysis_ms\n",
  );
  for (k, (name, types, spec)) in matrices().into_iter().enumerate() {
    if !selected(&name) {
      continue;
    }
    for seed in 0..seeds {
      let (options, spec) = env_setup(spec.clone());
      let mut rng = StdRng::seed_from_u64(1000 + k as u64 + 7919 * seed);
      let Some(mut harness) = variant.harness(options, spec, types, &mut rng) else {
        return;
      };
      let mut analyses: Vec<Analysis> = Vec::new();
      let mut snapshot = Snapshot::default();
      let mut now = 0;
      let mut elapsed = std::time::Duration::ZERO;
      for at in [last - 1000, last - 500, last] {
        let (snap, history) =
          run_with_history(&mut harness, types, variant.world, now, at, &params);
        now = at;
        let started = std::time::Instant::now();
        analyses.push(analyze(&snap, &history, &params));
        elapsed = started.elapsed();
        snapshot = snap;
      }
      let refs: Vec<&Analysis> = analyses.iter().collect();
      let a = *refs.last().unwrap();
      let keep = persistent(&refs);
      let prop = propensity(&refs, n, S_MIN, 17);
      let descriptors = describe_structures(a, &snapshot);
      for d in &descriptors {
        writeln!(
          objects,
          "{name},{seed},{},{:?},{},{},{},{},{},{},{},{:.4},{},{:016x},{:.4},{:.4},{:?},{},{}",
          d.structure,
          d.kind,
          d.particles,
          d.cores,
          d.multispecies,
          opt(d.rg),
          opt(d.rg_norm),
          opt(d.anisotropy),
          d.holes.map_or(String::new(), |h| h.to_string()),
          d.chainness,
          d.leaves,
          d.wl_hash,
          d.polar,
          d.omega,
          d.motion_kind,
          d.winding_rank,
          keep[d.structure as usize],
        )
        .unwrap();
      }
      for p in describe_phases(a, &snapshot) {
        writeln!(
          phases,
          "{name},{seed},{},{:?},{},{},{},{},{},{:.4},{},{},{},{:.4},{:.4},{:?},{}",
          p.structure,
          p.kind,
          p.n.map_or(String::new(), |n| n.to_string()),
          p.pattern,
          opt(p.spacing),
          opt(p.spacing_ratio),
          opt(p.area_share),
          p.particle_share,
          p.cores,
          p.particles,
          opt(p.defect_density),
          p.polar,
          p.nematic,
          p.motion_kind,
          p.winding_rank,
        )
        .unwrap();
      }
      // Różnorodność obiektów trwałych o liczności co najmniej S_MIN: morfotypy WL i Vendi po
      // deskryptorach ciągłych.
      let chosen: Vec<_> = descriptors
        .iter()
        .filter(|d| {
          !d.kind.is_phase() && keep[d.structure as usize] && d.particles as usize >= S_MIN
        })
        .collect();
      let hashes: Vec<u64> = chosen.iter().map(|d| d.wl_hash).collect();
      let (richness, hill) = morphotype_hill(&hashes);
      let features: Vec<Vec<f64>> = chosen
        .iter()
        .map(|d| {
          vec![
            f64::from(d.particles).ln(),
            f64::from(d.cores).ln(),
            d.rg_norm.unwrap_or(0.0),
            d.anisotropy.unwrap_or(0.0),
            d.chainness,
            d.polar,
            d.omega.abs(),
            f64::from(d.multispecies),
          ]
        })
        .collect();
      let diversity = if features.len() >= 2 {
        vendi(&features)
      } else {
        features.len() as f64
      };
      let in_cores: usize = a.cores.cores.iter().map(|c| c.members.len()).sum();
      let n_phases = a.structures.iter().filter(|s| s.kind.is_phase()).count();
      writeln!(
        summary,
        "{name},{seed},{},{:.4},{},{},{n_phases},{},{:.4},{:.4},{:.1},{:.4},{:.4},{},{},{richness},\
         {hill:.3},{diversity:.3},{},{:.1}",
        a.cores.cores.len(),
        in_cores as f64 / n as f64,
        a.structures.len(),
        a.structures.len() - n_phases,
        keep.iter().filter(|&&k| k).count(),
        prop.phi_bound,
        prop.phi_objects,
        prop.mean_size_weighted,
        prop.s_max_fraction,
        prop.multispecies_fraction,
        prop
          .assortativity
          .map_or(String::new(), |x| format!("{:.3}", x.r)),
        prop
          .assortativity
          .map_or(String::new(), |x| format!("{:.2}", x.z)),
        a.has_history,
        elapsed.as_secs_f64() * 1000.0,
      )
      .unwrap();
      eprintln!("{name} s{seed}: {}", summary.lines().last().unwrap());
    }
  }
  std::fs::write(dir.join("objects.csv"), objects).unwrap();
  std::fs::write(dir.join("phases.csv"), phases).unwrap();
  std::fs::write(dir.join("summary.csv"), summary).unwrap();
}
