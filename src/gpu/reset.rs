//! Losowanie w trakcie działania: nowa macierz sił (klawisz R) i nowa paleta kolorów typów (też R),
//! do których symulacja przechodzi płynnie, od razu nowe parametry faz (klawisz T) i wartości faz
//! (klawisz Y). Ctrl+R/T/Y zeruje to, co dana litera losuje (macierz płynnie, fazy od razu). Nowy
//! stan cząstek ([`RerollState`]) nie ma klawisza, zostaje dla testów.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::color::{Mix, Oklaba};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use rand::prelude::*;

use super::{
  GpuSim, Palette, color_buffer, initial_particles, model_buffer, random_colors, state_buffer,
  zero_model_buffer,
};
use crate::args::ProgramArgs;
use crate::gpu::RuleParams;
use crate::loading::{LoadError, dump_timestamped_spec, generate_particle_spec};
use crate::options::{FieldInit, RuleSchema, SimState};
use crate::spec::{Interaction, ParticleSpec, random_frequency_offsets, random_phase_pairs};

/// Prośba o nową macierz sił.
#[derive(Message, Clone, Copy, Debug)]
pub struct RerollMatrix;

/// Prośba o nowy stan cząstek i kolory typów.
#[derive(Message, Clone, Copy, Debug)]
pub struct RerollState;

/// Prośba o macierz zerową (przejście do zer, jak przy nowej macierzy).
#[derive(Message, Clone, Copy, Debug)]
pub struct ZeroMatrix;

/// Prośba o nowe parametry faz (J, K, rozrzut częstości, pary gatunków); z `zero` ustawia je na zero.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct RerollPhaseParams {
  pub zero: bool,
}

/// Prośba o nowe wartości pól modelu z `init=random` (fazy), bez zmiany macierzy i pozycji
/// cząstek; z `zero` wszystkie pola modelu (fazy) są zerowane.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct RerollPhaseValues {
  pub zero: bool,
}

/// Prośba o nowe kolory typów.
#[derive(Message, Clone, Copy, Debug)]
pub struct RerollColors {
  pub over: Duration,
}

/// Trwające przejście macierzy (w pauzie stoi, jak symulacja).
#[derive(Resource, Default)]
struct MatrixTransition(Option<Tween<Interaction>>);

/// Trwające przejście palety (tylko wygląd, więc biegnie też w pauzie).
#[derive(Resource, Default)]
struct ColorTransition(Option<Tween<LinearRgba>>);

/// Przejście od listy wartości `from` do `to` (wierszy macierzy, kolorów typów).
struct Tween<T> {
  from: Vec<T>,
  to: Vec<T>,
  over: Duration,
  elapsed: Duration,
}

impl<T> Tween<T> {
  fn new(from: Vec<T>, to: Vec<T>, over: Duration) -> Self {
    Tween {
      from,
      to,
      over,
      elapsed: Duration::ZERO,
    }
  }
}

fn advance<T>(
  transition: &mut Option<Tween<T>>,
  delta: Duration,
  mix: impl Fn(&T, &T, f32) -> T,
) -> Option<Vec<T>> {
  let mut tween = transition.take()?;
  tween.elapsed += delta;
  if tween.elapsed >= tween.over {
    return Some(tween.to);
  }
  let t = tween.elapsed.div_duration_f32(tween.over);
  let values = tween
    .from
    .iter()
    .zip(&tween.to)
    .map(|(from, to)| mix(from, to, t))
    .collect();
  *transition = Some(tween);
  Some(values)
}

/// Wiersz macierzy w trakcie przejścia: każdy współczynnik liniowo.
fn mix_row(from: &Interaction, to: &Interaction, t: f32) -> Interaction {
  Interaction {
    force_coeffs: from
      .force_coeffs
      .iter()
      .zip(&to.force_coeffs)
      .map(|(a, b)| a + (b - a) * t)
      .collect(),
  }
}

/// Kolor w trakcie przejścia: liniowo w Oklab, więc jasność zmienia się równo dla oka.
fn mix_color(from: &LinearRgba, to: &LinearRgba, t: f32) -> LinearRgba {
  Oklaba::from(*from).mix(&Oklaba::from(*to), t).into()
}

pub(super) struct ResetPlugin;

