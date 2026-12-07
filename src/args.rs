use bevy::prelude::Resource;

use crate::gpu::{DEFAULT_MAX_CANDIDATES, RuleSource, SUBSTEP_CYCLE};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug, Resource)]
#[command(version, name = "partikl")]
pub struct ProgramArgs {
  /// Exit after this many seconds.
  ///
  /// This is useful for profiling/benchmarking.
  #[arg(long)]
  pub exit_after: Option<f64>,

  /// Seed used for generating the interaction spec.
  ///
  /// By default, the interaction specification is saved to a timestamped file
  /// after being generated (i.e. on every startup), to avoid interesting
  /// simulations being lost. If you wish to prevent this behaviour, use
  /// --no-dump-interaction-spec. The seed only affects the startup matrix, not
  /// the ones rolled at runtime with R.
  ///
  /// Note that it's usually more convenient to use the <interaction-spec> arg.
  #[arg(long)]
  pub interaction_seed: Option<u64>,

  /// Path to the interaction specification file.
  ///
  /// This file contains the force coefficient matrix and other parameters of
  /// the simulation that are considered "interesting", meaning they influence
  /// large-scale patterns that emerge during the simulation. Particle color,
  /// arrangement, initial velocity, and dish size are not configurable yet.
  ///
  /// If present, the spec is not saved again on startup and --num-types is
  /// ignored. Matrices rolled at runtime with R are still saved, unless
  /// --no-dump-interaction-spec is given.
  ///
  /// Any number of PATH=VALUE arguments override fields of the spec (loaded or
  /// generated), e.g. `params.repulsion_radius=1` or
  /// `interactions.0.force_coeffs.2=-300`. PATH names fields as in the `.ron`
  /// file, with list positions as numbers; VALUE is written as in the file.
  #[arg(value_name = "SPEC.ron | PATH=VALUE", value_parser = parse_spec_arg)]
  pub spec: Vec<SpecArg>,

  /// Replace the built-in rules (forces, integration) with a WESL module read from this file.
  ///
  /// The file follows the contract described at the top of
  /// `src/gpu/shaders/rules/default_rules.wesl`, which is a good starting point. It is watched:
  /// saving it recompiles the rules while the simulation runs. Rules files are assembled from
  /// behaviour modules in `src/gpu/shaders/rules/behaviours/` (attraction, separation, flock,
  /// overlap, phase, motion); `src/gpu/shaders/rules/boids.wesl` is the built-in set without the
  /// phase (no per-particle fields, a bit faster).
  ///
  /// The built-in rules already carry an oscillator phase on every particle (shifting its
  /// colour); tune it with `params.phase_attraction`, `params.phase_coupling`,
  /// `params.natural_frequency` and `params.frequency_spread` (presets in the header).
  #[arg(long, value_name = "PATH")]
  pub rules: Option<PathBuf>,

  /// Number of particle types, used when generating the interaction spec.
  #[arg(short = 't', long, default_value_t = 3, value_parser = parse_num_types)]
  pub num_types: usize,

  /// Number of particles to be generated initially.
  #[arg(short = 'n', long, default_value_t = 100000, value_parser = parse_nonzero_usize)]
  pub num_particles: usize,

  /// Prevents the interaction spec from being dumped, both on startup and when a
  /// new matrix is rolled with R.
  #[arg(long)]
  pub no_dump_interaction_spec: bool,

  /// Radius of each particle.
  #[arg(short = 's', long, default_value_t = 2.0)]
  pub particle_size: f32,

  /// Smooth the particle edges in the fragment shader (costs about 1 ms per frame at 500k
  /// particles; the edges are otherwise sharp). Toggled at runtime with A.
  #[arg(long)]
  pub antialias: bool,

  /// Start in HDR (tonemapped colours, subdued; better on HDR/OLED screens). Toggled at runtime
  /// with B.
  #[arg(long)]
  pub hdr: bool,

  /// Sort particles within grid cells so runs are bit-for-bit reproducible (slower).
  #[arg(long)]
  pub gpu_deterministic: bool,

  /// Set a rules option at startup, as NAME=CHOICE (repeatable).
  ///
  /// The rules declare their options (see `//@option` in
  /// `src/gpu/shaders/rules/default_rules.wesl`); the built-in rules declare `overlap`,
  /// `overlap_damp` and `kernel`. Options toggle at runtime with the key the rules declare. Unset options
  /// take the first choice.
  #[arg(long = "option", value_name = "NAME=CHOICE")]
  pub options: Vec<String>,

