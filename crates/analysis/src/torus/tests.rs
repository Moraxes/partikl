use super::*;

const T: Torus = Torus {
  size: [100.0, 60.0],
};

#[test]
fn delta_goes_the_short_way() {
  assert_eq!(T.delta([45.0, 0.0], [-45.0, 0.0]), [10.0, 0.0]);
  assert_eq!(T.image([45.0, 0.0], [-45.0, 0.0]), [1, 0]);
  assert_eq!(
    T.delta_through([45.0, 0.0], [-45.0, 0.0], [1, 0]),
    [10.0, 0.0]
  );
}

#[test]
fn wrap_stays_in_half_open_world() {
  assert_eq!(T.wrap([50.0, -30.0]), [-50.0, -30.0]);
  assert_eq!(T.wrap([-150.1, 89.0])[1], 29.0);
  let w = T.wrap([-50.0 - 1e-15, 0.0]);
  assert!(w[0] >= -50.0 && w[0] < 50.0, "{w:?}");
}

#[test]
fn centers_cross_the_seam() {
  let pts = [[49.0, 29.0], [-49.0, -29.0]];
  for c in [
    T.compact_center(pts).unwrap(),
    T.circular_center(&pts).unwrap(),
  ] {
    assert!(T.dist(c, [50.0, 30.0]) < 1e-9, "{c:?}");
  }
}
