use std::sync::Arc;

use super::*;
use crate::observe::Observation;
use crate::ui::test_util::*;
use partikl_analysis::{Core, History, Params, synth};

fn observation(scene: synth::Scene) -> Observation {
  let params = Params::default();
  let snapshot = scene.snapshot(synth::STEP, &params);
  let analysis = partikl_analysis::analyze(&snapshot, &History::new(0), &params);
  Observation { analysis, snapshot }
}

/// Dwa jądra po obu stronach szwu świata połączone krawędzią o danym obrazie.
fn two_cores(image: [i32; 2]) -> Analysis {
  let core = |x: f64| Core {
    members: vec![0],
    center: [x, 0.0],
    composition: vec![1],
    ..Core::default()
  };
  let mut analysis = Analysis::default();
  analysis.cores.cores = vec![core(-45.0), core(45.0)];
  analysis.bonds = vec![Bond {
    edge: Edge {
      a: 0,
      b: 1,
      image,
      dist: 10.0,
    },
    rigid: true,
    ..Bond::default()
  }];
  analysis
}

#[test]
fn graph_mode_cycles_skeleton_bonds_off() {
  let mut mode = GraphMode::Off;
  let mut seen = Vec::new();
  for _ in 0..3 {
    mode = mode.next();
    seen.push(mode);
  }
  assert_eq!(
    seen,
    [GraphMode::Skeleton, GraphMode::Bonds, GraphMode::Off]
  );
}

#[test]
fn geometry_has_content_with_result_and_none_when_off() {
  let observation = observation(synth::chain());
  let world = observation.snapshot.world;
  for mode in [GraphMode::Skeleton, GraphMode::Bonds] {
    let geometry = build_geometry(&observation.analysis, world, mode, &[], None);
    assert!(!geometry.is_empty(), "{mode:?}");
    assert_eq!(geometry.positions.len(), geometry.colors.len());
    assert!(
      geometry
        .indices
        .iter()
        .all(|&i| (i as usize) < geometry.positions.len())
    );
  }
  assert!(build_geometry(&observation.analysis, world, GraphMode::Off, &[], None).is_empty());
  assert!(build_geometry(&Analysis::default(), world, GraphMode::Skeleton, &[], None).is_empty());
}

#[test]
fn seam_edge_is_drawn_in_two_pieces() {
  let world = [100.0, 100.0];
  let plain = build_geometry(&two_cores([0, 0]), world, GraphMode::Bonds, &[], None);
  let seam = build_geometry(&two_cores([1, 0]), world, GraphMode::Bonds, &[], None);
  // Jeden prostokąt więcej (4 wierzchołki).
  assert_eq!(seam.positions.len(), plain.positions.len() + 4);
}

#[test]
fn skeleton_includes_edges_without_bond() {
  let mut analysis = two_cores([0, 0]);
  analysis.bonds.clear();
  analysis.graphs.rng = vec![Edge {
    a: 0,
    b: 1,
    ..Edge::default()
  }];
  let world = [100.0, 100.0];
  let skeleton = build_geometry(&analysis, world, GraphMode::Skeleton, &[], None);
  let bonds = build_geometry(&analysis, world, GraphMode::Bonds, &[], None);
  assert!(skeleton.positions.len() > bonds.positions.len());
}

fn graph_app() -> App {
  let mut app = input_app();
  app
    .init_resource::<Assets<Mesh>>()
    .init_resource::<Assets<ColorMaterial>>()
    .init_resource::<GraphMode>()
    .init_resource::<Observed>()
    .add_systems(Startup, spawn_graph)
    .add_systems(Update, rebuild_graph);
  app.update();
  app
}

fn graph_vertices(app: &mut App) -> (usize, Visibility) {
  let world = app.world_mut();
  let (mesh, visibility) = world
    .query_filtered::<(&Mesh2d, &Visibility), With<GraphView>>()
    .single(world)
    .unwrap();
  let (mesh, visibility) = (mesh.0.clone(), *visibility);
  let count = world
    .resource::<Assets<Mesh>>()
    .get(&mesh)
    .unwrap()
    .count_vertices();
  (count, visibility)
}

#[test]
fn graph_mesh_follows_result_and_mode() {
  let mut app = graph_app();
  assert_eq!(graph_vertices(&mut app).0, 0);

  *app.world_mut().resource_mut::<GraphMode>() = GraphMode::Skeleton;
  app.update();
  assert_eq!(
    graph_vertices(&mut app).0,
    0,
    "bez wyniku siatka jest pusta"
  );

  app.world_mut().resource_mut::<Observed>().0 = Some(Arc::new(observation(synth::chain())));
  app.update();
  let (count, visibility) = graph_vertices(&mut app);
  assert!(count > 0);
  assert_ne!(visibility, Visibility::Hidden);

  *app.world_mut().resource_mut::<GraphMode>() = GraphMode::Off;
  app.update();
  assert_eq!(graph_vertices(&mut app).0, 0);

  *app.world_mut().resource_mut::<GraphMode>() = GraphMode::Bonds;
  app.update();
  assert!(graph_vertices(&mut app).0 > 0);
  app.world_mut().resource_mut::<Observed>().0 = None;
  app.update();
  assert_eq!(graph_vertices(&mut app).0, 0);
}

#[test]
fn zoom_draws_core_rings_instead_of_discs_even_when_graph_off() {
  let observation = observation(synth::chain());
  let analysis = &observation.analysis;
  let world = observation.snapshot.world;
  let cores = analysis.cores.cores.len();
  assert!(cores > 0);
  let off = build_geometry(analysis, world, GraphMode::Off, &[], Some(0.5));
  // Same okręgi: każdy to pierścień z czworokątów, bez wachlarza środka dysku.
  assert!(!off.is_empty());
  assert_eq!(off.positions.len() % 4, 0);
  assert!(
    off
      .colors
      .iter()
      .all(|c| *c == CORE_RING_COLOR.to_f32_array())
  );
  let plain = build_geometry(analysis, world, GraphMode::Skeleton, &[], None);
  let zoomed = build_geometry(analysis, world, GraphMode::Skeleton, &[], Some(0.5));
  let discs = cores * (NODE_SIDES + 1);
  assert_eq!(
    zoomed.positions.len() - off.positions.len(),
    plain.positions.len() - discs,
    "w zoomie krawędzie te same, dyski zastąpione okręgami"
  );
}

#[test]
fn core_rings_rebuild_only_after_noticeable_rescale() {
  assert!(!needs_rescale(1.0, 1.05));
  assert!(!needs_rescale(1.0, 0.95));
  assert!(needs_rescale(1.0, 1.3));
  assert!(needs_rescale(1.0, 0.7));
}
