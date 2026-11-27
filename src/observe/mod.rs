//! Podgląd struktur w aplikacji (observability, `docs/observability/plan.md`, etap 5): historia
//! migawek z GPU w trakcie biegu, analiza stanu na pauzie w tle (`partikl-analysis`), etykiety
//! cząstek do rysowania, tryb kolorów i wybrana struktura.
//!
//! - W biegu co `Params::window_stride` taktów readback stanu do historii (najwyżej jeden naraz;
//!   krok migawki to licznik taktów w chwili prośby, więc przy potokowanym renderze bywa o klatkę
//!   wcześniejszy niż stan; dla stabilności wiązań liczy się tylko kolejność).
//! - Pauza (spacja): readback zatrzymanego stanu, analiza w `AsyncComputeTaskPool`, wynik w
//!   `Observed`. Wznowienie czyści wynik i wybór (stan się zmienia, etykiety by kłamały).
//! - Etykiety (`labels.wesl`): `[struktura, wartość trybu]` po id cząstki, przeliczane przy zmianie
//!   wyniku albo trybu kolorów.

use std::sync::{Arc, Mutex};

use bevy::math::Vec2;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::storage::ShaderBuffer;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use partikl_analysis::{
  Analysis, CoreClass, Frame, History, NONE, Params, Snapshot, StructureKind,
};

use crate::gpu::material::ParticleMaterial;
use crate::gpu::{GpuParams, GpuParticle, GpuSim, RerollState, labels_buffer, labels_buffer_from};
use crate::options::SimState;

/// Migawka z bufora stanu (kolejność dowolna; `id` to permutacja `0..n`).
pub fn snapshot(particles: &[GpuParticle], world: Vec2, types: usize, step: u64) -> Snapshot {
  Snapshot {
    step,
    world: world.to_array(),
    types,
    pos: particles.iter().map(|p| p.pos).collect(),
    vel: particles.iter().map(|p| p.vel).collect(),
    species: particles.iter().map(|p| p.species).collect(),
    id: particles.iter().map(|p| p.id).collect(),
  }
}

/// Tryb kolorów cząstek (klawisz V); numery jak `labels::MODE_*` w `labels.wesl`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
  #[default]
  Species,
  Structure,
  Class,
  Orientation,
  Direction,
}

impl ColorMode {
  pub const ALL: [ColorMode; 5] = [
    ColorMode::Species,
    ColorMode::Structure,
    ColorMode::Class,
    ColorMode::Orientation,
    ColorMode::Direction,
  ];

  pub fn next(self) -> ColorMode {
    let i = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
    Self::ALL[(i + 1) % Self::ALL.len()]
  }

  /// Numer trybu w shaderze.
  pub fn shader_value(self) -> u32 {
    self as u32
  }

  pub fn label(self) -> &'static str {
    match self {
      ColorMode::Species => "species",
      ColorMode::Structure => "structure",
      ColorMode::Class => "class",
      ColorMode::Orientation => "grain orientation",
      ColorMode::Direction => "motion direction",
    }
  }
}

/// Klasy cząstek jak `labels::CLASS_*` w `labels.wesl`.
pub mod class {
  pub const GAS: u32 = 0;
  pub const ISOLATED: u32 = 1;
  pub const OBJECT: u32 = 2;
  pub const GRAIN: u32 = 3;
  pub const BOUNDARY: u32 = 4;
  pub const PHASE: u32 = 5;
}

/// Klasa cząstki (jak w `labels.wesl`) z klasy jej jądra (`None`: gaz).
pub fn particle_class(core: Option<CoreClass>) -> u32 {
  match core {
    None => class::GAS,
    Some(CoreClass::Isolated) => class::ISOLATED,
    Some(CoreClass::Object(_)) => class::OBJECT,
    Some(CoreClass::Grain(_)) => class::GRAIN,
    Some(CoreClass::Boundary) => class::BOUNDARY,
    Some(CoreClass::Phase(_)) => class::PHASE,
  }
}

