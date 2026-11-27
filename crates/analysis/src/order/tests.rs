use super::*;
use crate::graphs::build_graphs;
use crate::synth;
use std::f64::consts::{PI, TAU};

/// Jądra o podanych środkach, gatunek `species[i]` (jedynka w składzie).
fn cores_at(points: &[[f64; 2]], species: &[u32]) -> Vec<Core> {
  points
    .iter()
    .zip(species)
    .map(|(&center, &s)| {
      let mut composition = vec![0; 3];
      composition[s as usize] = 1;
      Core {
        center,
        composition,
        ..Core::default()
      }
    })
    .collect()
}

struct Setup {
  cores: Vec<Core>,
  edges: Vec<Edge>,
  torus: Torus,
  params: Params,
}

impl Setup {
  fn new(points: &[[f64; 2]], species: &[u32], world: [f32; 2]) -> Self {
    let params = Params::default();
    let torus = Torus::new(world);
    let edges = build_graphs(points, torus, params.edge_range).gabriel;
    Setup {
      cores: cores_at(points, species),
      edges,
      torus,
      params,
    }
  }

  fn from_scene(scene: &synth::Scene) -> Self {
    let points: Vec<[f64; 2]> = scene.truth.iter().map(|c| c.center).collect();
    let species: Vec<u32> = scene.truth.iter().map(|c| c.species).collect();
    Setup::new(&points, &species, scene.world)
  }

  fn orders(&self) -> Vec<CoreOrder> {
    core_orders(&self.cores, &self.edges, self.torus, &self.params)
  }

  fn grains(&self, orders: &[CoreOrder]) -> GrainSet {
    find_grains(&self.edges, orders, self.torus, &self.params)
  }
}

/// Różnica kątów modulo `period`, w `[0, period/2]`.
fn angle_diff(a: f64, b: f64, period: f64) -> f64 {
  let d = (a - b).rem_euclid(period);
  d.min(period - d)
}

/// Płat siatki trójkątnej o środku w początku układu, obrócony o `alpha`.
fn rotated_patch(alpha: f64) -> Vec<[f64; 2]> {
  let (s, c) = alpha.sin_cos();
  let mut points = Vec::new();
  for j in -3i32..=3 {
    for i in -3i32..=3 {
      let u = (f64::from(i) + 0.5 * f64::from(j)) * 22.0;
      let v = f64::from(j) * 22.0 * 3f64.sqrt() / 2.0;
      if u.hypot(v) < 70.0 {
        points.push([c * u - s * v, s * u + c * v]);
      }
    }
  }
  points
}

#[test]
fn triangular_patch_orientation_follows_rotation() {
  for deg in [0.0, 10.0, 20.0, 45.0, 59.0, 70.0, 135.0, 250.0] {
    let alpha = f64::to_radians(deg);
    let points = rotated_patch(alpha);
    let center = points.iter().position(|p| p[0].hypot(p[1]) < 1e-9).unwrap();
    let s = Setup::new(&points, &vec![0; points.len()], [1000.0, 1000.0]);
    let o = &s.orders()[center];
    assert_eq!(o.neighbours, 6);
    let (mag, psi_or) = o.psi_polar(6);
    assert!((mag - 1.0).abs() < 1e-9, "{deg}: {mag}");
    let want = alpha.rem_euclid(PI / 3.0);
    assert!(angle_diff(psi_or, want, PI / 3.0) < 1e-9, "{deg}: {psi_or}");
    let p = o.pattern.as_ref().unwrap();
    assert_eq!(p.n, 6);
    assert!(p.rmsd < 1e-6);
    assert!(angle_diff(p.orientation, want, PI / 3.0) < 1e-9, "{deg}");
    assert!((0.0..PI / 3.0).contains(&p.orientation));
    assert!((0.0..PI / 3.0).contains(&psi_or));
  }
}

