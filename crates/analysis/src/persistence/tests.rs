use super::*;

const WORLD: [f32; 2] = [400.0, 400.0];
const DROP: usize = 40;
const STREAM: usize = 120;
/// Prędkość strumienia (j/s) i odstęp jego cząstek.
const SPEED: f32 = 40.0;
const GAP: f32 = 3.0;

/// Kropla w (0, 0) i strumień wzdłuż osi x przez nią, w chwili `step`. Id: najpierw kropla.
fn state(step: u64, params: &Params) -> Snapshot {
  let t = step as f32 * params.dt as f32;
  let mut s = Snapshot {
    step,
    world: WORLD,
    types: 1,
    ..Snapshot::default()
  };
  for k in 0..DROP {
    let a = k as f32 * 2.399;
    let r = 1.5 * ((k as f32 + 0.5) / DROP as f32).sqrt();
    s.pos.push([r * a.cos(), r * a.sin()]);
    s.vel.push([0.0; 2]);
  }
  for k in 0..STREAM {
    let x = (k as f32 * GAP + SPEED * t).rem_euclid(WORLD[0]) - WORLD[0] / 2.0;
    s.pos.push([x, 0.5]);
    s.vel.push([SPEED, 0.0]);
  }
  let n = s.pos.len();
  s.species = vec![0; n];
  s.id = (0..n as u32).collect();
  s
}

#[test]
fn drop_members_persist_and_stream_passing_through_is_transient() {
  let params = Params::default();
  let step = 2000;
  let mut history = History::new(params.window_frames);
  let span = (params.window_frames as u64 - 1) * params.window_stride;
  let mut at = step - span;
  while at <= step {
    history.push(Frame::from_snapshot(&state(at, &params)));
    at += params.window_stride;
  }
  let snapshot = state(step, &params);
  let cores = find_cores(&snapshot, &params);
  assert_eq!(cores.cores.len(), 1, "jedno jądro: kropla");
  let p = particle_persistence(&snapshot, &history, &cores, &params).expect("historia");
  assert!(p[..DROP].iter().all(|&x| x == 1.0), "{:?}", &p[..DROP]);
  let passing: Vec<f32> = (DROP..DROP + STREAM)
    .filter(|&id| cores.labels[id] != NONE)
    .map(|id| p[id])
    .collect();
  assert!(!passing.is_empty(), "część strumienia jest teraz w jądrze");
  assert!(passing.iter().all(|&x| x < TRANSIENT_BELOW), "{passing:?}");
  let mean = core_persistence(&cores, &p)[0];
  assert!(mean > 0.5 && mean < 1.0, "{mean}");
}

#[test]
fn without_history_there_is_no_persistence() {
  let params = Params::default();
  let snapshot = state(2000, &params);
  let cores = find_cores(&snapshot, &params);
  assert!(particle_persistence(&snapshot, &History::new(4), &cores, &params).is_none());
}
