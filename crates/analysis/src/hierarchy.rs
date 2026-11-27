//! Hierarchia gęstości (zadanie 100): dyskretny HDBSCAN. DBSCAN z tym samym `min_pts` na ciągu
//! malejących promieni `eps` (od `hierarchy_eps_max`, co `hierarchy_eps_ratio`); skupiska
//! drobniejszego poziomu leżą w skupiskach grubszego, więc tworzą drzewo. Z drzewa wybierane są
//! skupiska najtrwalsze, każde na swoim poziomie gęstości: siatka małych węzłów, kula z halo
//! i luźna otoczka z satelitów nie muszą mieć wspólnego `eps`.
//!
//! - Węzeł: jądro DBSCAN poziomu z co najmniej `hierarchy_min_cluster` cząstkami i gęstością
//!   (cząstki / 2π·r², r to promień RMS) co najmniej `hierarchy_contrast` razy większą od średniej
//!   w świecie. Rodzic: jądro poziomu grubszego, w którym jest najwięcej jego cząstek; węzeł bez
//!   węzła-rodzica jest korzeniem.
//! - Skupisko: łańcuch węzłów, w którym każdy ma dokładnie jedno dziecko; kończy się, gdy węzeł nie
//!   ma dzieci (rozpada się w gaz) albo ma co najmniej dwa (podział: dzieci zaczynają nowe
//!   skupiska).
//! - Trwałość skupiska: suma liczności jego węzłów (masa razy liczba poziomów życia; poziomy są
//!   równo rozłożone w skali log gęstości, jak w HDBSCAN z λ na skali log).
//! - Wybór (od liści): skupisko wybrane, gdy jego trwałość jest co najmniej sumą najlepszych
//!   wyborów w poddrzewach dzieci; inaczej biorą te wybory. Nie są wybierane: skupisko z ponad
//!   połową wszystkich cząstek (tło albo całe pole, nie obiekt) i skupisko żyjące jeden poziom
//!   (kawałek otoczki w chwili jej rozpadu).
//! - Członkowie wynikowego jądra: cząstki skupiska z poziomu narodzin, które były w nim przez co
//!   najmniej `hierarchy_membership` poziomów jego życia (jak siła przynależności w HDBSCAN): halo
//!   kuli trwa w niej przez większość poziomów i zostaje, gaz dookoła węzła siatki wpada do niego
//!   tylko przy największych promieniach i odpada. Opis jądra (środek, promień, prędkość) z tych
//!   członków.

use crate::cores::find_cores;
use crate::params::Params;
use crate::snapshot::Snapshot;
use crate::types::{Core, CoreSet, NONE};

/// Wybrane skupisko: poziom narodzin i ostatni poziom życia (indeksy w `DensityTree::eps`),
/// trwałość.
#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
  pub birth: usize,
  pub death: usize,
  pub stability: f64,
  /// Węzły skupiska od narodzin: indeks jądra na kolejnych poziomach.
  pub chain: Vec<u32>,
  pub children: Vec<u32>,
  pub selected: bool,
}

/// Drzewo skupisk; `cores` to jądra wybranych skupisk, gotowe dla reszty analizy.
#[derive(Clone, Debug, Default)]
pub struct DensityTree {
  /// Promienie poziomów, malejąco.
  pub eps: Vec<f64>,
  pub clusters: Vec<Cluster>,
  /// Skupiska bez rodzica (korzenie).
  pub roots: Vec<u32>,
  /// Po jednym na jądro wynikowe: indeks skupiska.
  pub core_cluster: Vec<u32>,
}

/// Promienie poziomów z `params`.
pub fn levels(params: &Params) -> Vec<f64> {
  let mut eps = params.hierarchy_eps_max;
  (0..params.hierarchy_levels)
    .map(|_| {
      let e = eps;
      eps /= params.hierarchy_eps_ratio;
      e
    })
    .collect()
}