/// Etykiety `[struktura, wartość trybu]` po id cząstki (`labels.wesl`).
pub fn labels(analysis: &Analysis, n: usize, mode: ColorMode) -> Vec<[u32; 2]> {
  // Odcień orientacji ziarna (0..65535) dla każdej struktury-ziarna.
  let grain_hue: Vec<u32> = analysis
    .structures
    .iter()
    .map(|s| match s.kind {
      StructureKind::Grain(n) => {
        let period = std::f64::consts::TAU / f64::from(n);
        let orientation = analysis
          .grains
          .grain_of
          .get(s.cores[0] as usize)
          .and_then(|&g| analysis.grains.grains.get(g as usize))
          .map_or(0.0, |g| g.orientation);
        ((orientation.rem_euclid(period) / period) * 65535.0) as u32
      }
      _ => NONE,
    })
    .collect();
  (0..n as u32)
    .map(|id| {
      let core = analysis
        .cores
        .labels
        .get(id as usize)
        .copied()
        .unwrap_or(NONE);
      let core_class = (core != NONE).then(|| analysis.classes[core as usize]);
      let structure = analysis.particle_structure(id);
      let value = match mode {
        ColorMode::Species | ColorMode::Direction | ColorMode::Structure => structure,
        ColorMode::Class => particle_class(core_class),
        ColorMode::Orientation => {
          if structure == NONE {
            NONE
          } else {
            grain_hue[structure as usize]
          }
        }
      };
      [structure, value]
    })
    .collect()
}

/// Wynik analizy wraz z migawką, z której powstał.
pub struct Observation {
  pub analysis: Analysis,
  pub snapshot: Snapshot,
}

/// Ostatni wynik analizy (na pauzie); `None` w biegu i przed pierwszą analizą.
#[derive(Resource, Default, Clone)]
pub struct Observed(pub Option<Arc<Observation>>);

/// Wybrana struktura (indeks w `Analysis::structures`).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection(pub Option<u32>);

/// Po co był readback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
  History,
  Analysis,
}

struct Delivery {
  purpose: Purpose,
  step: u64,
  bytes: Vec<u8>,
}

/// Stan podglądu: historia, readbacki w drodze, analiza w tle.
#[derive(Resource)]
pub struct Observer {
  pub params: Params,
  pub history: History,
  inbox: Arc<Mutex<Vec<Delivery>>>,
  history_in_flight: bool,
  last_frame_step: Option<u64>,
  task: Option<Task<Observation>>,
  /// Analiza w toku (readback albo zadanie w tle).
  pub busy: bool,
}

impl Default for Observer {
  fn default() -> Self {
    let params = Params::default();
    Observer {
      history: History::new(params.window_frames),
      params,
      inbox: Arc::default(),
      history_in_flight: false,
      last_frame_step: None,
      task: None,
      busy: false,
    }
  }
}

pub struct ObservePlugin;

impl Plugin for ObservePlugin {
  fn build(&self, app: &mut App) {
    app
      .init_resource::<Observer>()
      .init_resource::<Observed>()
      .init_resource::<Selection>()
      .init_resource::<ColorMode>()
      .add_systems(OnEnter(SimState::Paused), request_analysis)
      .add_systems(OnEnter(SimState::Running), forget_analysis)
      .add_systems(
        Update,
        (
          forget_history.run_if(on_message::<RerollState>),
          request_frame
            .run_if(in_state(SimState::Running))
            .run_if(resource_exists::<GpuSim>),
          receive.run_if(resource_exists::<GpuSim>),
          finish_analysis,
          apply_view.run_if(resource_exists::<GpuSim>),
        )
          .chain(),
      );
  }
}

fn spawn_readback(
  commands: &mut Commands,
  observer: &Observer,
  sim: &GpuSim,
  purpose: Purpose,
  step: u64,
) {
  let inbox = observer.inbox.clone();
  commands
    .spawn(ReadbackOnce::buffer(sim.state.clone()))
    .observe(move |event: On<ReadbackComplete>| {
      inbox.lock().unwrap().push(Delivery {
        purpose,
        step,
        bytes: event.data.clone(),
      });
    });
}

