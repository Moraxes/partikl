//! Union-find z przesunięciami na torusie: spójne składowe i liczby nawinięć (plan, 3.5).
//!
//! Konwencja krawędzi jak w `Edge`: `(a, b, image)` łączy `a` z obrazem `b + image·świat`. Każdy
//! element pamięta przesunięcie (w obrazach) względem korzenia: pozycja rozwinięta
//! `pos[x] + offset[x]·świat`, więc krawędź żąda `offset[b] = offset[a] + image`. Gdy `a` i `b` są już
//! w jednej składowej, różnica `offset[a] + image − offset[b] ≠ 0` to wektor nawinięcia.

/// Nawinięcie składowej: baza kraty wektorów `(nx, ny)`, którymi zamyka się wokół torusa. Postać
/// kanoniczna (Hermite): pusta; `[(p, q)]` z `p > 0` albo `p = 0, q > 0`; albo
/// `[(p, q), (0, r)]` z `p > 0`, `0 ≤ q < r`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Winding {
  basis: Vec<[i32; 2]>,
}

/// Największy wspólny dzielnik, nieujemny (`gcd(0, 0) = 0`).
fn gcd(a: i64, b: i64) -> i64 {
  let (mut a, mut b) = (a.abs(), b.abs());
  while b != 0 {
    (a, b) = (b, a % b);
  }
  a
}

impl Winding {
  pub fn basis(&self) -> &[[i32; 2]] {
    &self.basis
  }

  /// 0: skończona (ma brzeg), 1: pas wokół torusa, 2: wypełnia torus.
  pub fn rank(&self) -> usize {
    self.basis.len()
  }

  pub fn is_trivial(&self) -> bool {
    self.basis.is_empty()
  }

  /// Dokłada wektor do kraty i sprowadza bazę do postaci kanonicznej.
  pub fn add(&mut self, v: [i32; 2]) {
    if v == [0, 0] {
      return;
    }
    // `pivot`: jedyny wektor z niezerowym x; `r`: dzielnik y wszystkich wektorów z x = 0.
    let mut pivot = [0i64; 2];
    let mut r = 0;
    for w in self.basis.iter().copied().chain([v]) {
      let mut w = w.map(i64::from);
      // Algorytm Euklidesa na x (przekształcenia nie zmieniają kraty), aż `w` ma x = 0.
      while w[0] != 0 {
        let q = pivot[0] / w[0];
        pivot = [pivot[0] - q * w[0], pivot[1] - q * w[1]];
        std::mem::swap(&mut pivot, &mut w);
      }
      r = gcd(r, w[1]);
    }
    if pivot[0] < 0 {
      pivot = [-pivot[0], -pivot[1]];
    }
    if r != 0 {
      pivot[1] = pivot[1].rem_euclid(r);
    }
    let narrow = |w: [i64; 2]| w.map(|x| i32::try_from(x).expect("nawinięcie poza i32"));
    self.basis.clear();
    if pivot[0] != 0 {
      self.basis.push(narrow(pivot));
    }
    if r != 0 {
      self.basis.push(narrow([0, r]));
    }
  }
}

/// Spójna składowa grafu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Component {
  /// Elementy rosnąco.
  pub members: Vec<u32>,
  pub winding: Winding,
  /// Przesunięcie każdego członka (jak `members`) względem pierwszego, w obrazach świata: pozycje
  /// `pos + offset·świat` leżą w jednym kawałku (dla składowej bez nawinięcia). Przy nawinięciu
  /// przesunięcia są wyznaczone tylko modulo krata `winding` i zależą od kolejności krawędzi.
  pub offsets: Vec<[i32; 2]>,
}

