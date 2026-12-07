use super::*;
use crate::gpu::{
  DEFAULT_MAX_CANDIDATES, RerollColors, RerollMatrix, RerollPhaseParams, RerollPhaseValues,
  Substeps, ZeroMatrix,
};
use crate::ui::test_util::*;
use bevy::camera::{OrthographicProjection, Projection};
use bevy::input::mouse::MouseScrollUnit;
use bevy::input::touch::TouchPhase;
use bevy::window::WindowMode;

fn tap_key(app: &mut App, key: KeyCode) {
  app
    .world_mut()
    .resource_mut::<ButtonInput<KeyCode>>()
    .press(key);
  app.update();
  clear_input(app);
  app
    .world_mut()
    .resource_mut::<ButtonInput<KeyCode>>()
    .release(key);
  clear_input(app);
  // Zmiana `State` zostaje zastosowana w następnej klatce.
  app.update();
}

fn primary_window_mode(app: &mut App) -> WindowMode {
  app
    .world_mut()
    .query_filtered::<&Window, With<PrimaryWindow>>()
    .single(app.world())
    .unwrap()
    .mode
}

fn spawn_camera(app: &mut App, translation: Vec3, scale: f32) -> Entity {
  app
    .world_mut()
    .spawn((
      MainCamera {
        zoom_base: 1.125,
        zoom_exponent: 1,
      },
      Transform::from_translation(translation),
      Projection::from(OrthographicProjection {
        scale,
        ..OrthographicProjection::default_2d()
      }),
    ))
    .id()
}

fn camera_scale(app: &App, camera: Entity) -> f32 {
  match app.world().get::<Projection>(camera).unwrap() {
    Projection::Orthographic(p) => p.scale,
    _ => panic!("kamera nie jest ortograficzna"),
  }
}

// --- handle_keyboard_input ---

#[test]
fn space_toggles_pause() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  app.update();
  assert_eq!(
    *app.world().resource::<State<SimState>>().get(),
    SimState::Running
  );

  tap_key(&mut app, KeyCode::Space);
  assert_eq!(
    *app.world().resource::<State<SimState>>().get(),
    SimState::Paused
  );

  tap_key(&mut app, KeyCode::Space);
  assert_eq!(
    *app.world().resource::<State<SimState>>().get(),
    SimState::Running
  );
}

#[test]
fn unrelated_key_does_not_change_sim_state() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  tap_key(&mut app, KeyCode::KeyA);
  assert_eq!(
    *app.world().resource::<State<SimState>>().get(),
    SimState::Running
  );
}

/// Klawisze opcji pochodzą z deklaracji reguł: bez deklaracji N i O nic nie robią.
#[test]
fn option_keys_come_from_the_rules() {
  let mut app = input_app();
  app.insert_resource(RuleSchema::default());
  app.add_systems(Update, handle_keyboard_input);
  tap_key(&mut app, KeyCode::KeyN);
  tap_key(&mut app, KeyCode::KeyO);
  assert_eq!(*app.world().resource::<SimOptions>(), SimOptions::default());
}

#[test]
fn b_toggles_hdr_and_a_toggles_antialiasing() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  let quality = |app: &App| *app.world().resource::<RenderQuality>();
  // Domyślnie LDR bez wygładzania.
  assert!(!quality(&app).hdr && !quality(&app).analytic_aa);
  tap_key(&mut app, KeyCode::KeyB);
  assert!(quality(&app).hdr && !quality(&app).analytic_aa);
  tap_key(&mut app, KeyCode::KeyA);
  assert!(quality(&app).hdr && quality(&app).analytic_aa);
  tap_key(&mut app, KeyCode::KeyB);
  tap_key(&mut app, KeyCode::KeyA);
  assert!(!quality(&app).hdr && !quality(&app).analytic_aa);
}

#[test]
fn h_toggles_hud_visibility() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  let hud = app.world_mut().spawn((Hud, Visibility::default())).id();
  let visible = |app: &App| *app.world().get::<Visibility>(hud).unwrap() != Visibility::Hidden;
  assert!(visible(&app));
  tap_key(&mut app, KeyCode::KeyH);
  assert!(!visible(&app));
  tap_key(&mut app, KeyCode::KeyH);
  assert!(visible(&app));
}

