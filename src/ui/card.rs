//! Obrys i karta wybranego elementu (plan observability, 5.3).
//!
//! - Obrys to `Mesh2d` nad cząstkami i grafem (jądro: pierścień, krawędź: pogrubiona linia,
//!   cząstka: kółko); grubość stała w pikselach ekranu, więc siatka jest przebudowywana także przy
//!   zmianie skali kamery.
//! - Karta to węzeł `bevy_ui` zakotwiczony przy elemencie na ekranie (`world_to_viewport`),
//!   odsunięty w bok poza element. Linia prowadzi poziomym odcinkiem na wysokości zaczepienia
//!   do bliższej krawędzi karty (zamiast obróconego węzła: prosta i bez artefaktów skali).
//!   Pozycja liczona z `GlobalTransform` kamery z poprzedniej klatki, więc w trakcie przelotu
//!   karta spóźnia się o klatkę.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::Mesh2d;
use bevy::prelude::*;
use bevy::sprite_render::{AlphaMode2d, ColorMaterial, MeshMaterial2d};

use super::MainCamera;
use super::element::{Element, Picked, composition_shares, element_anchor, element_text};
use super::graph::{EDGE_WIDTH, Geometry, edge_pieces};
use super::inspect::HudFont;
use crate::gpu::Palette;
use crate::observe::{Observation, Observed};

/// Wysokość warstwy obrysu: nad grafem (z = 10) i cząstkami.
pub const OUTLINE_Z: f32 = 20.0;
/// Grubość obrysu w pikselach ekranu.
pub const OUTLINE_PIXELS: f32 = 2.0;
/// Promień kółka obrysu cząstki w pikselach ekranu.
pub const PARTICLE_RING_PIXELS: f32 = 6.0;
/// Długość linii prowadzącej między elementem a kartą (piksele).
pub const LEADER_GAP: f32 = 28.0;
/// Margines karty od krawędzi ekranu (piksele).
pub const CARD_MARGIN: f32 = 8.0;
/// Rozmiar karty przed pierwszym układem (piksele).
const CARD_FALLBACK: Vec2 = Vec2::new(240.0, 150.0);
const OUTLINE_COLOR: LinearRgba = LinearRgba::new(1.0, 1.0, 1.0, 0.85);

#[derive(Component)]
struct OutlineView;
#[derive(Component)]
struct CardRoot;
#[derive(Component)]
struct CardText;
#[derive(Component)]
struct CardBar;
#[derive(Component)]
struct CardLeader;

pub struct CardPlugin;

impl Plugin for CardPlugin {
  fn build(&self, app: &mut App) {
    app
      .init_resource::<Picked>()
      .add_systems(Startup, (spawn_outline, spawn_card.after(super::init_ui)))
      .add_systems(
        Update,
        (update_outline, update_card_content, place_card_system)
          .chain()
          .after(super::element::clear_stale)
          .after(super::element::pick_on_left_click),
      );
  }
}

/// Siatka obrysu elementu; `per_pixel`: rozmiar piksela ekranu w jednostkach świata.
pub fn outline_geometry(observation: &Observation, element: Element, per_pixel: f32) -> Geometry {
  let mut geometry = Geometry::default();
  let width = OUTLINE_PIXELS * per_pixel;
  let Some((anchor, radius)) = element_anchor(observation, element) else {
    return geometry;
  };
  match element {
    Element::Core(_) => geometry.ring(anchor, radius + width, width, OUTLINE_COLOR),
    Element::Edge(i) => {
      let analysis = &observation.analysis;
      let centers: Vec<[f64; 2]> = analysis.cores.cores.iter().map(|c| c.center).collect();
      if let Some(bond) = analysis.bonds.get(i as usize) {
        for (a, b) in edge_pieces(observation.snapshot.torus(), &centers, &bond.edge) {
          geometry.thick_segment(a, b, (2.5 * EDGE_WIDTH).max(width), OUTLINE_COLOR);
        }
      }
    }
    Element::Particle(_) => geometry.ring(
      anchor,
      PARTICLE_RING_PIXELS * per_pixel,
      width,
      OUTLINE_COLOR,
    ),
  }
  geometry
}

fn spawn_outline(
  mut commands: Commands,
  mut meshes: ResMut<Assets<Mesh>>,
  mut materials: ResMut<Assets<ColorMaterial>>,
) {
  commands.spawn((
    OutlineView,
    Mesh2d(meshes.add(Geometry::default().into_mesh())),
    MeshMaterial2d(materials.add(ColorMaterial {
      alpha_mode: AlphaMode2d::Blend,
      ..default()
    })),
    Transform::from_xyz(0.0, 0.0, OUTLINE_Z),
    Visibility::Hidden,
    NoFrustumCulling,
  ));
}

/// Skala rzutu kamery (rozmiar piksela ekranu w jednostkach świata).
fn camera_scale(projection: &Projection) -> f32 {
  match projection {
    Projection::Orthographic(p) => p.scale,
    _ => 1.0,
  }
}

