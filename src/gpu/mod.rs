//! Symulacja na GPU: stan cząstek w buforach, siatka (counting sort) i siły w compute
//! shaderach (`src/gpu/shaders`), rysowanie wprost z bufora stanu. W testach wyrocznią jest
//! skalarna implementacja f64 (`tests/`).

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::camera::{ClearColorConfig, Hdr, RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::mesh::{Mesh2d, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::storage::ShaderBuffer;
use bevy::sprite_render::{Material2dPlugin, MeshMaterial2d};
use bevy::window::PrimaryWindow;
use bytemuck::{Pod, Zeroable};
use rand::prelude::*;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

mod accumulation;
mod compute;
mod reset;
mod step_budget;
pub use compute::RuleParams;
pub use compute::stats::{GpuStats, SimStats};
pub use compute::timing::{GpuTimings, PassTimes, entries as timing_entries};
pub use reset::{
  RerollColors, RerollMatrix, RerollPhaseParams, RerollPhaseValues, RerollState, ZeroMatrix,
};
use step_budget::StepBudgetPlugin;
pub use step_budget::{SIM_SPEED, StepBudget, count_step};
pub mod headless;
mod material;
mod rules;
mod state_file;
pub use rules::{RuleFlags, RuleSource};

use crate::args::ProgramArgs;
use crate::config::*;
use crate::gpu::material::{NO_HUE, RenderParams};
use crate::options::{FieldInit, RuleSchema, SimOptions, SimState};
use crate::screen::ScreenSize;
use crate::spec::ParticleSpec;
use crate::ui::MainCamera;
use accumulation::FrameAccumulation;
use material::ParticleMaterial;

/// Największa liczba taktów fizyki na klatkę obrazu (podkroków GPU jest K razy więcej); nadwyżkę (zacięcie) pomijamy. Poniżej
/// tego limitu zakres kroków w klatce wyznacza `StepBudget` (symulacja zwalnia przy przeciążeniu).
pub const MAX_STEPS_PER_FRAME: u32 = 16;

/// Cząstka silnika w buforach GPU; układ jak `Particle` w `engine/types.wesl` (24 B). Pola modelu
/// są w osobnych buforach deklarowanych przez reguły (`GpuSim::model`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuParticle {
  pub pos: [f32; 2],
  /// Prędkość w obecnym kroku (j/s)
  pub vel: [f32; 2],
  pub species: u32,
  /// Stały identyfikator cząstki; bufor stanu jest w kolejności siatki, nie id.
  pub id: u32,
}

/// Geometria siatki: komórki o boku co najmniej `reach / GRID_REACH`, więc sąsiedztwo
/// `(2·GRID_REACH + 1)²` komórek pokrywa zasięg oddziaływania `reach` ([`RuleParams::reach`]). W
/// dużym świecie komórki są większe, żeby było ich najwyżej `MAX_CELLS` (więcej kandydatów na
/// cząstkę, wynik ten sam). W małym świecie (albo przy dużym zasięgu) komórek na oś jest co
/// najmniej `MIN_CELLS`, czyli sąsiedztwo obejmuje wtedy cały torus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
  pub world: Vec2,
  pub dims: UVec2,
  pub cell_size: Vec2,
  /// Zasięg oddziaływania: odcięcie sąsiadów w silniku (`EngineUniforms::interaction_radius`).
  pub reach: f32,
}

/// Komórek na oś co najmniej `2·GRID_REACH + 1`, żeby sąsiednie komórki się nie powtarzały.
const MIN_CELLS: u32 = 2 * GRID_REACH as u32 + 1;
/// Suma prefiksowa obsługuje do 256 bloków po 256 komórek; bufory komórek mają ten rozmiar, więc
/// zmiana geometrii nie wymaga nowych buforów.
pub const MAX_CELLS: u32 = 256 * 256;

impl Geometry {
  pub fn new(world: Vec2, reach: f32) -> Self {
    let dims_for = |side: f32| {
      UVec2::new(
        ((world.x / side).floor() as u32).max(MIN_CELLS),
        ((world.y / side).floor() as u32).max(MIN_CELLS),
      )
    };
    // Najmniejszy bok, przy którym komórek jest nie więcej niż `MAX_CELLS`; pętla tylko dla
    // bardzo wydłużonych światów, w których `MIN_CELLS` podbija krótszą oś.
    let mut side = (reach / GRID_REACH as f32).max((world.x * world.y / MAX_CELLS as f32).sqrt());
    while dims_for(side).element_product() > MAX_CELLS {
      side *= 1.01;
    }
    let dims = dims_for(side);
    Geometry {
      world,
      dims,
      cell_size: world / dims.as_vec2(),
      reach,
    }
  }

