// Swarmalatory (O'Keeffe, Hong, Strogatz 2017): cząstki z fazą oscylatora, w której ruch i faza
// sprzęgają się ze sobą. Kontrakt jak w `default_rules.wesl`; uruchamianie:
//   partikl --rules src/gpu/shaders/rules/swarmalators.wesl params.phase_coupling=1 ...
// Faza `phase` (obroty, [0, 1)) jest polem modelu: losowa na starcie i po losowaniu cząstek
// (`init=random`), widoczna jako odcień cząstki (`//@hue`).
//
// Model: przyciąganie, separacja i rozsuwanie jak we wbudowanych regułach (bez wyrównania
// i spójności stada), a do tego:
//  - współczynnik pary `c + P·J·cos 2πΔθ`: macierz plus człon fazowy jednakowy dla wszystkich par
//    (J = `phase_attraction`, P = `phase_pull`, domyślnie 300, typowe |c|): przy J > 0 podobne
//    fazy przyciągają się mocniej, a przeciwne słabiej (przy P·J > c odpychają), przy J < 0 odwrotnie;
//  - jądro (opcja `kernel`, klawisz L): `shell` to trójkąt `kernel_middle ± kernel_width`
//    (pierścień), `paper` to jądro z pracy obcięte do R = `kernel_middle + kernel_width`: każda para
//    w R przyciąga z wagą 1 (kierunek jednostkowy razy współczynnik pary), a do tego odpycha
//    z siłą P·ρ / max(d, `separation_radius`) (ρ = `repulsion_length`); równowaga stałego
//    przyciągania z odpychaniem 1/d daje pierścienie i fale fazowe zamiast gęstych dysków;
//  - faza: dθ/dt = ω_s + K/2π · ⟨sin 2πΔθ⟩ (K = `phase_coupling`, 1/s; średnia ważona liniowo
//    malejąco z odległością w `vision_radius`); ω_s = `natural_frequency` +
//    `frequency_spread`·(s/(T−1) − ½) dla gatunku s spośród T.
//
// Przykładowe nastawy (stany z pracy O'Keeffe'a, najwyraźniejsze z `kernel=paper`; do strojenia):
//   params.phase_attraction=1 params.phase_coupling=1        (synchronizacja: plamy jednego koloru)
//   params.phase_attraction=1 params.phase_coupling=-1       (asynchronia: kolory wymieszane)
//   params.phase_attraction=1 params.phase_coupling=0        (fala fazowa: tęczowe pierścienie)
//   params.phase_attraction=1 params.phase_coupling=-0.1     (rozszczepienie na kliny)
//   params.phase_attraction=1 params.phase_coupling=-0.75 params.frequency_spread=0.5
//                                                            (aktywny: wirujące, pulsujące kliny)
// Siłę członu fazowego względem macierzy zmienia `params.phase_pull=…` (0: faza nie rusza cząstek).
//
// Na żywo: P losuje J, K, rozrzut częstości i fazy od nowa przy tej samej macierzy (efekt faz
// osobno), R robi to samo razem z nową macierzą. Wartości J, K i rozrzutu widać w HUD.

//@option overlap key=O: unweighted, weighted=OVERLAP_WEIGHTED
//@option overlap_damp key=D: off, force=OVERLAP_DAMP
//@option kernel key=L: shell, paper=KERNEL_PAPER

//@field phase: f32 shared init=random
//@hue phase

import super::super::engine::types::Particle;
import super::super::engine::uniforms::uniforms;
import super::bindings::rule_params;
import super::matrix::{Coeffs, load_coeffs, coeff_for};
import super::nodes as nd;

const TAU: f32 = 6.2831853;

struct Model {
  // Faza w obrotach, [0, 1).
  phase: f32,
}

struct Neighbour {
  pos: vec2<f32>,
  phase: f32,
  species: u32,
}

// Układ `sorted_hot[slot]`: (pos.x, pos.y, phase, species).
fn pack_neighbour(p: Particle, m: Model) -> vec4<f32> {
  return vec4<f32>(p.pos, m.phase, bitcast<f32>(p.species));
}

fn unpack_neighbour(v: vec4<f32>) -> Neighbour {
  return Neighbour(v.xy, v.z, bitcast<u32>(v.w));
}

