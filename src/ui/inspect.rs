//! Wejście i widoki podglądu struktur (plan observability, 5.1): klawisze V (tryb kolorów),
//! G (graf), L (panel i legenda), Tab / Shift+Tab (kolejna / poprzednia struktura), prawy przycisk
//! myszy (wybór struktury pod kursorem) oraz panel boczny z opisem wybranej struktury, podsumowaniem
//! wyniku i legendą kolorów.

use std::collections::VecDeque;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use partikl_analysis::flocks::MotionKind;
use partikl_analysis::{Analysis, CoreClass, Structure, StructureKind, Torus};

use super::MainCamera;
use super::graph::{BOND_BOTH, BOND_MOVING, BOND_NONE, BOND_RIGID, GraphMode};
use crate::gpu::Palette;
use crate::observe::{ColorMode, Observation, Observed, Observer, Selection};

/// Zasięg wyboru wokół jądra w pikselach ekranu (plus promień jądra).
pub const PICK_PIXELS: f32 = 6.0;
/// Do tylu jąder średnicę grafu struktury liczymy dokładnie (BFS z każdego jądra); większe
/// struktury: przybliżenie podwójnym przeszukaniem.
const EXACT_DIAMETER_MAX: usize = 400;

/// Font napisów HUD, współdzielony z panelem.
#[derive(Resource)]
pub struct HudFont(pub Handle<Font>);

/// Czy panel boczny i legenda są widoczne (klawisz L).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelVisible(pub bool);

impl Default for PanelVisible {
  fn default() -> Self {
    PanelVisible(true)
  }
}

/// Bieżący widok podglądu do wypisania w HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewState {
  pub colors: ColorMode,
  pub graph: GraphMode,
  pub panel: bool,
  /// Metryka z prędkością w jądrach (klawisz M).
  pub velocity_metric: bool,
}

impl Default for ViewState {
  fn default() -> Self {
    ViewState {
      colors: ColorMode::default(),
      graph: GraphMode::default(),
      panel: true,
      velocity_metric: false,
    }
  }
}

/// Kursor w świecie symulacji: punkt i rozmiar piksela ekranu w jednostkach świata.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct CursorWorld(pub Option<(Vec2, f32)>);

#[derive(Component)]
struct PanelRoot;
#[derive(Component)]
struct PanelText;
#[derive(Component)]
struct LegendList;

pub struct InspectPlugin;

impl Plugin for InspectPlugin {
  fn build(&self, app: &mut App) {
    app
      .init_resource::<Observed>()
      .init_resource::<Selection>()
      .init_resource::<ColorMode>()
      .init_resource::<Observer>()
      .init_resource::<GraphMode>()
      .init_resource::<PanelVisible>()
      .init_resource::<CursorWorld>()
      .add_systems(Startup, spawn_panel.after(super::init_ui))
      .add_systems(
        Update,
        (
          handle_inspect_keys,
          track_cursor,
          pick_on_right_click,
          update_panel,
        )
          .chain(),
      );
  }
}

/// Następna (`backwards == false`) albo poprzednia struktura z cyklicznym zawinięciem; od braku
/// wyboru Tab daje pierwszą, Shift+Tab ostatnią. `None` bez struktur.
pub fn step_selection(current: Option<u32>, count: usize, backwards: bool) -> Option<u32> {
  if count == 0 {
    return None;
  }
  let count = count as u32;
  Some(match (current, backwards) {
    (None, false) => 0,
    (None, true) => count - 1,
    (Some(i), false) => (i + 1) % count,
    (Some(i), true) => (i + count - 1) % count,
  })
}

pub fn handle_inspect_keys(
  keyboard: Res<ButtonInput<KeyCode>>,
  observed: Res<Observed>,
  mut colors: ResMut<ColorMode>,
  mut graph: ResMut<GraphMode>,
  mut panel: ResMut<PanelVisible>,
  mut selection: ResMut<Selection>,
) {
  if keyboard.just_pressed(KeyCode::KeyV) {
    *colors = colors.next();
  }
  if keyboard.just_pressed(KeyCode::KeyG) {
    *graph = graph.next();
  }
  if keyboard.just_pressed(KeyCode::KeyL) {
    panel.0 = !panel.0;
  }
  if keyboard.just_pressed(KeyCode::Tab) {
    let backwards = keyboard.pressed(KeyCode::ShiftLeft) || keyboard.pressed(KeyCode::ShiftRight);
    let count = observed
      .0
      .as_ref()
      .map_or(0, |o| o.analysis.structures.len());
    let next = step_selection(selection.0, count, backwards);
    if next != selection.0 {
      selection.0 = next;
    }
  }
}

