// Pary faz między gatunkami, czytane przez zachowanie `phase`: `pair_for(row, other)` to J, K i
// przesunięcie α sąsiada typu `other` widzianego przez cząstkę typu własnego z `load_pair_row(species)`.
// Dwie opcje reguł (`//@option` w `default_rules.wesl`), niezależne:
//  - `phase_pairs` (flaga PHASE_PAIRS): J i K to mnożniki globalnych J i K per para gatunków;
//  - `phase_lag` (flaga PHASE_LAG): α to przesunięcie fazy w obrotach, `cos`/`sin` dostają Δθ − 2πα.
// Bez obu flag pary nie są czytane (wiersz to pusta struktura), a `pair_for` zwraca parę neutralną
// (1, 1, 0), więc fizyka jest taka jak bez par. Układ jak w `matrix.wesl`: dla małej liczby typów
// wiersz leży w rejestrach (`TYPES_AT_MOST_4` / `TYPES_AT_MOST_8`).

import super::super::engine::uniforms::uniforms;
import super::bindings::phase_pairs;

// Para: mnożnik J, mnożnik K, przesunięcie α (obroty).
struct PhasePair {
  j: f32,
  k: f32,
  lag: f32,
}

@if(PHASE_PAIRS || PHASE_LAG) {
  @if(TYPES_AT_MOST_4) {
    struct PairRow {
      j: vec4<f32>,
      k: vec4<f32>,
      lag: vec4<f32>,
    }

    fn load_pair_row(species: u32) -> PairRow {
      var r = PairRow(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
      for (var t = 0u; t < uniforms.num_types; t++) {
        let v = phase_pairs[t * uniforms.num_types + species];
        r.j[t] = v.x;
        r.k[t] = v.y;
        r.lag[t] = v.z;
      }
      return r;
    }

    fn raw_pair(r: PairRow, other: u32) -> PhasePair {
      return PhasePair(r.j[other], r.k[other], r.lag[other]);
    }
  }
  @elif(TYPES_AT_MOST_8) {
    struct PairRow {
      j_lo: vec4<f32>,
      j_hi: vec4<f32>,
      k_lo: vec4<f32>,
      k_hi: vec4<f32>,
      lag_lo: vec4<f32>,
      lag_hi: vec4<f32>,
    }

    fn load_pair_row(species: u32) -> PairRow {
      var r = PairRow(
        vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0),
        vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0),
      );
      for (var t = 0u; t < uniforms.num_types; t++) {
        let v = phase_pairs[t * uniforms.num_types + species];
        if t < 4u {
          r.j_lo[t] = v.x;
          r.k_lo[t] = v.y;
          r.lag_lo[t] = v.z;
        } else {
          r.j_hi[t - 4u] = v.x;
          r.k_hi[t - 4u] = v.y;
          r.lag_hi[t - 4u] = v.z;
        }
      }
      return r;
    }

    fn raw_pair(r: PairRow, other: u32) -> PhasePair {
      let hi = other >= 4u;
      let i = other & 3u;
      return PhasePair(
        select(r.j_lo[i], r.j_hi[i], hi),
        select(r.k_lo[i], r.k_hi[i], hi),
        select(r.lag_lo[i], r.lag_hi[i], hi),
      );
    }
  }
  @else {
    struct PairRow {
      species: u32,
    }

    fn load_pair_row(species: u32) -> PairRow {
      return PairRow(species);
    }

    fn raw_pair(r: PairRow, other: u32) -> PhasePair {
      let v = phase_pairs[other * uniforms.num_types + r.species];
      return PhasePair(v.x, v.y, v.z);
    }
  }
}
@else {
  struct PairRow {
    unused: u32,
  }

  fn load_pair_row(species: u32) -> PairRow {
    return PairRow(0u);
  }

  fn raw_pair(r: PairRow, other: u32) -> PhasePair {
    return PhasePair(1.0, 1.0, 0.0);
  }
}

// Para sąsiada typu `other`; składowa, której opcja nie włącza, jest neutralna.
fn pair_for(r: PairRow, other: u32) -> PhasePair {
  var p = raw_pair(r, other);
  @if(!PHASE_PAIRS) {
    p.j = 1.0;
    p.k = 1.0;
  }
  @if(!PHASE_LAG) {
    p.lag = 0.0;
  }
  return p;
}