// Dane własnej cząstki liczone raz na cząstkę, przed pętlą po sąsiadach.
struct RuleSelf {
  coeffs: Coeffs,
  phase: f32,
}

fn prepare_self(p: Particle, m: Model) -> RuleSelf {
  return RuleSelf(load_coeffs(p.species), m.phase);
}

// -- akumulatory (sumy ważone wagą próbkowania) --

// Przyciąganie (wszystkie gatunki w zasięgu jądra); w `kernel=paper` także odpychanie 1/d.
struct AttractionAcc {
  // [1] Σ coeff · h · dir: kierunki do sąsiadów ważone jądrem i współczynnikiem pary (macierz plus
  // człon fazowy); znak `coeff`: przyciąga (+) / odpycha (−), dopiero `attraction_scale` daje j/s².
  // W `kernel=paper` h = 1 w R, a od `coeff` odejmuje się odpychanie P·ρ / max(d, separation_radius).
  pull_sum: vec2<f32>,
  // [1] Σ h: łączna waga jądra; mianownik średniej.
  kernel_weight_sum: f32,
}

// Separacja (wszystkie gatunki bliżej niż `separation_radius`).
struct SeparationAcc {
  // [j] Σ wydłużeń sprężyn od sąsiadów; razy `separation_stiffness` (1/s²) daje j/s².
  spring_sum: vec2<f32>,
  // [1] Ile sąsiadów naciska (z wagą); steruje nasycaniem sumy (`separation_saturation`).
  crowd: f32,
}

// Sprzężenie faz (Kuramoto, wszystkie gatunki w `vision_radius`).
struct PhaseAcc {
  // [1] Σ w·sin 2πΔθ, w malejące liniowo z odległością (1 tuż obok, 0 na `vision_radius`).
  sin_sum: f32,
  // [1] Σ w; mianownik średniej.
  weight_sum: f32,
}

// Rozsuwanie nakładających się (bliżej niż `repulsion_radius`).
struct OverlapAcc {
  // [j] Σ poprawek pozycji wypychających z nakładania (z wagą próbkowania tylko w `overlap=weighted`).
  push_sum: vec2<f32>,
  // [1] Liczba nakładających się par (z wagą); mianownik uśredniania poprawki.
  count: f32,
}

struct RuleAccum {
  attraction: AttractionAcc,
  separation: SeparationAcc,
  phase: PhaseAcc,
  overlap: OverlapAcc,
}

fn accum_init() -> RuleAccum {
  return RuleAccum(
    AttractionAcc(vec2(0.0), 0.0),
    SeparationAcc(vec2(0.0), 0.0),
    PhaseAcc(0.0, 0.0),
    OverlapAcc(vec2(0.0), 0.0),
  );
}

// -- wkład pary --

fn attraction_pair(acc: AttractionAcc, g: nd::PairGeom, coeff: f32, weight: f32) -> AttractionAcc {
  let u = rule_params;
  @if(KERNEL_PAPER) {
    // Stałe przyciąganie w R i odpychanie 1/d (ograniczone z dołu promieniem separacji).
    if !nd::inside(g.dist, u.kernel_middle + u.kernel_width) {
      return acc;
    }
    let repel = u.phase_pull * u.repulsion_length / max(g.dist, u.separation_radius);
    return AttractionAcc(acc.pull_sum + weight * (coeff - repel) * g.dir, acc.kernel_weight_sum + weight);
  }
  @else {
    let h = nd::hat(g.dist, u.kernel_middle, u.kernel_width);
    return AttractionAcc(acc.pull_sum + weight * coeff * h * g.dir, acc.kernel_weight_sum + weight * h);
  }
}

fn separation_pair(acc: SeparationAcc, g: nd::PairGeom, weight: f32) -> SeparationAcc {
  let r = rule_params.separation_radius;
  if !nd::inside(g.dist, r) {
    return acc;
  }
  return SeparationAcc(acc.spring_sum + weight * nd::spring(g.dist, r, g.dir), acc.crowd + weight);
}

fn phase_pair(acc: PhaseAcc, g: nd::PairGeom, sin_dphase: f32, weight: f32) -> PhaseAcc {
  let reach = rule_params.vision_radius;
  if !nd::inside(g.dist, reach) {
    return acc;
  }
  let w = weight * (1.0 - g.dist / reach);
  return PhaseAcc(acc.sin_sum + w * sin_dphase, acc.weight_sum + w);
}