#[test]
fn ideal_stars_match_their_pattern() {
  for n in ORDERS {
    let k = n as usize;
    let points: Vec<[f64; 2]> = std::iter::once([0.0, 0.0])
      .chain((0..k).map(|i| {
        let (s, c) = (0.3 + TAU * i as f64 / k as f64).sin_cos();
        [20.0 * c, 20.0 * s]
      }))
      .collect();
    // Krawędzie tylko od środka do ramion.
    let edges: Vec<Edge> = (1..=k)
      .map(|i| Edge {
        a: 0,
        b: i as u32,
        image: [0, 0],
        dist: 20.0,
      })
      .collect();
    let cores = cores_at(&points, &vec![0; points.len()]);
    let torus = Torus::new([500.0, 500.0]);
    let o = &core_orders(&cores, &edges, torus, &Params::default())[0];
    let (mag, orientation) = o.psi_polar(n);
    assert!((mag - 1.0).abs() < 1e-9, "n = {n}");
    assert!(angle_diff(orientation, 0.3, TAU / f64::from(n)) < 1e-9);
    let p = o.pattern.as_ref().unwrap();
    assert_eq!(p.n, n);
    assert!(p.rmsd < 1e-6);
    assert!(angle_diff(p.orientation, 0.3, TAU / f64::from(n)) < 1e-9);
  }
}

#[test]
fn wrong_angles_and_no_neighbours_give_no_pattern() {
  // Trzech sąsiadów 0°, 90°, 180°: nie jest to plaster miodu.
  let points = [[0.0, 0.0], [20.0, 0.0], [0.0, 20.0], [-20.0, 0.0]];
  let edges: Vec<Edge> = (1..4)
    .map(|i| Edge {
      a: 0,
      b: i,
      image: [0, 0],
      dist: 20.0,
    })
    .collect();
  let cores = cores_at(&points, &[0; 4]);
  let torus = Torus::new([500.0, 500.0]);
  let o = core_orders(&cores, &edges, torus, &Params::default());
  assert_eq!(o[0].neighbours, 3);
  assert!(o[0].pattern.is_none());
  assert_eq!(o[1].neighbours, 1);
  assert!(o[1].pattern.is_none());
  let none = core_orders(&cores[..1], &[], torus, &Params::default());
  assert_eq!(none[0].psi, [[0.0; 2]; 4]);
  assert!(none[0].pattern.is_none());
}

#[test]
fn edge_across_the_seam_has_right_direction() {
  let torus = Torus::new([100.0, 100.0]);
  let points = [[45.0, 0.0], [-45.0, 0.0]];
  let edges = build_graphs(&points, torus, 20.0).gabriel;
  assert_eq!(edges.len(), 1);
  let cores = cores_at(&points, &[0, 0]);
  let o = core_orders(&cores, &edges, torus, &Params::default());
  // Od jądra 0 sąsiad leży w +x (θ = 0), od jądra 1 w −x (θ = π): ψ₁-podobnie dla n = 2 oba +1.
  assert!((o[0].psi[0][0] - 1.0).abs() < 1e-9, "{:?}", o[0].psi);
  assert!((o[1].psi[0][0] - 1.0).abs() < 1e-9);
  // Dla n = 6 θ = π daje e^{i6π} = 1, a θ = 0 też; orientacja 0 w obu.
  assert!(o[0].psi_polar(6).1.abs() < 1e-9);
}

#[test]
fn triangular_lattice_is_one_grain() {
  let scene = synth::triangular_lattice();
  let s = Setup::from_scene(&scene);
  let orders = s.orders();
  let grains = s.grains(&orders);
  assert_eq!(grains.grains.len(), 1);
  let g = &grains.grains[0];
  assert_eq!(g.n, 6);
  assert!(
    g.cores.len() * 10 >= scene.truth.len() * 9,
    "{}",
    g.cores.len()
  );
  assert_eq!(g.winding.rank(), 2);
  assert!((g.spacing - synth::SPACING).abs() < 2.0, "{}", g.spacing);
  assert!(g.cores.windows(2).all(|w| w[0] < w[1]));
  assert!(angle_diff(g.orientation, 0.0, PI / 3.0) < 5f64.to_radians());
  for &c in &g.cores {
    assert_eq!(grains.grain_of[c as usize], 0);
  }
  // Sześciu sąsiadów w sumie, długość jak skład jądra.
  let p = orders[0].pattern.as_ref().unwrap();
  assert_eq!(p.neighbour_species.len(), 3);
  assert_eq!(p.neighbour_species.iter().sum::<u32>(), 6);
  assert!(boundary_cores(&s.edges, &grains).len() * 10 <= scene.truth.len());
}