#[test]
fn c_cycles_the_sampling_cap() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  let cap = |app: &App| app.world().resource::<SamplingCap>().0;
  assert_eq!(cap(&app), DEFAULT_MAX_CANDIDATES);
  let mut seen = vec![cap(&app)];
  for _ in 0..4 {
    tap_key(&mut app, KeyCode::KeyC);
    seen.push(cap(&app));
  }
  assert_eq!(seen, [256, 512, 1024, 128, 256]);
}

#[test]
fn sampling_cap_next_handles_values_off_the_cycle() {
  assert_eq!(SamplingCap(128).next(), 256);
  assert_eq!(SamplingCap(1024).next(), 128);
  // Wartość z flagi spoza cyklu przechodzi do najbliższej większej.
  assert_eq!(SamplingCap(300).next(), 512);
  assert_eq!(SamplingCap(5000).next(), 128);
}

#[test]
fn hud_text_shows_fps_and_options() {
  let schema = builtin_schema();
  let options = SimOptions::default();
  let quality = RenderQuality {
    hdr: true,
    ..RenderQuality::default()
  };
  let text = hud_text(
    Some(59.6),
    Some(100.0),
    &schema,
    &options,
    &quality,
    256,
    1,
    None,
  );
  assert!(text.contains("60 fps"), "{text}");
  assert!(text.contains("candidates 256  C"), "{text}");
  assert!(text.contains("hdr on"), "{text}");
  assert!(text.contains("antialiasing off"), "{text}");
  assert!(
    hud_text(
      None,
      None,
      &schema,
      &SimOptions::default(),
      &RenderQuality::default(),
      DEFAULT_MAX_CANDIDATES,
      1,
      None
    )
    .contains("– fps")
  );
  // Prędkość symulacji widać tylko, gdy zwalnia.
  assert!(!text.contains("speed"), "{text}");
  let slow = hud_text(
    Some(55.0),
    Some(54.6),
    &schema,
    &options,
    &quality,
    DEFAULT_MAX_CANDIDATES,
    1,
    None,
  );
  assert!(slow.contains("sim speed 55%"), "{slow}");
}

/// Linia podkroków jest w HUD tylko dla K > 1.
#[test]
fn hud_shows_substeps_only_above_one() {
  let schema = builtin_schema();
  let hud = |k: u32| {
    hud_text(
      Some(60.0),
      None,
      &schema,
      &SimOptions::default(),
      &RenderQuality::default(),
      DEFAULT_MAX_CANDIDATES,
      k,
      None,
    )
  };
  assert!(!hud(1).contains("substeps"), "{}", hud(1));
  assert!(hud(2).contains("substeps 2  S"), "{}", hud(2));
  assert!(hud(4).contains("substeps 4  S"), "{}", hud(4));
}

#[test]
fn s_cycles_the_substeps() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  let substeps = |app: &App| app.world().resource::<Substeps>().0;
  assert_eq!(substeps(&app), 1);
  let mut seen = vec![substeps(&app)];
  for _ in 0..3 {
    tap_key(&mut app, KeyCode::KeyS);
    seen.push(substeps(&app));
  }
  assert_eq!(seen, [1, 2, 4, 1]);
}

#[test]
fn substeps_next_handles_values_off_the_cycle() {
  assert_eq!(Substeps(1).next(), 2);
  assert_eq!(Substeps(4).next(), 1);
  // Wartość spoza cyklu przechodzi do najbliższej większej.
  assert_eq!(Substeps(3).next(), 4);
  assert_eq!(Substeps(8).next(), 1);
}

#[test]
fn f_toggles_fullscreen() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  assert_eq!(primary_window_mode(&mut app), WindowMode::Windowed);

  tap_key(&mut app, KeyCode::KeyF);
  assert_eq!(
    primary_window_mode(&mut app),
    WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
  );

  tap_key(&mut app, KeyCode::KeyF);
  assert_eq!(primary_window_mode(&mut app), WindowMode::Windowed);
}