/// Pozycja kursora w świecie (kamera `MainCamera`) i rozmiar piksela w jednostkach świata.
pub(super) fn track_cursor(
  windows: Query<&Window, With<PrimaryWindow>>,
  cameras: Query<(&Camera, &GlobalTransform, &Projection), With<MainCamera>>,
  mut cursor: ResMut<CursorWorld>,
) {
  let found = (|| {
    let position = windows.single().ok()?.cursor_position()?;
    let (camera, transform, projection) = cameras.single().ok()?;
    let point = camera.viewport_to_world_2d(transform, position).ok()?;
    let scale = match projection {
      Projection::Orthographic(p) => p.scale,
      _ => 1.0,
    };
    Some((point, scale))
  })();
  if cursor.0 != found {
    cursor.0 = found;
  }
}

/// Struktura jądra (`None`: izolowane albo granica).
fn core_structure(class: CoreClass) -> Option<u32> {
  match class {
    CoreClass::Object(s) | CoreClass::Grain(s) | CoreClass::Phase(s) => Some(s),
    CoreClass::Isolated | CoreClass::Boundary => None,
  }
}

/// Struktura najbliższego jądra w zasięgu `tolerance` (jednostki świata) od promienia jądra, po
/// torusie. `None`, gdy żadne jądro nie jest w zasięgu albo najbliższe nie ma struktury.
pub fn pick_structure(
  analysis: &Analysis,
  world: [f32; 2],
  point: Vec2,
  tolerance: f32,
) -> Option<u32> {
  let torus = Torus::new(world);
  let p = [f64::from(point.x), f64::from(point.y)];
  let mut best: Option<(f64, usize)> = None;
  for (i, core) in analysis.cores.cores.iter().enumerate() {
    let distance = torus.dist(p, core.center);
    if distance <= core.radius + f64::from(tolerance) && best.is_none_or(|(d, _)| distance < d) {
      best = Some((distance, i));
    }
  }
  core_structure(analysis.classes[best?.1])
}

/// Prawy przycisk: wybiera strukturę pod kursorem, gdzie indziej odznacza. Tylko gdy jest wynik.
pub(super) fn pick_on_right_click(
  mouse: Res<ButtonInput<MouseButton>>,
  cursor: Res<CursorWorld>,
  observed: Res<Observed>,
  mut selection: ResMut<Selection>,
) {
  if !mouse.just_pressed(MouseButton::Right) {
    return;
  }
  let (Some(observation), Some((point, per_pixel))) = (&observed.0, cursor.0) else {
    return;
  };
  let picked = pick_structure(
    &observation.analysis,
    observation.snapshot.world,
    point,
    PICK_PIXELS * per_pixel,
  );
  if picked != selection.0 {
    selection.0 = picked;
  }
}

/// Rodzaj struktury po angielsku (jak reszta HUD).
pub fn kind_label(kind: StructureKind) -> String {
  match kind {
    StructureKind::Object => "object".to_string(),
    StructureKind::Trivial => "trivial (single core)".to_string(),
    StructureKind::Grain(n) => format!("grain ({n}-fold)"),
    StructureKind::Percolating => "percolating phase".to_string(),
    StructureKind::GlobalFlock => "global flock".to_string(),
  }
}

fn motion_label(kind: MotionKind) -> &'static str {
  match kind {
    MotionKind::Static => "static",
    MotionKind::Swarm => "swarm",
    MotionKind::Vortex => "vortex",
    MotionKind::Polar => "polar",
    MotionKind::Nematic => "nematic",
  }
}

