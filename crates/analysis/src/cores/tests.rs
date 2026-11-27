use std::time::Instant;

use rand::prelude::*;

use super::*;
use crate::synth::{self, STEP, Scene};

const TAU: f64 = std::f64::consts::TAU;

/// Migawka z pozycjami; id równe numerom wierszy, jeden gatunek, bez ruchu.
fn snapshot_of(world: [f32; 2], pos: &[[f64; 2]]) -> Snapshot {
  let torus = Torus::new(world);
  let pos: Vec<[f32; 2]> = pos
    .iter()
    .map(|&p| torus.wrap(p).map(|x| x as f32))
    .collect();
  let n = pos.len();
  Snapshot {
    step: 0,
    world,
    types: 1,
    pos,
    vel: vec![[0.0; 2]; n],
    species: vec![0; n],
    id: (0..n as u32).collect(),
  }
}

fn params(eps: f64, min_pts: usize) -> Params {
  Params {
    eps,
    min_pts,
    ..Params::default()
  }
}

/// `count` punktów jednostajnie w kole.
fn disc(rng: &mut StdRng, center: [f64; 2], radius: f64, count: usize) -> Vec<[f64; 2]> {
  (0..count)
    .map(|_| {
      let r = radius * rng.random::<f64>().sqrt();
      let (s, c) = (rng.random::<f64>() * TAU).sin_cos();
      [center[0] + r * c, center[1] + r * s]
    })
    .collect()
}

fn uniform(rng: &mut StdRng, world: [f32; 2], count: usize) -> Vec<[f64; 2]> {
  (0..count)
    .map(|_| std::array::from_fn(|k| (rng.random::<f64>() - 0.5) * f64::from(world[k])))
    .collect()
}

/// Wzorcowy DBSCAN o koszcie O(n²): etykiety po id, jądra numerowane od najmniejszego id.
fn naive_labels(s: &Snapshot, p: &Params) -> Vec<u32> {
  let n = s.len();
  let torus = s.torus();
  let row = s.index_by_id();
  let pos: Vec<[f64; 2]> = row
    .iter()
    .map(|&i| torus.wrap(s.pos_f64(i as usize)))
    .collect();
  let near: Vec<Vec<usize>> = (0..n)
    .map(|a| {
      (0..n)
        .filter(|&b| torus.dist2(pos[a], pos[b]) <= p.eps * p.eps)
        .collect()
    })
    .collect();
  let is_core: Vec<bool> = near.iter().map(|v| v.len() >= p.min_pts).collect();
  let mut cluster = vec![NONE; n];
  let mut count = 0;
  for start in 0..n {
    if !is_core[start] || cluster[start] != NONE {
      continue;
    }
    cluster[start] = count;
    let mut stack = vec![start];
    while let Some(a) = stack.pop() {
      for &b in &near[a] {
        if is_core[b] && cluster[b] == NONE {
          cluster[b] = count;
          stack.push(b);
        }
      }
    }
    count += 1;
  }
  let mut labels = cluster.clone();
  for a in (0..n).filter(|&a| !is_core[a]) {
    let nearest = near[a]
      .iter()
      .filter(|&&b| is_core[b])
      .map(|&b| (torus.dist2(pos[a], pos[b]), b))
      .min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    if let Some((_, b)) = nearest {
      labels[a] = cluster[b];
    }
  }
  let mut number = vec![NONE; count as usize];
  let mut next = 0;
  for label in &mut labels {
    if *label == NONE {
      continue;
    }
    let slot = &mut number[*label as usize];
    if *slot == NONE {
      *slot = next;
      next += 1;
    }
    *label = *slot;
  }
  labels
}

/// Etykiety i listy członków spójne ze sobą.
fn assert_consistent(set: &CoreSet, n: usize) {
  assert_eq!(set.labels.len(), n);
  let mut total = 0;
  for (c, core) in set.cores.iter().enumerate() {
    assert!(core.members.windows(2).all(|w| w[0] < w[1]));
    assert!(
      core
        .members
        .iter()
        .all(|&id| set.labels[id as usize] == c as u32)
    );
    assert_eq!(
      core.composition.iter().sum::<u32>() as usize,
      core.members.len()
    );
    assert!(core.center.iter().all(|x| x.is_finite()) && core.radius.is_finite());
    total += core.members.len();
  }
  assert!(
    set
      .cores
      .windows(2)
      .all(|w| w[0].members[0] < w[1].members[0])
  );
  assert_eq!(total, set.labels.iter().filter(|&&l| l != NONE).count());
}