/// Jądra z hierarchii gęstości i samo drzewo.
pub fn density_cores(snapshot: &Snapshot, params: &Params) -> (CoreSet, DensityTree) {
  let eps = levels(params);
  let sets: Vec<CoreSet> = eps
    .iter()
    .map(|&e| {
      // Metryka z prędkością: tolerancja prędkości eps/τ (przy domyślnych 5 / 0,05 = 100 j/s)
      // taka sama na każdym poziomie, więc τ skaluje się z promieniem. Przy stałym τ najmniejsze
      // promienie wymagałyby |Δv| poniżej kilkunastu j/s (prawie każda para za daleko, a siatka 4D
      // drobna i kosztowna).
      let velocity_tau = params.velocity_tau * e / params.eps;
      find_cores(
        snapshot,
        &Params {
          eps: e,
          velocity_tau,
          ..*params
        },
      )
    })
    .collect();
  let n = snapshot.len();
  let min = params.hierarchy_min_cluster;
  let background = n as f64 / snapshot.torus().area();
  // Węzeł: dość liczny i wyraźnie gęstszy od średniej (w jednostajnym gazie duże promienie
  // sklejają wszystko w rozległe skupiska o gęstości tła; to nie są obiekty).
  let sig: Vec<Vec<bool>> = sets
    .iter()
    .map(|set| {
      set
        .cores
        .iter()
        .map(|core| {
          let area = 2.0 * std::f64::consts::PI * core.radius.max(0.5).powi(2);
          core.members.len() >= min
            && core.members.len() as f64 / area >= params.hierarchy_contrast * background
        })
        .collect()
    })
    .collect();
  // Rodzic węzła: jądro poziomu grubszego z największą liczbą jego cząstek.
  let parent: Vec<Vec<Option<u32>>> = (0..eps.len())
    .map(|j| {
      sets[j]
        .cores
        .iter()
        .map(|core| {
          (j > 0)
            .then(|| {
              plurality(
                core
                  .members
                  .iter()
                  .map(|&id| sets[j - 1].labels[id as usize]),
              )
            })
            .flatten()
        })
        .collect()
    })
    .collect();
  // Dzieci węzła poziomu `j` na poziomie `j + 1`.
  let mut children: Vec<Vec<Vec<u32>>> = sets
    .iter()
    .map(|set| vec![Vec::new(); set.cores.len()])
    .collect();
  for j in 1..eps.len() {
    for c in 0..sets[j].cores.len() {
      if let (true, Some(p)) = (sig[j][c], parent[j][c])
        && sig[j - 1][p as usize]
      {
        children[j - 1][p as usize].push(c as u32);
      }
    }
  }

  let mut tree = DensityTree {
    eps: eps.clone(),
    ..DensityTree::default()
  };
  // Skupisko od węzła (poziom, jądro): idzie w dół, póki jest dokładnie jedno dziecko.
  fn grow(
    tree: &mut DensityTree,
    sets: &[CoreSet],
    children: &[Vec<Vec<u32>>],
    level: usize,
    core: u32,
  ) -> u32 {
    let (mut j, mut c) = (level, core);
    let mut chain = vec![c];
    let mut stability = sets[j].cores[c as usize].members.len() as f64;
    while children[j][c as usize].len() == 1 {
      c = children[j][c as usize][0];
      j += 1;
      chain.push(c);
      stability += sets[j].cores[c as usize].members.len() as f64;
    }
    let index = tree.clusters.len() as u32;
    tree.clusters.push(Cluster {
      birth: level,
      death: j,
      stability,
      chain,
      children: Vec::new(),
      selected: false,
    });
    let kids: Vec<u32> = children[j][c as usize]
      .iter()
      .map(|&k| grow(tree, sets, children, j + 1, k))
      .collect();
    tree.clusters[index as usize].children = kids;
    index
  }
  // Korzenie: węzły bez węzła-rodzica (na najgrubszym poziomie albo pod skupiskiem tła).
  for j in 0..eps.len() {
    for c in 0..sets[j].cores.len() {
      let orphan = parent[j][c].is_none_or(|p| !sig[j - 1][p as usize]);
      if sig[j][c] && orphan {
        let root = grow(&mut tree, &sets, &children, j, c as u32);
        tree.roots.push(root);
      }
    }
  }

  // Wybór od liści: najlepsza suma trwałości w poddrzewie.
  fn select(tree: &mut DensityTree, sets: &[CoreSet], c: u32, n: usize) -> f64 {
    let kids = tree.clusters[c as usize].children.clone();
    let below: f64 = kids.iter().map(|&k| select(tree, sets, k, n)).sum();
    let cl = &tree.clusters[c as usize];
    let size = sets[cl.birth].cores[cl.chain[0] as usize].members.len();
    // Skupisko z jednego poziomu to szum rozpadu (kawałki otoczki przy najmniejszych promieniach).
    let allowed = 2 * size <= n && cl.chain.len() >= 2;
    if allowed && (cl.stability >= below || kids.is_empty()) {
      for k in descendants(tree, c) {
        tree.clusters[k as usize].selected = false;
      }
      tree.clusters[c as usize].selected = true;
      tree.clusters[c as usize].stability
    } else {
      below
    }
  }
  for r in tree.roots.clone() {
    select(&mut tree, &sets, r, n);
  }

  // Jądra wynikowe: wybrane skupiska na poziomie narodzin, cząstka w pierwszym, które ją ma.
  let mut labels = vec![NONE; n];
  let mut cores: Vec<Core> = Vec::new();
  let rows_by_id = snapshot.index_by_id();
  for (k, cl) in tree.clusters.iter().enumerate() {
    if !cl.selected {
      continue;
    }
    let base = &sets[cl.birth].cores[cl.chain[0] as usize];
    let index = cores.len() as u32;
    let life = cl.chain.len();
    let need = (params.hierarchy_membership * life as f64).ceil().max(1.0) as usize;
    let members: Vec<u32> = base
      .members
      .iter()
      .copied()
      .filter(|&id| {
        labels[id as usize] == NONE
          && cl
            .chain
            .iter()
            .enumerate()
            .filter(|&(k, &c)| sets[cl.birth + k].labels[id as usize] == c)
            .count()
            >= need
      })
      .collect();
    if members.len() < min {
      continue;
    }
    for &id in &members {
      labels[id as usize] = index;
    }
    cores.push(describe_members(snapshot, &rows_by_id, base, members));
    tree.core_cluster.push(k as u32);
  }
  (CoreSet { cores, labels }, tree)
}

