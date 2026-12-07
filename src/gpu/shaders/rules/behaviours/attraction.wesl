// Zachowanie: przyciąganie z macierzy typów (wszystkie gatunki w zasięgu jądra). Opcja jądra
// (`KERNEL_PAPER`, deklaruje ją zestaw reguł, np. `//@option kernel key=L: shell, paper=KERNEL_PAPER`):
//  - `shell`: trójkątne jądro `kernel_middle ± kernel_width` (pierścień); średnia ważona jądrem
//    (ściągnięta do zera przy małej wadze), razy `attraction_scale`;
//  - `paper`: jądro z pracy O'Keeffe'a obcięte do R = `kernel_middle + kernel_width`: każda para
//    w R przyciąga z wagą 1 (kierunek jednostkowy razy współczynnik pary), a do tego odpycha
//    z siłą P·ρ / max(d, `separation_radius`) (P = `phase_pull`, ρ = `repulsion_length`);
//    równowaga stałego przyciągania z odpychaniem 1/d daje pierścienie zamiast gęstych dysków.

import super::super::bindings::rule_params;
import super::super::nodes as nd;

struct Acc {
  // [1] Σ coeff · h · dir: kierunki do sąsiadów ważone jądrem i współczynnikiem pary; znak `coeff`:
  // przyciąga (+) / odpycha (−), dopiero `attraction_scale` daje j/s². W `kernel=paper` h = 1 w R,
  // a od `coeff` odejmuje się odpychanie P·ρ / max(d, separation_radius).
  pull_sum: vec2<f32>,
  // [1] Σ h: łączna waga jądra; mianownik średniej.
  kernel_weight_sum: f32,
}

fn init() -> Acc {
  return Acc(vec2(0.0), 0.0);
}

// `coeff`: współczynnik pary (macierz typów, ewentualnie z dodatkami innych zachowań).
fn pair(acc: Acc, g: nd::PairGeom, coeff: f32, weight: f32) -> Acc {
  let u = rule_params;
  @if(KERNEL_PAPER) {
    // Stałe przyciąganie w R i odpychanie 1/d (ograniczone z dołu promieniem separacji).
    if !nd::inside(g.dist, u.kernel_middle + u.kernel_width) {
      return acc;
    }
    let repel = u.phase_pull * u.repulsion_length / max(g.dist, u.separation_radius);
    return Acc(acc.pull_sum + weight * (coeff - repel) * g.dir, acc.kernel_weight_sum + weight);
  }
  @else {
    let h = nd::hat(g.dist, u.kernel_middle, u.kernel_width);
    return Acc(acc.pull_sum + weight * coeff * h * g.dir, acc.kernel_weight_sum + weight * h);
  }
}

// [j/s²]
fn force(acc: Acc) -> vec2<f32> {
  return rule_params.attraction_scale * nd::shrunk_mean2(acc.pull_sum, acc.kernel_weight_sum, 2.0);
}