fn assert_matches_naive(s: &Snapshot, p: &Params, what: &str) -> CoreSet {
  let got = find_cores(s, p);
  assert_consistent(&got, s.len());
  assert_eq!(got.labels, naive_labels(s, p), "{what}");
  got
}

#[test]
fn matches_naive_dbscan_on_random_data() {
  let mut rng = StdRng::seed_from_u64(3);
  // Także światy mniejsze niż kilka komórek siatki i mniejsze niż eps.
  let worlds = [
    [200.0, 120.0],
    [60.0, 40.0],
    [23.0, 17.0],
    [11.0, 90.0],
    [9.0, 7.0],
    [3.0, 2.5],
  ];
  for world in worlds {
    for round in 0..25 {
      let n = rng.random_range(1..500);
      let mut pos = uniform(&mut rng, world, n);
      for _ in 0..rng.random_range(0..4) {
        let center = uniform(&mut rng, world, 1)[0];
        let radius = rng.random_range(0.5..12.0);
        let count = rng.random_range(5..150);
        pos.extend(disc(&mut rng, center, radius, count));
      }
      let mut s = snapshot_of(world, &pos);
      s.id.shuffle(&mut rng);
      let p = params(rng.random_range(1.0..8.0), rng.random_range(1..12));
      assert_matches_naive(&s, &p, &format!("{world:?} runda {round} {p:?}"));
    }
  }
}

#[test]
fn matches_naive_dbscan_with_ties_and_exact_distances() {
  // Punkty na siatce o oczku 1: wiele odległości równych dokładnie eps i remisy brzegowych.
  let mut rng = StdRng::seed_from_u64(11);
  for round in 0..60 {
    let n = rng.random_range(10..300);
    let pos: Vec<[f64; 2]> = (0..n)
      .map(|_| std::array::from_fn(|_| f64::from(rng.random_range(-20..20))))
      .collect();
    let mut s = snapshot_of([40.0, 40.0], &pos);
    s.id.shuffle(&mut rng);
    let p = params(
      [1.0, 2.0, 3.0, 5.0][round % 4],
      rng.random_range(2..9) + round % 4,
    );
    assert_matches_naive(&s, &p, &format!("runda {round} {p:?}"));
  }
}

#[test]
fn hyperdense_clusters_match_naive() {
  let mut rng = StdRng::seed_from_u64(4);
  let world = [300.0, 200.0];
  let mut pos = disc(&mut rng, [0.0, 0.0], 3.0, 2500);
  pos.extend(disc(&mut rng, [149.0, 99.0], 3.0, 1500));
  // Dwie gęste kule tuż poza zasięgiem i tuż w zasięgu.
  pos.extend(disc(&mut rng, [-80.0, 40.0], 3.0, 800));
  pos.extend(disc(&mut rng, [-80.0 + 6.0 + 5.05, 40.0], 3.0, 800));
  pos.extend(disc(&mut rng, [60.0, -50.0], 3.0, 800));
  pos.extend(disc(&mut rng, [60.0 + 3.5, -50.0 + 6.0], 3.0, 800));
  pos.extend(uniform(&mut rng, world, 600));
  let s = snapshot_of(world, &pos);
  assert_matches_naive(&s, &Params::default(), "hipergęste");
}

#[test]
fn nearly_touching_dense_cells_are_decided_exactly() {
  // Dwa gęste łuki oddalone o eps ± mało: wymaga dokładnego testu pary, nie prostokątów.
  let eps = 5.0;
  for gap in [-1e-3, 1e-3] {
    let mut pos = Vec::new();
    for i in 0..2000 {
      let t = f64::from(i) / 2000.0 * 2.0;
      let (s, c) = t.sin_cos();
      pos.push([10.0 * c, 10.0 * s]);
      pos.push([(15.0 + gap) * c, (15.0 + gap) * s]);
    }
    let s = snapshot_of([200.0, 200.0], &pos);
    let got = find_cores(&s, &params(eps, 6));
    assert_eq!(got.cores.len(), if gap < 0.0 { 1 } else { 2 }, "{gap}");
  }
}

