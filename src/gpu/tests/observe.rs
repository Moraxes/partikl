//! Podgląd struktur w aplikacji bez okna: historia w biegu, analiza po pauzie, etykiety na GPU,
//! przygaszenie cząstek spoza wybranej struktury na obrazie.

use std::time::{Duration, Instant};

use super::*;
use crate::gpu::headless::Offscreen;
use crate::observe::{ColorMode, ObservePlugin, Observed, Observer, Selection};
use partikl_analysis::{NONE, StructureKind, synth};

/// Łańcuch jąder z danych syntetycznych jako cząstki GPU; siły i rozsuwanie, które rozpychałyby
/// krople, wyłączone.
fn chain_harness() -> Option<(Harness, Vec<Option<u32>>)> {
  let scene = synth::chain();
  let snap = scene.snapshot(0, &partikl_analysis::Params::default());
  let particles: Vec<GpuParticle> = (0..snap.len())
    .map(|i| GpuParticle {
      pos: snap.pos[i],
      vel: [0.0, 0.0],
      species: snap.species[i],
      id: snap.id[i],
    })
    .collect();
  let mut spec = zero_forces(spec(&mut StdRng::seed_from_u64(1), 3));
  spec.params.separation_stiffness = 0.0;
  spec.params.cohesion_stiffness = 0.0;
  spec.params.alignment_rate = 0.0;
  // Krople syntetyczne są gęstsze, niż pozwala rozsuwanie nakładających się (rozleciałyby się).
  spec.params.repulsion_radius = 0.0;
  let world = Vec2::from(scene.world);
  let harness = Harness::with_setup(
    SimOptions::default(),
    spec,
    particles,
    world,
    Some(Offscreen {
      size: (world * 2.0).as_uvec2(),
      quality: RenderQuality::default(),
      app_colors: false,
      real_time: false,
    }),
    |app| {
      app.add_plugins(ObservePlugin);
    },
  )?;
  Some((harness, scene.truth_labels()))
}

/// Klatki aż do `done` (najwyżej 30 s).
fn update_until(harness: &mut Harness, mut done: impl FnMut(&mut Harness) -> bool) {
  let deadline = Instant::now() + Duration::from_secs(30);
  while !done(harness) {
    assert!(Instant::now() < deadline, "nie doczekałem się");
    harness.update();
  }
}

/// Jasne piksele (którykolwiek kanał powyżej progu).
fn lit(pixels: &[u8], threshold: u8) -> usize {
  pixels
    .chunks(4)
    .filter(|p| p[..3].iter().any(|&c| c > threshold))
    .count()
}

#[test]
fn pause_analyses_the_state_and_labels_particles() {
  let Some((mut harness, truth)) = chain_harness() else {
    return;
  };
  // Bieg: historia zbiera migawki.
  for _ in 0..12 {
    harness.step(25);
    harness.update();
  }
  assert!(harness.world().resource::<Observer>().history.len() >= 4);

  harness
    .world()
    .resource_mut::<NextState<SimState>>()
    .set(SimState::Paused);
  update_until(&mut harness, |h| {
    h.world().resource::<Observed>().0.is_some()
  });
  let observed = harness.world().resource::<Observed>().0.clone().unwrap();
  let a = &observed.analysis;
  assert!(a.has_history, "analiza bez historii");
  let objects: Vec<_> = a
    .structures
    .iter()
    .filter(|s| s.kind == StructureKind::Object)
    .collect();
  assert_eq!(objects.len(), 1, "{:?}", a.structures);
  assert_eq!(objects[0].cores.len(), 12);

  // Etykiety na GPU: członkowie łańcucha w strukturze 0.
  for _ in 0..4 {
    harness.update();
  }
  let bytes = harness.read_buffer(|sim| sim.labels.clone());
  let labels: Vec<[u32; 2]> = bytemuck::pod_collect_to_vec(&bytes);
  for (id, label) in labels.iter().enumerate() {
    if truth[id].is_some() {
      assert_eq!(label[0], 0, "cząstka {id}");
    }
  }
  assert!(labels.iter().any(|l| l[0] == NONE), "gaz bez etykiety");

  // Wybór struktury przygasza resztę: mniej jasnych pikseli, ale łańcuch zostaje.
  let before = lit(&harness.target_pixels(), 150);
  harness.world().resource_mut::<Selection>().0 = Some(0);
  *harness.world().resource_mut::<ColorMode>() = ColorMode::Structure;
  for _ in 0..4 {
    harness.update();
  }
  let after = lit(&harness.target_pixels(), 60);
  assert!(after > 0, "wybrana struktura niewidoczna");
  assert!(
    after < before,
    "reszta nie przygaszona: {after} vs {before}"
  );

  // Wznowienie czyści wynik i wybór.
  harness
    .world()
    .resource_mut::<NextState<SimState>>()
    .set(SimState::Running);
  harness.update();
  harness.update();
  assert!(harness.world().resource::<Observed>().0.is_none());
  assert_eq!(harness.world().resource::<Selection>().0, None);
}
