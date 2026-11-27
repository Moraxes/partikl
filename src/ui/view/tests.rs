use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::ui::handle_mouse_input;
use crate::ui::test_util::*;
use bevy::camera::OrthographicProjection;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::time::TimeUpdateStrategy;
use partikl_analysis::{History, Params, synth};

const FRAME: Duration = Duration::from_millis(50);
const VIEWPORT: Vec2 = Vec2::new(1280.0, 720.0);

fn observation(scene: synth::Scene) -> crate::observe::Observation {
  let params = Params::default();
  let snapshot = scene.snapshot(synth::STEP, &params);
  let analysis = partikl_analysis::analyze(&snapshot, &History::new(0), &params);
  crate::observe::Observation { analysis, snapshot }
}

/// Aplikacja z kamerą w `(300, -200)` o skali `zoom_base^1` i wynikiem analizy sceny.
fn app_with(scene: synth::Scene) -> (App, Entity) {
  let mut app = input_app();
  app
    .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
    .init_resource::<Selection>()
    .init_resource::<StructureView>()
    .insert_resource(Observed(Some(Arc::new(observation(scene)))))
    .add_systems(Update, (handle_mouse_input, drive_view).chain());
  let camera = app
    .world_mut()
    .spawn((
      MainCamera {
        zoom_base: 1.125,
        zoom_exponent: 1,
      },
      Transform::from_xyz(300.0, -200.0, 1000.0),
      Projection::from(OrthographicProjection {
        scale: 1.125,
        ..OrthographicProjection::default_2d()
      }),
    ))
    .id();
  (app, camera)
}

fn pose(app: &App, camera: Entity) -> Pose {
  let transform = app.world().get::<Transform>(camera).unwrap();
  let Projection::Orthographic(p) = app.world().get::<Projection>(camera).unwrap() else {
    panic!("kamera nie jest ortograficzna");
  };
  Pose {
    center: transform.translation.truncate(),
    scale: p.scale,
  }
}

fn frames(app: &mut App, n: usize) {
  for _ in 0..n {
    app.update();
    clear_input(app);
  }
}

fn select(app: &mut App, index: Option<u32>) {
  app.world_mut().resource_mut::<Selection>().0 = index;
}

/// Środek struktury 0 w świecie.
fn structure_center(app: &App) -> Vec2 {
  let o = app.world().resource::<Observed>().0.clone().unwrap();
  structure_bounds(&o.analysis, &o.analysis.structures[0], o.snapshot.world)
    .unwrap()
    .0
}

fn send_wheel(app: &mut App, y: f32) {
  let window = app
    .world_mut()
    .query_filtered::<Entity, With<Window>>()
    .single(app.world())
    .unwrap();
  app.world_mut().write_message(MouseWheel {
    unit: MouseScrollUnit::Line,
    x: 0.0,
    y,
    window,
    phase: TouchPhase::Moved,
  });
}

// --- czyste funkcje ---

#[test]
fn ease_out_starts_slow_to_end_fast() {
  assert_eq!(ease_out(0.0), 0.0);
  assert_eq!(ease_out(1.0), 1.0);
  assert_eq!(ease_out(2.0), 1.0);
  assert!((ease_out(0.5) - 0.875).abs() < 1e-6);
  // Rośnie, a przyrost maleje (hamowanie na końcu).
  assert!(ease_out(0.2) > 0.2 && ease_out(0.2) - ease_out(0.1) > ease_out(0.9) - ease_out(0.8));
}

#[test]
fn blend_is_linear_in_position_and_logarithmic_in_scale() {
  let from = Pose {
    center: Vec2::new(0.0, 10.0),
    scale: 1.0,
  };
  let to = Pose {
    center: Vec2::new(100.0, -10.0),
    scale: 4.0,
  };
  assert_eq!(blend(from, to, 0.0), from);
  let end = blend(from, to, 1.0);
  assert!(end.center.distance(to.center) < 1e-4 && (end.scale - 4.0).abs() < 1e-4);
  let mid = blend(from, to, 0.5);
  assert!(mid.center.distance(Vec2::new(50.0, 0.0)) < 1e-4);
  // Połowa drogi w skali logarytmicznej to średnia geometryczna.
  assert!((mid.scale - 2.0).abs() < 1e-4);
}

