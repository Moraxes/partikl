// Zachowanie: separacja. Sprężyny `separation_stiffness · (separation_radius − d)` od każdego
// sąsiada (wszystkie gatunki) bliżej niż `separation_radius`, suma nasycana licznikiem
// (`separation_saturation`): w tłumie siła rośnie wolniej niż liczba sąsiadów, więc dość silne
// przyciąganie może ją przełamać.

import super::super::bindings::rule_params;
import super::super::nodes as nd;

struct Acc {
  // [j] Σ wydłużeń sprężyn od sąsiadów; razy `separation_stiffness` (1/s²) daje j/s².
  spring_sum: vec2<f32>,
  // [1] Ile sąsiadów naciska (z wagą); steruje nasycaniem sumy (`separation_saturation`).
  crowd: f32,
}

fn init() -> Acc {
  return Acc(vec2(0.0), 0.0);
}

fn pair(acc: Acc, g: nd::PairGeom, weight: f32) -> Acc {
  let r = rule_params.separation_radius;
  if !nd::inside(g.dist, r) {
    return acc;
  }
  return Acc(acc.spring_sum + weight * nd::spring(g.dist, r, g.dir), acc.crowd + weight);
}

// [j/s²]
fn force(acc: Acc) -> vec2<f32> {
  let u = rule_params;
  return u.separation_stiffness * nd::saturating_sum2(acc.spring_sum, acc.crowd, u.separation_saturation);
}
