//! Trwałość przynależności cząstek (zadanie 098): jak często cząstka była w tym samym jądrze co
//! teraz. Oddziela trwały szkielet struktury od cząstek, które przez nią tylko przepływają.
//!
//! - Jądra liczone są DBSCAN-em (`cores::find_cores`, bez prędkości w metryce) w każdej migawce
//!   okna historii przed bieżącą.
//! - Dawne jądro odpowiada obecnemu, w którym jest najwięcej jego (dawnych) członków — jądro jako
//!   miejsce, nie zbiór cząstek: odpływ i dopływ części cząstek nie zrywa odpowiedniości.
//! - Trwałość cząstki obecnie w jądrze to udział migawek okna, w których była w jądrze
//!   odpowiadającym jej obecnemu. Cząstka gazu ma 0.

use std::collections::HashMap;

use crate::cores::find_cores;
use crate::params::Params;
use crate::snapshot::{Frame, History, Snapshot};
use crate::types::{CoreSet, NONE};

/// Cząstka o trwałości poniżej tej wartości jest przelotna (przepływa przez jądro).
pub const TRANSIENT_BELOW: f32 = 0.5;

/// Trwałość po id cząstki (`0..=1`) z migawek historii w oknie `params` przed `snapshot` (bez
/// niej samej); `None`, gdy takich migawek jest mniej niż `params.min_window_frames − 1`.
pub fn particle_persistence(
  snapshot: &Snapshot,
  history: &History,
  cores: &CoreSet,
  params: &Params,
) -> Option<Vec<f32>> {
  let n = snapshot.len();
  let span = (params.window_frames.max(1) as u64 - 1) * params.window_stride;
  let frames: Vec<&Frame> = history
    .frames()
    .filter(|f| f.step < snapshot.step && f.step + span >= snapshot.step && f.pos.len() == n)
    .collect();
  if frames.len() + 1 < params.min_window_frames {
    return None;
  }
  let mut species = vec![0; n];
  for (i, &id) in snapshot.id.iter().enumerate() {
    species[id as usize] = snapshot.species[i];
  }
  let now = &cores.labels;
  let mut hits = vec![0u32; n];
  for frame in &frames {
    let past = find_cores(
      &Snapshot {
        step: frame.step,
        world: snapshot.world,
        types: snapshot.types,
        pos: frame.pos.clone(),
        vel: frame.vel.clone(),
        species: species.clone(),
        id: (0..n as u32).collect(),
      },
      // Jądra migawek zawsze bez prędkości w metryce: migawka ma tylko chwilową prędkość (bez
      // średniej z okna), a metryka 4D jest kilka razy droższa.
      &Params {
        velocity_tau: 0.0,
        ..*params
      },
    )
    .labels;
    // Głosy: (dawne jądro, obecne jądro) → liczba wspólnych cząstek.
    let mut votes: HashMap<(u32, u32), u32> = HashMap::new();
    for id in 0..n {
      if past[id] != NONE && now[id] != NONE {
        *votes.entry((past[id], now[id])).or_default() += 1;
      }
    }
    let mut best: HashMap<u32, (u32, u32)> = HashMap::new();
    for (&(p, c), &k) in &votes {
      let entry = best.entry(p).or_insert((c, k));
      if k > entry.1 || (k == entry.1 && c < entry.0) {
        *entry = (c, k);
      }
    }
    for id in 0..n {
      if now[id] != NONE && past[id] != NONE && best.get(&past[id]).is_some_and(|b| b.0 == now[id])
      {
        hits[id] += 1;
      }
    }
  }
  let total = frames.len() as f32;
  Some(hits.iter().map(|&h| h as f32 / total).collect())
}

/// Średnia trwałość członków każdego jądra.
pub fn core_persistence(cores: &CoreSet, persistence: &[f32]) -> Vec<f32> {
  cores
    .cores
    .iter()
    .map(|c| {
      let sum: f32 = c.members.iter().map(|&id| persistence[id as usize]).sum();
      sum / c.members.len().max(1) as f32
    })
    .collect()
}

#[cfg(test)]
mod tests;
