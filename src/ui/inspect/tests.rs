use std::sync::Arc;

use super::*;
use crate::ui::test_util::*;
use partikl_analysis::{History, Params, synth};

fn observation(scene: synth::Scene) -> Observation {
  let params = Params::default();
  let snapshot = scene.snapshot(synth::STEP, &params);
  let analysis = partikl_analysis::analyze(&snapshot, &History::new(0), &params);
  Observation { analysis, snapshot }
}

/// Aplikacja z systemami wejścia podglądu i wynikiem analizy sceny (bez okna i kamery).
fn app_with(scene: synth::Scene) -> App {
  let mut app = input_app();
  app
    .init_resource::<ColorMode>()
    .init_resource::<GraphMode>()
    .init_resource::<PanelVisible>()
    .init_resource::<Selection>()
    .init_resource::<CursorWorld>()
    .insert_resource(Observed(Some(Arc::new(observation(scene)))))
    .add_systems(Update, (handle_inspect_keys, pick_on_right_click).chain());
  app
}

fn press(app: &mut App, key: KeyCode) {
  app
    .world_mut()
    .resource_mut::<ButtonInput<KeyCode>>()
    .press(key);
  app.update();
  app
    .world_mut()
    .resource_mut::<ButtonInput<KeyCode>>()
    .release(key);
  clear_input(app);
}

fn right_click(app: &mut App, at: Vec2) {
  app.world_mut().resource_mut::<CursorWorld>().0 = Some((at, 1.0));
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .press(MouseButton::Right);
  app.update();
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .release(MouseButton::Right);
  clear_input(app);
}

#[test]
fn tab_cycles_structures_both_ways() {
  assert_eq!(step_selection(None, 0, false), None);
  assert_eq!(step_selection(None, 3, false), Some(0));
  assert_eq!(step_selection(None, 3, true), Some(2));
  assert_eq!(step_selection(Some(2), 3, false), Some(0));
  assert_eq!(step_selection(Some(0), 3, true), Some(2));
}

#[test]
fn keys_switch_views_and_tab_selects() {
  let mut app = app_with(synth::chain());
  press(&mut app, KeyCode::KeyV);
  assert_ne!(*app.world().resource::<ColorMode>(), ColorMode::default());
  let graph = *app.world().resource::<GraphMode>();
  press(&mut app, KeyCode::KeyG);
  assert_ne!(*app.world().resource::<GraphMode>(), graph);
  let panel = app.world().resource::<PanelVisible>().0;
  press(&mut app, KeyCode::KeyL);
  assert_ne!(app.world().resource::<PanelVisible>().0, panel);
  press(&mut app, KeyCode::Tab);
  assert_eq!(app.world().resource::<Selection>().0, Some(0));
}

#[test]
fn right_click_on_a_core_selects_and_elsewhere_deselects() {
  let scene = synth::chain();
  let center = scene.truth[3].center;
  let mut app = app_with(scene);
  right_click(&mut app, Vec2::new(center[0] as f32, center[1] as f32));
  assert_eq!(app.world().resource::<Selection>().0, Some(0));
  right_click(&mut app, Vec2::new(300.0, -250.0));
  assert_eq!(app.world().resource::<Selection>().0, None);
}

#[test]
fn panel_texts_describe_the_result() {
  let observation = observation(synth::ring());
  assert!(!summary_text(&observation).is_empty());
  assert!(!structure_text(&observation, 0).is_empty());
  let structure = &observation.analysis.structures[0];
  assert!(chainness(&observation.analysis, structure) > 0.0);
  assert!(gyration(&observation.analysis, structure, observation.snapshot.world).is_some());
  for mode in ColorMode::ALL {
    assert!(
      !legend(mode, GraphMode::Skeleton, &[]).is_empty(),
      "{mode:?}"
    );
  }
}
