use super::*;
use partikl_analysis::synth;

#[test]
fn color_mode_cycles_through_all() {
  let mut mode = ColorMode::default();
  for _ in 0..ColorMode::ALL.len() {
    mode = mode.next();
  }
  assert_eq!(mode, ColorMode::Species);
}

#[test]
fn labels_mark_structure_members_and_gas() {
  let scene = synth::chain();
  let params = Params::default();
  let snap = scene.snapshot(synth::STEP, &params);
  let analysis = partikl_analysis::analyze(&snap, &History::new(0), &params);
  let truth = scene.truth_labels();
  for mode in ColorMode::ALL {
    let labels = labels(&analysis, snap.len(), mode);
    for (id, label) in labels.iter().enumerate() {
      if truth[id].is_some() {
        assert_eq!(label[0], 0, "jądro łańcucha poza strukturą 0");
      } else if analysis.cores.labels[id] == NONE {
        assert_eq!(label[0], NONE);
      }
    }
  }
  let classes = labels(&analysis, snap.len(), ColorMode::Class);
  let chain_member = truth.iter().position(Option::is_some).unwrap();
  assert_eq!(classes[chain_member][1], class::OBJECT);
}