#[test]
fn coincident_and_non_finite_points() {
  let mut pos = vec![[3.0, 4.0]; 5000];
  pos.extend(vec![[3.0, 9.5]; 5000]);
  let mut s = snapshot_of([100.0, 100.0], &pos);
  s.pos[7] = [f32::NAN, 0.0];
  s.pos[8] = [0.0, f32::INFINITY];
  let got = find_cores(&s, &Params::default());
  assert_consistent(&got, s.len());
  assert_eq!(got.cores.len(), 2);
  assert_eq!((got.labels[7], got.labels[8]), (NONE, NONE));
  assert_eq!(got.cores[0].members.len(), 4998);
  assert!(got.cores[0].radius < 1e-9);
}

#[test]
fn empty_and_sparse_snapshots() {
  let empty = find_cores(&snapshot_of([10.0, 10.0], &[]), &Params::default());
  assert_eq!(empty, CoreSet::default());
  let lonely = snapshot_of([100.0, 100.0], &[[0.0, 0.0], [20.0, 0.0]]);
  let got = find_cores(&lonely, &Params::default());
  assert!(got.cores.is_empty());
  assert_eq!(got.labels, [NONE, NONE]);
  // `min_pts = 1`: każda cząstka jest jądrem.
  assert_eq!(find_cores(&lonely, &params(5.0, 1)).cores.len(), 2);
}

#[test]
fn describes_a_core_across_the_corner() {
  let pos = [
    [49.0, 29.0],
    [-49.0, 29.0],
    [49.0, -29.0],
    [-49.0, -29.0],
    [-50.0, -30.0],
    [-50.0, 29.0],
  ];
  let mut s = snapshot_of([100.0, 60.0], &pos);
  s.types = 3;
  s.species = vec![2, 0, 2, 2, 0, 2];
  s.vel = (0..6).map(|i| [i as f32, 2.0]).collect();
  let got = find_cores(&s, &params(5.0, 6));
  assert_eq!(got.cores.len(), 1);
  let core = &got.cores[0];
  assert_eq!(core.members, [0, 1, 2, 3, 4, 5]);
  assert_eq!(core.composition, [2, 0, 4]);
  assert_eq!(core.vel, [2.5, 2.0]);
  // Rozwinięte wokół (50, 30): x ∈ {49, 51, 49, 51, 50, 50}, y ∈ {29, 29, 31, 31, 30, 29}.
  let want = [50.0, 30.0 - 1.0 / 6.0];
  assert!(s.torus().dist(core.center, want) < 1e-9, "{core:?}");
  // Odchylenia x od 50: ±1, ±1, 0, 0; y od 179/6: suma kwadratów 29/6.
  let want = ((4.0 + 29.0 / 6.0) / 6.0f64).sqrt();
  assert!((core.radius - want).abs() < 1e-9, "{}", core.radius);
}

/// Punkty co 0,5 wzdłuż odcinka, po trzy w poprzek.
fn stripe(from: [f64; 2], step: [f64; 2], count: usize) -> Vec<[f64; 2]> {
  (0..count)
    .flat_map(|i| {
      let t = i as f64;
      [-0.5, 0.0, 0.5].map(|w| {
        [
          from[0] + step[0] * t - step[1] * w,
          from[1] + step[1] * t + step[0] * w,
        ]
      })
    })
    .collect()
}

