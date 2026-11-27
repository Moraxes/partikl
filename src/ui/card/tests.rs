use super::*;
use partikl_analysis::{History, Params, synth};

const VIEWPORT: Vec2 = Vec2::new(1280.0, 720.0);
const CARD: Vec2 = Vec2::new(240.0, 150.0);

fn rect_contains(origin: Vec2, size: Vec2, p: Vec2) -> bool {
  p.x >= origin.x && p.x <= origin.x + size.x && p.y >= origin.y && p.y <= origin.y + size.y
}

#[test]
fn card_sits_beside_the_element_without_covering_it() {
  let anchor = Vec2::new(400.0, 300.0);
  let reach = 30.0;
  let placement = place_card(anchor, reach, CARD, VIEWPORT).unwrap();
  assert!(!rect_contains(placement.origin, CARD, anchor));
  // Cały okrąg elementu zostaje poza kartą (najbliższy punkt na poziomie zaczepienia).
  assert!(!rect_contains(
    placement.origin,
    CARD,
    anchor + Vec2::new(reach, 0.0)
  ));
  assert!(!rect_contains(
    placement.origin,
    CARD,
    anchor - Vec2::new(reach, 0.0)
  ));
  // Linia prowadząca zaczyna się przy elemencie, kończy przy karcie i leży na jego wysokości.
  let (from, to, y) = placement.leader;
  assert_eq!(y, anchor.y);
  assert!((from - anchor.x).abs() >= reach && (to - anchor.x).abs() > (from - anchor.x).abs());
}

#[test]
fn card_flips_to_the_left_near_the_right_edge_and_stays_on_screen() {
  let anchor = Vec2::new(1200.0, 20.0);
  let placement = place_card(anchor, 10.0, CARD, VIEWPORT).unwrap();
  assert!(placement.origin.x + CARD.x < anchor.x);
  assert!(placement.origin.x >= 0.0 && placement.origin.y >= 0.0);
  assert!(placement.origin.y + CARD.y <= VIEWPORT.y);
}

#[test]
fn card_is_hidden_when_the_element_is_off_screen() {
  assert_eq!(
    place_card(Vec2::new(-5.0, 100.0), 10.0, CARD, VIEWPORT),
    None
  );
  assert_eq!(
    place_card(Vec2::new(100.0, 800.0), 10.0, CARD, VIEWPORT),
    None
  );
}

#[test]
fn outlines_exist_for_every_element_kind_and_keep_their_pixel_width() {
  let params = Params::default();
  let snapshot = synth::chain().snapshot(synth::STEP, &params);
  let analysis = partikl_analysis::analyze(&snapshot, &History::new(0), &params);
  let o = Observation { analysis, snapshot };
  let edge = o
    .analysis
    .bonds
    .iter()
    .position(|b| b.edge.dist < 30.0)
    .unwrap();
  for element in [
    Element::Core(0),
    Element::Edge(edge as u32),
    Element::Particle(0),
  ] {
    assert!(
      !outline_geometry(&o, element, 1.0).is_empty(),
      "{element:?}"
    );
  }
  // Grubość pierścienia obrysu jądra rośnie z rozmiarem piksela (stała w pikselach).
  let ring_extent = |per_pixel: f32| {
    let g = outline_geometry(&o, Element::Core(0), per_pixel);
    let ys: Vec<f32> = g.positions.iter().map(|p| p[1]).collect();
    ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min)
  };
  assert!(ring_extent(4.0) > ring_extent(1.0));
  // Element spoza wyniku: pusty obrys bez paniki.
  assert!(outline_geometry(&o, Element::Core(9999), 1.0).is_empty());
}