// --- close_on_esc ---

fn window_count(app: &mut App) -> usize {
  app.world_mut().query::<&Window>().iter(app.world()).count()
}

#[test]
fn esc_closes_focused_window() {
  let mut app = input_app();
  app.add_systems(Update, close_on_esc);
  tap_key(&mut app, KeyCode::Escape);
  assert_eq!(window_count(&mut app), 0);
}

#[test]
fn esc_does_not_close_unfocused_window() {
  let mut app = input_app();
  app.add_systems(Update, close_on_esc);
  let window = app
    .world_mut()
    .query_filtered::<Entity, With<Window>>()
    .single(app.world())
    .unwrap();
  app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
  tap_key(&mut app, KeyCode::Escape);
  assert_eq!(window_count(&mut app), 1);
}

// --- handle_mouse_input ---

fn send_wheel(app: &mut App, unit: MouseScrollUnit, y: f32) {
  let window = app
    .world_mut()
    .query_filtered::<Entity, With<Window>>()
    .single(app.world())
    .unwrap();
  app.world_mut().write_message(MouseWheel {
    unit,
    x: 0.0,
    y,
    window,
    phase: TouchPhase::Moved,
  });
}

#[test]
fn wheel_up_zooms_in() {
  let mut app = input_app();
  app.add_systems(Update, handle_mouse_input);
  let camera = spawn_camera(&mut app, Vec3::ZERO, 1.125);
  let before = camera_scale(&app, camera);
  send_wheel(&mut app, MouseScrollUnit::Line, 1.0);
  app.update();
  assert!(camera_scale(&app, camera) < before);
}

#[test]
fn wheel_down_zooms_out() {
  let mut app = input_app();
  app.add_systems(Update, handle_mouse_input);
  let camera = spawn_camera(&mut app, Vec3::ZERO, 1.125);
  let before = camera_scale(&app, camera);
  send_wheel(&mut app, MouseScrollUnit::Line, -1.0);
  app.update();
  assert!(camera_scale(&app, camera) > before);
}

fn drag(app: &mut App, delta: Vec2) {
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .press(MouseButton::Left);
  app.world_mut().write_message(MouseMotion { delta });
  app.update();
  clear_input(app);
}

fn camera_translation(app: &App, camera: Entity) -> Vec3 {
  app.world().get::<Transform>(camera).unwrap().translation
}

#[test]
fn left_drag_moves_camera_with_the_content() {
  let mut app = input_app();
  app.add_systems(Update, handle_mouse_input);
  let camera = spawn_camera(&mut app, Vec3::new(0.0, 0.0, 1000.0), 1.0);
  let before = camera_translation(&app, camera);
  drag(&mut app, Vec2::new(10.0, 5.0));
  let moved = camera_translation(&app, camera) - before;
  // Zawartość podąża za kursorem: mysz w prawo i w dół (y ekranu rośnie w dół) cofa kamerę
  // w lewo i podnosi w górę świata.
  assert!(moved.x < 0.0 && moved.y > 0.0, "{moved}");
}

#[test]
fn motion_without_button_does_not_move_camera() {
  let mut app = input_app();
  app.add_systems(Update, handle_mouse_input);
  let camera = spawn_camera(&mut app, Vec3::new(0.0, 0.0, 1000.0), 1.0);
  let before = camera_translation(&app, camera);
  app.world_mut().write_message(MouseMotion {
    delta: Vec2::new(10.0, 5.0),
  });
  app.update();
  assert_eq!(camera_translation(&app, camera), before);
}

fn cursor_state(app: &mut App) -> (bool, CursorGrabMode) {
  let cursor = app
    .world_mut()
    .query_filtered::<&CursorOptions, With<PrimaryWindow>>()
    .single(app.world())
    .unwrap();
  (cursor.visible, cursor.grab_mode)
}

