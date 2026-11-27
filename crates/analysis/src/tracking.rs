//! Śledzenie grup w czasie: indeks Jaccarda po id członków (plan, 3.10).

use crate::params::Params;
use crate::torus::Torus;
use crate::types::Core;

/// Zdarzenie między dwiema migawkami; liczby to indeksy grup w odpowiedniej migawce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
  /// Nowa grupa, bez poprzedniczki.
  Birth { next: u32 },
  /// Grupa bez następczyni.
  Death { prev: u32 },
  /// Kilka grup (co najmniej dwie, większość członków każdej) w jednej.
  Merge { from: Vec<u32>, into: u32 },
  /// Jedna grupa w kilku (co najmniej dwie, większość członków każdej pochodzi z niej).
  Split { from: u32, into: Vec<u32> },
}

/// Dopasowanie grup dwóch migawek. Dopasowanie jest wzajemnie jednoznaczne.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracking {
  /// `forward[prev]`: ta sama grupa w następnej migawce.
  pub forward: Vec<Option<u32>>,
  /// `backward[next]`: ta sama grupa w poprzedniej.
  pub backward: Vec<Option<u32>>,
  /// `jaccard[prev]`: indeks Jaccarda dopasowanej pary (0 bez pary).
  pub jaccard: Vec<f64>,
  pub events: Vec<Event>,
}

/// Dopasowanie po zbiorach id (listy rosnące, w obrębie migawki rozłączne): para od progu
/// `threshold`.
pub fn match_members(prev: &[&[u32]], next: &[&[u32]], threshold: f64) -> Tracking {
  let _ = (prev, next, threshold);
  todo!("etap 1")
}

/// Jak `match_members` dla jąder; niedopasowane przy szybkiej wymianie członków dopasowuje też po
/// położeniu przewidzianym z prędkości (`center + vel·elapsed`, w promieniu `eps` plus promień).
pub fn match_cores(
  prev: &[Core],
  next: &[Core],
  elapsed_secs: f64,
  torus: Torus,
  params: &Params,
) -> Tracking {
  let _ = (prev, next, elapsed_secs, torus, params);
  todo!("etap 1")
}