  pub fn num_cells(&self) -> u32 {
    self.dims.x * self.dims.y
  }
}

/// Stan startowy: pozycje jednostajne w świecie,
/// prędkości z ±125, losowe typy.
pub fn initial_particles(
  n: usize,
  types: usize,
  world: Vec2,
  rng: &mut impl Rng,
) -> Vec<GpuParticle> {
  (0..n)
    .map(|id| {
      let pos = Vec2::new(
        rng.random::<f32>() * world.x - world.x / 2.0,
        rng.random::<f32>() * world.y - world.y / 2.0,
      );
      let velocity = Vec2::new(
        rng.random::<f32>() * 250.0 - 125.0,
        rng.random::<f32>() * 250.0 - 125.0,
      );
      GpuParticle {
        pos: pos.to_array(),
        vel: velocity.to_array(),
        species: rng.random_range(0..types) as u32,
        id: id as u32,
      }
    })
    .collect()
}

/// Kolory typów cząstek: odcienie rozłożone od losowej fazy o losową rozpiętość.
pub fn random_colors(n: usize, rng: &mut impl Rng) -> Vec<Color> {
  let phase = 360.0 * rng.random::<f32>();
  let spread = 60.0 + 300.0 * rng.random::<f32>();
  (0..n)
    .map(|it| {
      let mut hue = phase + spread * it as f32 / n as f32;
      if hue > 360.0 {
        hue -= 360.0;
      }
      Color::lch(
        0.5 + 0.5 * rng.random::<f32>(),
        0.325 + 0.5 * rng.random::<f32>(),
        hue,
      )
    })
    .collect()
}

/// Bieżące kolory typów cząstek: z nich powstaje bufor `GpuSim::colors`, którego świat główny
/// nie odczyta.
#[derive(Resource)]
struct Palette(Vec<LinearRgba>);

impl Palette {
  fn new(colors: Vec<Color>) -> Self {
    Palette(colors.into_iter().map(LinearRgba::from).collect())
  }
}

/// Opis symulacji przekazywany do świata renderowania.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct GpuSim {
  pub state: Handle<ShaderBuffer>,
  /// Model cząstek (pola z reguł) równolegle do `state`: `model_stride` bajtów na cząstkę (przy
  /// `model_stride == 0` bufor dummy 4 B dla wspólnego układu bind group).
  pub model: Handle<ShaderBuffer>,
  pub model_stride: u32,
  /// Kolory typów cząstek (wspólny z materiałem).
  pub colors: Handle<ShaderBuffer>,
  pub num_particles: u32,
  pub num_types: u32,
  pub geometry: Geometry,
  /// Zwiększany przy każdym zapisie do `state` z zewnątrz symulacji (podmiana stanu) i przy zmianie
  /// `geometry`: krok po zmianie liczy histogram komórek od zera zamiast brać go z przebiegu sił
  /// poprzedniego kroku.
  pub state_epoch: u32,
}

/// Parametry silnika inne niż opcje reguł i licznik kroków: świat renderowania wykonuje
/// różnicę kroków od ostatniej klatki.
#[derive(Resource, Clone, Copy, Debug, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct GpuParams {
  /// Kolejność cząstek w komórce po id: trajektorie takie same co do bitu (wolniej).
  pub deterministic: bool,
  /// Takty stałego kroku zlecone silnikowi; GPU wykonuje `step_count × Substeps` podkroków.
  pub step_count: u64,
}

/// Domyślny próg próbkowania sąsiadów (kandydatów na cząstkę); powyżej niego silnik liczy
/// co `every`-tego kandydata z wagą `every`.
pub const DEFAULT_MAX_CANDIDATES: u32 = 256;

/// Wartości klawisza C, w kolejności cyklu.
pub const SAMPLING_CAPS: [u32; 4] = [128, 256, 512, 1024];

/// Próg próbkowania sąsiadów, czytany przy każdym kroku (`EngineUniforms::max_candidates`), więc
/// zmiana (klawisz C, `--max-candidates`, bench) działa od następnego kroku bez przekompilowania.
#[derive(Resource, Clone, Copy, Debug, ExtractResource)]
#[extract_app(RenderApp)]
pub struct SamplingCap(pub u32);

