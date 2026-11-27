use rand::prelude::*;

use super::*;
use crate::synth::{self, STEP, Scene};
use crate::{bonds, cores, graphs};

const TAU: f64 = std::f64::consts::TAU;

fn ones(n: usize) -> Vec<f64> {
  vec![1.0; n]
}

/// Punkty na pierścieniach wokół `center`, z prędkością bryły sztywnej `omega` plus `drift`.
fn rotating(center: [f64; 2], omega: f64, drift: [f64; 2]) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
  let mut pos = Vec::new();
  let mut vel = Vec::new();
  for i in 0..60 {
    let radius = 10.0 + 3.0 * f64::from(i % 5);
    let (s, c) = (f64::from(i) * 0.7).sin_cos();
    let r = [radius * c, radius * s];
    pos.push([center[0] + r[0], center[1] + r[1]]);
    vel.push([drift[0] - omega * r[1], drift[1] + omega * r[0]]);
  }
  (pos, vel)
}

#[test]
fn rigid_rotation_is_a_vortex() {
  for omega in [0.5, -0.5] {
    let (pos, vel) = rotating([30.0, -20.0], omega, [0.0; 2]);
    let m = motion(&pos, &vel, &ones(pos.len()));
    assert!(m.vortex > 0.99, "{m:?}");
    assert!((m.omega - omega).abs() < 0.05, "{m:?}");
    assert!(m.polar < 0.1, "{m:?}");
    assert_eq!(classify(&m, &Params::default()), MotionKind::Vortex);
  }
}

#[test]
fn drift_does_not_hide_a_vortex() {
  let (pos, vel) = rotating([0.0; 2], 0.5, [100.0, 0.0]);
  let m = motion(&pos, &vel, &ones(pos.len()));
  assert!(m.vortex > 0.99, "{m:?}");
  assert!((m.omega - 0.5).abs() < 0.05, "{m:?}");
  assert!((m.mean_vel[0] - 100.0).abs() < 5.0, "{m:?}");
}

#[test]
fn translation_is_polar() {
  let mut rng = StdRng::seed_from_u64(1);
  let pos: Vec<[f64; 2]> = (0..50)
    .map(|_| [rng.random_range(-50.0..50.0), rng.random_range(-50.0..50.0)])
    .collect();
  let vel = vec![[30.0, -40.0]; 50];
  let m = motion(&pos, &vel, &ones(50));
  assert!((m.polar - 1.0).abs() < 1e-9, "{m:?}");
  assert!(m.vortex < 1e-9 && m.omega.abs() < 1e-9, "{m:?}");
  assert!((m.mean_speed - 50.0).abs() < 1e-9);
  assert_eq!(classify(&m, &Params::default()), MotionKind::Polar);
}

#[test]
fn opposite_lanes_are_nematic() {
  let mut pos = Vec::new();
  let mut vel = Vec::new();
  for i in 0..40 {
    let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
    pos.push([f64::from(i) * 3.0, sign * 5.0]);
    vel.push([sign * 40.0, 0.0]);
  }
  let m = motion(&pos, &vel, &ones(40));
  assert!(m.nematic > 0.99, "{m:?}");
  assert!(m.polar < 0.01, "{m:?}");
  assert_eq!(classify(&m, &Params::default()), MotionKind::Nematic);
}

#[test]
fn random_motion_is_a_swarm() {
  let mut rng = StdRng::seed_from_u64(2);
  let n = 2000;
  let pos: Vec<[f64; 2]> = (0..n)
    .map(|_| [rng.random_range(-50.0..50.0), rng.random_range(-50.0..50.0)])
    .collect();
  let vel: Vec<[f64; 2]> = (0..n)
    .map(|_| {
      let (s, c) = (rng.random::<f64>() * TAU).sin_cos();
      [40.0 * c, 40.0 * s]
    })
    .collect();
  let m = motion(&pos, &vel, &ones(n));
  assert!(m.polar < 0.2 && m.nematic < 0.2 && m.vortex < 0.2, "{m:?}");
  assert_eq!(classify(&m, &Params::default()), MotionKind::Swarm);
}

#[test]
fn weights_count_particles() {
  // Dwa punkty o prędkościach przeciwnych; waga 3:1 daje polar = 0,5.
  let m = motion(
    &[[0.0, 0.0], [10.0, 0.0]],
    &[[10.0, 0.0], [-10.0, 0.0]],
    &[3.0, 1.0],
  );
  assert!((m.polar - 0.5).abs() < 1e-12, "{m:?}");
  assert!((m.mean_vel[0] - 5.0).abs() < 1e-12);
}

#[test]
fn degenerate_input_has_no_nan() {
  let params = Params::default();
  type Case<'a> = (&'a [[f64; 2]], &'a [[f64; 2]], &'a [f64]);
  let cases: [Case; 4] = [
    (&[], &[], &[]),
    (&[[1.0, 2.0]], &[[3.0, 4.0]], &[1.0]),
    (&[[0.0, 0.0], [1.0, 1.0]], &[[0.0; 2]; 2], &[1.0, 1.0]),
    (&[[1.0, 1.0]; 2], &[[1.0, 0.0], [0.0, 1.0]], &[1.0, 1.0]),
  ];
  for (pos, vel, w) in cases {
    let m = motion(pos, vel, w);
    for x in [m.polar, m.nematic, m.vortex, m.mean_speed, m.omega] {
      assert!(x.is_finite(), "{m:?}");
    }
    classify(&m, &params);
  }
  let m = motion(&[[0.0; 2]; 3], &[[0.0; 2]; 3], &[1.0; 3]);
  assert_eq!(classify(&m, &params), MotionKind::Static);
}

