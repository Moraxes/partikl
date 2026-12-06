//! Motion blur przez akumulację klatek (`MotionBlur::Accumulation`, klawisz 2): poprzednia
//! klatka przyciemniona do `FADE` leży pod nowo narysowanymi cząstkami.
//!
//! Sposób: historia to własna tekstura w świecie renderowania, a dwa krótkie systemy w
//! harmonogramie kamery 2D (`Core2d`) robią resztę. Przed głównym przebiegiem `fade` rysuje
//! historię × `FADE` do głównej tekstury kamery (pipeline blit z Bevy, mnożnik jako stała
//! mieszania, więc bez własnego shadera), cząstki rysują się na tym, a po głównym przebiegu
//! `store` kopiuje główną teksturę do historii (przed tonemappingiem i UI, więc historia nie jest
//! tonemapowana co klatkę od nowa, a HUD nie zostawia smug). Ping-pong dwóch tekstur nie jest
//! potrzebny: historię czyta `fade` przed głównym przebiegiem, a zapisuje `store` po nim.
//!
//! Prostsze warianty odpadły: kamera z `ClearColorConfig::None` zachowuje poprzednią klatkę tylko
//! przypadkiem (główne tekstury są z puli `TextureCache`, a tonemapping HDR zamienia je miejscami
//! co klatkę, więc obraz byłby tonemapowany wielokrotnie); druga kamera rysująca do obrazu plus
//! pełnoekranowy sprite potrzebuje warstw renderowania, kopii projekcji i tak samo jawnej kopii
//! obrazu, czyli więcej kodu dla tego samego.
//!
//! Koszt poza trybem 2: żaden (systemy pomijają widok bez `FrameAccumulation`, tekstury historii
//! nie ma; powstaje przy wejściu w tryb i znika przy wyjściu). W trybie 2: jeden pełnoekranowy
//! przebieg i jedna kopia tekstury na klatkę.
//!
//! Ograniczenia: historia jest w przestrzeni ekranu, więc przesunięcie i zoom kamery rozmazują
//! cały obraz; zanik jest na klatkę, więc długość smug w czasie zależy od liczby klatek na
//! sekundę. W LDR (8 bitów sRGB) najciemniejsze odcienie (kody 1–2 z 255) nie gasną do zera, bo
//! `FADE` × kod zaokrągla się do tego samego kodu; to poziom niewidoczny na ekranie.

use bevy::core_pipeline::blit::{BlitPipeline, BlitPipelineKey};
use bevy::core_pipeline::schedule::{Core2d, Core2dSystems};
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::{
  BindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId,
  PipelineCache, RenderPassDescriptor, SpecializedRenderPipelines, Texture, TextureDescriptor,
  TextureDimension, TextureUsages, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::view::ViewTarget;
use bevy::render::{Render, RenderApp, RenderSystems};

/// Mnożnik poprzedniej klatki (w świetle liniowym): ślad cząstki gaśnie do ok. 10% po 10
/// klatkach, czyli przy 60 FPS smuga ma ok. 1/6 s. Stała na klatkę, nie na sekundę.
const FADE: f32 = 0.8;

/// Mnożnik poprzedniej klatki dla skali rozmycia: długość smugi (`1 − mnożnik` odwrotnie
/// proporcjonalne) rośnie liniowo ze skalą; granica 0,98 chroni przed nieskończoną smugą.
pub fn fade_for_scale(scale: f32) -> f32 {
  (1.0 - (1.0 - FADE) / scale.max(1.0e-3)).clamp(0.0, 0.98)
}

/// Znacznik kamery, której obraz akumuluje klatki; wstawia go `apply_render_quality` w trybie
/// `MotionBlur::Accumulation`.
#[derive(Component, Clone, Copy, Debug, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct FrameAccumulation {
  /// Mnożnik poprzedniej klatki.
  fade: f32,
}

impl FrameAccumulation {
  pub fn with_scale(scale: f32) -> Self {
    Self {
      fade: fade_for_scale(scale),
    }
  }
}

pub struct AccumulationPlugin;

impl Plugin for AccumulationPlugin {
  fn build(&self, app: &mut App) {
    app.add_plugins(ExtractComponentPlugin::<FrameAccumulation>::default());
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
      return;
    };
    render_app
      .add_systems(
        Render,
        // Jak `prepare_view_upscaling_pipelines` w Bevy: blokuje na kompilacji pipeline'u
        // (mutowalny `PipelineCache`), kolejność względem innych przygotowań bez znaczenia.
        prepare
          .in_set(RenderSystems::PrepareResources)
          .ambiguous_with_all(),
      )
      .add_systems(
        Core2d,
        (
          fade
            .after(Core2dSystems::Prepass)
            .before(Core2dSystems::MainPass),
          store
            .after(Core2dSystems::MainPass)
            .before(Core2dSystems::EarlyPostProcess),
        ),
      );
  }
}