#[test]
fn elongated_core_longer_than_half_world() {
  let mut rng = StdRng::seed_from_u64(2);
  // Odcinek długości 80 w świecie szerokości 100, przez szew.
  let pos = stripe([20.0, 7.0], [0.5, 0.0], 161);
  let mut s = snapshot_of([100.0, 60.0], &pos);
  s.id.shuffle(&mut rng);
  let got = find_cores(&s, &Params::default());
  assert_eq!(got.cores.len(), 1);
  let core = &got.cores[0];
  assert!(s.torus().dist(core.center, [60.0, 7.0]) < 1e-5, "{core:?}");
  assert!(
    (core.radius - 80.0 / 12f64.sqrt()).abs() < 1.0,
    "{}",
    core.radius
  );
}

#[test]
fn core_winding_around_the_world() {
  // Pas obiegający świat w x: środek w y i promień poprzeczny mają sens.
  let pos = stripe([-50.0, 29.0], [0.5, 0.0], 200);
  let s = snapshot_of([100.0, 60.0], &pos);
  let got = find_cores(&s, &Params::default());
  assert_eq!(got.cores.len(), 1);
  let core = &got.cores[0];
  assert_eq!(core.members.len(), 600);
  assert!((core.center[1] - 29.0).abs() < 1e-5, "{core:?}");
  assert!(core.radius < 40.0, "{}", core.radius);
  // Ukośnie (obie osie) i mały świat wypełniony w całości: bez paniki.
  let diagonal = stripe([0.0, 0.0], [0.5, 0.3], 200);
  let s = snapshot_of([100.0, 60.0], &diagonal);
  let got = find_cores(&s, &Params::default());
  assert_consistent(&got, s.len());
  assert_eq!(got.cores.len(), 1);
  let mut rng = StdRng::seed_from_u64(6);
  let world = [12.0, 12.0];
  let s = snapshot_of(world, &uniform(&mut rng, world, 400));
  assert_matches_naive(&s, &Params::default(), "pełny świat");
}

#[test]
fn row_order_does_not_change_the_result() {
  let mut rng = StdRng::seed_from_u64(8);
  let params = Params::default();
  for scene in [
    synth::chain(),
    synth::winding_chain(),
    synth::flock(),
    synth::gas(),
  ] {
    let s = scene.snapshot(STEP, &params);
    let want = find_cores(&s, &params);
    let mut order: Vec<usize> = (0..s.len()).collect();
    order.shuffle(&mut rng);
    let shuffled = Snapshot {
      pos: order.iter().map(|&i| s.pos[i]).collect(),
      vel: order.iter().map(|&i| s.vel[i]).collect(),
      species: order.iter().map(|&i| s.species[i]).collect(),
      id: order.iter().map(|&i| s.id[i]).collect(),
      ..s.clone()
    };
    // Równość dokładna, razem ze środkami i promieniami.
    assert_eq!(find_cores(&shuffled, &params), want);
  }
}

#[test]
fn translation_does_not_change_the_result() {
  let mut rng = StdRng::seed_from_u64(12);
  let world = [320.0, 192.0];
  let mut pos = uniform(&mut rng, world, 1500);
  for _ in 0..12 {
    let center = uniform(&mut rng, world, 1)[0];
    let count = rng.random_range(10..200);
    pos.extend(disc(&mut rng, center, 4.0, count));
  }
  pos.extend(stripe([100.0, 50.0], [0.5, 0.1], 400));
  // Pozycje i przesunięcia w wielokrotnościach 1/256, żeby przesunięcie było dokładne w f32.
  let grid = |x: f64| (x * 256.0).round() / 256.0;
  let pos: Vec<[f64; 2]> = pos.iter().map(|p| p.map(grid)).collect();
  let s = snapshot_of(world, &pos);
  let torus = s.torus();
  let params = params(5.0, 6);
  let want = find_cores(&s, &params);
  assert!(want.cores.len() >= 10);
  for _ in 0..20 {
    let shift: [f64; 2] =
      std::array::from_fn(|k| grid((rng.random::<f64>() - 0.5) * 2.0 * f64::from(world[k])));
    let got = find_cores(&s.translated(shift), &params);
    assert_eq!(got.labels, want.labels, "{shift:?}");
    for (a, b) in want.cores.iter().zip(&got.cores) {
      assert_eq!(a.members, b.members);
      assert_eq!(a.composition, b.composition);
      let moved = [a.center[0] + shift[0], a.center[1] + shift[1]];
      assert!(torus.dist(moved, b.center) < 1e-6, "{shift:?} {a:?} {b:?}");
      assert!((a.radius - b.radius).abs() < 1e-6, "{shift:?}");
    }
  }
}

