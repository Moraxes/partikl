use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::ui::MainCamera;
use crate::ui::test_util::*;
use crate::ui::view::drive_view;
use bevy::camera::OrthographicProjection;
use bevy::time::TimeUpdateStrategy;
use partikl_analysis::{History, synth};

fn observation(scene: synth::Scene) -> Observation {
  let params = partikl_analysis::Params::default();
  let snapshot = scene.snapshot(synth::STEP, &params);
  let analysis = partikl_analysis::analyze(&snapshot, &History::new(0), &params);
  Observation { analysis, snapshot }
}

/// Środek jądra `i` jako punkt świata.
fn center(o: &Observation, i: usize) -> Vec2 {
  let c = o.analysis.cores.cores[i].center;
  Vec2::new(c[0] as f32, c[1] as f32)
}

/// Punkt w połowie drogi między jądrami: na krawędzi, poza jądrami.
fn between(o: &Observation, a: usize, b: usize) -> Vec2 {
  (center(o, a) + center(o, b)) * 0.5
}

/// Wiersz cząstki gazu daleko od łańcucha.
fn far_gas_row(o: &Observation) -> usize {
  (0..o.snapshot.len())
    .find(|&i| {
      let id = o.snapshot.id[i] as usize;
      o.analysis.cores.labels[id] == partikl_analysis::NONE && o.snapshot.pos[i][1].abs() > 100.0
    })
    .expect("gaz daleko od łańcucha")
}

/// Indeks krawędzi grafu między sąsiednimi jądrami łańcucha.
fn chain_edge(o: &Observation) -> (usize, usize, usize) {
  let (i, bond) = o
    .analysis
    .bonds
    .iter()
    .enumerate()
    .find(|(_, b)| b.edge.dist < 30.0)
    .expect("krawędź łańcucha");
  (i, bond.edge.a as usize, bond.edge.b as usize)
}

// --- trafienie ---

#[test]
fn core_beats_edge_and_particle() {
  let o = observation(synth::chain());
  // Punkt na jądrze leży też na krawędziach i na cząstkach jądra, ale wygrywa jądro.
  let hit = pick_element(&o, GraphMode::Skeleton, center(&o, 3), 1.0);
  assert!(matches!(hit, Some(Element::Core(_))), "{hit:?}");
}

#[test]
fn edge_beats_particle_and_needs_a_visible_graph() {
  let o = observation(synth::chain());
  let (index, a, b) = chain_edge(&o);
  let mid = between(&o, a, b);
  assert_eq!(
    pick_element(&o, GraphMode::Skeleton, mid, 1.0),
    Some(Element::Edge(index as u32))
  );
  // Bez grafu krawędzie nie są klikalne.
  assert!(!matches!(
    pick_element(&o, GraphMode::Off, mid, 1.0),
    Some(Element::Edge(_))
  ));
}

#[test]
fn a_loose_particle_is_picked_when_nothing_else_is_near() {
  let o = observation(synth::chain());
  let row = far_gas_row(&o);
  let at = Vec2::from(o.snapshot.pos[row]);
  assert_eq!(
    pick_element(&o, GraphMode::Skeleton, at, 1.0),
    Some(Element::Particle(row as u32))
  );
}

#[test]
fn hit_radius_scales_with_the_pixel_size() {
  let o = observation(synth::chain());
  let core = &o.analysis.cores.cores[3];
  let just_outside = center(&o, 3) + Vec2::new(0.0, core_radius(core) + 3.0 * 4.0);
  // Przy dużym pikselu (oddalony widok) trafienie sięga dalej niż przy małym.
  assert_eq!(
    pick_element(&o, GraphMode::Off, just_outside, 4.0),
    Some(Element::Core(3))
  );
  assert_ne!(
    pick_element(&o, GraphMode::Off, just_outside, 0.01),
    Some(Element::Core(3))
  );
}

#[test]
fn empty_space_hits_nothing() {
  let o = observation(synth::gas());
  // Gaz gęsty tylko średnio: punkt w miejscu bez cząstek w promieniu trafienia.
  let torus = o.snapshot.torus();
  let empty = (0..40)
    .flat_map(|x| (0..40).map(move |y| Vec2::new(x as f32 * 20.0 - 400.0, y as f32 * 20.0 - 400.0)))
    .find(|p| {
      (0..o.snapshot.len())
        .all(|i| torus.dist([f64::from(p.x), f64::from(p.y)], o.snapshot.pos_f64(i)) > 8.0)
    })
    .expect("puste miejsce");
  assert_eq!(pick_element(&o, GraphMode::Skeleton, empty, 1.0), None);
}

// --- klik lewym przyciskiem ---

