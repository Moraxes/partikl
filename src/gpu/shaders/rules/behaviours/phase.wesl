// Zachowanie: faza oscylatora (swarmalatory, O'Keeffe, Hong, Strogatz 2017). Faza w obrotach, [0, 1),
// jest polem modelu cząstki (zestaw reguł deklaruje `//@field phase: f32 shared init=random`):
//  - człon pary `P·J·cos 2πΔθ` dodawany do współczynnika macierzy (J = `phase_attraction`,
//    P = `phase_pull`, domyślnie 300, typowe |c|): przy J > 0 podobne fazy przyciągają się mocniej,
//    a przeciwne słabiej (przy P·J > c odpychają), przy J < 0 odwrotnie;
//  - dθ/dt = ω_s + K/2π · ⟨sin 2πΔθ⟩ (K = `phase_coupling`, 1/s; średnia ważona liniowo malejąco
//    z odległością w `vision_radius`), ω_s = `natural_frequency` + `frequency_spread`·o_s, gdzie
//    o_s ∈ [−½, ½] to jednostkowe odchylenie gatunku s (`species_offsets`; domyślnie liniowe
//    s/(T−1) − ½, po losowaniu klawiszem T dowolne, z ostatnim gatunkiem równym średniej pozostałych).
// Sąsiedzi widzą fazę spakowaną z gatunkiem w jednym słowie (`pack_species_phase`).
// Pary gatunków (`phase_pairs.wesl`, opcje `phase_pairs` i `phase_lag`): J i K mnożone przez
// mnożniki pary, a Δθ pomniejszone o przesunięcie 2πα pary; bez opcji para jest neutralna.

import super::super::bindings::{rule_params, species_offsets};
import super::super::nodes as nd;
import super::super::phase_pairs::PhasePair;

const TAU: f32 = 6.2831853;

struct Acc {
  // [1] Σ w·sin 2πΔθ, w malejące liniowo z odległością (1 tuż obok, 0 na `vision_radius`).
  sin_sum: f32,
  // [1] Σ w; mianownik średniej.
  weight_sum: f32,
}

fn init() -> Acc {
  return Acc(0.0, 0.0);
}

// Gatunek w młodszych 16 bitach (`num_types` ≤ 65536), faza jako unorm16 w starszych (rozdzielczość
// 1/65536 obrotu).
fn pack_species_phase(species: u32, phase: f32) -> f32 {
  let p = min(u32(fract(phase) * 65536.0), 65535u);
  return bitcast<f32>((species & 0xffffu) | (p << 16u));
}

fn unpack_species(word: f32) -> u32 {
  return bitcast<u32>(word) & 0xffffu;
}

fn unpack_phase(word: f32) -> f32 {
  return f32(bitcast<u32>(word) >> 16u) / 65536.0;
}

// Różnica faz pary w radianach (sąsiad minus własna, minus przesunięcie 2πα pary gatunków).
fn delta(self_phase: f32, other_phase: f32, pp: PhasePair) -> f32 {
  return TAU * (other_phase - self_phase - pp.lag);
}

// Dodatek do współczynnika pary (J skalowane mnożnikiem pary).
fn coeff_term(dphase: f32, pp: PhasePair) -> f32 {
  return rule_params.phase_pull * rule_params.phase_attraction * pp.j * cos(dphase);
}

// Wkład pary do sprzężenia: sinus z mnożnikiem K pary; waga w mianowniku bez niego, więc K pary
// równe 0 wyłącza sprzężenie z tym gatunkiem, a nie rozcieńcza średniej.
fn pair(acc: Acc, g: nd::PairGeom, dphase: f32, weight: f32, pp: PhasePair) -> Acc {
  let reach = rule_params.vision_radius;
  if !nd::inside(g.dist, reach) {
    return acc;
  }
  let w = weight * (1.0 - g.dist / reach);
  return Acc(acc.sin_sum + w * pp.k * sin(dphase), acc.weight_sum + w);
}

// Prędkość fazy (obr/s): częstość własna gatunku i sprzężenie z sąsiadami.
fn rate(acc: Acc, species: u32) -> f32 {
  let u = rule_params;
  let omega = u.natural_frequency + u.frequency_spread * species_offsets[species];
  var coupling = 0.0;
  if acc.weight_sum > 0.0 {
    coupling = u.phase_coupling / TAU * acc.sin_sum / acc.weight_sum;
  }
  return omega + coupling;
}

// Faza po kroku `dt`.
fn advance(phase: f32, acc: Acc, species: u32) -> f32 {
  return fract(phase + rule_params.dt * rate(acc, species));
}

// Czy faza w ogóle działa na cząstki: przy `phase_pull·phase_attraction` = 0 i `phase_coupling` = 0
// (domyślnie) człon pary jest 0 (mnożniki par skończone), a sprzężenie zerowe niezależnie od sum.
fn engaged() -> bool {
  return rule_params.phase_pull * rule_params.phase_attraction != 0.0 || rule_params.phase_coupling != 0.0;
}