/// Jądra odpowiadają jeden do jednego kroplom sceny.
fn assert_scene(scene: &Scene, name: &str) {
  let params = Params::default();
  let s = scene.snapshot(STEP, &params);
  let got = find_cores(&s, &params);
  assert_consistent(&got, s.len());
  assert_eq!(got.cores.len(), scene.truth.len(), "{name}: liczba jąder");
  let truth = scene.truth_labels();
  let torus = s.torus();
  let mut seen = vec![false; scene.truth.len()];
  for core in &got.cores {
    let of = truth[core.members[0] as usize].expect("jądro z gazu");
    assert!(
      !std::mem::replace(&mut seen[of as usize], true),
      "{name}: podzielona kropla"
    );
    let from_truth = core
      .members
      .iter()
      .filter(|&&id| truth[id as usize] == Some(of))
      .count();
    assert!(
      from_truth >= synth::DROPLET - 1 && core.members.len() <= synth::DROPLET + 5,
      "{name}: jądro {from_truth}/{}",
      core.members.len()
    );
    // Nadmiarowe cząstki to gaz, który w ciągu kroków przeleciał przez kroplę.
    assert!(
      core
        .members
        .iter()
        .all(|&id| truth[id as usize] == Some(of) || truth[id as usize].is_none()),
      "{name}: obca cząstka w jądrze"
    );
    let species = scene.truth[of as usize].species;
    assert_eq!(core.dominant_species(), species, "{name}");
    assert!(
      core.radius < 1.5 * synth::DROPLET_RADIUS,
      "{name}: {core:?}"
    );
  }
  // Środki w chwili migawki: sprawdzane tam, gdzie kropla stoi (w ruchu przesunięta).
  if scene.truth.iter().zip(&got.cores).all(|(_, c)| {
    let speed = c.vel[0].hypot(c.vel[1]);
    speed < 1.0
  }) {
    for core in &got.cores {
      let of = truth[core.members[0] as usize].unwrap() as usize;
      assert!(
        torus.dist(core.center, scene.truth[of].center) < 1.5,
        "{name}: {core:?}"
      );
    }
  }
}

#[test]
fn synthetic_scenes_give_one_core_per_droplet() {
  for (name, scene) in [
    ("chain", synth::chain()),
    ("bent_chain", synth::bent_chain()),
    ("winding_chain", synth::winding_chain()),
    ("triangular_lattice", synth::triangular_lattice()),
    ("two_grains", synth::two_grains()),
    ("ring", synth::ring()),
    ("flock", synth::flock()),
    ("vortex", synth::vortex()),
  ] {
    assert_scene(&scene, name);
  }
}

#[test]
fn gas_has_almost_no_cores() {
  let s = synth::gas().snapshot(STEP, &Params::default());
  // Przy `min_pts = 6` gęstość gazu daje przypadkowe skupiska (ok. 0,3% cząstek ma ≥ 5 sąsiadów).
  let six = find_cores(&s, &params(5.0, 6));
  assert!(six.cores.len() < 60, "{}", six.cores.len());
  for min_pts in [8, 10] {
    let got = find_cores(&s, &params(5.0, min_pts));
    assert!(
      got.cores.len() <= 2,
      "min_pts {min_pts}: {}",
      got.cores.len()
    );
  }
}

/// `n` cząstek: kilka hipergęstych skupisk, krople po 20 (ok. połowa reszty) i gaz.
fn heavy_scene(world: [f32; 2], n: usize, seed: u64) -> Snapshot {
  let mut rng = StdRng::seed_from_u64(seed);
  let mut pos = Vec::with_capacity(n);
  for size in [20_000, 10_000, 5000, 3000, 2000, 2000, 1000, 1000] {
    let center = uniform(&mut rng, world, 1)[0];
    pos.extend(disc(&mut rng, center, 3.0, size * n.min(100_000) / 100_000));
  }
  for _ in 0..(n - pos.len()) / 2 / 20 {
    let center = uniform(&mut rng, world, 1)[0];
    pos.extend(disc(&mut rng, center, 2.0, 20));
  }
  let rest = n - pos.len();
  pos.extend(uniform(&mut rng, world, rest));
  let mut s = snapshot_of(world, &pos);
  s.id.shuffle(&mut rng);
  s
}