/// Opis jądra z podzbioru członków `base` (środek przesunięty o średnie przesunięcie od środka
/// `base` po torusie, promień RMS, prędkość i skład z członków).
fn describe_members(snapshot: &Snapshot, index: &[u32], base: &Core, members: Vec<u32>) -> Core {
  if members.len() == base.members.len() {
    return base.clone();
  }
  let torus = snapshot.torus();
  let n = members.len() as f64;
  let rows: Vec<usize> = members
    .iter()
    .map(|&id| index[id as usize] as usize)
    .collect();
  let deltas: Vec<[f64; 2]> = rows
    .iter()
    .map(|&i| torus.delta(base.center, snapshot.pos_f64(i)))
    .collect();
  let shift = deltas
    .iter()
    .fold([0.0; 2], |m, d| [m[0] + d[0] / n, m[1] + d[1] / n]);
  let spread = deltas
    .iter()
    .map(|d| (d[0] - shift[0]).powi(2) + (d[1] - shift[1]).powi(2))
    .sum::<f64>();
  let mut vel = [0.0; 2];
  let mut composition = vec![0; base.composition.len()];
  for &i in &rows {
    let v = snapshot.vel_f64(i);
    vel = [vel[0] + v[0] / n, vel[1] + v[1] / n];
    composition[snapshot.species[i] as usize] += 1;
  }
  Core {
    members,
    center: torus.wrap([base.center[0] + shift[0], base.center[1] + shift[1]]),
    vel,
    composition,
    radius: (spread / n).sqrt(),
  }
}

/// Skupisko i wszyscy jego potomkowie (bez niego).
fn descendants(tree: &DensityTree, c: u32) -> Vec<u32> {
  let mut out = Vec::new();
  let mut stack = tree.clusters[c as usize].children.clone();
  while let Some(k) = stack.pop() {
    out.push(k);
    stack.extend(&tree.clusters[k as usize].children);
  }
  out
}

/// Najczęstsza etykieta różna od `NONE` (remis: mniejsza).
fn plurality(labels: impl Iterator<Item = u32>) -> Option<u32> {
  let mut v: Vec<u32> = labels.filter(|&l| l != NONE).collect();
  v.sort_unstable();
  let mut best: Option<(usize, u32)> = None;
  for run in v.chunk_by(|a, b| a == b) {
    if best.is_none_or(|(k, _)| run.len() > k) {
      best = Some((run.len(), run[0]));
    }
  }
  best.map(|(_, l)| l)
}

#[cfg(test)]
mod tests;