fn add(a: [i32; 2], b: [i32; 2]) -> [i32; 2] {
  [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: [i32; 2], b: [i32; 2]) -> [i32; 2] {
  [a[0] - b[0], a[1] - b[1]]
}

/// Union-find nad `0..n` ze skracaniem ścieżek.
#[derive(Clone, Debug)]
pub struct UnionFind {
  parent: Vec<u32>,
  size: Vec<u32>,
  /// Przesunięcie względem rodzica, w obrazach świata.
  offset: Vec<[i32; 2]>,
  /// Nawinięcie składowej, aktualne dla korzeni.
  winding: Vec<Winding>,
}

impl UnionFind {
  pub fn new(n: usize) -> Self {
    UnionFind {
      parent: (0..n as u32).collect(),
      size: vec![1; n],
      offset: vec![[0, 0]; n],
      winding: vec![Winding::default(); n],
    }
  }

  /// Korzeń składowej `x` i przesunięcie `x` względem niego.
  pub fn find(&mut self, x: usize) -> (usize, [i32; 2]) {
    let (mut root, mut total) = (x, [0, 0]);
    while self.parent[root] as usize != root {
      total = add(total, self.offset[root]);
      root = self.parent[root] as usize;
    }
    // Drugie przejście: każdy element ścieżki podpina się wprost pod korzeń.
    let (mut node, mut rest) = (x, total);
    while node != root {
      let next = self.parent[node] as usize;
      let step = self.offset[node];
      self.parent[node] = root as u32;
      self.offset[node] = rest;
      rest = sub(rest, step);
      node = next;
    }
    (root, total)
  }

  /// Łączy składowe krawędzią `(a, b, image)`; zapisuje nawinięcie, gdy zamyka pętlę wokół torusa.
  pub fn union(&mut self, a: usize, b: usize, image: [i32; 2]) {
    let (ra, oa) = self.find(a);
    let (rb, ob) = self.find(b);
    // Przesunięcie korzenia `rb` względem `ra`, jakiego żąda krawędź.
    let shift = sub(add(oa, image), ob);
    if ra == rb {
      self.winding[ra].add(shift);
      return;
    }
    let (root, child, shift) = if self.size[ra] >= self.size[rb] {
      (ra, rb, shift)
    } else {
      (rb, ra, sub([0, 0], shift))
    };
    self.parent[child] = root as u32;
    self.offset[child] = shift;
    self.size[root] += self.size[child];
    for v in std::mem::take(&mut self.winding[child]).basis {
      self.winding[root].add(v);
    }
  }

  /// Nawinięcie składowej zawierającej `x`.
  pub fn winding(&mut self, x: usize) -> &Winding {
    let (root, _) = self.find(x);
    &self.winding[root]
  }

  /// Wszystkie składowe, rosnąco po najmniejszym członku.
  pub fn components(&mut self) -> Vec<Component> {
    let n = self.parent.len();
    // Numer składowej korzenia i przesunięcie jej pierwszego członka względem korzenia.
    let mut slot = vec![u32::MAX; n];
    let mut first: Vec<[i32; 2]> = Vec::new();
    let mut out: Vec<Component> = Vec::new();
    for x in 0..n {
      let (root, offset) = self.find(x);
      if slot[root] == u32::MAX {
        slot[root] = out.len() as u32;
        first.push(offset);
        let size = self.size[root] as usize;
        out.push(Component {
          members: Vec::with_capacity(size),
          winding: self.winding[root].clone(),
          offsets: Vec::with_capacity(size),
        });
      }
      let c = slot[root] as usize;
      out[c].members.push(x as u32);
      out[c].offsets.push(sub(offset, first[c]));
    }
    out
  }
}

/// Spójne składowe grafu o `n` wierzchołkach i krawędziach `(a, b, image)`.
pub fn components(
  n: usize,
  edges: impl IntoIterator<Item = (u32, u32, [i32; 2])>,
) -> Vec<Component> {
  let mut uf = UnionFind::new(n);
  for (a, b, image) in edges {
    uf.union(a as usize, b as usize, image);
  }
  uf.components()
}

#[cfg(test)]
mod tests;
