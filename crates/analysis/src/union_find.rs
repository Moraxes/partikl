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
    let _ = v;
    todo!("etap 1")
  }
}

/// Spójna składowa grafu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Component {
  /// Elementy rosnąco.
  pub members: Vec<u32>,
  pub winding: Winding,
  /// Przesunięcie każdego członka (jak `members`) względem pierwszego, w obrazach świata: pozycje
  /// `pos + offset·świat` leżą w jednym kawałku (dla składowej bez nawinięcia).
  pub offsets: Vec<[i32; 2]>,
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
    let _ = (x, &mut self.parent, &self.offset);
    todo!("etap 1")
  }

  /// Łączy składowe krawędzią `(a, b, image)`; zapisuje nawinięcie, gdy zamyka pętlę wokół torusa.
  pub fn union(&mut self, a: usize, b: usize, image: [i32; 2]) {
    let _ = (a, b, image, &self.size, &self.winding);
    todo!("etap 1")
  }

  /// Wszystkie składowe, rosnąco po najmniejszym członku.
  pub fn components(&mut self) -> Vec<Component> {
    todo!("etap 1")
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