/// Najkrótszy z kilku pomiarów (s) i liczba jąder.
fn measure(name: &str, s: &Snapshot) -> f64 {
  let params = Params::default();
  let mut best = f64::INFINITY;
  let mut cores = 0;
  for _ in 0..5 {
    let start = Instant::now();
    let got = find_cores(s, &params);
    best = best.min(start.elapsed().as_secs_f64());
    cores = got.cores.len();
  }
  println!(
    "{name}: {} cząstek, {cores} jąder, {:.1} ms",
    s.len(),
    best * 1e3
  );
  best
}

#[test]
#[ignore = "pomiar czasu: --release --ignored --nocapture"]
fn performance_large_n() {
  let world = [3840.0, 2160.0];
  let mut rng = StdRng::seed_from_u64(20);
  let small = measure("100 tys., skupiska", &heavy_scene(world, 100_000, 21));
  let gas = measure(
    "100 tys., sam gaz",
    &snapshot_of(world, &uniform(&mut rng, world, 100_000)),
  );
  // Cała setka tysięcy w kilku kulach o promieniu 3.
  let mut balls = Vec::new();
  for _ in 0..4 {
    let center = uniform(&mut rng, world, 1)[0];
    balls.extend(disc(&mut rng, center, 3.0, 25_000));
  }
  let dense = measure("100 tys., 4 kule", &snapshot_of(world, &balls));
  measure("1 mln, ten sam świat", &heavy_scene(world, 1_000_000, 22));
  let side = 10f32.sqrt();
  measure(
    "1 mln, świat 10 razy większy",
    &heavy_scene([world[0] * side, world[1] * side], 1_000_000, 23),
  );
  if !cfg!(debug_assertions) {
    for t in [small, gas, dense] {
      assert!(t < 0.3, "{t} s");
    }
  }
}

/// Dwie gęste chmury w tym samym miejscu lecące w przeciwne strony: bez prędkości w metryce jedno
/// jądro, z prędkością dwa (każde jednego kierunku). Wirująca kropla zostaje jednym jądrem.
#[test]
fn velocity_metric_splits_crossing_streams_but_keeps_vortex() {
  let mut rng = StdRng::seed_from_u64(77);
  let world = [300.0, 300.0];
  let mut points = disc(&mut rng, [0.0, 0.0], 4.0, 200);
  points.extend(disc(&mut rng, [0.0, 0.0], 4.0, 200));
  let mut s = snapshot_of(world, &points);
  for (i, v) in s.vel.iter_mut().enumerate() {
    *v = if i < 200 { [50.0, 0.0] } else { [-50.0, 0.0] };
  }
  assert_eq!(find_cores(&s, &params(2.0, 8)).cores.len(), 1);
  let with_velocity = Params {
    velocity_tau: 0.05,
    ..params(2.0, 8)
  };
  let split = find_cores(&s, &with_velocity);
  assert_eq!(split.cores.len(), 2);
  for core in &split.cores {
    let right = core.members.iter().filter(|&&id| id < 200).count();
    assert!(
      right == 0 || right == core.members.len(),
      "kierunki pomieszane"
    );
  }

  // Wir: v = ω × r, ω = 5 rad/s; sąsiedzi w eps różnią się o ω·eps = 10 j/s, τ·10 = 0,5 < eps.
  let points = disc(&mut rng, [50.0, 50.0], 6.0, 400);
  let mut s = snapshot_of(world, &points);
  for (v, p) in s.vel.iter_mut().zip(&points) {
    let (x, y) = (p[0] - 50.0, p[1] - 50.0);
    *v = [(-5.0 * y) as f32, (5.0 * x) as f32];
  }
  assert_eq!(find_cores(&s, &with_velocity).cores.len(), 1);
}