/// Historia obrazu kamery (świat renderowania): tekstura w formacie i rozmiarze głównej
/// tekstury widoku, bind group do jej odczytu i pipeline zaniku.
#[derive(Component)]
struct History {
  texture: Texture,
  bind_group: BindGroup,
  pipeline: CachedRenderPipelineId,
  key: BlitPipelineKey,
}

/// Mieszanie zaniku: `historia × FADE` (stała mieszania), cel ignorowany.
const FADE_BLEND: BlendState = BlendState {
  color: BlendComponent {
    src_factor: BlendFactor::Constant,
    dst_factor: BlendFactor::Zero,
    operation: BlendOperation::Add,
  },
  alpha: BlendComponent::REPLACE,
};

/// Tworzy historię przy wejściu w tryb (wgpu zeruje nową teksturę, więc start jest od czarnego
/// obrazu) i od nowa po zmianie rozmiaru, formatu (HDR) albo MSAA; usuwa ją przy wyjściu z trybu.
fn prepare(
  mut commands: Commands,
  device: Res<RenderDevice>,
  mut pipeline_cache: ResMut<PipelineCache>,
  mut pipelines: ResMut<SpecializedRenderPipelines<BlitPipeline>>,
  blit: Res<BlitPipeline>,
  views: Query<(Entity, &ViewTarget, &Msaa, Option<&History>), With<FrameAccumulation>>,
  stale: Query<Entity, (With<History>, Without<FrameAccumulation>)>,
) {
  for entity in &stale {
    commands.entity(entity).remove::<History>();
  }
  for (entity, target, msaa, history) in &views {
    let main = target.main_texture();
    let key = BlitPipelineKey {
      target_format: target.main_texture_format(),
      blend_state: Some(FADE_BLEND),
      samples: msaa.samples(),
      source_space: None,
    };
    if history.is_some_and(|h| h.key == key && h.texture.size() == main.size()) {
      continue;
    }
    let texture = device.create_texture(&TextureDescriptor {
      label: Some("motion_blur_history"),
      size: main.size(),
      mip_level_count: 1,
      sample_count: 1,
      dimension: TextureDimension::D2,
      format: main.format(),
      usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
      view_formats: &[],
    });
    let view = texture.create_view(&TextureViewDescriptor::default());
    let bind_group = blit.create_bind_group(&device, &view, &pipeline_cache);
    let pipeline = pipelines.specialize(&pipeline_cache, &blit, key);
    pipeline_cache.block_on_render_pipeline(pipeline);
    commands.entity(entity).insert(History {
      texture,
      bind_group,
      pipeline,
      key,
    });
  }
}

/// Przed głównym przebiegiem: historia × `FADE` jako tło klatki (zamiast czyszczenia).
fn fade(
  view: ViewQuery<(&ViewTarget, &History, &FrameAccumulation)>,
  pipeline_cache: Res<PipelineCache>,
  mut ctx: RenderContext,
) {
  let (target, history, accumulation) = view.into_inner();
  let Some(pipeline) = pipeline_cache.get_render_pipeline(history.pipeline) else {
    return;
  };
  // Pierwsze użycie załącznika w klatce czyści go; główny przebieg potem go wczytuje.
  let color_attachments = [Some(target.get_color_attachment())];
  let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
    label: Some("motion_blur_fade"),
    color_attachments: &color_attachments,
    depth_stencil_attachment: None,
    timestamp_writes: None,
    occlusion_query_set: None,
    multiview_mask: None,
  });
  pass.set_render_pipeline(pipeline);
  pass.set_bind_group(0, &history.bind_group, &[]);
  pass.set_blend_constant(LinearRgba::rgb(
    accumulation.fade,
    accumulation.fade,
    accumulation.fade,
  ));
  pass.draw(0..3, 0..1);
}

/// Po głównym przebiegu (przed tonemappingiem): obraz klatki staje się historią.
fn store(view: ViewQuery<(&ViewTarget, &History)>, mut ctx: RenderContext) {
  let (target, history) = view.into_inner();
  let main = target.main_texture();
  ctx.command_encoder().copy_texture_to_texture(
    main.as_image_copy(),
    history.texture.as_image_copy(),
    main.size(),
  );
}