impl Plugin for ResetPlugin {
  fn build(&self, app: &mut App) {
    app
      .add_message::<RerollMatrix>()
      .add_message::<RerollState>()
      .add_message::<ZeroMatrix>()
      .add_message::<RerollPhaseParams>()
      .add_message::<RerollPhaseValues>()
      .add_message::<RerollColors>()
      .init_resource::<MatrixTransition>()
      .init_resource::<ColorTransition>()
      .add_systems(
        Update,
        (
          // Najpierw krok trwającego przejścia: ponowne losowanie startuje z macierzy tej klatki.
          // Parametry faz przed macierzą: zapisana specyfikacja (R) ma już nowe.
          (
            advance_matrix_transition.run_if(in_state(SimState::Running)),
            reroll_phase_params.run_if(on_message::<RerollPhaseParams>),
            start_matrix_transition.run_if(on_message::<RerollMatrix>),
            start_zero_matrix_transition.run_if(on_message::<ZeroMatrix>),
          )
            .chain(),
          // Jak wyżej dla palety; nowy stan kończy jej przejście, a nowe przejście startuje z
          // palety nowego stanu. W `Update`, przed zdarzeniami assetów (`PostUpdate`): nowe
          // bufory i `state_epoch` trafiają do świata renderowania w tej samej klatce.
          (
            advance_color_transition.run_if(resource_exists::<Palette>),
            reroll_state
              .run_if(resource_exists::<GpuSim>)
              .run_if(on_message::<RerollState>),
            reroll_phase_values
              .run_if(resource_exists::<GpuSim>)
              .run_if(on_message::<RerollPhaseValues>),
            start_color_transition
              .run_if(resource_exists::<Palette>)
              .run_if(on_message::<RerollColors>),
            upload_palette
              .run_if(resource_exists::<GpuSim>)
              .run_if(resource_exists_and_changed::<Palette>),
          )
            .chain(),
        ),
      );
  }
}

/// Przesuwa macierz w stronę celu. Bez przejścia nie dotyka `ParticleSpec`, więc macierz nie
/// jest wysyłana na GPU.
fn advance_matrix_transition(
  time: Res<Time>,
  mut transition: ResMut<MatrixTransition>,
  mut spec: ResMut<ParticleSpec>,
) {
  if let Some(interactions) = advance(&mut transition.0, time.delta(), mix_row) {
    spec.interactions = interactions;
  }
}

/// Zakresy losowania parametrów faz (swarmalatory): J, K (1/s) i rozrzut
/// częstości (obr/s). Obejmują stany z pracy O'Keeffe'a (sync, async, fala fazowa, kliny, aktywny);
/// przy `phase_pull` = 300 człon fazowy sięga ±900, ponad typowe ±500 macierzy.
const PHASE_ATTRACTION_RANGE: std::ops::RangeInclusive<f32> = -1.0..=3.0;
const PHASE_COUPLING_RANGE: std::ops::RangeInclusive<f32> = -1.5..=1.5;
const FREQUENCY_SPREAD_RANGE: std::ops::RangeInclusive<f32> = 0.0..=0.5;

/// Parametry z nowymi losowymi parametrami faz (J, K, rozrzut częstości); pozostałe bez zmian.
pub(super) fn random_phase_params(params: RuleParams, rng: &mut impl Rng) -> RuleParams {
  RuleParams {
    phase_attraction: rng.random_range(PHASE_ATTRACTION_RANGE),
    phase_coupling: rng.random_range(PHASE_COUPLING_RANGE),
    frequency_spread: rng.random_range(FREQUENCY_SPREAD_RANGE),
    ..params
  }
}

/// Parametry z wyzerowanymi parametrami faz (J, K, rozrzut częstości); pozostałe bez zmian.
pub(super) fn zero_phase_params(params: RuleParams) -> RuleParams {
  RuleParams {
    phase_attraction: 0.0,
    phase_coupling: 0.0,
    frequency_spread: 0.0,
    ..params
  }
}

/// Losuje parametry faz i pary gatunków (albo je zeruje) i ustawia je od razu, bez przejścia. Ostatnia prośba z
/// klatki wygrywa.
fn reroll_phase_params(
  mut requests: MessageReader<RerollPhaseParams>,
  mut spec: ResMut<ParticleSpec>,
) {
  let Some(request) = requests.read().last() else {
    return;
  };
  let params = if request.zero {
    spec.frequency_offsets = Vec::new();
    spec.phase_pairs = Vec::new();
    zero_phase_params(spec.params)
  } else {
    spec.frequency_offsets = random_frequency_offsets(spec.interactions.len(), &mut rand::rng());
    spec.phase_pairs = random_phase_pairs(spec.interactions.len(), &mut rand::rng());
    random_phase_params(spec.params, &mut rand::rng())
  };
  info!(
    "parametry faz: phase_attraction={:.2} phase_coupling={:.2} frequency_spread={:.2}",
    params.phase_attraction, params.phase_coupling, params.frequency_spread
  );
  spec.params = params;
}

/// Losuje od nowa pola modelu z `init=random` (fazy); pozostałe pola modelu wracają do zera. Z
/// `zero` zeruje cały model. Pozycje cząstek bez zmian, więc bez `state_epoch`. Bez losowych pól
/// nic nie robi.
fn reroll_phase_values(
  mut requests: MessageReader<RerollPhaseValues>,
  sim: Res<GpuSim>,
  schema: Res<RuleSchema>,
  mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
  let Some(request) = requests.read().last() else {
    return;
  };
  if !schema.fields.iter().any(|f| f.init == FieldInit::Random) {
    return;
  }
  let n = sim.num_particles as usize;
  let buffer = if request.zero {
    zero_model_buffer(n, &schema)
  } else {
    model_buffer(n, &schema, &mut rand::rng())
  };
  if let Err(error) = buffers.insert(&sim.model, buffer) {
    error!("nie da się podmienić bufora modelu: {error}");
  }
}