impl Default for SamplingCap {
  fn default() -> Self {
    SamplingCap(DEFAULT_MAX_CANDIDATES)
  }
}

impl SamplingCap {
  /// Następna wartość z `SAMPLING_CAPS`; po największej wraca do najmniejszej, a wartość spoza
  /// listy (z flagi) przechodzi do najbliższej większej.
  pub fn next(self) -> u32 {
    SAMPLING_CAPS
      .into_iter()
      .find(|&cap| cap > self.0)
      .unwrap_or(SAMPLING_CAPS[0])
  }
}

/// Największa liczba podkroków na takt (`Substeps`).
pub const MAX_SUBSTEPS: u32 = 8;

/// Wartości klawisza S i flagi `--substeps`, w kolejności cyklu.
pub const SUBSTEP_CYCLE: [u32; 3] = [1, 2, 4];

/// Podkroki GPU na takt stałego kroku (`DELTA_TIME`): K podkroków po `dt / K`, więcej pracy GPU
/// na takt za cenę mniejszego kroku czasu (sztywność, stabilność trybu RESOLVE). Zmiana działa od
/// następnego taktu: zapisuje `RuleParams::dt` (prędkość cząstki jest w j/s, więc się nie zmienia).
///
/// `GpuParams::step_count` liczy takty, `GpuProgress` podkroki GPU (takty × K).
#[derive(Resource, Clone, Copy, Debug, ExtractResource)]
#[extract_app(RenderApp)]
pub struct Substeps(pub u32);

impl Default for Substeps {
  fn default() -> Self {
    Substeps(1)
  }
}

impl Substeps {
  /// K ograniczone do `1..=MAX_SUBSTEPS`.
  pub fn get(self) -> u32 {
    self.0.clamp(1, MAX_SUBSTEPS)
  }

  /// Następna wartość z `SUBSTEP_CYCLE`; po największej wraca do najmniejszej, a wartość spoza
  /// cyklu przechodzi do najbliższej większej.
  pub fn next(self) -> u32 {
    SUBSTEP_CYCLE
      .into_iter()
      .find(|&k| k > self.0)
      .unwrap_or(SUBSTEP_CYCLE[0])
  }
}

/// Liczba podkroków wykonanych na GPU (takty × `Substeps`); `Arc` jest wspólny dla świata głównego i renderowania
/// (do wiadomości testów i metryk, bez readbacku).
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct GpuProgress(pub Arc<AtomicU64>);

pub struct GpuPlugin;