#[test]
fn fit_scale_makes_the_tighter_dimension_take_the_fraction() {
  // Prostokąt 640×100 na ekranie 1280×720: szerokość jest ciaśniejsza.
  let scale = fit_scale(Vec2::new(640.0, 100.0), VIEWPORT, 0.5);
  assert!((scale - 1.0).abs() < 1e-6);
  // Po tej skali zajmuje połowę szerokości, a w pionie mniej niż połowę.
  assert!((640.0 / scale / VIEWPORT.x - 0.5).abs() < 1e-6);
  assert!(100.0 / scale / VIEWPORT.y < 0.5);
  // Wysoki prostokąt: ciaśniejsza jest wysokość.
  let tall = fit_scale(Vec2::new(100.0, 360.0), VIEWPORT, 0.5);
  assert!((360.0 / tall / VIEWPORT.y - 0.5).abs() < 1e-6);
}

#[test]
fn transition_ends_exactly_on_the_target() {
  let from = Pose {
    center: Vec2::ZERO,
    scale: 1.0,
  };
  let to = Pose {
    center: Vec2::new(5.0, 5.0),
    scale: 0.25,
  };
  let mut t = Transition::new(from, to);
  assert_eq!(t.pose(), from);
  t.elapsed = 0.5 * TRANSITION_SECONDS;
  assert!(!t.finished());
  t.elapsed = TRANSITION_SECONDS;
  assert!(t.finished());
  assert!((t.pose().scale - 0.25).abs() < 1e-5);
}

#[test]
fn structure_pose_centres_and_fits_the_unwrapped_bounds() {
  let o = observation(synth::chain());
  let s = &o.analysis.structures[0];
  let (center, size) = structure_bounds(&o.analysis, s, o.snapshot.world).unwrap();
  let pose = structure_pose(&o.analysis, s, o.snapshot.world, VIEWPORT).unwrap();
  assert_eq!(pose.center, center);
  // Łańcuch jest szeroki: jego szerokość zajmuje połowę ekranu.
  assert!((size.x / pose.scale / VIEWPORT.x - VIEW_FRACTION).abs() < 1e-4);
}

#[test]
fn winding_structure_zooms_to_the_whole_world() {
  let o = observation(synth::winding_chain());
  let s = o
    .analysis
    .structures
    .iter()
    .find(|s| !s.winding.is_trivial())
    .expect("struktura z nawinięciem");
  let pose = structure_pose(&o.analysis, s, o.snapshot.world, VIEWPORT).unwrap();
  let whole = fit_scale(Vec2::from(o.snapshot.world), VIEWPORT, 1.0);
  assert!((pose.scale - whole).abs() < 1e-6);
}

// --- kamera w aplikacji ---

#[test]
fn selecting_a_structure_flies_closer_and_zooms_in() {
  let (mut app, camera) = app_with(synth::chain());
  let before = pose(&app, camera);
  let center = structure_center(&app);
  select(&mut app, Some(0));
  frames(&mut app, 20);
  let after = pose(&app, camera);
  assert!(after.center.distance(center) < before.center.distance(center));
  assert!(after.center.distance(center) < 1.0, "{after:?} {center}");
  assert!(after.scale < before.scale);
  assert!(app.world().resource::<StructureView>().active());
}

#[test]
fn transition_is_gradual() {
  let (mut app, camera) = app_with(synth::chain());
  let before = pose(&app, camera);
  select(&mut app, Some(0));
  frames(&mut app, 2);
  let early = pose(&app, camera);
  // Po krótkiej chwili kamera już ruszyła, ale jeszcze nie dotarła.
  assert_ne!(early, before);
  assert!(early.center.distance(structure_center(&app)) > 1.0);
}

