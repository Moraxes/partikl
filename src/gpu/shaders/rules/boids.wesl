// Boidy bez fazy: przyciąganie z macierzy, separacja, stado i rozsuwanie, bez pól modelu (silnik
// działa bez bufora modelu, wariant bez `HAS_MODEL`). Kontrakt jak w `default_rules.wesl`; to te same
// reguły bez zachowania `phase` i przy zerowych parametrach faz dają ten sam ruch co bit w bit.
// Uruchamianie: `partikl --rules src/gpu/shaders/rules/boids.wesl`.

//@option overlap key=O: unweighted, weighted=OVERLAP_WEIGHTED
//@option overlap_damp key=D: off, force=OVERLAP_DAMP
//@option kernel key=L: shell, paper=KERNEL_PAPER

import super::super::engine::types::Particle;
import super::matrix::{Coeffs, load_coeffs, coeff_for};
import super::nodes as nd;
import super::behaviours::attraction;
import super::behaviours::separation;
import super::behaviours::flock;
import super::behaviours::overlap;
import super::behaviours::motion;

struct Neighbour {
  pos: vec2<f32>,
  vel: vec2<f32>,
  species: u32,
}

// Układ `sorted_hot[slot]`: (pos.x, pos.y, vel 2×f16, gatunek).
fn pack_neighbour(p: Particle) -> vec4<f32> {
  return vec4<f32>(p.pos, flock::pack_vel(p.vel), bitcast<f32>(p.species));
}

fn unpack_neighbour(v: vec4<f32>) -> Neighbour {
  return Neighbour(v.xy, flock::unpack_vel(v.z), bitcast<u32>(v.w));
}

struct RuleSelf {
  coeffs: Coeffs,
}

fn prepare_self(p: Particle) -> RuleSelf {
  return RuleSelf(load_coeffs(p.species));
}

struct RuleAccum {
  attraction: attraction::Acc,
  separation: separation::Acc,
  flock: flock::Acc,
  overlap: overlap::Acc,
}

fn accum_init() -> RuleAccum {
  return RuleAccum(attraction::init(), separation::init(), flock::init(), overlap::init());
}

fn pair_interact(self_p: Particle, other: Neighbour, delta: vec2<f32>, dist_sq: f32, rule_self: RuleSelf, weight: f32, accum: ptr<function, RuleAccum>) {
  let g = nd::pair_geom(delta, dist_sq);
  let coeff = coeff_for(rule_self.coeffs, other.species);
  (*accum).attraction = attraction::pair((*accum).attraction, g, coeff, weight);
  (*accum).separation = separation::pair((*accum).separation, g, weight);
  if self_p.species == other.species {
    (*accum).flock = flock::pair((*accum).flock, g, delta, other.vel, weight);
  }
  (*accum).overlap = overlap::pair((*accum).overlap, g, weight);
}

fn integrate_particle(self_p: Particle, accum: RuleAccum) -> Particle {
  let flocking = flock::force(accum.flock, self_p.vel);
  let force = separation::force(accum.separation) + flocking + attraction::force(accum.attraction);
  return motion::step(self_p, overlap::damp(force, accum.overlap), overlap::correction(accum.overlap));
}