/// Promień bezwładności Rg i anizotropia ((λ₁ − λ₂)/(λ₁ + λ₂), 0 koło, 1 odcinek) struktury z
/// tensora bezwładności pozycji jąder rozwiniętych przez `offsets`, ważonych liczbą cząstek.
/// `None` dla struktury z nawinięciem (nie ma skończonego kształtu).
pub fn gyration(analysis: &Analysis, structure: &Structure, world: [f32; 2]) -> Option<(f64, f64)> {
  if !structure.winding.is_trivial() {
    return None;
  }
  let points: Vec<([f64; 2], f64)> = structure
    .cores
    .iter()
    .zip(&structure.offsets)
    .map(|(&c, offset)| {
      let core = &analysis.cores.cores[c as usize];
      let p = std::array::from_fn(|k| core.center[k] + f64::from(offset[k]) * f64::from(world[k]));
      (p, core.members.len() as f64)
    })
    .collect();
  let total: f64 = points.iter().map(|(_, w)| w).sum();
  if total <= 0.0 {
    return None;
  }
  let mean: [f64; 2] =
    std::array::from_fn(|k| points.iter().map(|(p, w)| p[k] * w).sum::<f64>() / total);
  let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
  for (p, w) in &points {
    let (dx, dy) = (p[0] - mean[0], p[1] - mean[1]);
    xx += w * dx * dx;
    xy += w * dx * dy;
    yy += w * dy * dy;
  }
  let (xx, xy, yy) = (xx / total, xy / total, yy / total);
  let trace = xx + yy;
  let spread = ((xx - yy) * 0.5).hypot(xy);
  let anisotropy = if trace > 0.0 {
    2.0 * spread / trace
  } else {
    0.0
  };
  Some((trace.sqrt(), anisotropy))
}

/// Odległości (liczba krawędzi) od `start` w grafie list sąsiedztwa: (najdalszy, jego odległość).
fn farthest(adjacency: &[Vec<usize>], start: usize) -> (usize, usize) {
  let mut distance = vec![usize::MAX; adjacency.len()];
  distance[start] = 0;
  let mut queue = VecDeque::from([start]);
  let mut last = (start, 0);
  while let Some(v) = queue.pop_front() {
    last = (v, distance[v]);
    for &w in &adjacency[v] {
      if distance[w] == usize::MAX {
        distance[w] = distance[v] + 1;
        queue.push_back(w);
      }
    }
  }
  last
}

/// Łańcuchowość: średnica grafu RNG struktury (w krawędziach, w jej największej składowej) przez
/// liczbę jąder. Łańcuch to ok. 1, zwarta siatka dużo mniej. Powyżej `EXACT_DIAMETER_MAX` jąder
/// średnica jest przybliżona (BFS z najdalszego od pierwszego jądra).
pub fn chainness(analysis: &Analysis, structure: &Structure) -> f64 {
  let n = structure.cores.len();
  if n == 0 {
    return 0.0;
  }
  let local = |c: u32| structure.cores.binary_search(&c).ok();
  let mut adjacency = vec![Vec::new(); n];
  for edge in &analysis.graphs.rng {
    if let (Some(a), Some(b)) = (local(edge.a), local(edge.b)) {
      adjacency[a].push(b);
      adjacency[b].push(a);
    }
  }
  let diameter = if n <= EXACT_DIAMETER_MAX {
    (0..n).map(|v| farthest(&adjacency, v).1).max().unwrap_or(0)
  } else {
    let (far, _) = farthest(&adjacency, 0);
    farthest(&adjacency, far).1
  };
  diameter as f64 / n as f64
}

/// Opis wybranej struktury.
pub fn structure_text(observation: &Observation, index: u32) -> String {
  let analysis = &observation.analysis;
  let Some(s) = analysis.structures.get(index as usize) else {
    return String::new();
  };
  let mut composition = vec![0u32; observation.snapshot.types];
  for &c in &s.cores {
    for (total, n) in composition
      .iter_mut()
      .zip(&analysis.cores.cores[c as usize].composition)
    {
      *total += n;
    }
  }
  let all: u32 = composition.iter().sum::<u32>().max(1);
  let species: Vec<String> = composition
    .iter()
    .enumerate()
    .filter(|(_, n)| **n > 0)
    .map(|(i, n)| format!("{i}: {:.0}%", 100.0 * f64::from(*n) / f64::from(all)))
    .collect();
  let winding = if s.winding.is_trivial() {
    "none".to_string()
  } else {
    s.winding
      .basis()
      .iter()
      .map(|v| format!("({},{})", v[0], v[1]))
      .collect::<Vec<_>>()
      .join(" ")
  };
  let shape = gyration(analysis, s, observation.snapshot.world)
    .map_or("Rg –  anisotropy –".to_string(), |(rg, an)| {
      format!("Rg {rg:.1}  anisotropy {an:.2}")
    });
  let radial =
    partikl_analysis::radial::structure_anatomy(analysis, &observation.snapshot, index as usize)
      .map_or(String::new(), |r| {
        format!(
          "\nradial {}\n  r50 {:.1}  r90/r10 {:.1}\n  dipole {:.2}  swirl {:+.2}",
          r.kind.label(),
          r.r50,
          r.concentration,
          r.dipole,
          r.swirl
        )
      });
  format!(
    "{}  #{}\nparticles {}  cores {}\nspecies {}\nwinding {winding}\nmotion {}\n  polar {:.2}  vortex {:.2}\n  |v| {:.1}  omega {:.3}\n{shape}\nchainness {:.2}{radial}",
    kind_label(s.kind),
    index,
    s.particles,
    s.cores.len(),
    species.join("  "),
    motion_label(s.motion_kind),
    s.motion.polar,
    s.motion.vortex,
    s.motion.mean_speed,
    s.motion.omega,
    chainness(analysis, s),
  )
}