/// Przebudowuje obrys przy zmianie elementu, wyniku albo skali kamery.
/// Przesunięcie (wielokrotność świata) przenoszące `anchor` do obrazu torusa najbliższego środkowi
/// kamery: kamera w widoku struktury stoi na rozwiniętym środku, który bywa poza światem.
fn image_shift(observation: &Observation, anchor: Vec2, camera: Vec2) -> Vec2 {
  let torus = observation.snapshot.torus();
  let c = [f64::from(camera.x), f64::from(camera.y)];
  let a = [f64::from(anchor.x), f64::from(anchor.y)];
  let d = torus.delta(c, a);
  Vec2::new((c[0] + d[0] - a[0]) as f32, (c[1] + d[1] - a[1]) as f32)
}

fn update_outline(
  picked: Res<Picked>,
  observed: Res<Observed>,
  camera: Query<(&Projection, &GlobalTransform), With<MainCamera>>,
  mut meshes: ResMut<Assets<Mesh>>,
  mut view: Query<(&Mesh2d, &mut Visibility, &mut Transform), With<OutlineView>>,
  mut last: Local<Option<(Option<Element>, f32)>>,
) {
  let per_pixel = camera.single().map_or(1.0, |(p, _)| camera_scale(p));
  let Ok((mesh, mut visibility, mut transform)) = view.single_mut() else {
    return;
  };
  // Obrys w obrazie torusa najbliższym kamerze (co klatkę: kamera się porusza).
  if let (Some(o), Some(element), Ok((_, camera))) = (&observed.0, picked.0, camera.single())
    && let Some((anchor, _)) = element_anchor(o, element)
  {
    let shift = image_shift(o, anchor, camera.translation().truncate());
    if transform.translation.truncate() != shift {
      transform.translation.x = shift.x;
      transform.translation.y = shift.y;
    }
  }
  let state = (picked.0, per_pixel);
  if *last == Some(state) && !observed.is_changed() {
    return;
  }
  *last = Some(state);
  let geometry = match (&observed.0, picked.0) {
    (Some(o), Some(element)) => outline_geometry(o, element, per_pixel),
    _ => Geometry::default(),
  };
  *visibility = if geometry.is_empty() {
    Visibility::Hidden
  } else {
    Visibility::Inherited
  };
  if let Some(mut target) = meshes.get_mut(&mesh.0) {
    *target = geometry.into_mesh();
  }
}

fn spawn_card(mut commands: Commands, font: Option<Res<HudFont>>) {
  let font = font.map_or(FontSource::default(), |f| FontSource::Handle(f.0.clone()));
  commands
    .spawn((
      CardRoot,
      Node {
        position_type: PositionType::Absolute,
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.0),
        padding: UiRect::all(Val::Px(super::HUD_PADDING)),
        ..default()
      },
      BackgroundColor(super::HUD_BACKGROUND),
      Visibility::Hidden,
    ))
    .with_children(|card| {
      card.spawn((
        CardText,
        Text::new(""),
        TextFont {
          font,
          font_size: FontSize::Px(13.0),
          ..default()
        },
        TextColor(super::HUD_TEXT),
        super::hud_shadow(),
      ));
      card.spawn((
        CardBar,
        Node {
          width: Val::Px(200.0),
          height: Val::Px(6.0),
          display: Display::None,
          ..default()
        },
      ));
    });
  commands.spawn((
    CardLeader,
    Node {
      position_type: PositionType::Absolute,
      height: Val::Px(1.0),
      ..default()
    },
    BackgroundColor(Color::WHITE.with_alpha(0.7)),
    Visibility::Hidden,
  ));
}

/// Treść karty (tekst i pasek składu); tylko przy zmianie elementu, wyniku albo palety.
#[allow(clippy::too_many_arguments)]
fn update_card_content(
  mut commands: Commands,
  picked: Res<Picked>,
  observed: Res<Observed>,
  palette: Option<Res<Palette>>,
  mut text: Query<&mut Text, With<CardText>>,
  mut bar: Query<(Entity, &mut Node), With<CardBar>>,
) {
  let palette_changed = palette.as_ref().is_some_and(|p| p.is_changed());
  if !(picked.is_changed() || observed.is_changed() || palette_changed) {
    return;
  }
  let observation = observed.0.as_ref();
  let text_changed = picked.is_changed() || observed.is_changed();
  let content = if text_changed {
    match (observation, picked.0) {
      (Some(o), Some(element)) => element_text(o, element),
      _ => String::new(),
    }
  } else {
    String::new()
  };
  // Tekst (dla cząstki z przeszukaniem sąsiadów) tylko przy zmianie elementu albo wyniku; paleta
  // zmienia tylko pasek.
  if text_changed
    && let Ok(mut text) = text.single_mut()
    && text.0 != content
  {
    text.0 = content;
  }
  let Ok((bar, mut node)) = bar.single_mut() else {
    return;
  };
  commands.entity(bar).despawn_related::<Children>();
  let shares = match (observation, picked.0) {
    (Some(o), Some(Element::Core(i))) => o
      .analysis
      .cores
      .cores
      .get(i as usize)
      .map(|core| composition_shares(&core.composition))
      .unwrap_or_default(),
    _ => Vec::new(),
  };
  node.display = if shares.is_empty() {
    Display::None
  } else {
    Display::Flex
  };
  commands.entity(bar).with_children(|bar| {
    for (species, share) in shares {
      let color = palette
        .as_ref()
        .and_then(|p| p.color(species))
        .map_or(Color::WHITE.with_alpha(0.5), Color::from);
      bar.spawn((
        Node {
          width: Val::Percent(100.0 * share),
          height: Val::Percent(100.0),
          ..default()
        },
        BackgroundColor(color),
      ));
    }
  });
}

