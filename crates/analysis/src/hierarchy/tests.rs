use rand::prelude::*;

use super::*;

const TAU: f64 = std::f64::consts::TAU;

fn disc(rng: &mut StdRng, center: [f64; 2], radius: f64, count: usize) -> Vec<[f64; 2]> {
  (0..count)
    .map(|_| {
      let r = radius * rng.random::<f64>().sqrt();
      let (s, c) = (rng.random::<f64>() * TAU).sin_cos();
      [center[0] + r * c, center[1] + r * s]
    })
    .collect()
}

fn snapshot_of(world: [f32; 2], pos: &[[f64; 2]]) -> Snapshot {
  let n = pos.len();
  Snapshot {
    step: 0,
    world,
    types: 1,
    pos: pos.iter().map(|p| p.map(|x| x as f32)).collect(),
    vel: vec![[0.0; 2]; n],
    species: vec![0; n],
    id: (0..n as u32).collect(),
  }
}

fn params() -> Params {
  Params {
    hierarchy: true,
    ..Params::default()
  }
}

/// Członkowie jądra pochodzą z jednego zakresu id (jednego obiektu sceny).
fn from_range(core: &Core, range: std::ops::Range<u32>) -> usize {
  core.members.iter().filter(|id| range.contains(id)).count()
}

#[test]
fn levels_decrease_geometrically() {
  let e = levels(&params());
  assert_eq!(e.len(), params().hierarchy_levels);
  assert!(e.windows(2).all(|w| w[1] < w[0]));
  assert_eq!(e[0], params().hierarchy_eps_max);
}

/// Dwa gęste środki w jednej rzadszej otoczce: zwykły DBSCAN (eps 5) widzi jedno jądro, hierarchia
/// dwa (każdy środek osobno, z częścią otoczki).
#[test]
fn two_nuclei_in_one_envelope_are_split() {
  let mut rng = StdRng::seed_from_u64(1);
  let mut pos = disc(&mut rng, [-8.0, 0.0], 2.0, 400);
  pos.extend(disc(&mut rng, [8.0, 0.0], 2.0, 400));
  pos.extend(disc(&mut rng, [0.0, 0.0], 22.0, 260));
  let s = snapshot_of([400.0, 400.0], &pos);
  assert_eq!(find_cores(&s, &Params::default()).cores.len(), 1);
  let (cores, tree) = density_cores(&s, &params());
  assert_eq!(cores.cores.len(), 2, "{:?}", tree.clusters);
  for core in &cores.cores {
    let (a, b) = (from_range(core, 0..400), from_range(core, 400..800));
    assert!(a.min(b) == 0 && a.max(b) >= 390, "{a} {b}");
  }
}

/// Siatka małych kropli (odstęp 22) i daleko duża kula z halo: każda kropla osobnym jądrem, kula
/// z halo jednym.
#[test]
fn lattice_droplets_and_halo_ball_each_on_own_level() {
  let mut rng = StdRng::seed_from_u64(2);
  let mut pos = Vec::new();
  for i in 0..6 {
    for j in 0..6 {
      pos.extend(disc(
        &mut rng,
        [-150.0 + 22.0 * i as f64, -60.0 + 22.0 * j as f64],
        1.5,
        20,
      ));
    }
  }
  let drops = pos.len() as u32;
  pos.extend(disc(&mut rng, [120.0, 0.0], 3.0, 2000));
  pos.extend(disc(&mut rng, [120.0, 0.0], 12.0, 600));
  let ball_end = pos.len() as u32;
  // Rzadki gaz (ok. 1 sąsiad w eps 5): kula nie przekracza połowy wszystkich cząstek.
  for _ in 0..3000 {
    pos.push([
      rng.random_range(-250.0..250.0),
      rng.random_range(-200.0..200.0),
    ]);
  }
  let s = snapshot_of([500.0, 400.0], &pos);
  let (cores, _) = density_cores(&s, &params());
  let ball: Vec<&Core> = cores
    .cores
    .iter()
    .filter(|c| from_range(c, drops..ball_end) > 100)
    .collect();
  assert_eq!(ball.len(), 1);
  assert!(ball[0].members.len() >= 2400, "{}", ball[0].members.len());
  let droplets = cores
    .cores
    .iter()
    .filter(|c| from_range(c, 0..drops) >= 18)
    .count();
  assert_eq!(droplets, 36);
}