  /// Neighbour sampling cap: above this many candidates per particle, the engine samples them
  /// (each sampled one weighted by the stride). Cycles through 128, 256, 512, 1024 with C.
  #[arg(long, value_name = "N", default_value_t = DEFAULT_MAX_CANDIDATES, value_parser = clap::value_parser!(u32).range(1..))]
  pub max_candidates: u32,

  /// GPU sub-steps per simulation tick: each tick is split into K steps of dt/K. Cycles through
  /// 1, 2, 4 with S. Only 1, 2 or 4 are accepted.
  #[arg(long, value_name = "K", default_value_t = 1, value_parser = parse_substeps)]
  pub substeps: u32,
}

/// Dozwolone wartości `--substeps` (te same co w cyklu klawisza S).
fn parse_substeps(value: &str) -> Result<u32, String> {
  match value.parse::<u32>() {
    Ok(k) if SUBSTEP_CYCLE.contains(&k) => Ok(k),
    _ => Err(format!(
      "`{value}`: dozwolone wartości to {SUBSTEP_CYCLE:?}"
    )),
  }
}

/// Największa liczba typów: numer gatunku mieści się w 16 bitach słowa sąsiada (obok fazy).
const MAX_TYPES: usize = 65536;

/// Liczba typów: od 1 do `MAX_TYPES`.
fn parse_num_types(value: &str) -> Result<usize, String> {
  let n = parse_nonzero_usize(value)?;
  if n > MAX_TYPES {
    return Err(format!("`{value}`: oczekiwano wartości <= {MAX_TYPES}"));
  }
  Ok(n)
}

/// Dodatnia liczba całkowita (>= 1) dla `--num-particles` i `--num-particles`.
fn parse_nonzero_usize(value: &str) -> Result<usize, String> {
  match value.parse::<usize>() {
    Ok(n) if n >= 1 => Ok(n),
    Ok(_) => Err(format!("`{value}`: oczekiwano wartości >= 1")),
    Err(e) => Err(e.to_string()),
  }
}

impl ProgramArgs {
  /// Źródło modułu reguł.
  pub fn rule_source(&self) -> RuleSource {
    self
      .rules
      .clone()
      .map_or(RuleSource::Builtin, RuleSource::File)
  }
}

/// Argument pozycyjny: plik specyfikacji albo nadpisanie jej pola.
#[derive(Clone, Debug, PartialEq)]
pub enum SpecArg {
  File(PathBuf),
  /// `PATH=VALUE`, np. `params.repulsion_radius=1`.
  Set {
    path: String,
    value: String,
  },
}

fn parse_spec_arg(arg: &str) -> Result<SpecArg, String> {
  // Nadpisanie ma `=` przed pierwszym separatorem ścieżki pliku; plik `.ron` nigdy nim nie jest.
  match arg.split_once('=') {
    Some((path, value)) if !arg.ends_with(".ron") && !path.contains(['/', '\\']) => {
      if path.is_empty() || value.is_empty() {
        return Err(format!(
          "`{arg}`: oczekiwano PATH=VALUE, np. params.repulsion_radius=1"
        ));
      }
      Ok(SpecArg::Set {
        path: path.into(),
        value: value.into(),
      })
    }
    _ => Ok(SpecArg::File(arg.into())),
  }
}

impl ProgramArgs {
  /// Pliki specyfikacji spośród argumentów pozycyjnych (poprawnie najwyżej jeden).
  pub fn spec_files(&self) -> Vec<&PathBuf> {
    self
      .spec
      .iter()
      .filter_map(|a| match a {
        SpecArg::File(path) => Some(path),
        SpecArg::Set { .. } => None,
      })
      .collect()
  }

  /// Nadpisania pól specyfikacji `(PATH, VALUE)` w kolejności podania.
  pub fn spec_overrides(&self) -> Vec<(&str, &str)> {
    self
      .spec
      .iter()
      .filter_map(|a| match a {
        SpecArg::Set { path, value } => Some((path.as_str(), value.as_str())),
        SpecArg::File(_) => None,
      })
      .collect()
  }
}

#[cfg(test)]
mod tests;