fn request_frame(
  mut commands: Commands,
  mut observer: ResMut<Observer>,
  sim: Res<GpuSim>,
  params: Res<GpuParams>,
) {
  let step = params.step_count;
  let due = observer
    .last_frame_step
    .is_none_or(|last| step >= last + observer.params.window_stride);
  if due && !observer.history_in_flight {
    spawn_readback(&mut commands, &observer, &sim, Purpose::History, step);
    observer.history_in_flight = true;
    observer.last_frame_step = Some(step);
  }
}

fn request_analysis(
  mut commands: Commands,
  mut observer: ResMut<Observer>,
  sim: Option<Res<GpuSim>>,
  params: Res<GpuParams>,
) {
  let Some(sim) = sim else { return };
  spawn_readback(
    &mut commands,
    &observer,
    &sim,
    Purpose::Analysis,
    params.step_count,
  );
  observer.busy = true;
}

fn forget_analysis(
  mut observer: ResMut<Observer>,
  mut observed: ResMut<Observed>,
  mut selection: ResMut<Selection>,
) {
  observer.task = None;
  observer.busy = false;
  observed.0 = None;
  selection.0 = None;
}

fn forget_history(
  mut observer: ResMut<Observer>,
  mut observed: ResMut<Observed>,
  mut selection: ResMut<Selection>,
) {
  observer.history.clear();
  observer.last_frame_step = None;
  observed.0 = None;
  selection.0 = None;
}

fn receive(mut observer: ResMut<Observer>, sim: Res<GpuSim>, state: Res<State<SimState>>) {
  let deliveries = std::mem::take(&mut *observer.inbox.lock().unwrap());
  for delivery in deliveries {
    let particles: Vec<GpuParticle> = bytemuck::pod_collect_to_vec(&delivery.bytes);
    let snap = snapshot(
      &particles,
      sim.geometry.world,
      sim.num_types as usize,
      delivery.step,
    );
    match delivery.purpose {
      Purpose::History => {
        observer.history_in_flight = false;
        observer.history.push(Frame::from_snapshot(&snap));
      }
      Purpose::Analysis => {
        // Wznowione, zanim readback wrócił: wynik byłby nieaktualny.
        if *state.get() != SimState::Paused {
          continue;
        }
        let history = observer.history.clone();
        let params = observer.params;
        observer.task = Some(AsyncComputeTaskPool::get().spawn(async move {
          let analysis = partikl_analysis::analyze(&snap, &history, &params);
          Observation {
            analysis,
            snapshot: snap,
          }
        }));
      }
    }
  }
}

fn finish_analysis(
  mut observer: ResMut<Observer>,
  mut observed: ResMut<Observed>,
  mut selection: ResMut<Selection>,
) {
  let Some(task) = observer.task.as_mut() else {
    return;
  };
  if let Some(observation) = check_ready(task) {
    observer.task = None;
    observer.busy = false;
    observed.0 = Some(Arc::new(observation));
    selection.0 = None;
  }
}

/// Tryb kolorów, wybór i etykiety do materiału cząstek (przy zmianie).
fn apply_view(
  mode: Res<ColorMode>,
  selection: Res<Selection>,
  observed: Res<Observed>,
  sim: Res<GpuSim>,
  mut buffers: ResMut<Assets<ShaderBuffer>>,
  mut materials: ResMut<Assets<ParticleMaterial>>,
) {
  if observed.is_changed() || mode.is_changed() {
    let n = sim.num_particles as usize;
    let buffer = match &observed.0 {
      Some(o) => labels_buffer_from(labels(&o.analysis, n, *mode)),
      None => labels_buffer(n),
    };
    if let Err(error) = buffers.insert(&sim.labels, buffer) {
      error!("nie da się podmienić bufora etykiet: {error}");
    }
  }
  if mode.is_changed() || selection.is_changed() {
    for (_, material) in materials.iter_mut() {
      material.params.color_mode = mode.shader_value();
      material.params.selected = selection.0.unwrap_or(u32::MAX);
    }
  }
}

#[cfg(test)]
mod tests;