#[test]
fn cursor_is_hidden_and_locked_only_while_dragging() {
  let mut app = input_app();
  app.add_systems(Update, handle_mouse_input);
  spawn_camera(&mut app, Vec3::new(0.0, 0.0, 1000.0), 1.0);
  assert_eq!(cursor_state(&mut app), (true, CursorGrabMode::None));

  drag(&mut app, Vec2::new(10.0, 5.0));
  assert_eq!(cursor_state(&mut app), (false, CursorGrabMode::Locked));

  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .release(MouseButton::Left);
  app.update();
  assert_eq!(cursor_state(&mut app), (true, CursorGrabMode::None));
}

#[test]
fn input_without_window_or_camera_does_not_panic() {
  // Brak kamery (okno obecne): kółko myszy i przeciąganie nie panikują.
  let mut app = input_app();
  app.add_systems(Update, (handle_keyboard_input, handle_mouse_input));
  send_wheel(&mut app, MouseScrollUnit::Line, 1.0);
  app.update();
  drag(&mut app, Vec2::new(10.0, 5.0));
  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .release(MouseButton::Left);
  app.update();
  clear_input(&mut app);

  // Brak okna i brak kamery: klawisz F, kliknięcie, puszczenie, ruch i kółko myszy.
  let window = app
    .world_mut()
    .query_filtered::<Entity, With<Window>>()
    .single(app.world())
    .unwrap();
  app.world_mut().entity_mut(window).despawn();

  tap_key(&mut app, KeyCode::KeyF);
  app.world_mut().write_message(MouseWheel {
    unit: MouseScrollUnit::Line,
    x: 0.0,
    y: -1.0,
    window: Entity::PLACEHOLDER,
    phase: TouchPhase::Moved,
  });
  app.update();

  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .press(MouseButton::Left);
  app.update();
  clear_input(&mut app);

  app.world_mut().write_message(MouseMotion {
    delta: Vec2::new(5.0, -3.0),
  });
  app.update();

  app
    .world_mut()
    .resource_mut::<ButtonInput<MouseButton>>()
    .release(MouseButton::Left);
  app.update();
}

/// Odebrane prośby o losowanie.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
struct Rerolls {
  matrix: usize,
  colors: usize,
  zero_matrix: usize,
  /// (losowanie, zerowanie) parametrów faz.
  params: (usize, usize),
  /// (losowanie, zerowanie) wartości faz.
  values: (usize, usize),
}

fn count_rerolls(
  mut matrix: MessageReader<RerollMatrix>,
  mut colors: MessageReader<RerollColors>,
  mut zero_matrix: MessageReader<ZeroMatrix>,
  mut params: MessageReader<RerollPhaseParams>,
  mut values: MessageReader<RerollPhaseValues>,
  mut seen: ResMut<Rerolls>,
) {
  seen.matrix += matrix.read().count();
  seen.colors += colors.read().count();
  seen.zero_matrix += zero_matrix.read().count();
  for request in params.read() {
    if request.zero {
      seen.params.1 += 1;
    } else {
      seen.params.0 += 1;
    }
  }
  for request in values.read() {
    if request.zero {
      seen.values.1 += 1;
    } else {
      seen.values.0 += 1;
    }
  }
}

fn reroll_app() -> App {
  let mut app = input_app();
  app
    .init_resource::<Rerolls>()
    .add_systems(Update, (handle_keyboard_input, count_rerolls).chain());
  app
}

/// R: nowa macierz i kolory (bez faz); T: parametry faz; Y: wartości faz; P i inne nic.
#[test]
fn r_t_y_request_rerolls_and_p_does_nothing() {
  let mut app = reroll_app();
  for (key, expected) in [
    (
      KeyCode::KeyR,
      Rerolls {
        matrix: 1,
        colors: 1,
        ..Rerolls::default()
      },
    ),
    (
      KeyCode::KeyT,
      Rerolls {
        params: (1, 0),
        ..Rerolls::default()
      },
    ),
    (
      KeyCode::KeyY,
      Rerolls {
        values: (1, 0),
        ..Rerolls::default()
      },
    ),
    (KeyCode::KeyP, Rerolls::default()),
    (KeyCode::KeyB, Rerolls::default()),
  ] {
    *app.world_mut().resource_mut::<Rerolls>() = Rerolls::default();
    tap_key(&mut app, key);
    assert_eq!(*app.world().resource::<Rerolls>(), expected, "{key:?}");
  }
}