impl Plugin for GpuPlugin {
  fn build(&self, app: &mut App) {
    // Shadery są wkompilowane w binarkę (`embedded://partikl/gpu/shaders/...`), więc nie
    // potrzeba katalogu `assets/`. Ładujemy wszystkie moduły, bo importy WESL między
    // modułami wbudowanymi nie doczytują się same. Z feature `dev` zapis pliku przeładowuje
    // shader.
    // Uchwyty trzymamy: pipeline'y kolejkuje się dopiero po załadowaniu wszystkich modułów.
    let mut library = Vec::new();
    embedded_asset!(app, "shaders/engine/types.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/types.wesl"));
    embedded_asset!(app, "shaders/engine/uniforms.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/uniforms.wesl"));
    embedded_asset!(app, "shaders/rules/bindings.wesl");
    library.push(load_embedded_asset!(app, "shaders/rules/bindings.wesl"));
    embedded_asset!(app, "shaders/engine/bindings.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/bindings.wesl"));
    embedded_asset!(app, "shaders/engine/grid_build.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/grid_build.wesl"));
    embedded_asset!(app, "shaders/engine/prefix_sum.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/prefix_sum.wesl"));
    embedded_asset!(app, "shaders/engine/step_driver.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/step_driver.wesl"));
    embedded_asset!(app, "shaders/engine/stats.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/stats.wesl"));
    embedded_asset!(app, "shaders/engine/render.wesl");
    library.push(load_embedded_asset!(app, "shaders/engine/render.wesl"));
    embedded_asset!(app, "shaders/rules/matrix.wesl");
    library.push(load_embedded_asset!(app, "shaders/rules/matrix.wesl"));
    embedded_asset!(app, "shaders/rules/nodes.wesl");
    library.push(load_embedded_asset!(app, "shaders/rules/nodes.wesl"));
    // Zachowania, z których pliki reguł składają fizykę (`rules/behaviours/`).
    embedded_asset!(app, "shaders/rules/behaviours/attraction.wesl");
    library.push(load_embedded_asset!(
      app,
      "shaders/rules/behaviours/attraction.wesl"
    ));
    embedded_asset!(app, "shaders/rules/behaviours/separation.wesl");
    library.push(load_embedded_asset!(
      app,
      "shaders/rules/behaviours/separation.wesl"
    ));
    embedded_asset!(app, "shaders/rules/behaviours/flock.wesl");
    library.push(load_embedded_asset!(
      app,
      "shaders/rules/behaviours/flock.wesl"
    ));
    embedded_asset!(app, "shaders/rules/behaviours/overlap.wesl");
    library.push(load_embedded_asset!(
      app,
      "shaders/rules/behaviours/overlap.wesl"
    ));
    embedded_asset!(app, "shaders/rules/behaviours/phase.wesl");
    library.push(load_embedded_asset!(
      app,
      "shaders/rules/behaviours/phase.wesl"
    ));
    embedded_asset!(app, "shaders/rules/behaviours/motion.wesl");
    library.push(load_embedded_asset!(
      app,
      "shaders/rules/behaviours/motion.wesl"
    ));
    app.insert_resource(compute::ShaderLibrary(library));
    app
      .insert_resource(Time::<Fixed>::from_seconds(DELTA_TIME))
      .init_state::<SimState>()
      .init_resource::<SimOptions>()
      .init_resource::<GpuParams>()
      .init_resource::<GpuProgress>()
      .init_resource::<SamplingCap>()
      .init_resource::<Substeps>()
      .init_resource::<RenderQuality>()
      .add_plugins((
        Material2dPlugin::<ParticleMaterial>::default(),
        ExtractResourcePlugin::<GpuSim>::default(),
        ExtractResourcePlugin::<ParticleSpec>::default(),
        ExtractResourcePlugin::<rules::RuleFlags>::default(),
        ExtractResourcePlugin::<GpuParams>::default(),
        ExtractResourcePlugin::<GpuProgress>::default(),
        ExtractResourcePlugin::<SamplingCap>::default(),
        ExtractResourcePlugin::<Substeps>::default(),
        rules::RulesPlugin,
        compute::GpuComputePlugin,
        accumulation::AccumulationPlugin,
      ))
      // Bez okna (testy headless) stan dostarcza wywołujący przez `spawn_sim`.
      .add_systems(
        Startup,
        init_gpu.run_if(any_with_component::<PrimaryWindow>),
      )
      .init_resource::<RenderInterpolation>()
      .add_systems(
        Update,
        apply_render_quality.run_if(resource_changed::<RenderQuality>),
      )
      .add_systems(
        Update,
        update_interpolation.run_if(resource_exists::<GpuSim>),
      )
      .add_systems(
        Update,
        apply_hue
          .run_if(resource_exists::<GpuSim>)
          .run_if(resource_changed::<RuleSchema>),
      )
      // W `PostUpdate`: widzi zmiany specyfikacji z `Update` (klawisze, losowanie) w tej samej klatce,
      // przed ekstrakcją do świata renderowania.
      .add_systems(
        PostUpdate,
        sync_geometry
          .run_if(resource_exists::<GpuSim>)
          .run_if(resource_exists_and_changed::<ParticleSpec>),
      )
      .add_plugins((StepBudgetPlugin, reset::ResetPlugin))
      .add_systems(FixedUpdate, count_step.run_if(in_state(SimState::Running)));
  }
}

/// Czy render interpoluje pozycje między taktami (`params.w` materiału). Wyłączony w testach
/// headless, gdzie zegar stały nie biegnie (ułamek taktu byłby zawsze 0).
#[derive(Resource, Clone, Copy, Debug)]
pub struct RenderInterpolation(pub bool);

impl Default for RenderInterpolation {
  fn default() -> Self {
    RenderInterpolation(true)
  }
}

/// Cofnięcie rysowanej pozycji w sekundach: `(1 − α)·DELTA_TIME`, gdzie `α` to ułamek taktu od
/// ostatniego kroku (nie zależy od liczby podkroków). Gdy takt przepadł (`dropped`), GPU jest za zegarem i ułamek
/// taktu nie dotyczy jego ostatniego kroku: 0 (rysunek ostatniego stanu bez opóźnienia).
pub fn interpolation_lag(alpha: f32, dropped: bool) -> f32 {
  if dropped {
    0.0
  } else {
    (1.0 - alpha.clamp(0.0, 1.0)) * DELTA_TIME as f32
  }
}

