use super::*;

const HEADER: &str = "
// reguły
//@option average_forces key=N: on=AVERAGE_FORCES, off
//@option overlap key=O: spring, resolve=OVERLAP_RESOLVE, adaptive_range=OVERLAP_ADAPTIVE
fn unrelated() {}
";

fn schema() -> RuleSchema {
  RuleSchema::parse(HEADER).unwrap()
}

#[test]
fn parses_options_keys_choices_and_flags() {
  let schema = schema();
  assert_eq!(schema.options.len(), 2);
  let overlap = schema.option("overlap").unwrap();
  assert_eq!(overlap.key, Some('O'));
  assert_eq!(overlap.keycode(), Some(KeyCode::KeyO));
  assert_eq!(
    overlap
      .choices
      .iter()
      .map(|c| c.label.as_str())
      .collect::<Vec<_>>(),
    ["spring", "resolve", "adaptive_range"]
  );
  assert_eq!(overlap.choices[0].flag, None);
  assert_eq!(overlap.choices[2].flag.as_deref(), Some("OVERLAP_ADAPTIVE"));
  assert_eq!(overlap.title(), "overlap");
}

#[test]
fn defaults_are_first_choices_and_flags_follow_choices() {
  let schema = schema();
  let flags = |options: &SimOptions| {
    schema
      .flags(options)
      .into_iter()
      .filter(|(_, on)| *on)
      .map(|(flag, _)| flag)
      .collect::<Vec<_>>()
  };
  assert_eq!(flags(&SimOptions::default()), ["AVERAGE_FORCES"]);
  let options = SimOptions::default()
    .with("average_forces", "off")
    .with("overlap", "resolve");
  assert_eq!(flags(&options), ["OVERLAP_RESOLVE"]);
  // Wszystkie zadeklarowane flagi są zawsze podane, żeby shader nie widział niezdefiniowanej.
  assert_eq!(schema.flags(&options).len(), 3);
}

#[test]
fn cycling_visits_every_choice_and_wraps() {
  let schema = schema();
  let overlap = schema.option("overlap").unwrap();
  let mut options = SimOptions::default();
  let seen: Vec<_> = (0..4)
    .map(|_| {
      options.cycle(overlap);
      options.choice(overlap).label.clone()
    })
    .collect();
  assert_eq!(seen, ["resolve", "adaptive_range", "spring", "resolve"]);
}

#[test]
fn combinations_cover_the_product() {
  assert_eq!(schema().combinations().len(), 6);
}

#[test]
fn overrides_are_checked_against_the_schema() {
  let schema = schema();
  let options = SimOptions::from_overrides(
    &schema,
    &["overlap=resolve".into(), "average_forces=off".into()],
  )
  .unwrap();
  assert_eq!(options.value("overlap"), Some("resolve"));
  assert!(
    SimOptions::from_overrides(&schema, &["overlap=nope".into()])
      .unwrap_err()
      .contains("spring")
  );
  assert!(
    SimOptions::from_overrides(&schema, &["nope=on".into()])
      .unwrap_err()
      .contains("overlap")
  );
  assert!(SimOptions::from_overrides(&schema, &["overlap".into()]).is_err());
}

#[test]
fn malformed_declarations_are_errors() {
  for bad in [
    "//@option x: only_one",
    "//@option x key=H: a, b",
    "//@option x key=R: a, b",
    "//@option x key=T: a, b",
    "//@option x key=Y: a, b",
    "//@option x key=n: a, b",
    "//@option x: a=F, b=F",
    "//@option x: a, b\n//@option x: c, d",
    "//@option x key=N: a, b\n//@option y key=N: a, b",
    "//@option : a, b",
    "//@option x a, b",
  ] {
    assert!(RuleSchema::parse(bad).is_err(), "{bad}");
  }
}

#[test]
fn source_without_declarations_has_no_options() {
  assert_eq!(
    RuleSchema::parse("fn f() {}").unwrap(),
    RuleSchema::default()
  );
}

#[test]
fn model_fields_have_wgsl_layout_and_limits() {
  let one = RuleSchema::parse("//@field crowding: f32 shared").unwrap();
  assert_eq!(
    one.fields,
    [ModelField {
      name: "crowding".into(),
      ty: FieldType::F32,
      shared: true,
      init: FieldInit::Zero,
    }]
  );
  assert_eq!((one.model_stride(), one.shared_bytes()), (4, 4));
  assert!(one.validate_model().is_ok());

  // vec2f wyrównany do 8: f32 (0..4), przerwa, vec2f (8..16).
  let mixed =
    RuleSchema::parse("//@field a: f32\n//@field b: vec2f\n//@field c: u32 shared").unwrap();
  assert_eq!(mixed.model_stride(), 24);
  assert_eq!(mixed.shared_bytes(), 4);

  let empty = RuleSchema::default();
  assert_eq!((empty.model_stride(), empty.shared_bytes()), (0, 0));
  assert!(empty.validate_model().is_ok(), "pusty model jest dozwolony");
  let too_much = RuleSchema::parse("//@field a: f32 shared\n//@field b: f32 shared").unwrap();
  assert!(too_much.validate_model().unwrap_err().contains("M3"));
  for bad in [
    "//@field a f32",
    "//@field a: f64",
    "//@field a: f32 sharedd",
    "//@field a: f32\n//@field a: u32",
    "//@field 1a: f32",
  ] {
    assert!(RuleSchema::parse(bad).is_err(), "{bad}");
  }
}

#[test]
fn random_init_is_parsed_in_any_order_and_only_for_f32() {
  for line in [
    "//@field phase: f32 shared init=random",
    "//@field phase: f32 init=random shared",
  ] {
    let schema = RuleSchema::parse(line).unwrap();
    assert_eq!(schema.fields[0].init, FieldInit::Random, "{line}");
    assert!(schema.fields[0].shared, "{line}");
  }
  let private = RuleSchema::parse("//@field phase: f32 init=random").unwrap();
  assert_eq!(
    (private.fields[0].init, private.fields[0].shared),
    (FieldInit::Random, false)
  );
  for bad in [
    "//@field n: u32 init=random",
    "//@field v: vec2f init=random",
    "//@field a: f32 init=zero",
    "//@field a: f32 init=random init=random",
    "//@field a: f32 shared shared",
  ] {
    assert!(RuleSchema::parse(bad).is_err(), "{bad}");
  }
}

#[test]
fn field_offsets_follow_wgsl_layout() {
  let schema =
    RuleSchema::parse("//@field a: f32\n//@field b: vec2f\n//@field c: f32 shared").unwrap();
  assert_eq!(schema.field_offsets().collect::<Vec<_>>(), [0, 8, 16]);
  assert_eq!(schema.model_stride(), 24);
}

#[test]
fn hue_names_an_f32_field() {
  let schema = RuleSchema::parse(
    "//@field n: u32\n//@field b: vec2f\n//@field phase: f32 shared init=random\n//@hue phase",
  )
  .unwrap();
  assert_eq!(schema.hue.as_deref(), Some("phase"));
  // u32 (0..4), vec2f (8..16), phase (16..20): słowo 4.
  assert_eq!(schema.hue_word(), Some(4));
  assert_eq!(
    RuleSchema::parse("//@field a: f32").unwrap().hue_word(),
    None
  );
  for bad in [
    "//@hue phase",
    "//@field n: u32\n//@hue n",
    "//@field a: f32\n//@field b: f32\n//@hue a\n//@hue b",
  ] {
    assert!(RuleSchema::parse(bad).is_err(), "{bad}");
  }
}
