use super::*;
use rand::prelude::*;

/// Punkt w odległości `r` i kącie `a` od `(100, 50)`, z prędkością `vel`.
fn at(r: f64, a: f64, vel: [f64; 2], species: u32) -> Point {
  Point {
    pos: [100.0 + r * a.cos(), 50.0 + r * a.sin()],
    vel,
    species,
  }
}

/// Jednostajny dysk promienia `radius`.
fn disc(rng: &mut StdRng, n: usize, radius: f64, species: u32) -> Vec<Point> {
  (0..n)
    .map(|_| {
      let r = radius * rng.random::<f64>().sqrt();
      at(
        r,
        rng.random_range(0.0..std::f64::consts::TAU),
        [0.0; 2],
        species,
      )
    })
    .collect()
}

/// Halo w pierścieniu `r0..r1` na łuku `arc` (pełne koło: 2π) z prędkością od kąta.
fn halo(
  rng: &mut StdRng,
  n: usize,
  (r0, r1): (f64, f64),
  arc: f64,
  vel: impl Fn(f64) -> [f64; 2],
  species: u32,
) -> Vec<Point> {
  (0..n)
    .map(|_| {
      let a = rng.random_range(0.0..arc);
      at(rng.random_range(r0..r1), a, vel(a), species)
    })
    .collect()
}

#[test]
fn uniform_disc_is_compact_and_centered() {
  let mut rng = StdRng::seed_from_u64(1);
  let r = anatomy(&disc(&mut rng, 2000, 10.0, 0), 1).unwrap();
  assert_eq!(r.kind, RadialKind::Compact);
  assert!((r.center[0] - 100.0).abs() < 1.0 && (r.center[1] - 50.0).abs() < 1.0);
  assert!(r.dipole < 0.1 && r.swirl.abs() < 0.1);
}

#[test]
fn dense_center_with_symmetric_halo_is_halo_and_layered() {
  let mut rng = StdRng::seed_from_u64(2);
  let mut points = disc(&mut rng, 1500, 3.0, 0);
  points.extend(halo(
    &mut rng,
    1000,
    (8.0, 30.0),
    std::f64::consts::TAU,
    |_| [0.0; 2],
    1,
  ));
  let r = anatomy(&points, 2).unwrap();
  assert_eq!(r.kind, RadialKind::Halo, "{r:?}");
  let (inner, outer) = (r.layering[0].unwrap(), r.layering[1].unwrap());
  assert!(inner < 1.0 && outer > 3.0, "{inner} {outer}");
}

#[test]
fn one_sided_tail_is_comet_and_center_stays_on_head() {
  let mut rng = StdRng::seed_from_u64(3);
  let mut points = disc(&mut rng, 1500, 3.0, 0);
  points.extend(halo(&mut rng, 1500, (5.0, 40.0), 1.0, |_| [0.0; 2], 0));
  let r = anatomy(&points, 1).unwrap();
  assert_eq!(r.kind, RadialKind::Comet, "{r:?}");
  assert!((r.center[0] - 100.0).hypot(r.center[1] - 50.0) < 2.0);
}

#[test]
fn rotating_halo_is_spiral_with_sign_of_rotation() {
  let mut rng = StdRng::seed_from_u64(4);
  // Środek leci w prawo; halo krąży wokół niego zgodnie z ruchem wskazówek zegara.
  let drift = [30.0, 0.0];
  let mut points: Vec<Point> = disc(&mut rng, 1500, 3.0, 0)
    .into_iter()
    .map(|p| Point { vel: drift, ..p })
    .collect();
  points.extend(halo(
    &mut rng,
    1000,
    (8.0, 30.0),
    std::f64::consts::TAU,
    |a| [drift[0] + 20.0 * a.sin(), drift[1] - 20.0 * a.cos()],
    0,
  ));
  let r = anatomy(&points, 1).unwrap();
  assert_eq!(r.kind, RadialKind::Spiral, "{r:?}");
  assert!(r.swirl < -0.9, "{}", r.swirl);
  assert!(r.inflow.abs() < 0.1);
}

#[test]
fn too_few_particles_have_no_anatomy() {
  let mut rng = StdRng::seed_from_u64(5);
  assert!(anatomy(&disc(&mut rng, MIN_PARTICLES - 1, 3.0, 0), 1).is_none());
}
