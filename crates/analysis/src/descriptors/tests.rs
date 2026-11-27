use super::*;
use crate::params::Params;
use crate::pipeline::analyze;
use crate::snapshot::History;
use crate::synth::{self, STEP, Scene};
use rand::prelude::*;

fn run(scene: &Scene) -> (Snapshot, Analysis) {
  let params = Params::default();
  let snapshot = scene.snapshot(STEP, &params);
  let analysis = analyze(&snapshot, &scene.history(STEP, &params), &params);
  (snapshot, analysis)
}

/// Opis jedynego obiektu sceny.
fn only_object(scene: &Scene) -> ObjectDescriptor {
  let (snapshot, a) = run(scene);
  assert_eq!(a.structures.len(), 1, "{:?}", a.structures);
  assert_eq!(a.structures[0].kind, StructureKind::Object);
  describe_structure(&a, &snapshot, 0)
}

/// Te same cząstki z inną numeracją: id przepermutowane, wiersze przetasowane, świat przesunięty.
fn renumbered(snapshot: &Snapshot, seed: u64) -> Snapshot {
  let mut rng = StdRng::seed_from_u64(seed);
  let mut perm: Vec<u32> = (0..snapshot.len() as u32).collect();
  perm.shuffle(&mut rng);
  let mut rows: Vec<usize> = (0..snapshot.len()).collect();
  rows.shuffle(&mut rng);
  let moved = snapshot.translated([137.3, -211.9]);
  Snapshot {
    pos: rows.iter().map(|&i| moved.pos[i]).collect(),
    vel: rows.iter().map(|&i| moved.vel[i]).collect(),
    species: rows.iter().map(|&i| moved.species[i]).collect(),
    id: rows.iter().map(|&i| perm[moved.id[i] as usize]).collect(),
    ..moved
  }
}

#[test]
fn chain_is_long_thin_and_has_two_leaves() {
  let d = only_object(&synth::chain());
  assert_eq!(d.cores, 12);
  assert!(d.chainness > 0.9, "{}", d.chainness);
  assert_eq!(d.leaves, 2);
  assert_eq!(d.holes, Some(0));
  assert!(d.anisotropy.unwrap() > 0.95, "{:?}", d.anisotropy);
  assert!(d.rg.unwrap() > 50.0 && d.rg_norm.unwrap() > 3.0);
  assert!((d.species_share.iter().sum::<f64>() - 1.0).abs() < 1e-9);
  assert!(d.multispecies);
  assert_eq!(d.radial_profile.len(), PROFILE_RINGS);
  assert_eq!(d.winding_rank, 0);
}

#[test]
fn ring_has_one_hole_and_no_leaves() {
  let d = only_object(&synth::ring());
  assert_eq!(d.holes, Some(1));
  assert_eq!(d.leaves, 0);
  assert!(d.chainness < 0.6, "{}", d.chainness);
  assert!(d.anisotropy.unwrap() < 0.2, "{:?}", d.anisotropy);
}

#[test]
fn chain_and_bent_chain_differ_from_ring_in_wl_hash() {
  let chain = only_object(&synth::chain());
  let bent = only_object(&synth::bent_chain());
  let ring = only_object(&synth::ring());
  assert_ne!(chain.wl_hash, ring.wl_hash);
  assert_ne!(bent.wl_hash, ring.wl_hash);
  assert_ne!(chain.wl_hash, bent.wl_hash);
  assert_eq!(bent.leaves, 2);
  assert_eq!(bent.holes, Some(0));
}

#[test]
fn wl_hash_does_not_depend_on_numbering() {
  let params = Params::default();
  for scene in [synth::chain(), synth::bent_chain(), synth::ring()] {
    let (snapshot, a) = run(&scene);
    let want = describe_structure(&a, &snapshot, 0);
    for seed in 0..3 {
      let other = renumbered(&snapshot, seed);
      let b = analyze(&other, &History::new(0), &params);
      assert_eq!(b.structures.len(), 1);
      let got = describe_structure(&b, &other, 0);
      assert_eq!(got.wl_hash, want.wl_hash, "seed {seed}");
      assert_eq!(got.leaves, want.leaves);
      assert_eq!(got.holes, want.holes);
    }
  }
}

#[test]
fn flock_has_high_polar_order() {
  let d = only_object(&synth::flock());
  assert!(d.polar > 0.9, "{}", d.polar);
  assert_eq!(d.motion_kind, MotionKind::Polar);
  assert!(d.species_share[0] > 0.95);
  assert!(!d.multispecies);
}

