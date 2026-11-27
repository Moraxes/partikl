use super::*;
use crate::synth::{self, STEP, Scene};

/// Jądra wprost z prawdy sceny (bez DBSCAN).
fn truth_cores(scene: &Scene, snapshot: &Snapshot) -> Vec<Core> {
  let torus = snapshot.torus();
  let labels = scene.truth_labels();
  (0..scene.truth.len() as u32)
    .map(|c| {
      let members: Vec<u32> = (0..snapshot.len() as u32)
        .filter(|&id| labels[id as usize] == Some(c))
        .collect();
      let center = torus
        .compact_center(members.iter().map(|&id| snapshot.pos_f64(id as usize)))
        .unwrap();
      let n = members.len() as f64;
      let vel = members.iter().fold([0.0, 0.0], |acc, &id| {
        let v = snapshot.vel_f64(id as usize);
        [acc[0] + v[0] / n, acc[1] + v[1] / n]
      });
      Core {
        members,
        center,
        vel,
        radius: synth::DROPLET_RADIUS * 0.7,
        composition: Vec::new(),
      }
    })
    .collect()
}

/// Krawędzie między jądrami bliższymi niż `reach`.
fn near_edges(cores: &[Core], torus: Torus, reach: f64) -> Vec<Edge> {
  let mut edges = Vec::new();
  for a in 0..cores.len() {
    for b in a + 1..cores.len() {
      let dist = torus.dist(cores[a].center, cores[b].center);
      if dist <= reach {
        edges.push(Edge {
          a: a as u32,
          b: b as u32,
          image: torus.image(cores[a].center, cores[b].center),
          dist,
        });
      }
    }
  }
  edges
}

fn bonds_of(scene: &Scene, history: bool) -> (Vec<Bond>, bool) {
  let params = Params::default();
  let snapshot = scene.snapshot(STEP, &params);
  let cores = truth_cores(scene, &snapshot);
  let edges = near_edges(&cores, snapshot.torus(), 30.0);
  assert!(!edges.is_empty());
  let past = if history {
    scene.history(STEP, &params)
  } else {
    History::new(0)
  };
  evaluate(&snapshot, &past, &cores, &edges, &params)
}

#[test]
fn static_chain_is_rigid_not_moving() {
  let (bonds, used) = bonds_of(&synth::chain(), true);
  assert!(used);
  assert!(bonds.iter().all(|b| b.rigid && !b.moving), "{bonds:?}");
}

#[test]
fn flock_bonds_move_together() {
  let (bonds, _) = bonds_of(&synth::flock(), true);
  assert!(bonds.iter().all(|b| b.moving), "{bonds:?}");
}

#[test]
fn vortex_neighbours_are_rigid_and_moving() {
  let (bonds, _) = bonds_of(&synth::vortex(), true);
  let near: Vec<_> = bonds.iter().filter(|b| b.edge.dist < 20.0).collect();
  assert!(near.len() >= 32);
  assert!(near.iter().all(|b| b.rigid && b.moving), "{near:?}");
}

#[test]
fn without_history_geometry_decides() {
  let (bonds, used) = bonds_of(&synth::chain(), false);
  assert!(!used);
  assert!(bonds.iter().all(|b| b.stability.is_none() && b.rigid));
}

#[test]
fn drifting_pair_is_not_rigid() {
  let mut scene = Scene::new([600.0, 400.0], 2, 21);
  scene.moving_droplet([0.0, 0.0], 0, [0.0, 0.0]);
  // W kroku STEP (10 s) oddalone o 22, w oknie przed nim odstęp rośnie od ok. 8,5.
  scene.moving_droplet([-38.0, 0.0], 1, [6.0, 0.0]);
  let params = Params::default();
  let snapshot = scene.snapshot(STEP, &params);
  let cores = truth_cores(&scene, &snapshot);
  let edges = near_edges(&cores, snapshot.torus(), 45.0);
  let (bonds, used) = evaluate(
    &snapshot,
    &scene.history(STEP, &params),
    &cores,
    &edges,
    &params,
  );
  assert!(used);
  assert!(bonds[0].edge.dist < 25.0);
  assert!(
    bonds[0].stability.unwrap() > params.stability_max,
    "{bonds:?}"
  );
  assert!(!bonds[0].rigid && !bonds[0].moving, "{bonds:?}");
}