/// Podsumowanie wyniku bez wyboru: liczby struktur wg rodzaju, jąder, udział cząstek w strukturach.
pub fn summary_text(observation: &Observation) -> String {
  let analysis = &observation.analysis;
  let count =
    |pred: fn(StructureKind) -> bool| analysis.structures.iter().filter(|s| pred(s.kind)).count();
  let in_structures: u32 = analysis.structures.iter().map(|s| s.particles).sum();
  let share = 100.0 * f64::from(in_structures) / observation.snapshot.len().max(1) as f64;
  format!(
    "structures {}\n  objects {}  trivial {}\n  grains {}  phases {}\ncores {}\nparticles in structures {share:.0}%\nbonds {}\nTab / right click: select",
    analysis.structures.len(),
    count(|k| k == StructureKind::Object),
    count(|k| k == StructureKind::Trivial),
    count(|k| matches!(k, StructureKind::Grain(_))),
    count(|k| matches!(k, StructureKind::Percolating | StructureKind::GlobalFlock)),
    analysis.cores.cores.len(),
    if analysis.has_history {
      "from history"
    } else {
      "no history"
    },
  )
}

/// Wpis legendy: kwadracik w kolorze (`None`: sam tekst) i opis.
#[derive(Clone, Debug, PartialEq)]
pub struct LegendEntry {
  pub color: Option<LinearRgba>,
  pub text: String,
}

fn entry(color: LinearRgba, text: &str) -> LegendEntry {
  LegendEntry {
    color: Some(color),
    text: text.to_string(),
  }
}

fn note(text: &str) -> LegendEntry {
  LegendEntry {
    color: None,
    text: text.to_string(),
  }
}

/// Legenda trybu kolorów i grafu. Kolory klas jak `class_color` w `labels.wesl`; `species` to
/// kolory gatunków z palety.
pub fn legend(mode: ColorMode, graph: GraphMode, species: &[LinearRgba]) -> Vec<LegendEntry> {
  let mut entries = match mode {
    ColorMode::Species => species
      .iter()
      .enumerate()
      .map(|(i, c)| entry(*c, &format!("species {i}")))
      .collect(),
    ColorMode::Structure => vec![
      note("random hue per structure"),
      entry(LinearRgba::rgb(0.06, 0.06, 0.06), "gas, no structure"),
    ],
    ColorMode::Class => vec![
      entry(LinearRgba::rgb(0.06, 0.06, 0.06), "gas"),
      entry(LinearRgba::rgb(0.25, 0.25, 0.3), "isolated core"),
      entry(LinearRgba::rgb(1.0, 0.45, 0.05), "object"),
      entry(LinearRgba::rgb(0.1, 0.45, 1.0), "grain"),
      entry(LinearRgba::rgb(0.9, 0.05, 0.6), "boundary"),
      entry(LinearRgba::rgb(0.1, 0.85, 0.3), "phase"),
    ],
    ColorMode::Orientation => vec![
      note("hue = grain orientation"),
      entry(LinearRgba::rgb(0.06, 0.06, 0.06), "not in a grain"),
    ],
    ColorMode::Direction => vec![note("hue = direction, brightness = speed")],
    ColorMode::Persistence => vec![
      note("share of history in the same core"),
      entry(LinearRgba::rgb(1.0, 0.0, 0.0), "passing through"),
      entry(LinearRgba::rgb(0.25, 1.0, 0.0), "half"),
      entry(LinearRgba::rgb(0.02, 1.0, 1.0), "persistent"),
      entry(LinearRgba::rgb(0.06, 0.06, 0.06), "gas, no history"),
    ],
  };
  if graph != GraphMode::Off {
    entries.push(note("graph:"));
    entries.push(entry(BOND_RIGID, "rigid bond"));
    entries.push(entry(BOND_MOVING, "moving bond"));
    entries.push(entry(BOND_BOTH, "rigid and moving"));
    if graph == GraphMode::Skeleton {
      entries.push(entry(BOND_NONE, "no bond"));
    }
  }
  entries
}