#[test]
fn vortex_has_rotation_and_a_hole() {
  let d = only_object(&synth::vortex());
  assert!(d.omega.abs() > 0.3, "{}", d.omega);
  assert_eq!(d.holes, Some(1));
}

#[test]
fn winding_structures_have_no_shape_measures() {
  let (snapshot, a) = run(&synth::winding_chain());
  let d = describe_structure(&a, &snapshot, 0);
  assert_eq!(d.winding_rank, 1);
  assert!(d.rg.is_none() && d.rg_norm.is_none() && d.anisotropy.is_none() && d.holes.is_none());
  assert!(d.radial_profile.is_empty());
  // Obiekt nie jest fazą, a faza nie ma opisu obiektowego z dziurami.
  let p = describe_phase(&a, &snapshot, 0).unwrap();
  assert_eq!(p.pattern, "band");
  assert_eq!(p.winding_rank, 1);
  assert!(p.n.is_none() && p.spacing.is_none());
}

#[test]
fn object_is_not_a_phase() {
  let (snapshot, a) = run(&synth::chain());
  assert!(describe_phase(&a, &snapshot, 0).is_none());
  assert!(describe_phases(&a, &snapshot).is_empty());
}

#[test]
fn lattice_is_a_triangular_phase() {
  let (snapshot, a) = run(&synth::triangular_lattice());
  let phases = describe_phases(&a, &snapshot);
  assert_eq!(phases.len(), 1, "{:?}", a.structures);
  let p = &phases[0];
  assert_eq!(p.n, Some(6));
  assert_eq!(p.pattern, "triangular");
  assert!(
    (p.spacing.unwrap() - synth::SPACING).abs() < 2.0,
    "{:?}",
    p.spacing
  );
  assert!((p.spacing_ratio.unwrap() - p.spacing.unwrap() / KERNEL_MIDDLE).abs() < 1e-12);
  assert!((p.basis.iter().sum::<f64>() - 1.0).abs() < 1e-9);
  assert!(p.basis.iter().all(|&x| x > 0.2), "{:?}", p.basis);
  // Siatka zajmuje prawie cały torus (węzły są losowe, więc jedno jądro ≈ komórka elementarna).
  let area = p.area_share.unwrap();
  assert!((0.85..=1.05).contains(&area), "{area}");
  assert!(p.particle_share > 0.9);
  assert!(p.defect_density.unwrap() < 0.1);
  assert_eq!(p.winding_rank, 2);
}

#[test]
fn two_grains_are_two_phases_with_defects() {
  let (snapshot, a) = run(&synth::two_grains());
  let phases = describe_phases(&a, &snapshot);
  assert_eq!(phases.len(), 2);
  assert!(phases.iter().all(|p| p.n == Some(6)));
  assert!(phases.iter().all(|p| p.defect_density.unwrap() > 0.0));
  assert!(phases.iter().map(|p| p.particle_share).sum::<f64>() < 1.0);
}

/// Pomiar czasu dla 100 tys. cząstek: siatka 4000 kropli i wiele krótkich łańcuchów.
#[test]
#[ignore = "pomiar czasu: --ignored --nocapture"]
fn timing_100k() {
  let mut scene = Scene::new([3840.0, 2160.0], 3, 31);
  for j in 0..40 {
    for i in 0..80 {
      let x = -1700.0 + (i as f64 + 0.5 * (j % 2) as f64) * synth::SPACING;
      let y = -1000.0 + j as f64 * synth::SPACING * 0.866;
      scene.fixed_droplet([x, y], (i + j) as u32 % 3);
    }
  }
  // Łańcuchy po 6 jąder w wolnej części świata.
  for row in 0..20 {
    for col in 0..12 {
      for k in 0..6 {
        let x = -1700.0 + col as f64 * 280.0 + k as f64 * synth::SPACING;
        let y = -150.0 + row as f64 * 60.0;
        scene.fixed_droplet([x, y], k % 3);
      }
    }
  }
  scene.gas(7_000.0 / (3840.0 * 2160.0), 10.0);
  let params = Params::default();
  let snapshot = scene.snapshot(STEP, &params);
  let a = analyze(&snapshot, &History::new(0), &params);
  let t = std::time::Instant::now();
  let objects = describe_structures(&a, &snapshot);
  let phases = describe_phases(&a, &snapshot);
  eprintln!(
    "N = {}, struktur {}, obiektów {}, faz {}, deskryptory {:?}",
    snapshot.len(),
    a.structures.len(),
    objects.len(),
    phases.len(),
    t.elapsed()
  );
  assert!(t.elapsed().as_secs_f64() < 1.0);
}
