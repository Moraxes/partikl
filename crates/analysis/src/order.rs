//! Porządek lokalny: ψₙ, dopasowanie do wzorców, ziarna i granice (plan, 3.7).

use crate::params::Params;
use crate::torus::Torus;
use crate::types::{Core, Edge};
use crate::union_find::Winding;

/// Rzędy symetrii: łańcuch, plaster miodu, siatka kwadratowa, siatka trójkątna.
pub const ORDERS: [u32; 4] = [2, 3, 4, 6];

/// Wzorzec otoczenia dopasowany do sąsiadów jądra.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
  /// Symetria wzorca (z `ORDERS`).
  pub n: u32,
  /// Odchylenie po najlepszym obrocie, w jednostkach średniej odległości sąsiada.
  pub rmsd: f64,
  /// Obrót wzorca w `[0, 2π/n)`, radiany, przeciwnie do zegara od osi x.
  pub orientation: f64,
  /// Liczba sąsiadów każdego gatunku (dominującego w sąsiednim jądrze).
  pub neighbour_species: Vec<u32>,
}

/// Porządek otoczenia jądra.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreOrder {
  /// Liczba sąsiadów w grafie.
  pub neighbours: u32,
  /// ψₙ = (1/k)·Σ e^{inθ} dla `n` z `ORDERS`, jako `[re, im]`; zero bez sąsiadów.
  pub psi: [[f64; 2]; 4],
  /// Najlepszy wzorzec z RMSD do `params.pattern_rmsd_max`.
  pub pattern: Option<Pattern>,
}

impl CoreOrder {
  /// |ψₙ| i orientacja `arg ψₙ / n` w `[0, 2π/n)` dla `n` z `ORDERS`.
  pub fn psi_polar(&self, n: u32) -> (f64, f64) {
    let _ = n;
    todo!("etap 2")
  }
}

/// ψₙ i wzorce wszystkich jąder; sąsiedzi z krawędzi `edges` (graf Gabriela).
pub fn core_orders(
  cores: &[Core],
  edges: &[Edge],
  torus: Torus,
  params: &Params,
) -> Vec<CoreOrder> {
  let _ = (cores, edges, torus, params);
  todo!("etap 2")
}

/// Ziarno: spójny obszar siatki o jednym wzorcu i orientacji.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grain {
  /// Jądra rosnąco.
  pub cores: Vec<u32>,
  /// Symetria: 3, 4 albo 6 (łańcuchy, `n = 2`, nie tworzą ziaren).
  pub n: u32,
  /// Średnia orientacja w `[0, 2π/n)` (średnia kołowa).
  pub orientation: f64,
  /// Stała sieci: mediana długości krawędzi wewnątrz ziarna.
  pub spacing: f64,
  pub winding: Winding,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GrainSet {
  /// `grain_of[jądro]`: indeks ziarna albo `NONE`.
  pub grain_of: Vec<u32>,
  /// Rosnąco po najmniejszym jądrze.
  pub grains: Vec<Grain>,
}

/// Ziarna: krawędź łączy dwa jądra, gdy oba pasują do tego samego `n ∈ {3, 4, 6}` z
/// `|ψₙ| ≥ params.psi_min`, a orientacje różnią się (modulo `2π/n`) najwyżej o
/// `params.orientation_tolerance`; składowe od `params.grain_min_cores` jąder.
pub fn find_grains(
  edges: &[Edge],
  orders: &[CoreOrder],
  torus: Torus,
  params: &Params,
) -> GrainSet {
  let _ = (edges, orders, torus, params);
  todo!("etap 2")
}