/// Co klatkę przekazuje materiałowi cofnięcie pozycji (`params.w`). W pauzie zostawia ostatnie:
/// zegar stały biegnie dalej, więc ułamek taktu krążyłby od 0 do 1 nad zamrożonym stanem
/// i szybkie cząstki drgałyby o `vel·DELTA_TIME` wzdłuż prędkości.
fn update_interpolation(
  enabled: Res<RenderInterpolation>,
  state: Res<State<SimState>>,
  fixed: Res<Time<Fixed>>,
  budget: Res<StepBudget>,
  mut materials: ResMut<Assets<ParticleMaterial>>,
) {
  if *state.get() == SimState::Paused {
    return;
  }
  let lag = if enabled.0 {
    interpolation_lag(fixed.overstep_fraction(), budget.dropped())
  } else {
    0.0
  };
  for (_, material) in materials.iter_mut() {
    material.params.lag = lag;
  }
}

/// Stosuje `RenderQuality` w trakcie działania (klawisze B, A, `` ` ``, 1–2, `-` i `=`): format kamery (HDR),
/// akumulację klatek na kamerze i wygładzanie krawędzi oraz motion blur w materiale cząstek (tryb
/// mieszania i flagi w shaderze).
fn apply_render_quality(
  quality: Res<RenderQuality>,
  mut commands: Commands,
  cameras: Query<Entity, With<MainCamera>>,
  mut materials: ResMut<Assets<ParticleMaterial>>,
) {
  for camera in &cameras {
    let mut camera = commands.entity(camera);
    if quality.hdr {
      camera.insert(Hdr);
    } else {
      camera.remove::<Hdr>();
    }
    camera.insert(quality.msaa);
    if quality.tonemapping {
      camera.insert((Tonemapping::default(), DebandDither::default()));
    } else {
      camera.insert((Tonemapping::None, DebandDither::Disabled));
    }
    // Usunięcie znacznika zwalnia historię; ponowne wejście w tryb zaczyna od czarnego obrazu.
    if quality.motion_blur == MotionBlur::Accumulation {
      camera.insert(FrameAccumulation::with_scale(quality.blur_scale));
    } else {
      camera.remove::<FrameAccumulation>();
    }
  }
  for (_, material) in materials.iter_mut() {
    material.analytic_aa = quality.analytic_aa;
    material.params.analytic_aa = if quality.analytic_aa { 1.0 } else { 0.0 };
    material.params.motion_blur = quality.motion_blur as u32;
    material.params.blur_scale = quality.blur_scale;
    material.params.hue_mix = quality.hue_mix;
  }
}

/// Przesunięcie odcienia koloru gatunku polem z reguł (`//@hue`) albo sam kolor gatunku. Odświeżane przy
/// przeładowaniu reguł (pola modelu, a więc i offsety, się wtedy nie zmieniają).
fn apply_hue(schema: Res<RuleSchema>, mut materials: ResMut<Assets<ParticleMaterial>>) {
  let hue_word = schema.hue_word().unwrap_or(NO_HUE);
  for (_, material) in materials.iter_mut() {
    material.params.hue_word = hue_word;
  }
}

#[allow(clippy::too_many_arguments)] // parametry systemu Bevy
fn init_gpu(
  mut commands: Commands,
  args: Res<ProgramArgs>,
  spec: Res<ParticleSpec>,
  schema: Res<RuleSchema>,
  screen: ScreenSize,
  mut params: ResMut<GpuParams>,
  mut cap: ResMut<SamplingCap>,
  mut substeps: ResMut<Substeps>,
  buffers: ResMut<Assets<ShaderBuffer>>,
  meshes: ResMut<Assets<Mesh>>,
  materials: ResMut<Assets<ParticleMaterial>>,
) {
  params.deterministic = args.gpu_deterministic;
  cap.0 = args.max_candidates;
  substeps.0 = args.substeps;
  let mut rng = rand::rng();
  let world = screen.get();
  info!("świat symulacji {world} (ekran)");
  let particles = initial_particles(args.num_particles, spec.interactions.len(), world, &mut rng);
  let quality = RenderQuality {
    analytic_aa: args.antialias,
    hdr: args.hdr,
    ..RenderQuality::default()
  };
  commands.insert_resource(quality);
  let look = ParticleLook {
    size: args.particle_size,
    colors: random_colors(spec.interactions.len(), &mut rng),
    analytic_aa: quality.analytic_aa,
  };
  spawn_sim(
    &mut commands,
    buffers,
    meshes,
    materials,
    particles,
    &spec,
    &schema,
    world,
    look,
    &mut rng,
  );

  spawn_camera(&mut commands, None, ScalingMode::WindowSize, &quality);
}

