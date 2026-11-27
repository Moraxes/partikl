//! Testy akceptacyjne etapów 1 i 2 na danych syntetycznych a–i (plan, etap 0).

use super::*;
use crate::flocks::MotionKind;
use crate::snapshot::Frame;
use crate::synth::{self, STEP, Scene};

fn run(scene: &Scene) -> Analysis {
  let params = Params::default();
  let snapshot = scene.snapshot(STEP, &params);
  analyze(&snapshot, &scene.history(STEP, &params), &params)
}

/// Stopnie wierzchołków grafu RNG.
fn rng_degrees(a: &Analysis) -> Vec<u32> {
  let mut degree = vec![0; a.cores.cores.len()];
  for e in &a.graphs.rng {
    degree[e.a as usize] += 1;
    degree[e.b as usize] += 1;
  }
  degree.sort_unstable();
  degree
}

fn of_kind(a: &Analysis, f: impl Fn(StructureKind) -> bool) -> Vec<&Structure> {
  a.structures.iter().filter(|s| f(s.kind)).collect()
}

/// Jądra odpowiadają kroplom sceny (po członkach).
fn assert_cores_match(a: &Analysis, scene: &Scene) {
  assert_eq!(a.cores.cores.len(), scene.truth.len(), "liczba jąder");
  let truth = scene.truth_labels();
  for core in &a.cores.cores {
    let of = truth[core.members[0] as usize];
    assert!(of.is_some(), "jądro z gazu");
    let from_truth = core
      .members
      .iter()
      .filter(|&&id| truth[id as usize] == of)
      .count();
    assert!(
      from_truth >= crate::synth::DROPLET - 1 && core.members.len() <= crate::synth::DROPLET + 5,
      "jądro {from_truth}/{}",
      core.members.len()
    );
  }
}

/// Jeden obiekt z wszystkimi jądrami sceny.
fn single_object<'a>(a: &'a Analysis, scene: &Scene) -> &'a Structure {
  let objects = of_kind(a, |k| k == StructureKind::Object);
  assert_eq!(objects.len(), 1, "{:?}", a.structures);
  assert_eq!(objects[0].cores.len(), scene.truth.len());
  assert!(objects[0].winding.is_trivial());
  objects[0]
}

fn assert_path(a: &Analysis, n: usize) {
  assert_eq!(a.graphs.rng.len(), n - 1);
  let degrees = rng_degrees(a);
  assert_eq!(degrees[..2], [1, 1]);
  assert!(degrees[2..].iter().all(|&d| d == 2), "{degrees:?}");
}

#[test]
fn a_gas_has_no_structures() {
  let scene = synth::gas();
  let a = run(&scene);
  assert!(a.cores.cores.len() <= 2, "{}", a.cores.cores.len());
  assert!(a.structures.is_empty(), "{:?}", a.structures);
}

#[test]
fn b_chain_is_a_path() {
  let scene = synth::chain();
  let a = run(&scene);
  assert_cores_match(&a, &scene);
  assert_path(&a, 12);
  single_object(&a, &scene);
}

#[test]
fn c_bent_chain_is_a_path() {
  let scene = synth::bent_chain();
  let a = run(&scene);
  assert_cores_match(&a, &scene);
  assert_path(&a, 14);
  single_object(&a, &scene);
}

#[test]
fn d_winding_chain_is_a_phase() {
  let scene = synth::winding_chain();
  let a = run(&scene);
  assert_cores_match(&a, &scene);
  assert!(rng_degrees(&a).iter().all(|&d| d == 2));
  assert!(of_kind(&a, |k| k == StructureKind::Object).is_empty());
  let phases = of_kind(&a, |k| k == StructureKind::Percolating);
  assert_eq!(phases.len(), 1, "{:?}", a.structures);
  assert_eq!(phases[0].winding.basis(), [[1, 0]]);
}

#[test]
fn e_lattice_is_one_grain() {
  let scene = synth::triangular_lattice();
  let a = run(&scene);
  assert_cores_match(&a, &scene);
  assert_eq!(a.grains.grains.len(), 1);
  let grain = &a.grains.grains[0];
  assert_eq!(grain.n, 6);
  assert!(grain.cores.len() * 10 >= scene.truth.len() * 9);
  assert_eq!(grain.winding.rank(), 2);
  assert!((grain.spacing - synth::SPACING).abs() < 2.0);
  assert!(of_kind(&a, |k| k == StructureKind::Object).is_empty());
}

