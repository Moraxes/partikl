//! Sprawdziany globalne: funkcja rozkładu radialnego g(r) i czynnik struktury S(k) (plan, 3.8).

use crate::torus::Torus;

/// g(r) w koszykach `[i·dr, (i+1)·dr)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rdf {
  /// Środki koszyków.
  pub r: Vec<f64>,
  /// Liczba punktów `b` w pierścieniu wokół punktu `a`, w stosunku do rozmieszczenia losowego o tej
  /// samej gęstości.
  pub g: Vec<f64>,
}

/// g_AB(r): wokół punktów `a` liczone punkty `b`. `same`: `a` i `b` to ten sam zbiór (bez par punktu
/// z sobą). `r_max` mniejsze niż połowa krótszego boku świata.
pub fn rdf(
  torus: Torus,
  a: &[[f64; 2]],
  b: &[[f64; 2]],
  same: bool,
  r_max: f64,
  bins: usize,
) -> Rdf {
  let _ = (torus, a, b, same, r_max, bins);
  todo!("etap 2")
}

/// Pierwszy pik g(r): jego `r`; `None`, gdy nie ma wyraźnego maksimum powyżej 1.
pub fn first_peak(rdf: &Rdf) -> Option<f64> {
  let _ = rdf;
  todo!("etap 2")
}

/// Pierwsze minimum za pierwszym pikiem (naturalny promień sąsiedztwa).
pub fn first_minimum(rdf: &Rdf) -> Option<f64> {
  let _ = rdf;
  todo!("etap 2")
}

/// Pik S(k).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
  /// Wektor falowy (1/j).
  pub k: [f64; 2],
  pub s: f64,
}

/// Czynnik struktury S(k) = |Σ e^{−ik·r}|² / N, z FFT rastra gęstości.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructureFactor {
  /// Średnia po pierścieniach |k|: środki koszyków.
  pub k: Vec<f64>,
  /// S w koszykach.
  pub s: Vec<f64>,
  /// Najsilniejsze lokalne maksima w płaszczyźnie k (bez k = 0), malejąco; para `±k` raz.
  pub peaks: Vec<Peak>,
}

/// `cell`: bok komórki rastra; `k_max`: największe |k|; `peaks`: ile maksimów zwrócić.
pub fn structure_factor(
  torus: Torus,
  points: &[[f64; 2]],
  cell: f64,
  k_max: f64,
  peaks: usize,
) -> StructureFactor {
  let _ = (torus, points, cell, k_max, peaks);
  todo!("etap 2")
}