/// Jakość rysowania: wygładzanie krawędzi (MSAA albo analitycznie w fragment shaderze, nie oba
/// naraz), format głównej tekstury kamery (HDR to `Rgba16Float`) i tonemapping z ditheringiem.
///
/// MSAA nie wygładza krawędzi elips: okrąg wycina `discard` w fragment shaderze (jedna decyzja
/// na piksel), więc MSAA kosztuje (ok. 12% renderu przy 500k), a obraz zostaje taki sam. Stąd
/// domyślnie wyłączone. Domyślnie LDR: kamera nie tonemapuje, kolory są żywe (biały 255) i
/// render tańszy (ok. 10%). HDR z tonemappingiem daje kolory przygaszone (biały 196) i wrażenie
/// na ekranach HDR/OLED; w aplikacji przełącza je klawisz B, analityczne AA klawisz A.
#[derive(Resource, Clone, Copy, Debug)]
pub struct RenderQuality {
  pub msaa: Msaa,
  pub hdr: bool,
  pub tonemapping: bool,
  /// Krawędź elipsy wygładzona w fragment shaderze (alpha blending); z MSAA wyłączonym.
  pub analytic_aa: bool,
  /// Rozmycie ruchu; klawisze `` ` ``, 1, 2.
  pub motion_blur: MotionBlur,
  /// Skala rozmycia (klawisze `-` i `=`): mnoży wydłużenie w trybie 1 i długość smugi w trybie 2.
  pub blur_scale: f32,
  /// Udział odcienia z pola `//@hue` (faza) w kolorze gatunku (klawisze `;` i `'`), w [0, 1].
  pub hue_mix: f32,
}

/// Domyślny udział odcienia z fazy w kolorze i krok klawiszy `;` `'`.
pub const DEFAULT_HUE_MIX: f32 = 0.25;
pub const HUE_MIX_STEP: f32 = 0.05;

/// Domyślna skala rozmycia i krok (mnożnik na naciśnięcie klawisza); skala nie ma ograniczeń.
pub const DEFAULT_BLUR_SCALE: f32 = 4.0;
pub const BLUR_SCALE_STEP: f32 = 1.25;

impl RenderQuality {
  /// Skala po `steps` krokach (ujemne: mniejsza); mnożenie, więc zawsze dodatnia.
  pub fn scaled_blur(&self, steps: i32) -> f32 {
    self.blur_scale * BLUR_SCALE_STEP.powi(steps)
  }

  /// Udział odcienia z fazy po `steps` krokach `HUE_MIX_STEP`, w [0, 1].
  pub fn stepped_hue_mix(&self, steps: i32) -> f32 {
    (self.hue_mix + HUE_MIX_STEP * steps as f32).clamp(0.0, 1.0)
  }
}

/// Tryb rozmycia ruchu. Wartość liczbowa trafia do shadera (`RenderParams::motion_blur`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum MotionBlur {
  /// Bez rozmycia (klawisz `` ` ``).
  #[default]
  Off = 0,
  /// Splot dysku z jednoosiowym kernelem pudełkowym wzdłuż prędkości (długość: przemieszczenie na
  /// takt × skala rozmycia); krycie liczone analitycznie w shaderze (klawisz 1).
  Elongation = 1,
  /// Akumulacja klatek: poprzednia klatka z mnożnikiem `accumulation::FADE` pod nową (klawisz 2).
  Accumulation = 2,
}

impl MotionBlur {
  /// Tryb przypisany klawiszowi (`Backquote`, `Digit1..2`).
  pub fn from_key(key: KeyCode) -> Option<MotionBlur> {
    match key {
      KeyCode::Backquote => Some(MotionBlur::Off),
      KeyCode::Digit1 => Some(MotionBlur::Elongation),
      KeyCode::Digit2 => Some(MotionBlur::Accumulation),
      _ => None,
    }
  }