/// Zaczyna przejście macierzy od bieżącej do zerowej (bez zapisu specyfikacji).
fn start_zero_matrix_transition(spec: Res<ParticleSpec>, mut transition: ResMut<MatrixTransition>) {
  let target = spec
    .interactions
    .iter()
    .map(|row| Interaction {
      force_coeffs: vec![0.0; row.force_coeffs.len()],
    })
    .collect();
  transition.0 = Some(Tween::new(
    spec.interactions.clone(),
    target,
    Duration::from_secs(1),
  ));
}

/// Losuje macierz docelową, od razu ją zapisuje i zaczyna przejście od bieżącej.
fn start_matrix_transition(
  args: Option<Res<ProgramArgs>>,
  spec: Res<ParticleSpec>,
  mut transition: ResMut<MatrixTransition>,
) {
  let mut rng = rand::rng();
  let target = ParticleSpec {
    params: spec.params,
    frequency_offsets: spec.frequency_offsets.clone(),
    phase_pairs: spec.phase_pairs.clone(),
    ..generate_particle_spec(&mut rng, spec.interactions.len())
  };
  match dump_rolled(Path::new(""), args.as_deref(), &target) {
    Ok(Some(path)) => info!("nowa macierz zapisana w {}", path.display()),
    Ok(None) => {}
    Err(error) => error!("{error}"),
  }
  transition.0 = Some(Tween::new(
    spec.interactions.clone(),
    target.interactions,
    Duration::from_secs(1),
  ));
}

/// Zapisuje wylosowaną specyfikację w `dir`, chyba że `--no-dump-interaction-spec` (bez
/// argumentów programu, jak w testach, też nic nie zapisuje).
fn dump_rolled(
  dir: &Path,
  args: Option<&ProgramArgs>,
  spec: &ParticleSpec,
) -> Result<Option<PathBuf>, LoadError> {
  if args.is_none_or(|args| args.no_dump_interaction_spec) {
    return Ok(None);
  }
  dump_timestamped_spec(dir, spec).map(Some)
}

/// Przesuwa paletę w stronę celu. Bez przejścia nie dotyka `Palette`.
fn advance_color_transition(
  time: Res<Time>,
  mut transition: ResMut<ColorTransition>,
  mut palette: ResMut<Palette>,
) {
  if let Some(colors) = advance(&mut transition.0, time.delta(), mix_color) {
    palette.0 = colors;
  }
}

/// Losuje paletę docelową i zaczyna przejście od bieżącej.
fn start_color_transition(
  mut requests: MessageReader<RerollColors>,
  palette: Res<Palette>,
  mut transition: ResMut<ColorTransition>,
) {
  let Some(request) = requests.read().last() else {
    return;
  };
  let target = Palette::new(random_colors(palette.0.len(), &mut rand::rng()));
  transition.0 = Some(Tween::new(palette.0.clone(), target.0, request.over));
}

/// Wysyła zmienioną paletę do bufora kolorów (ten sam rozmiar, więc materiał zostaje ten sam).
fn upload_palette(
  palette: Res<Palette>,
  sim: Res<GpuSim>,
  mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
  if let Err(error) = buffers.insert(&sim.colors, color_buffer(&palette.0)) {
    error!("nie da się podmienić bufora kolorów: {error}");
  }
}

/// Podmienia stan cząstek i kolory typów na nowe losowe (od razu, kończąc przejście palety),
/// zeruje model.
fn reroll_state(
  mut sim: ResMut<GpuSim>,
  mut buffers: ResMut<Assets<ShaderBuffer>>,
  mut palette: ResMut<Palette>,
  mut transition: ResMut<ColorTransition>,
  schema: Res<RuleSchema>,
) {
  let n = sim.num_particles as usize;
  let types = sim.num_types as usize;
  let mut rng = rand::rng();
  let particles = initial_particles(n, types, sim.geometry.world, &mut rng);
  *palette = Palette::new(random_colors(types, &mut rng));
  transition.0 = None;
  let mut writes = vec![(&sim.state, state_buffer(particles))];
  if sim.model_stride > 0 {
    writes.push((&sim.model, model_buffer(n, &schema, &mut rng)));
  }
  for (handle, buffer) in writes {
    if let Err(error) = buffers.insert(handle, buffer) {
      error!("nie da się podmienić bufora cząstek: {error}");
    }
  }
  sim.state_epoch += 1;
}

#[cfg(test)]
mod tests;
