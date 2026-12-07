// Reguły modelu (fizyka) wymienne bez ruszania silnika siatki.
// Silnik podaje jeszcze flagi TYPES_AT_MOST_4 / TYPES_AT_MOST_8 (liczba typów, dla `matrix.wesl`).
// Kontrakt (silnik tylko to woła):
//  - Opcjonalnie `Model`: pola modelu cząstki w osobnych buforach (silnik przenosi je z cząstką w
//    scatterze i nie zna ich pól); deklaracja `//@field` mówi Rustowi, ile to bajtów (WGSL musi mieć
//    te same pola w tej samej kolejności). Pola `shared` czytają też sąsiedzi, `private` tylko
//    cząstka w całkowaniu. Gdy reguły nie mają `//@field`, nie definiują `Model`, a `pack_neighbour`,
//    `prepare_self` i `integrate_particle` pomijają parametr modelu (przykład: `boids.wesl`).
//  - `Neighbour` (musi mieć `pos`), `pack_neighbour`, `unpack_neighbour`: co reguły widzą o sąsiedzie
//    w pętli sił; w pamięci jeden `vec4` na sąsiada, a pola `shared` mieszczą się w jednym słowie 4 B.
//  - `RuleAccum`, `accum_init`, `RuleSelf`, `prepare_self`, `pair_interact`, `integrate_particle`.
// Reguły same importują swoje wiązania (parametry, macierz sił z `rules/bindings.wesl`).
//
// Zachowania (akumulator, wkład pary, siła) leżą w `rules/behaviours/`; plik reguł to zestaw:
// deklaruje pola i opcje, pakuje sąsiada i składa wybrane zachowania. Ten zestaw: przyciąganie
// z macierzy, separacja, stado, rozsuwanie i faza (swarmalatory). Wszystkie składowe sił są
// przyspieszeniami (j/s², masa 1).
//
// Domyślnie J = K = ω = rozrzut = 0, więc faza stoi i fizyka jest boidowa (jak `boids.wesl`). Stany
// z pracy O'Keeffe'a (bez wyrównania i spójności: `params.alignment_rate=0 params.cohesion_stiffness=0`,
// najwyraźniejsze z `kernel=paper`; do strojenia):
//   params.phase_attraction=1 params.phase_coupling=1        (synchronizacja: plamy jednego koloru)
//   params.phase_attraction=1 params.phase_coupling=-1       (asynchronia: kolory wymieszane)
//   params.phase_attraction=1 params.phase_coupling=0        (fala fazowa: tęczowe pierścienie)
//   params.phase_attraction=1 params.phase_coupling=-0.1     (rozszczepienie na kliny)
//   params.phase_attraction=1 params.phase_coupling=-0.75 params.frequency_spread=0.5
//                                                            (aktywny: wirujące, pulsujące kliny)
// Siłę członu fazowego względem macierzy zmienia `params.phase_pull=…` (0: faza nie rusza cząstek).
// Na żywo: T losuje J, K, rozrzut częstości i układ częstości gatunków (ω_s dowolnie, ostatni gatunek
// = średnia pozostałych, więc wspólna rotacja zostaje), Y losuje fazy, R nową macierz; Ctrl+litera
// zeruje to, co dana litera losuje (Ctrl+T przywraca liniowy układ częstości).
//
// Gatunki w fazie (`phase_pairs.wesl`, dane `ParticleSpec::phase_pairs`, losowane razem z T):
//   N `phase_pairs=per_pair`: J i K mnożone przez J_ab i K_ab pary gatunków (sąsiad a, własny b);
//   M `phase_lag=lag`: Δθ pomniejszone o przesunięcie α_ab (obroty), czyli interakcja niesymetryczna.
// Bez obu opcji (domyślnie) fizyka jest ta sama co bez par.

//@option overlap key=O: unweighted, weighted=OVERLAP_WEIGHTED
//@option overlap_damp key=D: off, force=OVERLAP_DAMP
//@option kernel key=L: shell, paper=KERNEL_PAPER
//@option phase_pairs key=N: global, per_pair=PHASE_PAIRS
//@option phase_lag key=M: off, lag=PHASE_LAG

// Faza oscylatora (obroty, [0, 1)): losowa na starcie i po losowaniu (`init=random`), widoczna jako
// przesunięcie odcienia cząstki (`//@hue`).
//@field phase: f32 shared init=random
//@hue phase