  /// Klawisz (do HUD).
  pub fn key(self) -> &'static str {
    match self {
      MotionBlur::Off => "`",
      MotionBlur::Elongation => "1",
      MotionBlur::Accumulation => "2",
    }
  }

  pub fn label(self) -> &'static str {
    match self {
      MotionBlur::Off => "off",
      MotionBlur::Elongation => "elongation",
      MotionBlur::Accumulation => "accumulation",
    }
  }
}

impl Default for RenderQuality {
  fn default() -> Self {
    RenderQuality {
      msaa: Msaa::Off,
      hdr: false,
      tonemapping: true,
      analytic_aa: false,
      motion_blur: MotionBlur::Elongation,
      blur_scale: DEFAULT_BLUR_SCALE,
      hue_mix: DEFAULT_HUE_MIX,
    }
  }
}

/// Wygląd cząstek: promień, kolory typów, wygładzenie krawędzi.
pub struct ParticleLook {
  pub size: f32,
  pub colors: Vec<Color>,
  pub analytic_aa: bool,
}

/// Kamera symulacji: rzut ortogonalny na czarnym tle. `target` `None` to okno główne; obraz to
/// rysowanie bez okna (benchmark renderu).
pub fn spawn_camera(
  commands: &mut Commands,
  target: Option<Handle<Image>>,
  scaling_mode: ScalingMode,
  quality: &RenderQuality,
) {
  let mut camera = commands.spawn((
    MainCamera {
      zoom_base: 1.125,
      zoom_exponent: 1,
    },
    Camera2d,
    Camera {
      clear_color: ClearColorConfig::Custom(Color::BLACK),
      ..Default::default()
    },
    quality.msaa,
    Transform::default(),
    Projection::from(OrthographicProjection {
      scaling_mode,
      ..OrthographicProjection::default_2d()
    }),
  ));
  if quality.hdr {
    camera.insert(Hdr);
  }
  if !quality.tonemapping {
    camera.insert((Tonemapping::None, DebandDither::Disabled));
  }
  if quality.motion_blur == MotionBlur::Accumulation {
    camera.insert(FrameAccumulation::with_scale(quality.blur_scale));
  }
  if let Some(image) = target {
    camera.insert(RenderTarget::Image(image.into()));
  }
}

/// Bufor stanu cząstek.
fn state_buffer(particles: Vec<GpuParticle>) -> ShaderBuffer {
  ShaderBuffer::new(particles, RenderAssetUsages::RENDER_WORLD)
}

/// Model `n` cząstek: pola z `init=random` losowe z [0, 1), reszta wyzerowana. Przy pustym modelu
/// (`model_stride == 0`) to bufor dummy 4 B dla wspólnego układu bind group.
fn model_buffer(n: usize, schema: &RuleSchema, rng: &mut impl Rng) -> ShaderBuffer {
  ShaderBuffer::new(model_words(n, schema, rng), RenderAssetUsages::RENDER_WORLD)
}

/// Słowa bufora modelu (patrz [`model_buffer`]).
fn model_words(n: usize, schema: &RuleSchema, rng: &mut impl Rng) -> Vec<u32> {
  let stride = (schema.model_stride() / 4) as usize;
  let mut words = vec![0u32; (n * stride).max(1)];
  let random: Vec<usize> = schema
    .field_offsets()
    .zip(&schema.fields)
    .filter(|(_, field)| field.init == FieldInit::Random)
    .map(|(offset, _)| (offset / 4) as usize)
    .collect();
  if !random.is_empty() {
    for particle in words.chunks_exact_mut(stride) {
      for &word in &random {
        particle[word] = rng.random::<f32>().to_bits();
      }
    }
  }
  words
}

/// Bufor modelu z samymi zerami (fazy wyzerowane), tego samego rozmiaru co [`model_buffer`].
fn zero_model_buffer(n: usize, schema: &RuleSchema) -> ShaderBuffer {
  let words = (n * (schema.model_stride() / 4) as usize).max(1);
  ShaderBuffer::new(vec![0u32; words], RenderAssetUsages::RENDER_WORLD)
}

/// Bufor kolorów typów (liniowe RGBA).
fn color_buffer(colors: &[LinearRgba]) -> ShaderBuffer {
  let colors: Vec<[f32; 4]> = colors.iter().map(|color| color.to_f32_array()).collect();
  ShaderBuffer::new(colors, RenderAssetUsages::RENDER_WORLD)
}