#[test]
fn slow_motion_is_static() {
  let m = motion(&[[0.0, 0.0], [5.0, 0.0]], &[[1.0, 0.0]; 2], &[1.0, 1.0]);
  assert_eq!(classify(&m, &Params::default()), MotionKind::Static);
}

fn edge(a: u32, b: u32) -> Edge {
  Edge {
    a,
    b,
    ..Edge::default()
  }
}

fn bond(a: u32, b: u32, moving: bool) -> Bond {
  Bond {
    edge: edge(a, b),
    moving,
    ..Bond::default()
  }
}

#[test]
fn flocks_are_moving_components_of_two_or_more() {
  let bonds = [bond(0, 1, true), bond(1, 2, true), bond(3, 4, false)];
  let f = flocks(6, &bonds);
  assert_eq!(f.len(), 1);
  assert_eq!(f[0].members, [0, 1, 2]);
}

fn core_with_vel(speed: f64, degrees: f64) -> Core {
  let (s, c) = degrees.to_radians().sin_cos();
  Core {
    vel: [speed * c, speed * s],
    ..Core::default()
  }
}

#[test]
fn velocity_domains_split_by_direction() {
  let cores = [
    core_with_vel(30.0, 179.0),
    core_with_vel(30.0, -179.0), // przez zawinięcie kąta 2° od poprzedniego
    core_with_vel(30.0, 90.0),
    core_with_vel(30.0, 92.0),
    core_with_vel(1.0, 90.0), // za wolne
    core_with_vel(30.0, 0.0),
  ];
  let edges = [edge(0, 1), edge(1, 2), edge(2, 3), edge(3, 4), edge(4, 5)];
  let torus = Torus::new([1000.0, 1000.0]);
  let d = velocity_domains(&cores, &edges, torus, &Params::default());
  let members: Vec<&[u32]> = d.iter().map(|c| c.members.as_slice()).collect();
  assert_eq!(members, [&[0, 1][..], &[2, 3][..]]);
}

/// Jądra, wiązania i stada sceny.
struct Run {
  snapshot: crate::Snapshot,
  cores: Vec<Core>,
  gabriel: Vec<Edge>,
  bonds: Vec<Bond>,
  flocks: Vec<Component>,
}

/// Parametry testów scen: wiązania ruchowe z luźniejszą tolerancją prędkości niż domyślna, bo
/// sąsiednie jądra wiru różnią się prędkością o ok. 20–30%.
fn scene_params() -> Params {
  Params {
    comoving_tolerance: 0.5,
    ..Params::default()
  }
}

fn run(scene: &Scene) -> Run {
  let params = scene_params();
  let snapshot = scene.snapshot(STEP, &params);
  let cores = cores::find_cores(&snapshot, &params).cores;
  let centers: Vec<[f64; 2]> = cores.iter().map(|c| c.center).collect();
  let gabriel = graphs::build_graphs(&centers, snapshot.torus(), params.edge_range).gabriel;
  // Bez historii (wiązania z chwili): jądra, które złapały cząstkę gazu, nie mają ocenianego okna
  // (`bonds::state_in_frame` odrzuca migawkę, w której członkowie byli rozproszeni).
  let history = crate::History::new(params.window_frames);
  let (bonds, _) = bonds::evaluate(&snapshot, &history, &cores, &gabriel, &params);
  let flocks = flocks(cores.len(), &bonds);
  Run {
    snapshot,
    cores,
    gabriel,
    bonds,
    flocks,
  }
}

/// Ruch cząstek jąder składowej, rozwiniętych przez `offsets` jąder.
fn particle_motion(r: &Run, flock: &Component) -> Motion {
  let torus = r.snapshot.torus();
  let (mut pos, mut vel) = (Vec::new(), Vec::new());
  for (&c, &offset) in flock.members.iter().zip(&flock.offsets) {
    let core = &r.cores[c as usize];
    for &id in &core.members {
      let q = r.snapshot.pos[id as usize].map(f64::from);
      let d = torus.delta(core.center, q);
      pos.push(std::array::from_fn(|k| {
        core.center[k] + d[k] + f64::from(offset[k]) * torus.size[k]
      }));
      vel.push(r.snapshot.vel[id as usize].map(f64::from));
    }
  }
  motion(&pos, &vel, &ones(pos.len()))
}

#[test]
fn flock_scene_is_one_polar_flock() {
  let r = run(&synth::flock());
  assert_eq!(r.cores.len(), 24);
  assert!(r.bonds.iter().any(|b| b.moving));
  assert_eq!(r.flocks.len(), 1);
  assert_eq!(r.flocks[0].members.len(), r.cores.len());
  let m = particle_motion(&r, &r.flocks[0]);
  assert!(m.polar > 0.9, "{m:?}");
  assert_eq!(classify(&m, &Params::default()), MotionKind::Polar);
}

#[test]
fn vortex_scene_is_one_vortex() {
  let r = run(&synth::vortex());
  assert_eq!(r.cores.len(), 32);
  assert_eq!(r.flocks.len(), 1);
  assert_eq!(r.flocks[0].members.len(), r.cores.len());
  let m = particle_motion(&r, &r.flocks[0]);
  assert!(m.vortex > 0.8, "{m:?}");
  assert!((m.omega - 0.6).abs() < 0.1, "{m:?}");
  assert_eq!(classify(&m, &Params::default()), MotionKind::Vortex);
}

#[test]
fn flock_scene_is_one_velocity_domain() {
  let r = run(&synth::flock());
  let torus = r.snapshot.torus();
  let d = velocity_domains(&r.cores, &r.gabriel, torus, &Params::default());
  assert_eq!(d.len(), 1);
  assert_eq!(d[0].members.len(), r.cores.len());
}