#[test]
fn f_two_grains_differ_by_15_degrees() {
  let scene = synth::two_grains();
  let a = run(&scene);
  assert_eq!(a.grains.grains.len(), 2, "{:?}", a.grains.grains);
  let [x, y] = [&a.grains.grains[0], &a.grains.grains[1]];
  let period = std::f64::consts::TAU / 6.0;
  let d = (x.orientation - y.orientation).rem_euclid(period);
  let d = d.min(period - d);
  assert!(
    (d - synth::GRAIN_ANGLE).abs() < 3f64.to_radians(),
    "{} stopni",
    d.to_degrees()
  );
}

#[test]
fn g_ring_is_a_cycle() {
  let scene = synth::ring();
  let a = run(&scene);
  assert_cores_match(&a, &scene);
  assert_eq!(a.graphs.rng.len(), synth::RING_CORES as usize);
  assert!(rng_degrees(&a).iter().all(|&d| d == 2));
  single_object(&a, &scene);
}

#[test]
fn h_flock_moves_together() {
  let scene = synth::flock();
  let a = run(&scene);
  assert_cores_match(&a, &scene);
  let object = single_object(&a, &scene);
  assert_eq!(object.motion_kind, MotionKind::Polar);
  assert!(object.motion.polar > 0.9);
  assert!(a.bonds.iter().any(|b| b.moving));
}

#[test]
fn i_vortex_circulates() {
  let scene = synth::vortex();
  let a = run(&scene);
  assert_cores_match(&a, &scene);
  let object = single_object(&a, &scene);
  assert_eq!(object.motion_kind, MotionKind::Vortex);
  assert!(object.motion.vortex > 0.8);
}

#[test]
fn translation_does_not_change_the_result() {
  let params = Params::default();
  for scene in [synth::chain(), synth::winding_chain(), synth::two_grains()] {
    let snapshot = scene.snapshot(STEP, &params);
    let a = analyze(&snapshot, &History::new(0), &params);
    for shift in [[137.3, -211.9], [-399.0, 250.5]] {
      let b = analyze(&snapshot.translated(shift), &History::new(0), &params);
      assert_eq!(a.cores.labels, b.cores.labels, "{shift:?}");
      let pairs =
        |x: &Analysis| -> Vec<(u32, u32)> { x.graphs.rng.iter().map(|e| (e.a, e.b)).collect() };
      assert_eq!(pairs(&a), pairs(&b), "{shift:?}");
      let shape = |x: &Analysis| -> Vec<(StructureKind, Vec<u32>, Winding)> {
        x.structures
          .iter()
          .map(|s| (s.kind, s.cores.clone(), s.winding.clone()))
          .collect()
      };
      assert_eq!(shape(&a), shape(&b), "{shift:?}");
    }
  }
}

#[test]
#[ignore = "pomiar czasu: --ignored --nocapture"]
fn timing_100k() {
  // Świat jak w testach GPU, 4000 kropel w siatce trójkątnej na części świata i gaz.
  let mut scene = Scene::new([3840.0, 2160.0], 3, 31);
  for j in 0..50 {
    for i in 0..80 {
      let x = -1700.0 + (i as f64 + 0.5 * (j % 2) as f64) * synth::SPACING;
      let y = -900.0 + j as f64 * synth::SPACING * 0.866;
      scene.fixed_droplet([x, y], (i + j) as u32 % 3);
    }
  }
  scene.gas(20_000.0 / (3840.0 * 2160.0), 10.0);
  let params = Params::default();
  let snapshot = scene.snapshot(STEP, &params);
  let history = scene.history(STEP, &params);
  for _ in 0..3 {
    let started = std::time::Instant::now();
    let a = analyze(&snapshot, &history, &params);
    println!(
      "{} cząstek, {} jąder, {} struktur: {:?}",
      snapshot.len(),
      a.cores.cores.len(),
      a.structures.len(),
      started.elapsed()
    );
  }
}

#[test]
fn small_world_does_not_panic() {
  let mut scene = Scene::new([80.0, 70.0], 2, 41);
  scene.fixed_droplet([0.0, 0.0], 0);
  scene.fixed_droplet([22.0, 0.0], 1);
  let a = run_without_history(&scene);
  assert_eq!(a.cores.cores.len(), 2);
}

