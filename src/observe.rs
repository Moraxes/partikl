//! Most między symulacją a biblioteką analizy (`partikl-analysis`): migawka stanu z cząstek GPU.

use bevy::math::Vec2;
use partikl_analysis::Snapshot;

use crate::gpu::GpuParticle;

/// Migawka z bufora stanu (kolejność dowolna; `id` to permutacja `0..n`).
pub fn snapshot(particles: &[GpuParticle], world: Vec2, types: usize, step: u64) -> Snapshot {
  Snapshot {
    step,
    world: world.to_array(),
    types,
    pos: particles.iter().map(|p| p.pos).collect(),
    vel: particles.iter().map(|p| p.vel).collect(),
    species: particles.iter().map(|p| p.species).collect(),
    id: particles.iter().map(|p| p.id).collect(),
  }
}
