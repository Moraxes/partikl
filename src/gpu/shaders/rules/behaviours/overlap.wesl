// Zachowanie: rozsuwanie nakładających się (bliżej niż `repulsion_radius`). To poprawka pozycji, nie
// siła: średnia poprawek od nakładających się sąsiadów. Opcje (deklaruje je zestaw reguł):
//  - `overlap` (`OVERLAP_WEIGHTED`): `unweighted` sumuje poprawki bez wagi próbkowania przy liczniku
//    z wagą, więc przy próbkowaniu (gęsto) średnia maleje ok. `every` razy; `weighted` waży też sumę
//    (średnia nieobciążona);
//  - `overlap_damp` (`OVERLAP_DAMP`): `force` dzieli sumę sił przez `1 + liczba nakładających się
//    sąsiadów` (z wagą), patrz `damp`.

import super::super::bindings::rule_params;
import super::super::nodes as nd;

struct Acc {
  // [j] Σ poprawek pozycji wypychających z nakładania (z wagą próbkowania tylko w `overlap=weighted`).
  push_sum: vec2<f32>,
  // [1] Liczba nakładających się par (z wagą); mianownik uśredniania poprawki.
  count: f32,
}

fn init() -> Acc {
  return Acc(vec2(0.0), 0.0);
}

fn pair(acc: Acc, g: nd::PairGeom, weight: f32) -> Acc {
  let reach = rule_params.repulsion_radius;
  if !nd::inside(g.dist, reach) {
    return acc;
  }
  @if(OVERLAP_WEIGHTED) {
    return Acc(acc.push_sum + weight * nd::overlap_push(g.dist, reach, g.dir), acc.count + weight);
  }
  @else {
    // Poprawka bez wagi próbkowania, licznik z wagą (jak przed podziałem na akumulatory).
    return Acc(acc.push_sum + nd::overlap_push(g.dist, reach, g.dir), acc.count + weight);
  }
}

// Suma sił po tłumieniu nakładaniem (`overlap_damp=force`); bez opcji bez zmian.
fn damp(force: vec2<f32>, acc: Acc) -> vec2<f32> {
  @if(OVERLAP_DAMP) {
    return force / (1.0 + acc.count);
  }
  @else {
    return force;
  }
}

// [j] Poprawka pozycji (średnia).
fn correction(acc: Acc) -> vec2<f32> {
  return nd::mean2(acc.push_sum, acc.count);
}
