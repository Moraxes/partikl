use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{
  AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dKey, Material2dPipeline};

use crate::gpu::MotionBlur;

const SHADER: &str = "embedded://partikl/gpu/shaders/engine/render.wesl";

/// Materiał cząstek: vertex shader czyta stan wprost z bufora (bez encji na cząstkę).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
#[bind_group_data(ParticleMaterialKey)]
pub struct ParticleMaterial {
  #[storage(0, read_only)]
  pub particles: Handle<ShaderBuffer>,
  #[storage(1, read_only)]
  pub colors: Handle<ShaderBuffer>,
  #[uniform(2)]
  pub params: RenderParams,
  /// Jak `params.analytic_aa`; wybiera tryb mieszania materiału.
  pub analytic_aa: bool,
}

/// Parametry rysowania cząstek (`RenderParams` w `render.wesl`).
#[derive(Debug, Clone, Copy, ShaderType)]
pub struct RenderParams {
  /// Promień cząstki.
  pub radius: f32,
  /// Próg `|vel|²` (j²/s²): wolniejsze cząstki są okręgami, szybsze elipsami wzdłuż prędkości.
  pub velocity_threshold: f32,
  /// 1: krawędź wygładzona w fragment shaderze (alpha blending), 0: ostra (`discard`).
  pub analytic_aa: f32,
  /// Cofnięcie rysowanej pozycji w sekundach, `(1 − α)·DELTA_TIME` (patrz `interpolation_lag`).
  pub lag: f32,
  /// Długość taktu (`DELTA_TIME`): `vel·tick` to przemieszczenie na takt, z którego liczony jest
  /// kształt elipsy.
  pub tick: f32,
  /// Tryb motion blur jako `MotionBlur as u32`.
  pub motion_blur: u32,
  /// Dodatkowe cofnięcie (s) próbki toru w trybie wielokrotnych próbek; 0 dla zwykłego rysunku.
  pub sample_lag: f32,
  /// Mnożnik krycia próbki toru w trybie wielokrotnych próbek; 1 dla zwykłego rysunku.
  pub sample_alpha: f32,
}

/// Klucz specjalizacji potoku: zapis głębokości przy alpha blendingu.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct ParticleMaterialKey {
  depth_write: bool,
}

impl From<&ParticleMaterial> for ParticleMaterialKey {
  fn from(material: &ParticleMaterial) -> Self {
    // Wielokrotne próbki bez wygładzania: aktualna pozycja (pierwsza próbka) ma pełne krycie,
    // więc może zapisać warstwę jak w trybie opaque i przykrycie nadal zależy od `p.id`. Krawędź
    // wygładzona (krycie ułamkowe) zapisałaby głębokość półprzezroczystym pikselem i zasłoniła
    // cząstki rysowane później (ciemna obwódka), więc z wygładzaniem bez zapisu.
    ParticleMaterialKey {
      depth_write: material.params.motion_blur == MotionBlur::MultiSample as u32
        && !material.analytic_aa,
    }
  }
}

impl Material2d for ParticleMaterial {
  fn vertex_shader() -> ShaderRef {
    SHADER.into()
  }

  fn fragment_shader() -> ShaderRef {
    SHADER.into()
  }

  fn alpha_mode(&self) -> AlphaMode2d {
    // Rozmyte wydłużenie i wielokrotne próbki wymagają krycia z alpha blendingiem także bez
    // wygładzania krawędzi.
    let blur = self.params.motion_blur;
    if self.analytic_aa
      || blur == MotionBlur::Elongation as u32
      || blur == MotionBlur::MultiSample as u32
    {
      AlphaMode2d::Blend
    } else {
      AlphaMode2d::Opaque
    }
  }

  fn specialize(
    _pipeline: &Material2dPipeline,
    descriptor: &mut RenderPipelineDescriptor,
    _layout: &MeshVertexBufferLayoutRef,
    key: Material2dKey<Self>,
  ) -> Result<(), SpecializedMeshPipelineError> {
    // Bevy przy alpha blendingu wyłącza zapis głębokości; test (`GreaterEqual`) zostaje.
    if key.bind_group_data.depth_write
      && let Some(depth) = descriptor.depth_stencil.as_mut()
    {
      depth.depth_write_enabled = Some(true);
    }
    Ok(())
  }
}
