use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::ExtractResource;

use rand::RngExt;
use serde::{Deserialize, Serialize};

use crate::gpu::RuleParams;

/// Specyfikacja symulacji: macierz sił między typami cząstek i parametry reguł. Zmiana zasobu w
/// trakcie działania trafia do buforów GPU bez rekompilacji shaderów (liczba typów jest stała).
#[derive(Default, Clone, Debug, Resource, ExtractResource, Deserialize, Serialize)]
#[extract_app(RenderApp)]
pub struct ParticleSpec {
  pub interactions: Vec<Interaction>,
  /// Parametry reguł; brakujące pola mają wartości z `config.rs`.
  #[serde(default)]
  pub params: RuleParams,
  /// Odchylenia częstości własnej gatunków, jednostkowe ([−½, ½]): ω_s = `natural_frequency` +
  /// `frequency_spread`·offset[s]. Pusta (albo o złej długości) lista = liniowy układ po indeksie
  /// gatunku. Ostatni element losowego układu to średnia pozostałych (wspólna rotacja).
  #[serde(default)]
  pub frequency_offsets: Vec<f32>,
  /// Wpływ fazy między gatunkami (opcje reguł `phase_pairs` i `phase_lag`), spłaszczony jak
  /// macierz sił: `pairs[a * T + b]` opisuje sąsiada gatunku `a` widzianego przez cząstkę gatunku
  /// `b`. Pusta (albo o złej długości) lista = neutralne pary (mnożniki 1, bez przesunięcia).
  #[serde(default)]
  pub phase_pairs: Vec<PhasePair>,
}

impl ParticleSpec {
  /// Macierz sił z domyślnymi parametrami reguł.
  pub fn new(interactions: Vec<Interaction>) -> Self {
    ParticleSpec {
      interactions,
      params: RuleParams::default(),
      frequency_offsets: Vec::new(),
      phase_pairs: Vec::new(),
    }
  }

  /// Odchylenia częstości dla `types` gatunków: `frequency_offsets`, a gdy ich brak albo długość
  /// się nie zgadza, układ liniowy `s/(T−1) − ½` (jeden gatunek: 0).
  pub fn flat_frequency_offsets(&self, types: usize) -> Vec<f32> {
    if self.frequency_offsets.len() == types {
      return self.frequency_offsets.clone();
    }
    (0..types)
      .map(|s| {
        if types < 2 {
          0.0
        } else {
          s as f32 / (types - 1) as f32 - 0.5
        }
      })
      .collect()
  }

  /// Pary faz dla `types` gatunków jako `[J, K, α, 0]` (`vec4` na parę, `[a * T + b]`):
  /// `phase_pairs`, a gdy ich brak albo długość się nie zgadza, pary neutralne.
  pub fn flat_phase_pairs(&self, types: usize) -> Vec<[f32; 4]> {
    let pairs = if self.phase_pairs.len() == types * types {
      self.phase_pairs.clone()
    } else {
      vec![PhasePair::default(); types * types]
    };
    pairs.iter().map(PhasePair::gpu).collect()
  }

  /// Macierz sił spłaszczona jako `m[a * T + b]` (siła typu `a` na typ `b`).
  pub fn flat_matrix(&self) -> Vec<f32> {
    self
      .interactions
      .iter()
      .flat_map(|row| row.force_coeffs.iter().copied())
      .collect()
  }
}

/// Wiersz macierzy sił dla jednego typu cząstki `a`: `force_coeffs[b]` to siła,
/// z jaką cząstka typu `a` działa na cząstkę typu `b`.
#[derive(Default, Clone, Deserialize, Serialize, Debug)]
pub struct Interaction {
  pub force_coeffs: Vec<f32>,
}

/// Para faz: sąsiad gatunku `a` widziany przez cząstkę gatunku `b`. `j` i `k` mnożą globalne J
/// (człon siłowy) i K (sprzężenie), gdy włączona jest opcja `phase_pairs`; `lag` (obroty) to
/// przesunięcie α w `cos`/`sin` różnicy faz, gdy włączona jest `phase_lag`. Neutralna: 1, 1, 0.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct PhasePair {
  pub j: f32,
  pub k: f32,
  pub lag: f32,
}

impl Default for PhasePair {
  fn default() -> Self {
    PhasePair {
      j: 1.0,
      k: 1.0,
      lag: 0.0,
    }
  }
}

impl PhasePair {
  /// Układ w buforze GPU (`vec4<f32>`): J, K, α i wypełnienie.
  fn gpu(&self) -> [f32; 4] {
    [self.j, self.k, self.lag, 0.0]
  }
}

/// Losowe pary faz dla `types` gatunków (`types`² par): `j` i `k` jednostajnie z [−1, 1], `lag`
/// z [0, 1) obrotu. Pary są niezależne, więc `lag[a][b]` ≠ −`lag[b][a]`: interakcja jest
/// niesymetryczna.
pub fn random_phase_pairs(types: usize, rng: &mut impl rand::Rng) -> Vec<PhasePair> {
  (0..types * types)
    .map(|_| PhasePair {
      j: rng.random_range(-1.0..=1.0),
      k: rng.random_range(-1.0..=1.0),
      lag: rng.random_range(0.0..1.0),
    })
    .collect()
}

/// Losowe odchylenia częstości dla `types` gatunków, jednostajnie z [−½, ½]; ostatnie to średnia
/// pozostałych, więc średnia wszystkich równa się ostatniemu (wspólna rotacja). Dla `types` < 2
/// same zera.
pub fn random_frequency_offsets(types: usize, rng: &mut impl rand::Rng) -> Vec<f32> {
  if types < 2 {
    return vec![0.0; types];
  }
  let mut offsets: Vec<f32> = (0..types - 1)
    .map(|_| rng.random_range(-0.5..=0.5))
    .collect();
  let mean = offsets.iter().sum::<f32>() / offsets.len() as f32;
  offsets.push(mean);
  offsets
}

#[cfg(test)]
mod tests;