/// Położenie karty i linii prowadzącej na ekranie (piksele logiczne).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
  /// Lewy górny róg karty.
  pub origin: Vec2,
  /// Linia prowadząca: poziomy odcinek na wysokości zaczepienia, od `x_from` do `x_to`.
  pub leader: (f32, f32, f32),
}

/// Układ karty `card` (piksele) przy elemencie zaczepionym w `anchor` o promieniu ekranowym
/// `reach`: z boku (po prawej, a gdy się nie mieści, po lewej), pionowo wyśrodkowana na zaczepieniu
/// i przesunięta do ekranu. Linia prowadząca idzie od brzegu elementu do karty, więc karta nie
/// zasłania elementu. `None`, gdy zaczepienie jest poza ekranem.
pub fn place_card(anchor: Vec2, reach: f32, card: Vec2, viewport: Vec2) -> Option<Placement> {
  if anchor.x < 0.0 || anchor.y < 0.0 || anchor.x > viewport.x || anchor.y > viewport.y {
    return None;
  }
  let reach = reach.min(0.3 * viewport.x) + 4.0;
  let right = anchor.x + reach + LEADER_GAP + card.x + CARD_MARGIN <= viewport.x;
  let (x_from, x_to, left) = if right {
    let from = anchor.x + reach;
    (from, from + LEADER_GAP, from + LEADER_GAP)
  } else {
    let from = anchor.x - reach;
    (from, from - LEADER_GAP, from - LEADER_GAP - card.x)
  };
  let top = (anchor.y - 0.5 * card.y).clamp(
    CARD_MARGIN,
    (viewport.y - card.y - CARD_MARGIN).max(CARD_MARGIN),
  );
  Some(Placement {
    origin: Vec2::new(left, top),
    leader: (x_from, x_to, anchor.y),
  })
}

/// Ustawia kartę i linię prowadzącą przy elemencie; chowa je bez elementu albo poza ekranem.
#[allow(clippy::type_complexity)]
fn place_card_system(
  picked: Res<Picked>,
  observed: Res<Observed>,
  camera: Query<(&Camera, &GlobalTransform, &Projection), With<MainCamera>>,
  mut card: Query<
    (&mut Node, &mut Visibility, &ComputedNode),
    (With<CardRoot>, Without<CardLeader>),
  >,
  mut leader: Query<(&mut Node, &mut Visibility), (With<CardLeader>, Without<CardRoot>)>,
) {
  let (
    Ok((mut card_node, mut card_visibility, computed)),
    Ok((mut leader_node, mut leader_visibility)),
  ) = (card.single_mut(), leader.single_mut())
  else {
    return;
  };
  let placement = (|| {
    let element = picked.0?;
    let observation = observed.0.as_ref()?;
    let (camera, transform, projection) = camera.single().ok()?;
    let (anchor, radius) = element_anchor(observation, element)?;
    let anchor = anchor + image_shift(observation, anchor, transform.translation().truncate());
    let screen = camera
      .world_to_viewport(transform, anchor.extend(0.0))
      .ok()?;
    let viewport = camera.logical_viewport_size()?;
    let size = computed.size() * computed.inverse_scale_factor();
    let size = if size.x > 0.0 && size.y > 0.0 {
      size
    } else {
      CARD_FALLBACK
    };
    place_card(screen, radius / camera_scale(projection), size, viewport)
  })();
  let (card_wanted, leader_wanted) = if placement.is_some() {
    (Visibility::Inherited, Visibility::Inherited)
  } else {
    (Visibility::Hidden, Visibility::Hidden)
  };
  if *card_visibility != card_wanted {
    *card_visibility = card_wanted;
  }
  if *leader_visibility != leader_wanted {
    *leader_visibility = leader_wanted;
  }
  let Some(placement) = placement else { return };
  card_node.left = Val::Px(placement.origin.x);
  card_node.top = Val::Px(placement.origin.y);
  let (from, to, y) = placement.leader;
  leader_node.left = Val::Px(from.min(to));
  leader_node.top = Val::Px(y);
  leader_node.width = Val::Px((to - from).abs());
}

#[cfg(test)]
mod tests;