/// Ctrl+R/T/Y zeruje to, co litera losuje, a goła litera nie działa przy wciśniętym Ctrl.
#[test]
fn ctrl_r_t_y_zero_what_the_letter_rerolls() {
  for ctrl in [KeyCode::ControlLeft, KeyCode::ControlRight] {
    let mut app = reroll_app();
    for (key, expected) in [
      (
        KeyCode::KeyR,
        Rerolls {
          zero_matrix: 1,
          ..Rerolls::default()
        },
      ),
      (
        KeyCode::KeyT,
        Rerolls {
          params: (0, 1),
          ..Rerolls::default()
        },
      ),
      (
        KeyCode::KeyY,
        Rerolls {
          values: (0, 1),
          ..Rerolls::default()
        },
      ),
    ] {
      *app.world_mut().resource_mut::<Rerolls>() = Rerolls::default();
      app
        .world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(ctrl);
      tap_key(&mut app, key);
      app
        .world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(ctrl);
      assert_eq!(
        *app.world().resource::<Rerolls>(),
        expected,
        "{ctrl:?}+{key:?}"
      );
    }
  }
}

/// HUD zawsze pokazuje parametry faz (J, K, rozrzut), też przy wbudowanych regułach.
#[test]
fn hud_shows_phase_params() {
  let params = RuleParams {
    phase_attraction: 1.0,
    phase_coupling: -0.75,
    natural_frequency: 0.25,
    frequency_spread: 0.5,
    ..RuleParams::default()
  };
  let text = hud_text(
    None,
    None,
    &builtin_schema(),
    &SimOptions::default(),
    &RenderQuality::default(),
    256,
    1,
    Some(&params),
  );
  assert!(
    text.contains("J 1.00  K -0.75  ω 0.25  spread 0.50"),
    "{text}"
  );
}

#[test]
fn hud_lists_reroll_keys() {
  let text = hud_text(
    Some(60.0),
    None,
    &builtin_schema(),
    &SimOptions::default(),
    &RenderQuality::default(),
    DEFAULT_MAX_CANDIDATES,
    1,
    None,
  );
  assert!(text.contains("new matrix  R"), "{text}");
  assert!(text.contains("phase params  T"), "{text}");
  assert!(text.contains("phases  Y"), "{text}");
  assert!(text.contains("^ zero"), "{text}");
  assert!(!text.contains("new particles"), "{text}");
  assert!(!text.contains("new colors"), "{text}");
}

/// Backquote przełącza rozmycie ruchu (elongation ↔ off); 1 i 2 nic nie robią.
#[test]
fn backquote_toggles_motion_blur() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  app.update();
  let mode = |app: &App| app.world().resource::<RenderQuality>().motion_blur;
  let start = mode(&app);
  for key in [KeyCode::Digit1, KeyCode::Digit2] {
    tap_key(&mut app, key);
    assert_eq!(mode(&app), start);
  }
  for expected in [start.toggled(), start] {
    tap_key(&mut app, KeyCode::Backquote);
    assert_eq!(mode(&app), expected);
  }
}

/// `=` powiększa, `-` zmniejsza skalę rozmycia; skala nie ma ograniczeń (zawsze dodatnia).
#[test]
fn blur_scale_keys_change_scale_without_limits() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  app.update();
  let scale = |app: &App| app.world().resource::<RenderQuality>().blur_scale;
  let start = scale(&app);
  tap_key(&mut app, KeyCode::Equal);
  assert!(scale(&app) > start);
  tap_key(&mut app, KeyCode::Minus);
  tap_key(&mut app, KeyCode::Minus);
  assert!(scale(&app) < start);
  for _ in 0..50 {
    tap_key(&mut app, KeyCode::Minus);
  }
  let low = scale(&app);
  assert!(low > 0.0);
  tap_key(&mut app, KeyCode::Minus);
  assert!(scale(&app) < low);
  let before = scale(&app);
  for _ in 0..50 {
    tap_key(&mut app, KeyCode::Equal);
  }
  assert!(scale(&app) > before);
}

