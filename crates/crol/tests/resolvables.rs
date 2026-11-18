//! `crol::Resolvable` (`SPEC.md` 10.15): reading and writing values over a
//! few bounded parameters.

use std::collections::HashMap;

use crol::{CrolComposer, CrolLayer, Resolvable};
use crol_derive::Schema;
use serde_derive::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Schema)]
struct Unit {
    name: String,
    hit_points: u32,
    speed: f64,
    is_heavy: bool,
}

#[derive(Debug, Deserialize, Schema)]
struct Defs {
    units: HashMap<String, Resolvable<(u32, bool), Unit>>,
}

const ARTILLERY: &str = r#"
+units: {
    artillery: \level in 0..3, elite -> Unit {
        name: "Artillery",
        hit_points: 120 + &level * 30,
        speed: 1.0,
        is_heavy: ge!(&level, 1),
        name<(level >= 1)>: "Hvy Artillery",
        speed<elite & (level == 2)>: & * 1.5,
    },
},
"#;

fn layer(name: &str, text: &str) -> CrolLayer {
    CrolLayer::from_sources(name, [("a.crod", text)])
}

fn defs(layers: &[&str]) -> Result<Defs, crol::Error> {
    let mut composer = CrolComposer::new().schema(crol::schema::build::<Defs>());
    for (i, text) in layers.iter().enumerate() {
        composer = composer.load_layer(layer(&format!("l{i}"), text));
    }
    composer.compose()
}

#[test]
fn the_example_of_the_issue() {
    let defs = defs(&[ARTILLERY]).unwrap();
    let artillery = &defs.units["artillery"];
    let unit: &Unit = artillery.resolve((1, true)).unwrap();
    assert_eq!(unit.name, "Hvy Artillery");
    assert_eq!(unit.hit_points, 150);
    assert_eq!(artillery.resolve((2, true)).unwrap().speed, 1.5);
    assert_eq!(artillery.resolve((2, false)).unwrap().speed, 1.0);
    assert_eq!(artillery.resolve((0, false)).unwrap().name, "Artillery");
    assert!(artillery.resolve((3, false)).is_none());
    assert_eq!(artillery.len(), 6);
    let keys: Vec<(u32, bool)> = artillery.keys().copied().collect();
    assert_eq!(
        keys,
        [
            (0, false),
            (0, true),
            (1, false),
            (1, true),
            (2, false),
            (2, true)
        ]
    );
    // Identical alternatives are stored once.
    assert_eq!(artillery.values().len(), 4);
    assert_eq!(artillery.params().collect::<Vec<_>>(), ["level", "elite"]);
}

#[test]
fn errors_name_the_alternative() {
    let error = defs(&[
        ARTILLERY,
        "units.artillery.hit_points<(level == 2) & (elite == true)>: -1",
    ])
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("artillery (level = 2, elite = true)"),
        "{error}"
    );
}

#[test]
fn a_key_that_does_not_fit_is_an_error() {
    let error = defs(&[r#"
        +units: { a: \level in -1..1, elite -> Unit { name: "a", hit_points: 1, speed: 1.0, is_heavy: false } },
    "#])
    .unwrap_err()
    .to_string();
    assert!(error.contains("level"), "{error}");
}

#[test]
fn a_plain_value_is_an_error() {
    let error = defs(&[r#"
        +units: { a: Unit { name: "a", hit_points: 1, speed: 1.0, is_heavy: false } },
    "#])
    .unwrap_err()
    .to_string();
    assert!(error.contains("expected a resolvable"), "{error}");
}

#[test]
fn one_parameter_and_strings() {
    #[derive(Debug, PartialEq, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Civ {
        Empire,
        Rebels,
    }
    let names: Resolvable<Civ, String> =
        crol::from_str(r#"\civ in "empire" | "rebels" -> "for the " + &civ"#).unwrap();
    assert_eq!(names.resolve(Civ::Rebels).unwrap(), "for the rebels");
    let levels: Resolvable<u8, i64> = crol::from_str(r"\l in 1 | 5 | 10..12 -> &l * 2").unwrap();
    assert_eq!(levels.resolve(11), Some(&22));
    assert_eq!(levels.resolve(2), None);
}

#[test]
fn writing_reads_back() {
    let defs = defs(&[ARTILLERY]).unwrap();
    let artillery = &defs.units["artillery"];
    let text = crol::to_string(artillery).unwrap();
    let back: Resolvable<(u32, bool), Unit> = crol::from_str(&text).unwrap();
    assert_eq!(&back, artillery, "{text}");
}

#[test]
fn other_formats_see_a_map() {
    let levels: Resolvable<u8, i64> = crol::from_str(r"\l in 1 | 5 -> &l * 2").unwrap();
    let json = serde_json::to_string(&levels).unwrap();
    assert_eq!(json, r#"{"1":2,"5":10}"#);
    let back: Resolvable<u8, i64> = serde_json::from_str(&json).unwrap();
    assert_eq!(back.resolve(5), Some(&10));
    assert_eq!(back.params().count(), 0);
    let error = crol::to_string(&back).unwrap_err().to_string();
    assert!(error.contains("no parameter names"), "{error}");
}

#[test]
fn made_in_rust_needs_keys_that_fit() {
    let error = Resolvable::<(u32, bool), u32>::from_fn(
        [("level", vec![0, 1]), ("elite", vec![0, 1])],
        |&(l, e)| l * 10 + u32::from(e),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("level = 0, elite = 0"), "{error}");
}

#[test]
fn made_in_rust_with_booleans() {
    let made: Resolvable<(u32, bool), u32> = Resolvable::from_fn(
        [
            ("level", vec![crol::ParamValue::from(0), 1.into()]),
            ("elite", vec![false.into(), true.into()]),
        ],
        |&(l, e)| l * 10 + u32::from(e),
    )
    .unwrap();
    assert_eq!(made.resolve((1, true)), Some(&11));
    let text = crol::to_string(&made).unwrap();
    let back: Resolvable<(u32, bool), u32> = crol::from_str(&text).unwrap();
    assert_eq!(back, made, "{text}");
}

#[test]
fn the_schema_records_it() {
    let schema = crol::schema::build::<Defs>();
    let text = schema.to_text().unwrap();
    let text: String = text.split_whitespace().collect();
    assert!(
        text.contains("Resolvable(Tuple([U32,Bool]),Named(\"resolvables::Unit\"),)"),
        "{text}"
    );
}
