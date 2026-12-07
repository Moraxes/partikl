// Ruch po akumulacji: poprawka pozycji jako prędkość, spoczynek poniżej progu, siła, tarcie
// kwadratowe, napęd do `target_speed` i krok półjawnego Eulera (v, potem pos). Zawijanie robi silnik.

import super::super::super::engine::types::Particle;
import super::super::bindings::rule_params;
import super::super::nodes as nd;

// `force` [j/s²]: suma sił zachowań; `correction` [j]: poprawka pozycji (np. rozsuwanie).
fn step(self_p: Particle, force: vec2<f32>, correction: vec2<f32>) -> Particle {
  let u = rule_params;
  var p = self_p;
  // Poprawka tylko w prędkości; pozycja idzie za nią w tym samym kroku (p.pos += v * dt).
  p.vel += correction / u.dt;
  var v = nd::rest_below(p.vel, u.velocity_threshold);
  v = nd::quad_drag(nd::kick(v, force, u.dt), u.friction, u.dt);
  v = nd::drive(v, u.target_speed, u.drive_rate, u.dt);
  p.vel = v;
  p.pos += v * u.dt;
  return p;
}