import super::super::engine::types::Particle;
import super::matrix::{Coeffs, load_coeffs, coeff_for};
import super::phase_pairs::{PairRow, load_pair_row, pair_for};
import super::nodes as nd;
import super::behaviours::attraction;
import super::behaviours::separation;
import super::behaviours::flock;
import super::behaviours::overlap;
import super::behaviours::phase;
import super::behaviours::motion;

struct Model {
  // Faza w obrotach, [0, 1).
  phase: f32,
}

struct Neighbour {
  pos: vec2<f32>,
  vel: vec2<f32>,
  species: u32,
  phase: f32,
}

// Układ `sorted_hot[slot]`: (pos.x, pos.y, vel 2×f16, gatunek | faza unorm16 << 16).
fn pack_neighbour(p: Particle, m: Model) -> vec4<f32> {
  return vec4<f32>(p.pos, flock::pack_vel(p.vel), phase::pack_species_phase(p.species, m.phase));
}

fn unpack_neighbour(v: vec4<f32>) -> Neighbour {
  return Neighbour(v.xy, flock::unpack_vel(v.z), phase::unpack_species(v.w), phase::unpack_phase(v.w));
}

// Dane własnej cząstki liczone raz na cząstkę, przed pętlą po sąsiadach.
struct RuleSelf {
  coeffs: Coeffs,
  pairs: PairRow,
  phase: f32,
  // `phase::engaged()`: J·pull ≠ 0 albo K ≠ 0; inaczej człon fazowy pary i sprzężenie są zerowe.
  phase_on: bool,
}

fn prepare_self(p: Particle, m: Model) -> RuleSelf {
  return RuleSelf(load_coeffs(p.species), load_pair_row(p.species), m.phase, phase::engaged());
}

// Akumulatory zachowań (sumy ważone wagą próbkowania).
struct RuleAccum {
  attraction: attraction::Acc,
  separation: separation::Acc,
  flock: flock::Acc,
  phase: phase::Acc,
  overlap: overlap::Acc,
}

fn accum_init() -> RuleAccum {
  return RuleAccum(attraction::init(), separation::init(), flock::init(), phase::init(), overlap::init());
}

// Wkład jednego sąsiada (już w zasięgu oddziaływania, `dist_sq > 0`). `delta` wskazuje od
// `self_p` do `other` (po torusie; `other.pos` jest bez przesunięcia torusa), siłę typu sąsiada
// na typ `self_p` reguła czyta z macierzy (`rule_self.coeffs`), `weight` to waga próbkowania
// (1 bez próbkowania).
fn pair_interact(self_p: Particle, other: Neighbour, delta: vec2<f32>, dist_sq: f32, rule_self: RuleSelf, weight: f32, accum: ptr<function, RuleAccum>) {
  let g = nd::pair_geom(delta, dist_sq);
  var coeff = coeff_for(rule_self.coeffs, other.species);
  // Jedna gałąź po fladze liczonej raz na cząstkę: bez fazy (domyślne J = K = 0) pętla nie niesie
  // jej kodu ani akumulatorów w rejestrach; osobne gałęzie dla cos i sin tego nie dawały.
  if rule_self.phase_on {
    let pp = pair_for(rule_self.pairs, other.species);
    let dphase = phase::delta(rule_self.phase, other.phase, pp);
    coeff += phase::coeff_term(dphase, pp);
    (*accum).phase = phase::pair((*accum).phase, g, dphase, weight, pp);
  }
  (*accum).attraction = attraction::pair((*accum).attraction, g, coeff, weight);
  (*accum).separation = separation::pair((*accum).separation, g, weight);
  if self_p.species == other.species {
    (*accum).flock = flock::pair((*accum).flock, g, delta, other.vel, weight);
  }
  (*accum).overlap = overlap::pair((*accum).overlap, g, weight);
}

// Faza, siły z prędkości sprzed poprawki rozsuwania, potem ruch.
fn integrate_particle(self_p: Particle, m: ptr<function, Model>, accum: RuleAccum) -> Particle {
  (*m).phase = phase::advance((*m).phase, accum.phase, self_p.species);
  let flocking = flock::force(accum.flock, self_p.vel);
  let force = separation::force(accum.separation) + flocking + attraction::force(accum.attraction);
  return motion::step(self_p, overlap::damp(force, accum.overlap), overlap::correction(accum.overlap));
}
