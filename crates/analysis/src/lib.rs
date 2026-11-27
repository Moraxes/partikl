//! Analiza stanu symulacji (observability): z samych pozycji, prędkości, gatunków i id mówi, jakie
//! struktury są w symulacji, co je trzyma i jak są różnorodne. Bez Bevy i bez reguł fizyki.
//! Plan i teoria metod: `docs/observability/plan.md`.
//!
//! Przepływ (`pipeline::analyze`): `Snapshot` + `History` → jądra (`cores`) → grafy jąder (`graphs`)
//! → wiązania (`bonds`) → porządek lokalny i ziarna (`order`), ruch (`flocks`) → struktury i klasy
//! jąder (`pipeline`).

pub mod bonds;
pub mod cores;
pub mod descriptors;
pub mod diversity;
pub mod flocks;
pub mod graphs;
pub mod grid;
pub mod hierarchy;
pub mod order;
pub mod par;
pub mod params;
pub mod persistence;
pub mod pipeline;
pub mod radial;
pub mod snapshot;
pub mod spectra;
pub mod synth;
pub mod torus;
pub mod tracking;
pub mod types;
pub mod union_find;

pub use params::Params;
pub use pipeline::{Analysis, Structure, StructureKind, analyze};
pub use snapshot::{Frame, History, Snapshot};
pub use torus::Torus;
pub use types::*;
pub use union_find::{Component, Winding};
