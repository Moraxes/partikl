//! Graf struktur nad cząstkami (klawisz G): `Mesh2d` z kolorami wierzchołków i `ColorMaterial`.
//! Krawędzie to cienkie prostokąty (kolor to typ wiązania, przezroczystość to stabilność), węzły to
//! wielokąty o polu proporcjonalnym do liczby cząstek jądra, w kolorze gatunku dominującego.
//! Siatka jest przebudowywana przy zmianie wyniku analizy, trybu grafu albo palety.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, Mesh2d, PrimitiveTopology};
use bevy::prelude::*;
use bevy::sprite_render::{AlphaMode2d, ColorMaterial, MeshMaterial2d};
use partikl_analysis::{Analysis, Bond, Edge, Torus};

use crate::gpu::Palette;
use crate::observe::Observed;

/// Grubość krawędzi w jednostkach świata.
pub const EDGE_WIDTH: f32 = 0.6;
/// Promień węzła na pierwiastek z liczby cząstek jądra (pole proporcjonalne do liczby cząstek).
pub const NODE_RADIUS_PER_SQRT: f32 = 0.8;
/// Liczba boków wielokąta węzła.
pub const NODE_SIDES: usize = 12;
/// Liczba boków pierścienia obrysu.
pub const RING_SIDES: usize = 40;
/// Wysokość warstwy grafu: nad cząstkami (z = 0).
pub const GRAPH_Z: f32 = 10.0;
/// Stabilność (σ_d / ⟨d⟩), od której krawędź jest najbardziej przezroczysta.
const UNSTABLE: f64 = 0.1;

/// Kolory typów wiązań (liniowe RGBA); legenda w panelu używa tych samych.
pub const BOND_RIGID: LinearRgba = LinearRgba::new(0.05, 0.45, 1.0, 1.0);
pub const BOND_MOVING: LinearRgba = LinearRgba::new(1.0, 0.45, 0.05, 1.0);
pub const BOND_BOTH: LinearRgba = LinearRgba::new(0.1, 0.9, 0.2, 1.0);
pub const BOND_NONE: LinearRgba = LinearRgba::new(0.3, 0.3, 0.3, 1.0);
/// Kolor węzła, gdy brak palety.
const NODE_NEUTRAL: LinearRgba = LinearRgba::new(0.6, 0.6, 0.6, 1.0);

/// Tryb grafu (klawisz G): szkielet RNG → wszystkie wiązania → wyłączony.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphMode {
  /// Krawędzie grafu sąsiedztwa względnego (RNG), także bez wiązania.
  Skeleton,
  /// Wszystkie wiązania (krawędzie Gabriela, które są sztywne albo ruchowe).
  Bonds,
  #[default]
  Off,
}

impl GraphMode {
  pub fn next(self) -> GraphMode {
    match self {
      GraphMode::Skeleton => GraphMode::Bonds,
      GraphMode::Bonds => GraphMode::Off,
      GraphMode::Off => GraphMode::Skeleton,
    }
  }

  pub fn label(self) -> &'static str {
    match self {
      GraphMode::Skeleton => "skeleton",
      GraphMode::Bonds => "all bonds",
      GraphMode::Off => "off",
    }
  }
}

/// Znacznik encji z siatką grafu.
#[derive(Component)]
pub struct GraphView;

pub struct GraphPlugin;

impl Plugin for GraphPlugin {
  fn build(&self, app: &mut App) {
    app
      .init_resource::<GraphMode>()
      .init_resource::<Observed>()
      .add_systems(Startup, spawn_graph)
      .add_systems(Update, rebuild_graph);
  }
}

/// Siatka z samych wierzchołków: pozycje, kolory (liniowe RGBA) i trójkąty.
#[derive(Default)]
pub struct Geometry {
  pub positions: Vec<[f32; 3]>,
  pub colors: Vec<[f32; 4]>,
  pub indices: Vec<u32>,
}

impl Geometry {
  pub fn is_empty(&self) -> bool {
    self.indices.is_empty()
  }