#[test]
fn two_grains_differ_by_15_degrees() {
  let scene = synth::two_grains();
  let s = Setup::from_scene(&scene);
  let orders = s.orders();
  let grains = s.grains(&orders);
  assert_eq!(grains.grains.len(), 2, "{}", grains.grains.len());
  let [x, y] = [&grains.grains[0], &grains.grains[1]];
  assert!(x.n == 6 && y.n == 6);
  assert!(x.winding.is_trivial() && y.winding.is_trivial());
  let d = angle_diff(x.orientation, y.orientation, PI / 3.0);
  assert!(
    (d - synth::GRAIN_ANGLE).abs() < 3f64.to_radians(),
    "{} stopni",
    d.to_degrees()
  );
  assert!(!boundary_cores(&s.edges, &grains).is_empty());
}

#[test]
fn chain_has_pairs_and_no_grains() {
  let scene = synth::chain();
  let s = Setup::from_scene(&scene);
  let orders = s.orders();
  let n = scene.truth.len();
  for o in &orders[1..n - 1] {
    assert_eq!(o.neighbours, 2);
    assert_eq!(o.pattern.as_ref().map(|p| p.n), Some(2));
    assert!(o.psi_polar(2).0 > 0.9);
  }
  assert!(s.grains(&orders).grains.is_empty());
}

#[test]
fn square_lattice_is_n4() {
  let k = 12;
  let a = 22.0;
  let world = (k as f64 * a) as f32;
  let points: Vec<[f64; 2]> = (0..k * k)
    .map(|i| {
      let (x, y) = ((i % k) as f64, (i / k) as f64);
      [(x - 6.0) * a, (y - 6.0) * a]
    })
    .collect();
  let s = Setup::new(&points, &vec![0; points.len()], [world, world]);
  let orders = s.orders();
  for o in &orders {
    assert_eq!(o.neighbours, 4);
    let p = o.pattern.as_ref().unwrap();
    assert_eq!(p.n, 4);
    assert!(angle_diff(p.orientation, 0.0, PI / 2.0) < 1e-6);
    assert!(o.psi_polar(4).0 > 0.99);
  }
  let grains = s.grains(&orders);
  assert_eq!(grains.grains.len(), 1);
  let g = &grains.grains[0];
  assert_eq!((g.n, g.cores.len(), g.winding.rank()), (4, k * k, 2));
  assert!((g.spacing - a).abs() < 1e-6);
}

#[test]
fn large_lattice_is_fast() {
  // 200 × 200 jąder, ok. 40 tys.
  let (nx, ny) = (200usize, 200usize);
  let row = 22.0 * 3f64.sqrt() / 2.0;
  let world = [(nx as f64 * 22.0) as f32, (ny as f64 * row) as f32];
  let points: Vec<[f64; 2]> = (0..nx * ny)
    .map(|i| {
      let (x, y) = ((i % nx) as f64, (i / nx) as f64);
      [
        (x + 0.5 * (y % 2.0)) * 22.0 - 0.5 * f64::from(world[0]),
        y * row - 0.5 * f64::from(world[1]),
      ]
    })
    .collect();
  let s = Setup::new(&points, &vec![0; points.len()], world);
  let t = std::time::Instant::now();
  let orders = s.orders();
  let grains = s.grains(&orders);
  let elapsed = t.elapsed();
  eprintln!("40 tys. jąder: {elapsed:?}");
  assert_eq!(grains.grains.len(), 1);
  assert!(elapsed.as_secs_f64() < 2.0, "{elapsed:?}");
}
