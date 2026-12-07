use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d};

use crate::gpu::MotionBlur;

const SHADER: &str = "embedded://partikl/gpu/shaders/engine/render.wesl";

/// Materiał cząstek: vertex shader czyta stan wprost z bufora (bez encji na cząstkę).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct ParticleMaterial {
  #[storage(0, read_only)]
  pub particles: Handle<ShaderBuffer>,
  #[storage(1, read_only)]
  pub colors: Handle<ShaderBuffer>,
  #[uniform(2)]
  pub params: RenderParams,
  /// Model cząstek (`GpuSim::model`, słowa 4 B w kolejności `particles`); render czyta z niego
  /// tylko pole odcienia (`RenderParams::hue_word`).
  #[storage(3, read_only)]
  pub model: Handle<ShaderBuffer>,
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
  /// Skala rozmycia (`RenderQuality::blur_scale`).
  pub blur_scale: f32,
  /// Udział odcienia z fazy w kolorze gatunku (`RenderQuality::hue_mix`).
  pub hue_mix: f32,
  /// Słowo pola odcienia w modelu cząstki (`RuleSchema::hue_word`): przesunięcie odcienia koloru
  /// gatunku; [`NO_HUE`]: sam kolor z palety gatunków.
  pub hue_word: u32,
  /// Słowa 4 B modelu na cząstkę (`model_stride / 4`).
  pub model_words: u32,
}

/// `RenderParams::hue_word` bez pola odcienia.
pub const NO_HUE: u32 = u32::MAX;

impl Material2d for ParticleMaterial {
  fn vertex_shader() -> ShaderRef {
    SHADER.into()
  }

  fn fragment_shader() -> ShaderRef {
    SHADER.into()
  }

  fn alpha_mode(&self) -> AlphaMode2d {
    // Rozmyte wydłużenie wymaga krycia z alpha blendingiem także bez wygładzania krawędzi.
    if self.analytic_aa || self.params.motion_blur == MotionBlur::Elongation as u32 {
      AlphaMode2d::Blend
    } else {
      AlphaMode2d::Opaque
    }
  }
}
