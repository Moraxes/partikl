use std::time::Duration;

use bevy::app::AppExit;
use bevy::color::palettes::css::WHITE;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::mouse::{MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowMode};

use crate::args::ProgramArgs;
use crate::gpu::{
  MotionBlur, RenderQuality, RerollColors, RerollMatrix, RerollPhaseParams, RerollPhaseValues,
  RuleParams, SIM_SPEED, SamplingCap, Substeps, ZeroMatrix,
};
use crate::options::{RuleSchema, SimOptions, SimState};
use crate::spec::ParticleSpec;

pub struct UiPlugin;

impl Plugin for UiPlugin {
  fn build(&self, app: &mut App) {
    app
      .add_plugins(FrameTimeDiagnosticsPlugin::default())
      .add_systems(Startup, init_ui)
      .add_systems(
        Update,
        (
          update_text,
          exit_after_time,
          handle_keyboard_input,
          handle_mouse_input,
          close_on_esc,
        ),
      );
  }
}

/// Kamera symulacji; zoom kółkiem myszy: skala rzutu `zoom_base^zoom_exponent`.
#[derive(Component, Default, Debug)]
pub struct MainCamera {
  pub zoom_exponent: i32,
  pub zoom_base: f32,
}

/// Napisy w prawym dolnym rogu (na półprzezroczystym tle): FPS i stan opcji symulacji.
/// Przełączane klawiszem H.
#[derive(Component)]
pub struct Hud;

/// Mnożnik promienia oddziaływania na jedno naciśnięcie `]` (`[` dzieli).
pub const RADIUS_STEP: f32 = 1.25;

/// Font napisów, wbudowany w binarkę (bez katalogu `assets` obok pliku wykonywalnego).
const HUD_FONT: &[u8] = include_bytes!("../../assets/FiraMono-Regular.ttf");

/// Tło napisów: ciemne i półprzezroczyste, żeby tekst był czytelny na jasnych cząstkach, a
/// symulacja dalej prześwitywała.
const HUD_BACKGROUND: Color = Color::srgba(0.0, 0.0, 0.0, 0.65);

pub fn init_ui(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
  let font = fonts.add(Font::from_bytes(HUD_FONT.to_vec()));
  commands.spawn((
    Hud,
    Text::new(""),
    TextFont {
      font: FontSource::Handle(font),
      font_size: FontSize::Px(15.0),
      ..Default::default()
    },
    TextColor(WHITE.with_alpha(0.95).into()),
    // Cień pod literami: krawędzie czytelne też tam, gdzie tło prześwituje jasno.
    TextShadow {
      offset: Vec2::splat(1.0),
      color: Color::BLACK,
    },
    TextLayout::justify(Justify::Right),
    BackgroundColor(HUD_BACKGROUND),
    Node {
      position_type: PositionType::Absolute,
      right: Val::Px(12.0),
      bottom: Val::Px(10.0),
      padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
      border_radius: BorderRadius::all(Val::Px(6.0)),
      ..Default::default()
    },
  ));
}

/// Treść napisów: FPS (`None`, dopóki nie ma średniej), prędkość symulacji w procentach czasu
/// rzeczywistego (tylko gdy zwalnia poniżej 97%), opcje z klawiszami, próg próbkowania `candidates`,
/// podkroki `substeps` (tylko gdy K > 1), promień oddziaływania `radius` (z parametrami) i klawisze
/// losowania.
#[allow(clippy::too_many_arguments)]
pub fn hud_text(
  fps: Option<f64>,
  speed: Option<f64>,
  schema: &RuleSchema,
  options: &SimOptions,
  quality: &RenderQuality,
  candidates: u32,
  substeps: u32,
  params: Option<&RuleParams>,
) -> String {
  let fps = fps.map_or("–".to_string(), |fps| format!("{fps:.0}"));
  let speed = speed
    .filter(|speed| *speed < 97.0)
    .map_or(String::new(), |speed| format!("sim speed {speed:.0}%\n"));
  let substeps = if substeps > 1 {
    format!("substeps {substeps}  S\n")
  } else {
    String::new()
  };
  let on_off = |on: bool| if on { "on" } else { "off" };
  // Opcje reguł z klawiszami zadeklarowanymi przez moduł reguł.
  let rule_options: String = schema
    .options
    .iter()
    .map(|decl| {
      let value = options.choice(decl).label.replace('_', " ");
      format!(
        "{} {value}  {}\n",
        decl.title(),
        decl.key.map_or(String::new(), String::from)
      )
    })
    .collect();
  // Promień jądra R = kernel_middle + kernel_width, zmieniany klawiszami `[` `]`.
  let radius = params.map_or(String::new(), |p| {
    format!("radius {:.0}  [ ]\n", p.kernel_middle + p.kernel_width)
  });
  // Parametry faz (losowane klawiszem T).
  let phases = params.map_or(String::new(), |p| {
    format!(
      "J {:.2}  K {:.2}  spread {:.2}\n",
      p.phase_attraction, p.phase_coupling, p.frequency_spread
    )
  });
  format!(
    "{fps} fps\n{speed}{rule_options}{substeps}candidates {candidates}  C\n{radius}hdr {}  B\nantialiasing {}  A\nmotion blur {}  {}\nblur scale {:.2}  - =\nphase colour {:.2}  ; '\n{phases}new matrix  R\nphase params  T\nphases  Y\n^ zero  R T Y\nhide  H",
    on_off(quality.hdr),
    on_off(quality.analytic_aa),
    quality.motion_blur.label(),
    quality.motion_blur.key(),
    quality.blur_scale,
    quality.hue_mix,
  )
}

