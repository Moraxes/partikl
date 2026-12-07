// Zachowanie: stado (boidy) wśród sąsiadów własnego gatunku w `vision_radius`:
//  - wyrównanie: relaksacja prędkości do średniej sąsiadów z szybkością `alignment_rate` (1/s);
//  - spójność: sprężyna do środka sąsiadów, `cohesion_stiffness` (1/s²).
// Potrzebuje prędkości sąsiada: zestaw reguł pakuje ją `pack_vel` (2×f16 w jednym słowie).

import super::super::bindings::rule_params;
import super::super::nodes as nd;

const F16_MAX: f32 = 65504.0;

struct Acc {
  // [j/s] Σ prędkości sąsiadów; po podzieleniu przez `count` cel relaksacji wyrównania.
  vel_sum: vec2<f32>,
  // [j] Σ przesunięć do sąsiadów; po podzieleniu przez `count` wektor do środka grupy (spójność).
  offset_sum: vec2<f32>,
  // [1] Liczba sąsiadów stada (z wagą); zero wyłącza wyrównanie.
  count: f32,
}

fn init() -> Acc {
  return Acc(vec2(0.0), vec2(0.0), 0.0);
}

// Prędkość jako 2×binary16 w jednym słowie. Zakres binary16 to [-65504, 65504]; większe składowe
// dawałyby ±Inf i propagowały NaN u sąsiadów, więc są przycinane.
fn pack_vel(vel: vec2<f32>) -> f32 {
  return bitcast<f32>(pack2x16float(clamp(vel, vec2(-F16_MAX), vec2(F16_MAX))));
}

fn unpack_vel(word: f32) -> vec2<f32> {
  return unpack2x16float(bitcast<u32>(word));
}

// Wołać tylko dla sąsiadów własnego gatunku.
fn pair(acc: Acc, g: nd::PairGeom, delta: vec2<f32>, other_vel: vec2<f32>, weight: f32) -> Acc {
  if !nd::inside(g.dist, rule_params.vision_radius) {
    return acc;
  }
  return Acc(acc.vel_sum + weight * other_vel, acc.offset_sum + weight * delta, acc.count + weight);
}

// [j/s²] Wyrównanie plus spójność; `vel` to prędkość własna sprzed poprawek.
fn force(acc: Acc, vel: vec2<f32>) -> vec2<f32> {
  let u = rule_params;
  let alignment = nd::relax2(vel, nd::mean2(acc.vel_sum, acc.count), u.alignment_rate, acc.count > 0.0);
  let cohesion = u.cohesion_stiffness * nd::mean2(acc.offset_sum, acc.count);
  return alignment + cohesion;
}