/// Wysyła `particles` na GPU, tworzy encję do rysowania i zasób `GpuSim`; zwraca uchwyt bufora
/// stanu (do readbacku).
#[allow(clippy::too_many_arguments)]
pub fn spawn_sim(
  commands: &mut Commands,
  mut buffers: ResMut<Assets<ShaderBuffer>>,
  mut meshes: ResMut<Assets<Mesh>>,
  mut materials: ResMut<Assets<ParticleMaterial>>,
  particles: Vec<GpuParticle>,
  spec: &ParticleSpec,
  schema: &RuleSchema,
  world: Vec2,
  look: ParticleLook,
  rng: &mut impl Rng,
) -> Handle<ShaderBuffer> {
  let n = particles.len();
  let state = buffers.add(state_buffer(particles));
  let model_stride = schema.model_stride();
  let model = buffers.add(model_buffer(n, schema, rng));
  let palette = Palette::new(look.colors);
  let colors = buffers.add(color_buffer(&palette.0));

  let mut mesh = Mesh::new(
    PrimitiveTopology::TriangleList,
    RenderAssetUsages::RENDER_WORLD,
  );
  mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, particle_quads(n));
  let material = materials.add(ParticleMaterial {
    particles: state.clone(),
    colors: colors.clone(),
    model: model.clone(),
    params: RenderParams {
      radius: look.size,
      velocity_threshold: VELOCITY_THRESHOLD,
      analytic_aa: if look.analytic_aa { 1.0 } else { 0.0 },
      lag: 0.0,
      tick: DELTA_TIME as f32,
      motion_blur: RenderQuality::default().motion_blur as u32,
      blur_scale: DEFAULT_BLUR_SCALE,
      hue_mix: DEFAULT_HUE_MIX,
      hue_word: schema.hue_word().unwrap_or(NO_HUE),
      model_words: model_stride / 4,
    },
    analytic_aa: look.analytic_aa,
  });
  commands.spawn((
    Mesh2d(meshes.add(mesh)),
    MeshMaterial2d(material),
    NoFrustumCulling,
  ));

  commands.insert_resource(GpuSim {
    state: state.clone(),
    model,
    model_stride,
    colors,
    num_particles: n as u32,
    num_types: spec.interactions.len() as u32,
    geometry: Geometry::new(world, spec.params.reach()),
    state_epoch: 0,
  });
  commands.insert_resource(palette);
  state
}

/// Przebudowuje geometrię siatki, gdy zmienił się zasięg oddziaływania w `ParticleSpec`
/// (klawisze `[` `]`, przeładowanie reguł). Bufory komórek mają rozmiar `MAX_CELLS`, więc wystarczy
/// nowy `GpuSim`; `state_epoch` wymusza przeliczenie histogramu (cząstki są w komórkach starej
/// siatki), a `GpuSim` i `ParticleSpec` trafiają do świata renderowania w tej samej klatce.
fn sync_geometry(spec: Res<ParticleSpec>, mut sim: ResMut<GpuSim>) {
  let reach = spec.params.reach();
  if reach == sim.geometry.reach {
    return;
  }
  sim.geometry = Geometry::new(sim.geometry.world, reach);
  sim.state_epoch += 1;
}

/// Narożniki quada (dwa trójkąty) w jednostkach promienia cząstki.
const QUAD: [[f32; 2]; 6] = [
  [-1.0, -1.0],
  [1.0, -1.0],
  [1.0, 1.0],
  [-1.0, -1.0],
  [1.0, 1.0],
  [-1.0, 1.0],
];

/// Wierzchołki do rysowania: 6 na cząstkę, `(narożnik.x, narożnik.y, numer cząstki)`. Pozycję
/// cząstki czyta vertex shader z bufora stanu. Numer jest w wierzchołku, bo `vertex_index`
/// nie zaczyna się od 0: Bevy pakuje siatki do wspólnego bufora i rysuje od przesunięcia.
fn particle_quads(n: usize) -> Vec<[f32; 3]> {
  // Numer w f32 jest dokładny do 2^24.
  assert!(n <= 1 << 24, "za dużo cząstek do rysowania: {n}");
  (0..n)
    .flat_map(|i| QUAD.map(|[x, y]| [x, y, i as f32]))
    .collect()
}

#[cfg(test)]
mod tests;