fn overlap_pair(acc: OverlapAcc, g: nd::PairGeom, weight: f32) -> OverlapAcc {
  let reach = rule_params.repulsion_radius;
  if !nd::inside(g.dist, reach) {
    return acc;
  }
  @if(OVERLAP_WEIGHTED) {
    return OverlapAcc(acc.push_sum + weight * nd::overlap_push(g.dist, reach, g.dir), acc.count + weight);
  }
  @else {
    // Poprawka bez wagi próbkowania, licznik z wagą (jak przed podziałem na akumulatory).
    return OverlapAcc(acc.push_sum + nd::overlap_push(g.dist, reach, g.dir), acc.count + weight);
  }
}

// Wkład jednego sąsiada (już w zasięgu oddziaływania, `dist_sq > 0`). `delta` wskazuje od
// `self_p` do `other` (po torusie; `other.pos` jest bez przesunięcia torusa), siłę typu sąsiada
// na typ `self_p` reguła czyta z macierzy (`rule_self.coeffs`), `weight` to waga próbkowania
// (1 bez próbkowania).
fn pair_interact(self_p: Particle, other: Neighbour, delta: vec2<f32>, dist_sq: f32, rule_self: RuleSelf, weight: f32, accum: ptr<function, RuleAccum>) {
  let g = nd::pair_geom(delta, dist_sq);
  let dphase = TAU * (other.phase - rule_self.phase);
  let phase_term = rule_params.phase_pull * rule_params.phase_attraction * cos(dphase);
  let coeff = coeff_for(rule_self.coeffs, other.species) + phase_term;
  (*accum).attraction = attraction_pair((*accum).attraction, g, coeff, weight);
  (*accum).separation = separation_pair((*accum).separation, g, weight);
  (*accum).phase = phase_pair((*accum).phase, g, sin(dphase), weight);
  (*accum).overlap = overlap_pair((*accum).overlap, g, weight);
}

// -- siły (po akumulacji) --

fn attraction_force(acc: AttractionAcc) -> vec2<f32> {
  let u = rule_params;
  return u.attraction_scale * nd::shrunk_mean2(acc.pull_sum, acc.kernel_weight_sum, 2.0);
}

fn separation_force(acc: SeparationAcc) -> vec2<f32> {
  let u = rule_params;
  return u.separation_stiffness * nd::saturating_sum2(acc.spring_sum, acc.crowd, u.separation_saturation);
}

// Prędkość fazy (obr/s): częstość własna gatunku i sprzężenie z sąsiadami.
fn phase_rate(acc: PhaseAcc, species: u32) -> f32 {
  let u = rule_params;
  let types = f32(max(uniforms.num_types, 2u) - 1u);
  let omega = u.natural_frequency + u.frequency_spread * (f32(species) / types - 0.5);
  var coupling = 0.0;
  if acc.weight_sum > 0.0 {
    coupling = u.phase_coupling / TAU * acc.sin_sum / acc.weight_sum;
  }
  return omega + coupling;
}

// Faza, poprawka pozycji (rozsuwanie), tarcie kwadratowe i krok półjawnego Eulera (v, potem pos).
// Zawijanie robi silnik.
fn integrate_particle(self_p: Particle, m: ptr<function, Model>, accum: RuleAccum) -> Particle {
  let u = rule_params;
  var p = self_p;

  (*m).phase = fract((*m).phase + u.dt * phase_rate(accum.phase, p.species));

  var force = separation_force(accum.separation) + attraction_force(accum.attraction);
  @if(OVERLAP_DAMP) {
    force /= 1.0 + accum.overlap.count;
  }

  // Poprawka tylko w prędkości; pozycja idzie za nią w tym samym kroku (p.pos += v * dt).
  let corr = nd::mean2(accum.overlap.push_sum, accum.overlap.count);
  p.vel += corr / u.dt;
  var v = nd::rest_below(p.vel, u.velocity_threshold);
  v = nd::quad_drag(nd::kick(v, force, u.dt), u.friction, u.dt);
  v = nd::drive(v, u.target_speed, u.drive_rate, u.dt);

  p.vel = v;
  p.pos += v * u.dt;
  return p;
}