fn spawn_panel(mut commands: Commands, font: Option<Res<HudFont>>) {
  let font = font.map_or(FontSource::default(), |f| FontSource::Handle(f.0.clone()));
  commands
    .spawn((
      PanelRoot,
      Node {
        position_type: PositionType::Absolute,
        right: Val::Px(12.0),
        top: Val::Px(10.0),
        width: Val::Px(250.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(12.0),
        padding: UiRect::all(Val::Px(super::HUD_PADDING)),
        ..default()
      },
      BackgroundColor(super::HUD_BACKGROUND),
    ))
    .with_children(|root| {
      root.spawn((
        PanelText,
        Text::new(""),
        TextFont {
          font,
          font_size: FontSize::Px(13.0),
          ..default()
        },
        TextColor(super::HUD_TEXT),
        super::hud_shadow(),
      ));
      root.spawn((
        LegendList,
        Node {
          flex_direction: FlexDirection::Column,
          row_gap: Val::Px(2.0),
          ..default()
        },
      ));
    });
}

/// Zawartość panelu i legendy; widoczność według `PanelVisible`. Opis struktury liczony tylko przy
/// zmianie wyniku albo wyboru (BFS średnicy bywa drogi), reszta co klatkę.
#[allow(clippy::too_many_arguments)]
fn update_panel(
  mut commands: Commands,
  observed: Res<Observed>,
  selection: Res<Selection>,
  observer: Res<Observer>,
  mode: Res<ColorMode>,
  graph: Res<GraphMode>,
  visible: Res<PanelVisible>,
  palette: Option<Res<Palette>>,
  font: Option<Res<HudFont>>,
  mut cached: Local<String>,
  mut shown: Local<Vec<LegendEntry>>,
  mut root: Query<&mut Visibility, With<PanelRoot>>,
  mut text: Query<&mut Text, With<PanelText>>,
  legend_list: Query<Entity, With<LegendList>>,
) {
  if let Ok(mut visibility) = root.single_mut() {
    let wanted = if visible.0 {
      Visibility::Inherited
    } else {
      Visibility::Hidden
    };
    if *visibility != wanted {
      *visibility = wanted;
    }
  }
  if observed.is_changed() || selection.is_changed() {
    *cached = match (&observed.0, selection.0) {
      (Some(o), Some(i)) => structure_text(o, i),
      (Some(o), None) => summary_text(o),
      (None, _) => String::new(),
    };
  }
  let content = match (&observed.0, observer.busy) {
    (Some(_), _) => cached.clone(),
    (None, true) => "analysis…".to_string(),
    (None, false) => "pause (space) to analyse".to_string(),
  };
  if let Ok(mut text) = text.single_mut()
    && text.0 != content
  {
    text.0 = content;
  }

  let colors: Vec<LinearRgba> = palette
    .map(|p| (0..p.len()).filter_map(|i| p.color(i)).collect())
    .unwrap_or_default();
  let entries = legend(*mode, *graph, &colors);
  if entries == *shown {
    return;
  }
  let Ok(list) = legend_list.single() else {
    return;
  };
  let font = font.map_or(FontSource::default(), |f| FontSource::Handle(f.0.clone()));
  commands.entity(list).despawn_related::<Children>();
  commands.entity(list).with_children(|list| {
    for entry in &entries {
      list
        .spawn(Node {
          align_items: AlignItems::Center,
          column_gap: Val::Px(6.0),
          ..default()
        })
        .with_children(|row| {
          if let Some(color) = entry.color {
            row.spawn((
              Node {
                width: Val::Px(10.0),
                height: Val::Px(10.0),
                ..default()
              },
              BackgroundColor(color.into()),
            ));
          }
          row.spawn((
            Text::new(entry.text.clone()),
            TextFont {
              font: font.clone(),
              font_size: FontSize::Px(13.0),
              ..default()
            },
            TextColor(super::HUD_TEXT_DIM),
            super::hud_shadow(),
          ));
        });
    }
  });
  *shown = entries;
}

#[cfg(test)]
mod tests;
