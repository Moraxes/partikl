//! Migawka stanu i historia migawek (okno czasu do stabilności wiązań).

use std::collections::VecDeque;
use std::sync::Arc;

use crate::torus::Torus;

/// Stan symulacji w jednej chwili. Wiersz `i` we wszystkich wektorach to ta sama cząstka;
/// kolejność wierszy dowolna, `id` to permutacja `0..n` (stałe w czasie).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
  pub step: u64,
  pub world: [f32; 2],
  /// Liczba gatunków (`species < types`).
  pub types: usize,
  pub pos: Vec<[f32; 2]>,
  pub vel: Vec<[f32; 2]>,
  pub species: Vec<u32>,
  pub id: Vec<u32>,
}

impl Snapshot {
  pub fn len(&self) -> usize {
    self.id.len()
  }

  pub fn is_empty(&self) -> bool {
    self.id.is_empty()
  }

  pub fn torus(&self) -> Torus {
    Torus::new(self.world)
  }

  pub fn pos_f64(&self, i: usize) -> [f64; 2] {
    [self.pos[i][0] as f64, self.pos[i][1] as f64]
  }

  pub fn vel_f64(&self, i: usize) -> [f64; 2] {
    [self.vel[i][0] as f64, self.vel[i][1] as f64]
  }

  /// Wiersz cząstki o danym id (`index[id] = i`).
  pub fn index_by_id(&self) -> Vec<u32> {
    let mut index = vec![u32::MAX; self.len()];
    for (i, &id) in self.id.iter().enumerate() {
      index[id as usize] = i as u32;
    }
    index
  }

  /// Sprawdza niezmienniki (panikuje z opisem).
  pub fn validate(&self) {
    let n = self.len();
    assert!(self.pos.len() == n && self.vel.len() == n && self.species.len() == n);
    assert!(self.species.iter().all(|&s| (s as usize) < self.types));
    let mut seen = vec![false; n];
    for &id in &self.id {
      let slot = seen.get_mut(id as usize).expect("id poza 0..n");
      assert!(!std::mem::replace(slot, true), "powtórzone id {id}");
    }
  }

  /// Cały stan przesunięty po torusie (testy niezmienniczości).
  pub fn translated(&self, shift: [f64; 2]) -> Snapshot {
    let torus = self.torus();
    let mut out = self.clone();
    for p in &mut out.pos {
      let q = torus.wrap([p[0] as f64 + shift[0], p[1] as f64 + shift[1]]);
      *p = [q[0] as f32, q[1] as f32];
    }
    out
  }
}

/// Migawka w historii: tylko pozycje i prędkości, indeksowane po id.
#[derive(Clone, Debug, Default)]
pub struct Frame {
  pub step: u64,
  pub pos: Vec<[f32; 2]>,
  pub vel: Vec<[f32; 2]>,
}

impl Frame {
  pub fn from_snapshot(s: &Snapshot) -> Frame {
    let mut frame = Frame {
      step: s.step,
      pos: vec![[0.0; 2]; s.len()],
      vel: vec![[0.0; 2]; s.len()],
    };
    for (i, &id) in s.id.iter().enumerate() {
      frame.pos[id as usize] = s.pos[i];
      frame.vel[id as usize] = s.vel[i];
    }
    frame
  }
}

/// Ostatnie migawki w kolejności rosnących kroków, najwyżej `capacity`. Migawki są współdzielone
/// (`Arc`), więc kopia historii (np. do analizy w tle) jest tania.
#[derive(Clone, Debug)]
pub struct History {
  capacity: usize,
  frames: VecDeque<Arc<Frame>>,
}

impl History {
  pub fn new(capacity: usize) -> Self {
    History {
      capacity,
      frames: VecDeque::with_capacity(capacity),
    }
  }

  /// Dodaje migawkę (najstarsza wypada). Ten sam krok co ostatnia podmienia ją; krok mniejszy albo
  /// inna liczba cząstek oznacza nową symulację: historia zaczyna się od nowa.
  pub fn push(&mut self, frame: impl Into<Arc<Frame>>) {
    let frame = frame.into();
    if let Some(last) = self.frames.back() {
      if last.pos.len() != frame.pos.len() || last.step > frame.step {
        self.frames.clear();
      } else if last.step == frame.step {
        self.frames.pop_back();
      }
    }
    if self.frames.len() == self.capacity {
      self.frames.pop_front();
    }
    if self.capacity > 0 {
      self.frames.push_back(frame);
    }
  }

  pub fn clear(&mut self) {
    self.frames.clear();
  }

  pub fn len(&self) -> usize {
    self.frames.len()
  }

  pub fn is_empty(&self) -> bool {
    self.frames.is_empty()
  }

  /// Od najstarszej do najnowszej.
  pub fn frames(&self) -> impl ExactSizeIterator<Item = &Frame> {
    self.frames.iter().map(|f| &**f)
  }
}
