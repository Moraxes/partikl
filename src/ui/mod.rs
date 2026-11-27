use std::time::Duration;

use bevy::app::AppExit;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::mouse::{MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowMode};

use crate::args::ProgramArgs;
use crate::gpu::{
  RenderQuality, RerollColors, RerollMatrix, RerollState, SIM_SPEED, SamplingCap, Substeps,
};
use crate::observe::ColorMode;
use crate::options::{RuleSchema, SimOptions, SimState};

mod card;
mod element;
mod graph;
mod inspect;
mod view;

pub use graph::GraphMode;
pub use inspect::ViewState;

pub struct UiPlugin;

impl Plugin for UiPlugin {
  fn build(&self, app: &mut App) {
    app
      .add_plugins(FrameTimeDiagnosticsPlugin::default())
      .add_plugins((
        inspect::InspectPlugin,
        graph::GraphPlugin,
        view::ViewPlugin,
        element::ElementPlugin,
        card::CardPlugin,
      ))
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

/// Napisy w prawym dolnym rogu: FPS i stan opcji symulacji. Przełączane klawiszem H.
#[derive(Component)]
pub struct Hud;

/// Tło okienek HUD, panelu i kart: ciemne, półprzezroczyste, bez krawędzi.
pub const HUD_BACKGROUND: Color = Color::srgba(0.0, 0.0, 0.0, 0.72);
/// Wewnętrzny margines okienek HUD (piksele).
pub const HUD_PADDING: f32 = 8.0;
/// Kolor tekstu HUD (prawie biały) i tekstu drugorzędnego (legenda).
pub const HUD_TEXT: Color = Color::srgba(1.0, 1.0, 1.0, 0.92);
pub const HUD_TEXT_DIM: Color = Color::srgba(1.0, 1.0, 1.0, 0.75);

/// Czarny cień tekstu (1 px w dół i w prawo): odcina litery od jasnych cząstek prześwitujących przez
/// tło.
pub fn hud_shadow() -> TextShadow {
  TextShadow {
    offset: Vec2::splat(1.0),
    color: Color::BLACK,
  }
}

/// Font napisów, wbudowany w binarkę (bez katalogu `assets` obok pliku wykonywalnego).
const HUD_FONT: &[u8] = include_bytes!("../../assets/FiraMono-Regular.ttf");

pub fn init_ui(mut commands: Commands, mut fonts: ResMut<Assets<Font>>) {
  let font = fonts.add(Font::from_bytes(HUD_FONT.to_vec()));
  commands.insert_resource(inspect::HudFont(font.clone()));
  commands.spawn((
    Hud,
    Text::new(""),
    TextFont {
      font: FontSource::Handle(font),
      font_size: FontSize::Px(13.0),
      ..Default::default()
    },
    TextColor(HUD_TEXT),
    hud_shadow(),
    TextLayout::justify(Justify::Right),
    Node {
      position_type: PositionType::Absolute,
      right: Val::Px(12.0),
      bottom: Val::Px(10.0),
      padding: UiRect::all(Val::Px(HUD_PADDING)),
      ..Default::default()
    },
    BackgroundColor(HUD_BACKGROUND),
  ));
}

/// Treść napisów: FPS (`None`, dopóki nie ma średniej), prędkość symulacji w procentach czasu
/// rzeczywistego (tylko gdy zwalnia poniżej 97%), opcje z klawiszami, próg próbkowania `candidates`,
/// podkroki `substeps` (tylko gdy K > 1), widok podglądu struktur `view` (tryb kolorów V, graf G,
/// panel L), metrykę z prędkością (M) i klawisze losowania.
#[allow(clippy::too_many_arguments)]
pub fn hud_text(
  fps: Option<f64>,
  speed: Option<f64>,
  schema: &RuleSchema,
  options: &SimOptions,
  quality: &RenderQuality,
  candidates: u32,
  substeps: u32,
  view: ViewState,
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
  format!(
    "{fps} fps\n{speed}{rule_options}{substeps}candidates {candidates}  C\nhdr {}  B\nantialiasing {}  A\ncolors {}  V\ngraph {}  G\npanel {}  L\nvelocity metric {}  M\nselect  Tab / right click\nelement  left click\nnew matrix  R\nnew particles  T\nnew colors  Y\nhide  H",
    on_off(quality.hdr),
    on_off(quality.analytic_aa),
    view.colors.label(),
    view.graph.label(),
    on_off(view.panel),
    on_off(view.velocity_metric),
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
  colors: Res<ColorMode>,
  graph: Res<GraphMode>,
  panel: Res<inspect::PanelVisible>,
  observer: Option<Res<crate::observe::Observer>>,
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
    ViewState {
      colors: *colors,
      graph: *graph,
      panel: panel.0,
      velocity_metric: observer.is_some_and(|o| o.params.velocity_tau > 0.0),
    },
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
  mut reroll_state: MessageWriter<RerollState>,
  mut reroll_colors: MessageWriter<RerollColors>,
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
  if keyboard.just_pressed(KeyCode::KeyC) {
    cap.0 = cap.next();
  }
  if keyboard.just_pressed(KeyCode::KeyS) {
    substeps.0 = substeps.next();
  }
  if keyboard.just_pressed(KeyCode::KeyH) {
    for mut visibility in hud.iter_mut() {
      *visibility = match *visibility {
        Visibility::Hidden => Visibility::Inherited,
        _ => Visibility::Hidden,
      };
    }
  }
  if keyboard.just_pressed(KeyCode::KeyR) {
    reroll_matrix.write(RerollMatrix);
    reroll_colors.write(RerollColors {
      over: Duration::from_secs(4),
    });
  }
  if keyboard.just_pressed(KeyCode::KeyT) {
    reroll_state.write(RerollState);
  }
  if keyboard.just_pressed(KeyCode::KeyY) {
    reroll_colors.write(RerollColors {
      over: Duration::from_secs(1),
    });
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

/// Wejście myszy: kółko (zoom), lewy przycisk (przeciąganie widoku). W widoku struktury
/// (`StructureView::active`) kółko skaluje ciągle względem środka struktury (mnożnik `zoom_base`
/// na ząbek, bez zmiany `zoom_exponent`), a lewy przycisk nie przesuwa kamery ani nie blokuje
/// kursora: służy do wyboru elementu (`element`).
pub fn handle_mouse_input(
  mut mouse_wheel_events: MessageReader<MouseWheel>,
  mut mouse_motion_events: MessageReader<MouseMotion>,
  mouse_button_input: Res<ButtonInput<MouseButton>>,
  mut cursor_options: Query<&mut CursorOptions, With<PrimaryWindow>>,
  mut camera: Query<(&mut MainCamera, &mut Projection, &mut Transform)>,
  mut view: Option<ResMut<view::StructureView>>,
) {
  let structure_view = view.as_ref().is_some_and(|v| v.active());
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
    if structure_view {
      let factor = main_camera.zoom_base.powi(-log_delta);
      if let Projection::Orthographic(projection) = &mut *projection {
        projection.scale *= factor;
      }
      if let Some(view) = view.as_mut() {
        view.zoom_by(factor);
      }
      continue;
    }
    // Zoom w trakcie powrotu z widoku struktury przejmuje kamerę od bieżącej (pośredniej) skali.
    if view.as_mut().is_some_and(|view| view.interrupt())
      && let Projection::Orthographic(projection) = &*projection
    {
      main_camera.zoom_exponent = nearest_exponent(projection.scale, main_camera.zoom_base);
    }
    main_camera.zoom_exponent -= log_delta;
    if let Projection::Orthographic(projection) = &mut *projection {
      projection.scale = main_camera.zoom_base.powf(main_camera.zoom_exponent as f32);
    }
  }

  // Przeciąganie lewym przyciskiem: kursor zablokowany i ukryty, dopóki przycisk jest wciśnięty.
  // W widoku struktury lewy przycisk wybiera element, więc nie przeciąga.
  if mouse_button_input.just_pressed(MouseButton::Left) && !structure_view {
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
    if structure_view || !mouse_button_input.pressed(MouseButton::Left) {
      continue;
    }
    let Ok((mut main_camera, projection, mut camera_transform)) = camera.single_mut() else {
      return;
    };
    // Przeciąganie w trakcie powrotu z widoku struktury przejmuje kamerę od bieżącej skali.
    if view.as_mut().is_some_and(|view| view.interrupt())
      && let Projection::Orthographic(projection) = &*projection
    {
      main_camera.zoom_exponent = nearest_exponent(projection.scale, main_camera.zoom_base);
    }
    if let Projection::Orthographic(projection) = &*projection {
      camera_transform.translation +=
        (event.delta * Vec2::new(-1.0, 1.0)).extend(0.0) * projection.scale;
    }
  }
}

/// Wykładnik dyskretnego zoomu najbliższy skali `scale` (`zoom_base^wykładnik`).
fn nearest_exponent(scale: f32, base: f32) -> i32 {
  (scale.ln() / base.ln()).round() as i32
}

#[cfg(test)]
pub(crate) mod test_util;
#[cfg(test)]
mod tests;