#[allow(clippy::too_many_arguments)]
pub fn update_text(
  diagnostics: Res<DiagnosticsStore>,
  schema: Res<RuleSchema>,
  options: Res<SimOptions>,
  quality: Res<RenderQuality>,
  cap: Res<SamplingCap>,
  substeps: Res<Substeps>,
  spec: Res<ParticleSpec>,
  query: Query<Entity, With<Hud>>,
  mut writer: TextUiWriter,
) {
  let Ok(entity) = query.single() else { return };
  let fps = diagnostics
    .get(&FrameTimeDiagnosticsPlugin::FPS)
    .and_then(|fps| fps.average());
  let speed = diagnostics.get(&SIM_SPEED).and_then(|speed| speed.value());
  let text = hud_text(
    fps,
    speed,
    &schema,
    &options,
    &quality,
    cap.0,
    substeps.get(),
    Some(&spec.params),
  );
  let mut current = writer.text(entity, 0);
  // Bez zapisu, gdy bez zmian: zapis oznacza tekst do ponownego układu.
  if *current != text {
    *current = text;
  }
}

pub fn close_on_esc(
  mut commands: Commands,
  focused_windows: Query<(Entity, &Window)>,
  input: Res<ButtonInput<KeyCode>>,
) {
  for (window, focus) in focused_windows.iter() {
    if !focus.focused {
      continue;
    }

    if input.just_pressed(KeyCode::Escape) {
      commands.entity(window).despawn();
    }
  }
}

pub fn exit_after_time(
  args: Res<ProgramArgs>,
  time: Res<Time>,
  mut app_exit_events: MessageWriter<AppExit>,
) {
  if let Some(time_limit) = args.exit_after
    && time.elapsed_secs_f64() >= time_limit
  {
    app_exit_events.write(AppExit::Success);
  }
}