fn app_with(scene: synth::Scene) -> App {
  let mut app = input_app();
  app
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
      50,
    )))
    .init_resource::<Selection>()
    .init_resource::<StructureView>()
    .init_resource::<CursorWorld>()
    .init_resource::<Picked>()
    .insert_resource(GraphMode::Skeleton)
    .insert_resource(Observed(Some(Arc::new(observation(scene)))))
    .add_systems(
      Update,
      (drive_view, clear_stale, pick_on_left_click).chain(),
    );
  app.world_mut().spawn((
    MainCamera {
      zoom_base: 1.125,
      zoom_exponent: 1,
    },
    Transform::from_xyz(0.0, 0.0, 1000.0),
    Projection::from(OrthographicProjection {
      scale: 1.125,
      ..OrthographicProjection::default_2d()
    }),
  ));
  app
}

fn frames(app: &mut App, n: usize) {
  for _ in 0..n {
    app.update();
    clear_input(app);
  }
}

fn left_click(app: &mut App, at: Vec2) {
  app.world_mut().resource_mut::<CursorWorld>().0 = Some((at, 1.0));
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .press(MouseButton::Left);
  frames(app, 1);
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .release(MouseButton::Left);
  clear_input(app);
}

fn picked(app: &App) -> Option<Element> {
  app.world().resource::<Picked>().0
}

fn observed(app: &App) -> Arc<Observation> {
  app.world().resource::<Observed>().0.clone().unwrap()
}

#[test]
fn left_click_outside_structure_view_picks_nothing() {
  let mut app = app_with(synth::chain());
  let o = observed(&app);
  left_click(&mut app, center(&o, 3));
  assert_eq!(picked(&app), None);
}

#[test]
fn left_click_in_structure_view_picks_in_priority_order() {
  let mut app = app_with(synth::chain());
  let o = observed(&app);
  app.world_mut().resource_mut::<Selection>().0 = Some(0);
  frames(&mut app, 20);

  left_click(&mut app, center(&o, 3));
  assert!(matches!(picked(&app), Some(Element::Core(_))));

  let (index, a, b) = chain_edge(&o);
  left_click(&mut app, between(&o, a, b));
  assert_eq!(picked(&app), Some(Element::Edge(index as u32)));

  let row = far_gas_row(&o);
  left_click(&mut app, Vec2::from(o.snapshot.pos[row]));
  assert_eq!(picked(&app), Some(Element::Particle(row as u32)));
}

#[test]
fn click_in_empty_space_closes_the_card() {
  let mut app = app_with(synth::chain());
  let o = observed(&app);
  app.world_mut().resource_mut::<Selection>().0 = Some(0);
  frames(&mut app, 20);
  left_click(&mut app, center(&o, 3));
  assert!(picked(&app).is_some());
  // Obok łańcucha: gaz omija jądra w odległości 60, więc nic tu nie leży.
  left_click(&mut app, center(&o, 3) + Vec2::new(0.0, 30.0));
  assert_eq!(picked(&app), None);
}

#[test]
fn changing_the_selection_closes_the_card() {
  let mut app = app_with(synth::chain());
  let o = observed(&app);
  app.world_mut().resource_mut::<Selection>().0 = Some(0);
  frames(&mut app, 20);
  left_click(&mut app, center(&o, 3));
  assert!(picked(&app).is_some());
  app.world_mut().resource_mut::<Selection>().0 = None;
  frames(&mut app, 1);
  assert_eq!(picked(&app), None);
}

// --- treść kart ---

#[test]
fn composition_shares_sum_to_one_and_skip_empty_species() {
  let shares = composition_shares(&[6, 0, 14]);
  assert_eq!(shares.len(), 2);
  assert!((shares.iter().map(|s| s.1).sum::<f32>() - 1.0).abs() < 1e-6);
  assert_eq!(shares[1].0, 2);
}

#[test]
fn cards_describe_each_element_kind() {
  let o = observation(synth::chain());
  let core = element_text(&o, Element::Core(3));
  assert!(core.contains("core #3") && core.contains("neighbours") && core.contains("class"));
  assert!(core.contains("no history"), "{core}");
  let (index, a, b) = chain_edge(&o);
  let bond = element_text(&o, Element::Edge(index as u32));
  assert!(
    bond.contains(&format!("#{a} - #{b}")) && bond.contains("distance"),
    "{bond}"
  );
  assert!(bond.contains("in ring 20-40"), "{bond}");
  let row = far_gas_row(&o);
  let particle = element_text(&o, Element::Particle(row as u32));
  assert!(
    particle.contains("species") && particle.contains("gas"),
    "{particle}"
  );
  // Nieistniejący element: pusty tekst bez paniki.
  assert!(element_text(&o, Element::Core(9999)).is_empty());
}

#[test]
fn anchors_lie_on_the_elements() {
  let o = observation(synth::chain());
  let (anchor, radius) = element_anchor(&o, Element::Core(3)).unwrap();
  assert!(anchor.distance(center(&o, 3)) < 1e-4 && radius > 0.0);
  let (index, a, b) = chain_edge(&o);
  let (mid, half) = element_anchor(&o, Element::Edge(index as u32)).unwrap();
  assert!(mid.distance(between(&o, a, b)) < 1e-3 && half > 0.0);
  assert_eq!(element_anchor(&o, Element::Particle(u32::MAX)), None);
}
