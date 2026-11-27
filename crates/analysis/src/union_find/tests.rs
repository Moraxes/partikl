use super::*;
use rand::prelude::*;

type TestEdge = (u32, u32, [i32; 2]);

fn winding(vectors: &[[i32; 2]]) -> Winding {
  let mut w = Winding::default();
  for &v in vectors {
    w.add(v);
  }
  w
}

#[test]
fn canonical_forms() {
  assert!(winding(&[]).is_trivial());
  assert!(winding(&[[0, 0]]).is_trivial());
  assert_eq!(winding(&[[-1, 0]]).basis(), [[1, 0]]);
  assert_eq!(winding(&[[0, -3]]).basis(), [[0, 3]]);
  assert_eq!(winding(&[[-2, 5]]).basis(), [[2, -5]]);
  // Pojedynczy wektor nie jest dzielony przez nwd.
  assert_eq!(winding(&[[2, 4]]).basis(), [[2, 4]]);
  assert_eq!(winding(&[[2, 0], [3, 0]]).basis(), [[1, 0]]);
  assert_eq!(winding(&[[0, 4], [0, -6]]).basis(), [[0, 2]]);
  assert_eq!(winding(&[[1, 1], [2, 2]]).basis(), [[1, 1]]);
  assert_eq!(winding(&[[1, 0], [0, 1]]).basis(), [[1, 0], [0, 1]]);
  assert_eq!(winding(&[[0, 1], [5, 7]]).basis(), [[5, 0], [0, 1]]);
  assert_eq!(winding(&[[2, 1], [0, -3]]).basis(), [[2, 1], [0, 3]]);
  assert_eq!(winding(&[[2, -1], [0, 3]]).basis(), [[2, 2], [0, 3]]);
}

/// Czy `v` należy do kraty o bazie w postaci kanonicznej.
fn contains(w: &Winding, v: [i32; 2]) -> bool {
  let mut v = v.map(i64::from);
  for b in w.basis() {
    let b = b.map(i64::from);
    let k = usize::from(b[0] == 0);
    if v[k] % b[k] == 0 {
      let q = v[k] / b[k];
      v = [v[0] - q * b[0], v[1] - q * b[1]];
    }
  }
  v == [0, 0]
}

#[test]
fn random_lattices_are_canonical_and_order_independent() {
  let mut rng = StdRng::seed_from_u64(5);
  for _ in 0..2000 {
    let count = rng.random_range(1..6);
    let mut vectors: Vec<[i32; 2]> = (0..count)
      .map(|_| std::array::from_fn(|_| rng.random_range(-6..7)))
      .collect();
    let w = winding(&vectors);
    match *w.basis() {
      [] => {}
      [[p, q]] => assert!(p > 0 || (p == 0 && q > 0), "{w:?}"),
      [[p, q], [z, r]] => assert!(p > 0 && z == 0 && 0 <= q && q < r, "{w:?}"),
      _ => panic!("{w:?}"),
    }
    for &v in &vectors {
      assert!(contains(&w, v), "{vectors:?} {w:?} {v:?}");
    }
    // Baza leży w kracie generatorów: dołożenie kombinacji nic nie zmienia.
    let mut again = w.clone();
    for &a in &vectors {
      for &b in &vectors {
        again.add([2 * a[0] - 3 * b[0], 2 * a[1] - 3 * b[1]]);
      }
    }
    assert_eq!(again, w, "{vectors:?}");
    // Rząd 2: wyznacznik bazy to nwd wyznaczników par generatorów.
    if let [[p, _], [_, r]] = *w.basis() {
      let mut det = 0;
      for a in &vectors {
        for b in &vectors {
          det = gcd(det, i64::from(a[0] * b[1] - a[1] * b[0]));
        }
      }
      assert_eq!(det, i64::from(p) * i64::from(r), "{vectors:?}");
    }
    vectors.shuffle(&mut rng);
    for v in &mut vectors {
      if rng.random::<bool>() {
        *v = [-v[0], -v[1]];
      }
    }
    assert_eq!(winding(&vectors), w, "{vectors:?}");
  }
}

/// Pętla `0 → 1 → … → n−1 → 0`, której ostatnia krawędź idzie przez obraz `image`.
fn cycle(n: u32, image: [i32; 2]) -> Vec<TestEdge> {
  (0..n)
    .map(|i| {
      let through = if i == n - 1 { image } else { [0, 0] };
      (i, (i + 1) % n, through)
    })
    .collect()
}

#[test]
fn loop_around_torus_does_not_depend_on_order_or_start() {
  let mut rng = StdRng::seed_from_u64(1);
  let n = 12;
  for start in 0..n {
    // Szew świata między `start − 1` i `start`.
    let mut edges: Vec<TestEdge> = (0..n)
      .map(|i| {
        let next = (i + 1) % n;
        (i, next, if next == start { [1, 0] } else { [0, 0] })
      })
      .collect();
    for _ in 0..30 {
      edges.shuffle(&mut rng);
      let flipped = edges.iter().map(|&(a, b, image)| {
        if (a + b) % 3 == 0 {
          (b, a, [-image[0], -image[1]])
        } else {
          (a, b, image)
        }
      });
      let c = components(n as usize, flipped);
      assert_eq!(c.len(), 1);
      assert_eq!(c[0].winding.basis(), [[1, 0]], "start {start}: {edges:?}");
      assert_eq!(c[0].members, (0..n).collect::<Vec<_>>());
    }
  }
}