#[test]
fn deselecting_returns_to_the_remembered_view() {
  let (mut app, camera) = app_with(synth::chain());
  let before = pose(&app, camera);
  select(&mut app, Some(0));
  frames(&mut app, 20);
  select(&mut app, None);
  frames(&mut app, 20);
  let after = pose(&app, camera);
  assert!(after.center.distance(before.center) < 1e-2, "{after:?}");
  assert!((after.scale - before.scale).abs() < 1e-4);
  assert!(!app.world().resource::<StructureView>().active());
  assert_eq!(
    app.world().get::<MainCamera>(camera).unwrap().zoom_exponent,
    1
  );
}

#[test]
fn switching_structures_flies_from_the_current_state() {
  let (mut app, camera) = app_with(synth::two_grains());
  let count = app
    .world()
    .resource::<Observed>()
    .0
    .as_ref()
    .unwrap()
    .analysis
    .structures
    .len();
  assert!(count >= 2, "scena ma {count} struktur");
  select(&mut app, Some(0));
  frames(&mut app, 20);
  let first = pose(&app, camera);
  select(&mut app, Some(1));
  frames(&mut app, 2);
  // Przelot startuje z bieżącego widoku (bez skoku) i jeszcze trwa.
  let mid = pose(&app, camera);
  assert!(mid.center.distance(first.center) < 400.0);
  frames(&mut app, 20);
  assert_ne!(pose(&app, camera).center, first.center);
  // Powrót prowadzi do widoku sprzed pierwszego wyboru, nie do pośredniego.
  select(&mut app, None);
  frames(&mut app, 20);
  assert!(pose(&app, camera).center.distance(Vec2::new(300.0, -200.0)) < 1e-2);
}

#[test]
fn wheel_in_structure_view_zooms_continuously_without_touching_the_exponent() {
  let (mut app, camera) = app_with(synth::chain());
  select(&mut app, Some(0));
  frames(&mut app, 20);
  let before = pose(&app, camera);
  send_wheel(&mut app, 1.0);
  frames(&mut app, 1);
  let after = pose(&app, camera);
  assert!(after.scale < before.scale);
  assert!((after.scale / before.scale - 1.0 / 1.125).abs() < 1e-3);
  // Środek struktury zostaje na miejscu.
  assert!(after.center.distance(before.center) < 1e-3);
  assert_eq!(
    app.world().get::<MainCamera>(camera).unwrap().zoom_exponent,
    1
  );
}

#[test]
fn wheel_during_the_flight_is_not_undone() {
  let (mut app, camera) = app_with(synth::chain());
  let (mut plain, plain_camera) = app_with(synth::chain());
  select(&mut app, Some(0));
  select(&mut plain, Some(0));
  frames(&mut app, 2);
  frames(&mut plain, 2);
  send_wheel(&mut app, 3.0);
  frames(&mut app, 30);
  frames(&mut plain, 30);
  assert!(pose(&app, camera).scale < pose(&plain, plain_camera).scale);
}

#[test]
fn left_drag_in_structure_view_does_not_move_the_camera() {
  let (mut app, camera) = app_with(synth::chain());
  select(&mut app, Some(0));
  frames(&mut app, 20);
  let before = pose(&app, camera);
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .press(MouseButton::Left);
  app
    .world_mut()
    .write_message(bevy::input::mouse::MouseMotion {
      delta: Vec2::new(30.0, 10.0),
    });
  frames(&mut app, 1);
  assert_eq!(pose(&app, camera), before);
  let cursor = app
    .world_mut()
    .query_filtered::<&bevy::window::CursorOptions, With<PrimaryWindow>>()
    .single(app.world())
    .unwrap();
  assert!(cursor.visible);
}

#[test]
fn left_drag_without_selection_still_pans() {
  let (mut app, camera) = app_with(synth::chain());
  let before = pose(&app, camera);
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .press(MouseButton::Left);
  app
    .world_mut()
    .write_message(bevy::input::mouse::MouseMotion {
      delta: Vec2::new(30.0, 10.0),
    });
  frames(&mut app, 1);
  assert_ne!(pose(&app, camera).center, before.center);
}
