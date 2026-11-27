use super::*;
use rand::prelude::*;

#[test]
fn matches_brute_force() {
  let mut rng = StdRng::seed_from_u64(1);
  // Także świat mniejszy niż kilka komórek, gdzie sąsiednie komórki by się powtarzały.
  for size in [[300.0, 200.0], [25.0, 12.0]] {
    let torus = Torus { size };
    let points: Vec<[f64; 2]> = (0..500)
      .map(|_| std::array::from_fn(|k| (rng.random::<f64>() - 0.5) * size[k]))
      .collect();
    let grid = Grid::new(torus, &points, 7.0);
    for radius in [3.0, 7.0, 19.0] {
      for &p in points.iter().take(50) {
        let mut got = Vec::new();
        grid.for_each_within(p, radius, |j, _, _| got.push(j));
        got.sort_unstable();
        let want: Vec<usize> = (0..points.len())
          .filter(|&j| torus.dist2(p, points[j]) <= radius * radius)
          .collect();
        assert_eq!(got, want, "size {size:?} radius {radius}");
      }
    }
  }
}