/// `'` zwiększa, `;` zmniejsza udział odcienia z fazy w kolorze; zostaje w [0, 1].
#[test]
fn hue_mix_keys_change_phase_colour_within_limits() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  app.update();
  let mix = |app: &App| app.world().resource::<RenderQuality>().hue_mix;
  let start = mix(&app);
  tap_key(&mut app, KeyCode::Quote);
  assert!(mix(&app) > start);
  tap_key(&mut app, KeyCode::Semicolon);
  tap_key(&mut app, KeyCode::Semicolon);
  assert!(mix(&app) < start);
  for _ in 0..50 {
    tap_key(&mut app, KeyCode::Semicolon);
  }
  assert_eq!(mix(&app), 0.0);
  for _ in 0..50 {
    tap_key(&mut app, KeyCode::Quote);
  }
  assert_eq!(mix(&app), 1.0);
}

/// `]` mnoży promień jądra R = kernel_middle + kernel_width przez 1.25, `[` dzieli; razem z nim
/// wzrok i skala odpychania, a promienie cząstki zostają. R w granicach [10, `MAX_REACH`].
#[test]
fn brackets_scale_the_interaction_radius_within_limits() {
  let mut app = input_app();
  app
    .insert_resource(ParticleSpec::new(Vec::new()))
    .add_systems(Update, handle_keyboard_input);
  app.update();
  let params = |app: &App| app.world().resource::<ParticleSpec>().params;
  let radius = |p: RuleParams| p.kernel_middle + p.kernel_width;
  let start = params(&app);
  let close = |a: f32, b: f32| (a - b).abs() < 1e-3 * b.abs().max(1.0);

  tap_key(&mut app, KeyCode::BracketRight);
  let up = params(&app);
  assert!(close(radius(up), radius(start) * RADIUS_STEP), "{up:?}");
  for (scaled, original) in [
    (up.kernel_middle, start.kernel_middle),
    (up.kernel_width, start.kernel_width),
    (up.vision_radius, start.vision_radius),
    (up.repulsion_length, start.repulsion_length),
  ] {
    assert!(close(scaled, original * RADIUS_STEP), "{up:?}");
  }
  assert_eq!(up.separation_radius, start.separation_radius);
  assert_eq!(up.repulsion_radius, start.repulsion_radius);

  tap_key(&mut app, KeyCode::BracketLeft);
  assert!(close(radius(params(&app)), radius(start)));

  for _ in 0..40 {
    tap_key(&mut app, KeyCode::BracketRight);
  }
  let top = params(&app);
  assert!(close(radius(top), crate::config::MAX_REACH), "{top:?}");
  assert!(top.validate().is_ok(), "{top:?}");
  for _ in 0..40 {
    tap_key(&mut app, KeyCode::BracketLeft);
  }
  let bottom = params(&app);
  assert!(
    close(radius(bottom), crate::config::MIN_SCALED_REACH),
    "{bottom:?}"
  );
  assert!(bottom.validate().is_ok(), "{bottom:?}");
  assert_eq!(bottom.separation_radius, start.separation_radius);
}

/// Bez specyfikacji (`ParticleSpec`) klawisze promienia nic nie robią i nie panikują.
#[test]
fn brackets_without_spec_do_nothing() {
  let mut app = input_app();
  app.add_systems(Update, handle_keyboard_input);
  tap_key(&mut app, KeyCode::BracketRight);
  tap_key(&mut app, KeyCode::BracketLeft);
}

/// Z parametrami HUD pokazuje promień jądra z klawiszami `[` `]`; bez nich linii nie ma.
#[test]
fn hud_shows_the_interaction_radius() {
  let params = RuleParams {
    kernel_middle: 50.0,
    kernel_width: 12.0,
    ..RuleParams::default()
  };
  let hud = |params: Option<&RuleParams>| {
    hud_text(
      None,
      None,
      &builtin_schema(),
      &SimOptions::default(),
      &RenderQuality::default(),
      DEFAULT_MAX_CANDIDATES,
      1,
      params,
    )
  };
  let text = hud(Some(&params));
  assert!(text.contains("radius 62  [ ]"), "{text}");
  assert!(!hud(None).contains("radius"));
}