  pub(super) fn quad(&mut self, corners: [Vec2; 4], color: LinearRgba) {
    let base = self.positions.len() as u32;
    for corner in corners {
      self.positions.push([corner.x, corner.y, 0.0]);
      self.colors.push(color.to_f32_array());
    }
    self
      .indices
      .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
  }

  /// Odcinek `a`–`b` jako prostokąt o grubości `EDGE_WIDTH`; zerowej długości pomija.
  fn segment(&mut self, a: Vec2, b: Vec2, color: LinearRgba) {
    self.thick_segment(a, b, EDGE_WIDTH, color);
  }

  /// Odcinek `a`–`b` jako prostokąt o grubości `width`; zerowej długości pomija.
  pub(super) fn thick_segment(&mut self, a: Vec2, b: Vec2, width: f32, color: LinearRgba) {
    let Some(dir) = (b - a).try_normalize() else {
      return;
    };
    let side = dir.perp() * (0.5 * width);
    self.quad([a - side, b - side, b + side, a + side], color);
  }

  /// Pierścień o promieniu wewnętrznym `radius` i grubości `width` (wielokąt `RING_SIDES` boków).
  pub(super) fn ring(&mut self, center: Vec2, radius: f32, width: f32, color: LinearRgba) {
    let at = |k: usize, r: f32| {
      let angle = std::f32::consts::TAU * k as f32 / RING_SIDES as f32;
      center + Vec2::new(angle.cos(), angle.sin()) * r
    };
    for k in 0..RING_SIDES {
      self.quad(
        [
          at(k, radius),
          at(k, radius + width),
          at(k + 1, radius + width),
          at(k + 1, radius),
        ],
        color,
      );
    }
  }

  /// Wielokąt foremny o `NODE_SIDES` bokach (wachlarz od środka).
  fn disc(&mut self, center: Vec2, radius: f32, color: LinearRgba) {
    let base = self.positions.len() as u32;
    self.positions.push([center.x, center.y, 0.0]);
    self.colors.push(color.to_f32_array());
    for k in 0..NODE_SIDES {
      let angle = std::f32::consts::TAU * k as f32 / NODE_SIDES as f32;
      self.positions.push([
        center.x + radius * angle.cos(),
        center.y + radius * angle.sin(),
        0.0,
      ]);
      self.colors.push(color.to_f32_array());
      let next = (k + 1) % NODE_SIDES;
      self
        .indices
        .extend([base, base + 1 + k as u32, base + 1 + next as u32]);
    }
  }

