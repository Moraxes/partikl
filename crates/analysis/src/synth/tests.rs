use super::*;

fn all() -> [(&'static str, Scene); 9] {
  [
    ("gas", gas()),
    ("chain", chain()),
    ("bent_chain", bent_chain()),
    ("winding_chain", winding_chain()),
    ("triangular_lattice", triangular_lattice()),
    ("two_grains", two_grains()),
    ("ring", ring()),
    ("flock", flock()),
    ("vortex", vortex()),
  ]
}

#[test]
fn snapshots_are_valid_and_reproducible() {
  let params = Params::default();
  for (name, scene) in all() {
    let s = scene.snapshot(STEP, &params);
    s.validate();
    assert_eq!(s, scene.snapshot(STEP, &params), "{name}");
    let torus = s.torus();
    assert!(
      (0..s.len()).all(|i| torus.wrap(s.pos_f64(i))[0].abs() <= torus.size[0] / 2.0),
      "{name}"
    );
    assert_eq!(
      scene.history(STEP, &params).len(),
      params.window_frames,
      "{name}"
    );
  }
}

#[test]
fn droplets_are_compact_and_apart() {
  let params = Params::default();
  for (name, scene) in all() {
    let s = scene.snapshot(STEP, &params);
    let torus = s.torus();
    let labels = scene.truth_labels();
    let centers: Vec<[f64; 2]> = (0..scene.truth.len() as u32)
      .map(|c| {
        torus
          .compact_center(
            (0..s.len())
              .filter(|&i| labels[i] == Some(c))
              .map(|i| s.pos_f64(i)),
          )
          .unwrap()
      })
      .collect();
    for (a, &p) in centers.iter().enumerate() {
      for &q in &centers[a + 1..] {
        let d = torus.dist(p, q);
        assert!(d > 12.0, "{name}: jądra w odległości {d}");
      }
    }
  }
}