#[allow(clippy::too_many_arguments)]
pub fn handle_keyboard_input(
  keyboard: Res<ButtonInput<KeyCode>>,
  state: Res<State<SimState>>,
  mut next_state: ResMut<NextState<SimState>>,
  schema: Res<RuleSchema>,
  mut options: ResMut<SimOptions>,
  mut quality: ResMut<RenderQuality>,
  mut cap: ResMut<SamplingCap>,
  mut substeps: ResMut<Substeps>,
  mut windows: Query<&mut Window, With<PrimaryWindow>>,
  mut hud: Query<&mut Visibility, With<Hud>>,
  mut reroll_matrix: MessageWriter<RerollMatrix>,
  mut zero_matrix: MessageWriter<ZeroMatrix>,
  mut reroll_colors: MessageWriter<RerollColors>,
  mut reroll_phase_params: MessageWriter<RerollPhaseParams>,
  mut reroll_phase_values: MessageWriter<RerollPhaseValues>,
  spec: Option<ResMut<ParticleSpec>>,
) {
  if keyboard.just_pressed(KeyCode::Space) {
    let new_state = match state.get() {
      SimState::Running => SimState::Paused,
      SimState::Paused => SimState::Running,
    };
    next_state.set(new_state);
  }
  // Klawisze opcji reguł deklaruje moduł reguł.
  for decl in &schema.options {
    if decl.keycode().is_some_and(|key| keyboard.just_pressed(key)) {
      options.cycle(decl);
    }
  }
  if keyboard.just_pressed(KeyCode::KeyB) {
    quality.hdr = !quality.hdr;
  }
  if keyboard.just_pressed(KeyCode::KeyA) {
    quality.analytic_aa = !quality.analytic_aa;
  }
  for key in keyboard.get_just_pressed() {
    if let Some(mode) = MotionBlur::from_key(*key) {
      quality.motion_blur = mode;
    }
  }
  for (key, steps) in [(KeyCode::Minus, -1), (KeyCode::Equal, 1)] {
    if keyboard.just_pressed(key) {
      quality.blur_scale = quality.scaled_blur(steps);
    }
  }
  // `;` `'`: udział odcienia z fazy w kolorze gatunku.
  for (key, steps) in [(KeyCode::Semicolon, -1), (KeyCode::Quote, 1)] {
    if keyboard.just_pressed(key) {
      quality.hue_mix = quality.stepped_hue_mix(steps);
    }
  }
  if keyboard.just_pressed(KeyCode::KeyC) {
    cap.0 = cap.next();
  }
  if keyboard.just_pressed(KeyCode::KeyS) {
    substeps.0 = substeps.next();
  }
  // `[` `]`: promień oddziaływania (jądro, wzrok, skala odpychania) razy 1/1.25 albo 1.25; siatka
  // dopasowuje się sama (`gpu::sync_geometry`).
  if let Some(mut spec) = spec {
    for (key, factor) in [
      (KeyCode::BracketLeft, 1.0 / RADIUS_STEP),
      (KeyCode::BracketRight, RADIUS_STEP),
    ] {
      if keyboard.just_pressed(key) {
        spec.params = spec.params.with_scaled_radius(factor);
      }
    }
  }
  if keyboard.just_pressed(KeyCode::KeyH) {
    for mut visibility in hud.iter_mut() {
      *visibility = match *visibility {
        Visibility::Hidden => Visibility::Inherited,
        _ => Visibility::Hidden,
      };
    }
  }
  // R: nowa macierz i kolory (bez faz); T: parametry faz (J, K, rozrzut); Y: wartości faz.
  // Ctrl+litera zeruje to, co litera losuje (macierz, parametry faz, wartości faz).
  let ctrl = keyboard.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
  if keyboard.just_pressed(KeyCode::KeyR) {
    if ctrl {
      zero_matrix.write(ZeroMatrix);
    } else {
      reroll_matrix.write(RerollMatrix);
      reroll_colors.write(RerollColors {
        over: Duration::from_secs(4),
      });
    }
  }
  if keyboard.just_pressed(KeyCode::KeyT) {
    reroll_phase_params.write(RerollPhaseParams { zero: ctrl });
  }
  if keyboard.just_pressed(KeyCode::KeyY) {
    reroll_phase_values.write(RerollPhaseValues { zero: ctrl });
  }
  if keyboard.just_pressed(KeyCode::KeyF) {
    let Ok(mut primary_window) = windows.single_mut() else {
      return;
    };
    primary_window.mode = match primary_window.mode {
      WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Primary),
      _ => WindowMode::Windowed,
    }
  }
}

pub fn handle_mouse_input(
  mut mouse_wheel_events: MessageReader<MouseWheel>,
  mut mouse_motion_events: MessageReader<MouseMotion>,
  mouse_button_input: Res<ButtonInput<MouseButton>>,
  mut cursor_options: Query<&mut CursorOptions, With<PrimaryWindow>>,
  mut camera: Query<(&mut MainCamera, &mut Projection, &mut Transform)>,
) {
  for event in mouse_wheel_events.read() {
    let log_delta = match event {
      MouseWheel {
        unit: MouseScrollUnit::Line,
        y,
        ..
      } => y.round() as i32,
      MouseWheel {
        unit: MouseScrollUnit::Pixel,
        y,
        ..
      } => (y / 10.0).round() as i32,
    };
    let Ok((mut main_camera, mut projection, _)) = camera.single_mut() else {
      return;
    };
    main_camera.zoom_exponent -= log_delta;
    if let Projection::Orthographic(projection) = &mut *projection {
      projection.scale = main_camera.zoom_base.powf(main_camera.zoom_exponent as f32);
    }
  }

  // Przeciąganie lewym przyciskiem: kursor zablokowany i ukryty, dopóki przycisk jest wciśnięty.
  if mouse_button_input.just_pressed(MouseButton::Left) {
    let Ok(mut cursor) = cursor_options.single_mut() else {
      return;
    };
    cursor.visible = false;
    cursor.grab_mode = CursorGrabMode::Locked;
  }
  if mouse_button_input.just_released(MouseButton::Left) {
    let Ok(mut cursor) = cursor_options.single_mut() else {
      return;
    };
    cursor.visible = true;
    cursor.grab_mode = CursorGrabMode::None;
  }

  for event in mouse_motion_events.read() {
    if !mouse_button_input.pressed(MouseButton::Left) {
      continue;
    }
    let Ok((_, projection, mut camera_transform)) = camera.single_mut() else {
      return;
    };
    if let Projection::Orthographic(projection) = &*projection {
      camera_transform.translation +=
        (event.delta * Vec2::new(-1.0, 1.0)).extend(0.0) * projection.scale;
    }
  }
}

#[cfg(test)]
pub(crate) mod test_util;
#[cfg(test)]
mod tests;