/// Bez historii rozrzucone, odległe jądra nie sklejają się w jedną fazę.
#[test]
fn without_history_distant_cores_stay_apart() {
  use rand::prelude::*;
  let mut scene = Scene::new([1200.0, 1000.0], 2, 42);
  let torus = crate::Torus {
    size: [1200.0, 1000.0],
  };
  let mut rng = StdRng::seed_from_u64(42);
  let mut placed: Vec<[f64; 2]> = Vec::new();
  // Losowo, co najmniej 34 od siebie (poza `instant_rigid_max`, w zasięgu krawędzi).
  while placed.len() < 400 {
    let p = [
      rng.random_range(-600.0..600.0),
      rng.random_range(-500.0..500.0),
    ];
    if placed.iter().all(|&q| torus.dist(p, q) >= 34.0) {
      scene.fixed_droplet(p, placed.len() as u32 % 2);
      placed.push(p);
    }
  }
  let a = run_without_history(&scene);
  assert!(!a.has_history);
  let sizes: Vec<_> = a
    .structures
    .iter()
    .map(|s| (s.kind, s.cores.len()))
    .collect();
  let near: Vec<_> = a
    .bonds
    .iter()
    .filter(|b| b.bonded())
    .map(|b| b.edge.dist)
    .collect();
  // Każde jądro osobno: same struktury trywialne, żadnej z kilku jąder.
  assert!(
    a.structures
      .iter()
      .all(|s| s.kind == StructureKind::Trivial && s.cores.len() == 1),
    "{sizes:?} {near:?} jąder {}",
    a.cores.cores.len()
  );
  assert_eq!(a.structures.len(), a.cores.cores.len());
}

fn run_without_history(scene: &Scene) -> Analysis {
  let params = Params::default();
  analyze(&scene.snapshot(STEP, &params), &History::new(0), &params)
}

#[test]
fn history_replaces_a_frame_of_the_same_step() {
  let params = Params::default();
  let scene = synth::chain();
  let mut history = scene.history(STEP, &params);
  let n = history.len();
  history.push(crate::Frame::from_snapshot(&scene.snapshot(STEP, &params)));
  assert_eq!(history.len(), n);
  history.push(crate::Frame::from_snapshot(
    &scene.snapshot(STEP - 1, &params),
  ));
  assert_eq!(history.len(), 1);
}

/// Pojedyncze trwałe jądro bez sąsiadów to struktura trywialna; za małe albo młodsze niż okno nie.
#[test]
fn lone_persistent_core_is_trivial_structure() {
  let mut scene = Scene::new([400.0, 400.0], 2, 3);
  scene.fixed_droplet([0.0, 0.0], 0);
  scene.gas(synth::GAS_DENSITY, 10.0);
  let a = run(&scene);
  assert_eq!(a.structures.len(), 1, "{:?}", a.structures);
  let s = &a.structures[0];
  assert_eq!(s.kind, StructureKind::Trivial);
  assert_eq!(s.cores, vec![0]);
  assert_eq!(a.classes[0], CoreClass::Object(0));
  assert_eq!(a.particle_structure(a.cores.cores[0].members[0]), 0);

  let params = Params {
    trivial_min_particles: synth::DROPLET + 1,
    ..Params::default()
  };
  let snapshot = scene.snapshot(STEP, &params);
  let small = analyze(&snapshot, &scene.history(STEP, &params), &params);
  assert!(small.structures.is_empty());

  // Wcześniejsze migawki z pozycjami przesuniętymi po id (członkowie kropli byli wtedy w gazie,
  // rozrzuceni): jądro powstało przed chwilą, więc nie jest trwałe.
  let params = Params::default();
  let mut history = History::new(params.window_frames);
  let past = scene.history(STEP, &params);
  let frames: Vec<&Frame> = past.frames().collect();
  for f in &frames[..frames.len() - 1] {
    let n = f.pos.len();
    let mut shifted = (*f).clone();
    for id in 0..n {
      shifted.pos[id] = f.pos[(id + n / 2) % n];
      shifted.vel[id] = f.vel[(id + n / 2) % n];
    }
    history.push(shifted);
  }
  history.push(frames[frames.len() - 1].clone());
  let young = analyze(&scene.snapshot(STEP, &params), &history, &params);
  assert!(young.has_history);
  assert!(young.structures.is_empty(), "{:?}", young.structures);
}
