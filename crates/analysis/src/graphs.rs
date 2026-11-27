//! Grafy bliskości jąder na torusie: Delaunay ⊇ Gabriel ⊇ RNG (plan, 3.4).
//!
//! - Delaunay z kopiami punktów leżących przy krawędziach świata (obrazy okresowe).
//! - Gabriel: krawędź `pq`, gdy żaden inny punkt nie leży w domkniętym kole o średnicy `pq`
//!   (punkt na okręgu blokuje, z tolerancją numeryczną: przekątne kwadratu odpadają).
//! - RNG: krawędź `pq`, gdy żaden punkt `r` nie ma `max(|pr|, |qr|) < |pq|`.
//! - Wszystkie obcięte do `max_len` (mniejszego niż połowa krótszego boku świata).
//! - Wejścia zdegenerowane (mniej niż 3 punkty, punkty współliniowe) dają poprawne grafy i dalej
//!   `rng ⊆ gabriel ⊆ delaunay`.

use crate::torus::Torus;
use crate::types::Graphs;

/// Grafy na punktach (środkach jąder); indeksy krawędzi to indeksy w `points`.
pub fn build_graphs(points: &[[f64; 2]], torus: Torus, max_len: f64) -> Graphs {
  let _ = (points, torus, max_len);
  todo!("etap 1")
}