#[test]
fn two_independent_loops_have_rank_two() {
  // Dwie pętle przez wspólny wierzchołek 0.
  let mut edges = vec![(0, 1, [0, 0]), (1, 0, [1, 0])];
  edges.extend([(0, 2, [0, 0]), (2, 0, [0, 1])]);
  let c = components(3, edges);
  assert_eq!(c.len(), 1);
  assert_eq!(c[0].winding.rank(), 2);
  assert_eq!(c[0].winding.basis(), [[1, 0], [0, 1]]);
}

#[test]
fn windings_survive_merging_of_components() {
  // Dwie osobne pętle, połączone na końcu.
  let mut uf = UnionFind::new(6);
  for (a, b, image) in cycle(3, [2, 0]) {
    uf.union(a as usize, b as usize, image);
  }
  for (a, b, image) in cycle(3, [3, 0]) {
    uf.union(a as usize + 3, b as usize + 3, image);
  }
  assert_eq!(uf.winding(1).basis(), [[2, 0]]);
  assert_eq!(uf.winding(4).basis(), [[3, 0]]);
  uf.union(2, 4, [-1, 1]);
  assert_eq!(uf.winding(0).basis(), [[1, 0]]);
  assert_eq!(uf.components().len(), 1);
}

#[test]
fn diagonal_and_multiple_loops() {
  let c = components(5, cycle(5, [1, 1]));
  assert_eq!(c[0].winding.basis(), [[1, 1]]);
  let mut edges = cycle(4, [2, 0]);
  edges.push((0, 3, [-3, 0]));
  assert_eq!(components(4, edges)[0].winding.basis(), [[1, 0]]);
  // Pętla własna.
  assert_eq!(
    components(1, [(0, 0, [0, -1])])[0].winding.basis(),
    [[0, 1]]
  );
}

#[test]
fn offsets_unwrap_a_chain_across_the_seam() {
  // 3 − 1 − 0 − 2, szew między 1 i 0 w x oraz między 0 i 2 w y.
  let edges = [(1, 3, [0, 0]), (1, 0, [1, 0]), (0, 2, [0, -1])];
  let c = components(5, edges);
  assert_eq!(c.len(), 2);
  assert_eq!(c[0].members, [0, 1, 2, 3]);
  assert_eq!(c[0].offsets, [[0, 0], [-1, 0], [0, -1], [-1, 0]]);
  assert!(c[0].winding.is_trivial());
  assert_eq!(c[1].members, [4]);
  assert_eq!(c[1].offsets, [[0, 0]]);
}

#[test]
fn matches_breadth_first_search_on_random_graphs() {
  let mut rng = StdRng::seed_from_u64(9);
  for round in 0..300 {
    let n = rng.random_range(1..40usize);
    // Co druga runda: graf z potencjałem (bez nawinięć), obrazy to różnice przesunięć.
    let potential: Vec<[i32; 2]> = (0..n)
      .map(|_| std::array::from_fn(|_| rng.random_range(-3..4)))
      .collect();
    let flat = round % 2 == 0;
    let edges: Vec<TestEdge> = (0..rng.random_range(0..50))
      .map(|_| {
        let (a, b) = (rng.random_range(0..n), rng.random_range(0..n));
        let image = if flat {
          sub(potential[b], potential[a])
        } else {
          std::array::from_fn(|_| rng.random_range(-1..2))
        };
        (a as u32, b as u32, image)
      })
      .collect();
    let got = components(n, edges.iter().copied());

    // Przeszukanie wszerz: przesunięcia po drzewie i wektory cykli.
    let mut seen: Vec<Option<[i32; 2]>> = vec![None; n];
    let mut want = Vec::new();
    for start in 0..n {
      if seen[start].is_some() {
        continue;
      }
      seen[start] = Some([0, 0]);
      let mut members = vec![start];
      let mut w = Winding::default();
      let mut head = 0;
      while head < members.len() {
        let x = members[head];
        head += 1;
        for &(a, b, image) in &edges {
          for (a, b, image) in [(a, b, image), (b, a, sub([0, 0], image))] {
            if a as usize != x {
              continue;
            }
            let at = add(seen[x].unwrap(), image);
            match seen[b as usize] {
              Some(known) => w.add(sub(at, known)),
              None => {
                seen[b as usize] = Some(at);
                members.push(b as usize);
              }
            }
          }
        }
      }
      members.sort_unstable();
      want.push((members, w));
    }

    assert_eq!(got.len(), want.len(), "{edges:?}");
    for (c, (members, w)) in got.iter().zip(&want) {
      assert!(
        c.members
          .iter()
          .map(|&m| m as usize)
          .eq(members.iter().copied())
      );
      assert_eq!(&c.winding, w, "{edges:?}");
      // Przesunięcia zgadzają się z drzewem BFS modulo krata nawinięć.
      for (&m, &offset) in c.members.iter().zip(&c.offsets) {
        let tree = sub(
          seen[m as usize].unwrap(),
          seen[c.members[0] as usize].unwrap(),
        );
        assert!(contains(w, sub(offset, tree)), "{edges:?}");
      }
      if flat {
        assert!(c.winding.is_trivial());
      }
    }
  }
}
