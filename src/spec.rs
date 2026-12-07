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
}

impl ParticleSpec {
  /// Macierz sił z domyślnymi parametrami reguł.
  pub fn new(interactions: Vec<Interaction>) -> Self {
    ParticleSpec {
      interactions,
      params: RuleParams::default(),
      frequency_offsets: Vec::new(),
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
