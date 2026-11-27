//! Jądra: DBSCAN na torusie, wszystkie gatunki naraz (plan, 3.2).
//!
//! - Cząstka rdzeniowa: co najmniej `min_pts` cząstek (razem z nią) w odległości `≤ eps`.
//! - Jądro: cząstki rdzeniowe połączone łańcuchem takich sąsiedztw plus brzegowe (nierdzeniowe
//!   w zasięgu rdzeniowej); brzegowa idzie do jądra najbliższej rdzeniowej (remis: mniejsze id).
//! - Wynik nie zależy od kolejności wierszy migawki ani od przesunięcia całego stanu po torusie.
//! - Hipergęste jądra (tysiące cząstek w `eps`): siatka o boku `≤ eps/√2`, gęsta komórka łączona
//!   hurtem, bez kosztu kwadratowego.

use crate::params::Params;
use crate::snapshot::Snapshot;
use crate::types::CoreSet;

/// Jądra migawki. Korzysta z `params.eps` i `params.min_pts`.
pub fn find_cores(snapshot: &Snapshot, params: &Params) -> CoreSet {
  let _ = (snapshot, params);
  todo!("etap 1")
}