  pub(super) fn into_mesh(self) -> Mesh {
    Mesh::new(
      PrimitiveTopology::TriangleList,
      RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
    .with_inserted_indices(Indices::U32(self.indices))
  }
}

/// Kolor krawędzi z wiązania: typ wiązania i przezroczystość według stabilności (bez historii
/// stała).
fn edge_color(bond: Option<&Bond>) -> LinearRgba {
  let Some(bond) = bond else {
    return BOND_NONE.with_alpha(0.35);
  };
  let base = match (bond.rigid, bond.moving) {
    (true, true) => BOND_BOTH,
    (true, false) => BOND_RIGID,
    (false, true) => BOND_MOVING,
    (false, false) => BOND_NONE,
  };
  let alpha = match bond.stability {
    Some(s) => 0.9 - 0.6 * (s / UNSTABLE).clamp(0.0, 1.0) as f32,
    None => 0.6,
  };
  base.with_alpha(alpha)
}

/// Kawałki krawędzi: jeden odcinek albo, gdy idzie przez szew torusa, dwa: od `a` w stronę obrazu
/// `b` i od `b` w stronę obrazu `a` (każdy kawałek wychodzi poza świat, gdzie kamera widzi kopię).
pub(super) fn edge_pieces(torus: Torus, centers: &[[f64; 2]], edge: &Edge) -> Vec<(Vec2, Vec2)> {
  let a = centers[edge.a as usize];
  let b = centers[edge.b as usize];
  let delta = torus.delta_through(a, b, edge.image);
  let (pa, pb) = (
    Vec2::new(a[0] as f32, a[1] as f32),
    Vec2::new(b[0] as f32, b[1] as f32),
  );
  let delta = Vec2::new(delta[0] as f32, delta[1] as f32);
  if edge.image == [0, 0] {
    vec![(pa, pb)]
  } else {
    vec![(pa, pa + delta), (pb, pb - delta)]
  }
}

fn add_edge(
  geometry: &mut Geometry,
  torus: Torus,
  centers: &[[f64; 2]],
  edge: &Edge,
  color: LinearRgba,
) {
  for (a, b) in edge_pieces(torus, centers, edge) {
    geometry.segment(a, b, color);
  }
}

/// Siatka grafu dla wyniku analizy i trybu; `species_colors` to kolory gatunków (puste: neutralne).
/// Węzły (jądra) leżą pod krawędziami w kolejności rysowania wierzchołków, ale z jedną warstwą z.
pub fn build_geometry(
  analysis: &Analysis,
  world: [f32; 2],
  mode: GraphMode,
  species_colors: &[LinearRgba],
) -> Geometry {
  let mut geometry = Geometry::default();
  if mode == GraphMode::Off {
    return geometry;
  }
  let torus = Torus::new(world);
  let centers: Vec<[f64; 2]> = analysis.cores.cores.iter().map(|c| c.center).collect();
  match mode {
    GraphMode::Skeleton => {
      // RNG ⊆ Gabriel: typ wiązania bierzemy z krawędzi Gabriela o tych samych końcach.
      let bonds: HashMap<(u32, u32), &Bond> = analysis
        .bonds
        .iter()
        .map(|bond| ((bond.edge.a, bond.edge.b), bond))
        .collect();
      for edge in &analysis.graphs.rng {
        let color = edge_color(bonds.get(&(edge.a, edge.b)).copied());
        add_edge(&mut geometry, torus, &centers, edge, color);
      }
    }
    GraphMode::Bonds => {
      for bond in analysis.bonds.iter().filter(|bond| bond.bonded()) {
        add_edge(
          &mut geometry,
          torus,
          &centers,
          &bond.edge,
          edge_color(Some(bond)),
        );
      }
    }
    GraphMode::Off => {}
  }
  for core in &analysis.cores.cores {
    let color = species_colors
      .get(core.dominant_species() as usize)
      .copied()
      .unwrap_or(NODE_NEUTRAL)
      .with_alpha(0.9);
    let radius = NODE_RADIUS_PER_SQRT * (core.members.len() as f32).sqrt();
    geometry.disc(
      Vec2::new(core.center[0] as f32, core.center[1] as f32),
      radius,
      color,
    );
  }
  geometry
}

fn spawn_graph(
  mut commands: Commands,
  mut meshes: ResMut<Assets<Mesh>>,
  mut materials: ResMut<Assets<ColorMaterial>>,
) {
  let mesh = Geometry::default().into_mesh();
  commands.spawn((
    GraphView,
    Mesh2d(meshes.add(mesh)),
    MeshMaterial2d(materials.add(ColorMaterial {
      alpha_mode: AlphaMode2d::Blend,
      ..default()
    })),
    Transform::from_xyz(0.0, 0.0, GRAPH_Z),
    Visibility::Hidden,
    NoFrustumCulling,
  ));
}

/// Przebudowuje siatkę przy zmianie wyniku, trybu grafu albo (przy włączonym grafie) palety.
fn rebuild_graph(
  mode: Res<GraphMode>,
  observed: Res<Observed>,
  palette: Option<Res<Palette>>,
  mut meshes: ResMut<Assets<Mesh>>,
  mut view: Query<(&Mesh2d, &mut Visibility), With<GraphView>>,
) {
  let palette_changed = *mode != GraphMode::Off && palette.as_ref().is_some_and(|p| p.is_changed());
  if !(observed.is_changed() || mode.is_changed() || palette_changed) {
    return;
  }
  let Ok((mesh, mut visibility)) = view.single_mut() else {
    return;
  };
  let colors: Vec<LinearRgba> = palette
    .map(|p| (0..p.len()).filter_map(|i| p.color(i)).collect())
    .unwrap_or_default();
  let geometry = match &observed.0 {
    Some(o) => build_geometry(&o.analysis, o.snapshot.world, *mode, &colors),
    None => Geometry::default(),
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

#[cfg(test)]
mod tests;
