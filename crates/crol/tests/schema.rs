//! Schemas (`SPEC.md` 10.9, 10.10) and the derives.

#![allow(missing_docs)]

use crol::schema::{self, FieldDefault, SchemaFile, TypeDef, TypeExpr, VariantShape};
use crol_derive::{Schema, VariantName};
use serde_derive::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
#[serde(default)]
#[crol(defaults)]
/// How much a service may use.
pub struct Limits {
    pub cpu: f64,
    pub memory_mb: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cpu: 1.0,
            memory_mb: 512,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Schema)]
#[crol(defaults)]
/// A service that runs one container image.
pub struct Service {
    /// Number of copies to run.
    pub replicas: u32,
    #[crol(refers(Service, Volume))]
    pub depends_on: Vec<crol::Id>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub limits: Limits,
    #[serde(rename = "url")]
    pub endpoint: Option<String>,
    #[serde(skip)]
    pub cache: u8,
}

#[derive(Debug, Deserialize, Serialize, Schema)]
pub struct Volume {
    pub size_gb: u32,
}

#[derive(Debug, Deserialize, Serialize, Schema)]
/// Everything the data can define.
pub enum Definition {
    Service(Service),
    Volume(Volume),
}

#[derive(Debug, Deserialize, Serialize, Schema)]
pub struct Pair<A, B>(A, B);

#[derive(Debug, Deserialize, Serialize, Schema)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum Shape {
    Circle { radius: f64 },
    BigBox,
}

#[derive(Debug, Deserialize, Schema)]
pub struct Renamed {
    #[serde(alias = "old", alias = "older")]
    pub new: u8,
}

#[test]
fn aliases_are_recorded() {
    let schema = schema::build::<Renamed>();
    let Some(TypeDef::Struct { fields, .. }) = schema.get("schema::Renamed") else {
        panic!()
    };
    assert_eq!(fields["new"].aliases, ["old", "older"]);
}

#[derive(Debug, Deserialize, Schema)]
pub struct Moved {
    #[serde(alias = "host")]
    pub address: String,
    pub port: u16,
}

#[derive(Debug, Deserialize, Schema)]
pub enum Moves {
    Moved(Moved),
}

#[test]
fn a_field_written_by_an_alias_is_complete() {
    let compose = |text: &str, with_schema: bool| {
        let mut composer = crol::CrolComposer::new()
            .load_layer(crol::CrolLayer::from_sources("base", [("a.crod", text)]));
        if with_schema {
            composer = composer.schema(schema::build::<Moves>());
        }
        composer.compose_data().unwrap()
    };
    let text = "+a: Moved { host: \"h\", port: 1 },";
    // With the schema, `host` writes `address`.
    let data = compose(text, true);
    let Moves::Moved(moved) = data.get::<Moves>("a").unwrap();
    assert_eq!(moved.address, "h");
    assert!(crol::check(&data, &schema::build::<Moves>(), None, &Default::default()).is_empty());
    // Without it, the deserializer cannot tell `host` is `address`.
    let error = compose(text, false).get::<Moves>("a").unwrap_err();
    assert!(
        error.message().contains("missing the field `address`"),
        "{error}"
    );
    // A field written by no name is still missing.
    let data = compose("+a: Moved { port: 1 },", true);
    let error = data.get::<Moves>("a").unwrap_err();
    assert!(
        error.message().contains("missing the field `address`"),
        "{error}"
    );
    let checked = crol::check(&data, &schema::build::<Moves>(), None, &Default::default());
    assert_eq!(checked.len(), 1, "{checked:?}");
}

#[derive(Debug, Clone, PartialEq, Eq, VariantName)]
enum Env {
    Dev,
    ProdEu,
    #[crol(rename = "qa")]
    Testing,
}

#[test]
fn the_schema_describes_the_types() {
    let schema = schema::build::<Definition>();
    assert_eq!(schema.root, "schema::Definition");
    let Some(TypeDef::Struct {
        fields,
        doc,
        default,
        ..
    }) = schema.get("schema::Service")
    else {
        panic!("{:?}", schema.types.keys().collect::<Vec<_>>())
    };
    assert_eq!(doc, "A service that runs one container image.");
    assert!(default.is_none(), "Service has no #[serde(default)]");
    assert_eq!(fields["replicas"].doc, "Number of copies to run.");
    assert_eq!(fields["replicas"].default, FieldDefault::Required);
    assert_eq!(
        fields["depends_on"].ty,
        TypeExpr::List(Box::new(TypeExpr::Id(vec![
            "schema::Service".into(),
            "schema::Volume".into()
        ])))
    );
    assert!(!fields.contains_key("cache"));
    assert!(matches!(&fields["tags"].default, FieldDefault::Value(v) if v.to_text() == "[]"));
    assert!(
        matches!(&fields["limits"].default, FieldDefault::Value(v) if v.to_text() == "Limits {cpu: 1.0, memory_mb: 512}")
    );
    assert!(matches!(&fields["url"].default, FieldDefault::Value(v) if v.to_text() == "None"));

    let Some(TypeDef::Struct {
        default: Some(default),
        ..
    }) = schema.get("schema::Limits")
    else {
        panic!()
    };
    assert_eq!(default.to_text(), "Limits {cpu: 1.0, memory_mb: 512}");
}

#[test]
fn generics_renames_and_tags() {
    let schema = schema::build::<Pair<u32, Shape>>();
    assert_eq!(schema.root, "schema::Pair<U32, schema::Shape>");
    let Some(TypeDef::Enum { variants, repr, .. }) = schema.get("schema::Shape") else {
        panic!()
    };
    assert_eq!(variants.keys().collect::<Vec<_>>(), ["circle", "big-box"]);
    assert_eq!(*repr, schema::Repr::Internal { tag: "kind".into() });
}

#[test]
fn variant_names() {
    use crol::VariantName as _;
    assert_eq!(Env::ProdEu.name(), "prod_eu");
    assert_eq!(Env::Testing.name(), "qa");
    assert_eq!(Env::from_name("dev"), Some(Env::Dev));
    assert_eq!(Env::from_name("testing"), None);
}

#[test]
fn schema_files_read_back() {
    let schema = schema::build::<Definition>();
    let text = schema.to_text().unwrap();
    expect_test::expect_file!["schema.expected.crol"].assert_eq(&text);
    let read = SchemaFile::from_text(&text).unwrap();
    assert_eq!(read, schema);
}

#[test]
fn check_file_writes_then_compares() {
    let path = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("schema/check.crol");
    let _ = std::fs::remove_file(&path);
    schema::check_file::<Definition>(&path).unwrap();
    schema::check_file::<Definition>(&path).unwrap();
    std::fs::write(&path, "stale").unwrap();
    let error = schema::check_file::<Definition>(&path).unwrap_err();
    assert!(
        error.to_string().contains("CROL_UPDATE_SCHEMA=1"),
        "{error}"
    );
}

/// Data with one error: `crol::check` and deserializing report it with the
/// same message and span (`SPEC.md` 10.9).
#[test]
fn check_agrees_with_the_deserializer() {
    use std::collections::BTreeMap;

    let cases = [
        r#"+web: Service { replicas: -1, depends_on: [], url: None, .. },"#,
        r#"+web: Service { replicas: 1, depends_on: [], url: None, extra: 1, .. },"#,
        r#"+web: Service { replicas: 1, depends_on: [], url: None },"#,
        r#"+web: Limits { cpu: 1.0, .. },"#,
        r#"+web: Service { replicas: 1, depends_on: ["db"], url: None, .. },"#,
        r#"+web: Service { replicas: 1, depends_on: [], url: 3, .. },"#,
        r#"+data: Volume { size_gb: "big" },"#,
        r#"+data: Unknown { size_gb: 1 },"#,
    ];
    let schema = schema::build::<Definition>();
    for case in cases {
        let data = crol::CrolComposer::new()
            .load_layer(crol::CrolLayer::from_sources("base", [("a.crod", case)]))
            .compose_data()
            .unwrap();
        let checked = crol::check(&data, &schema, None, &Default::default());
        let deserialized = data
            .deserialize_root::<BTreeMap<String, Definition>>(None)
            .unwrap_err();
        assert_eq!(checked.len(), 1, "{case}: {checked:?}");
        assert_eq!(checked[0].message, deserialized.message(), "{case}");
        assert_eq!(Some(checked[0].span), deserialized.span(), "{case}");
    }
}

#[test]
fn check_validates_ids() {
    let schema = schema::build::<Definition>();
    let data = crol::CrolComposer::new()
        .load_layer(crol::CrolLayer::from_sources(
            "base",
            [(
                "a.crod",
                r#"
                +web: Service { replicas: 1, depends_on: [@db, @nothing, @api], url: None, .. },
                +db: Volume { size_gb: 1 },
                +api: Service { replicas: 1, depends_on: [], url: None, .. },
                "#,
            )],
        ))
        .compose_data()
        .unwrap();
    let messages: Vec<String> = crol::check(&data, &schema, None, &Default::default())
        .into_iter()
        .map(|d| d.message)
        .collect();
    assert_eq!(messages, ["the id `@nothing` names no root key"]);

    let data = crol::CrolComposer::new()
        .load_layer(crol::CrolLayer::from_sources(
            "base",
            [(
                "a.crod",
                "+web: Service { replicas: 1, depends_on: [@n], url: None, .. },\n+n: 5,",
            )],
        ))
        .compose_data()
        .unwrap();
    let messages: Vec<String> = crol::check(&data, &schema, None, &Default::default())
        .into_iter()
        .map(|d| d.message)
        .collect();
    assert_eq!(
        messages,
        [
            "the id `@n` names a value without a type name, but it may only name `Service` or `Volume`",
            "expected a `Definition` variant, found 5",
        ]
    );
}

/// A context is checked by what differs from the base, but an id in a value
/// that does not differ names a root key of that context all the same.
#[test]
fn check_validates_ids_in_the_context_of_an_unchanged_value() {
    let schema = schema::build::<Definition>();
    let data = crol::CrolComposer::new()
        .load_layer(crol::CrolLayer::from_sources(
            "base",
            [(
                "a.crod",
                r#"
                +web: Service { replicas: 1, depends_on: [@db], url: None, .. },
                +db: Volume { size_gb: 1 },
                +other: Service { replicas: 1, depends_on: [], url: None, .. },
                <cloud> { -db }
                <wrong> { web.replicas: "many" }
                "#,
            )],
        ))
        .compose_data()
        .unwrap();
    let mut messages: Vec<String> = crol::check(&data, &schema, None, &Default::default())
        .into_iter()
        .map(|d| d.message)
        .collect();
    messages.sort();
    assert_eq!(
        messages,
        [
            "in {cloud}, {cloud, wrong}: the id `@db` names no root key",
            "in {wrong}, {cloud, wrong}: expected u32, found \"many\"",
        ]
    );
}

/// `&default` reads the Rust defaults from the schema (`SPEC.md` 6.1.3).
#[test]
fn default_references() {
    let source = r#"
        +web: Service {
            // `Service` has no struct-level default, so this is missing.
            ..(&default ?? {}),
            replicas: 2,
            depends_on: [],
            url: None,
            limits: Limits { ..&default, cpu: 2.0 },
            ..
        },
        +big: Service {
            replicas: 1,
            depends_on: [],
            url: None,
            limits: &default ~ { cpu: 4.0 },
            tags: &default + ["big"],
        },
        +nested: Service {
            replicas: 1,
            depends_on: [],
            url: None,
            limits: { cpu: &default * 2, memory_mb: &default },
            ..
        },
        +fallback: Service { replicas: &default ?? 3, depends_on: [], url: None, .. },
    "#;
    let data = crol::CrolComposer::new()
        .schema(schema::build::<Definition>())
        .load_layer(crol::CrolLayer::from_sources("base", [("a.crod", source)]))
        .compose_data()
        .unwrap();
    let web: Service = data.get("web").unwrap();
    assert_eq!(
        web.limits,
        Limits {
            cpu: 2.0,
            memory_mb: 512
        }
    );
    let big: Service = data.get("big").unwrap();
    assert_eq!((big.limits.cpu, big.limits.memory_mb), (4.0, 512));
    assert_eq!(big.tags, ["big"]);
    let nested: Service = data.get("nested").unwrap();
    assert_eq!((nested.limits.cpu, nested.limits.memory_mb), (2.0, 512));
    // `replicas` has no default, so `&default` is missing and `|` falls back.
    let fallback: Service = data.get("fallback").unwrap();
    assert_eq!(fallback.replicas, 3);

    // Without a schema, `&default` is an error.
    let error = crol::CrolComposer::new()
        .load_layer(crol::CrolLayer::from_sources(
            "base",
            [("a.crod", "+x: { a: &default },")],
        ))
        .compose_data()
        .unwrap_err();
    assert!(error.to_string().contains("no schema is given"), "{error}");
}

#[test]
fn defaults_are_filled_in_as_serde_fills_them() {
    let data = crol::CrolComposer::new()
        .load_layer(crol::CrolLayer::from_sources(
            "base",
            [(
                "a.crod",
                "+web: Service { replicas: 2, depends_on: [], url: None, limits: { cpu: 2.0, memory_mb: 1 }, .. },\n\
                 web: & ~ { -limits },\n\
                 +db: Volume { size_gb: 1 },",
            )],
        ))
        .compose_data()
        .unwrap();
    let mut sources = crol::Sources::new();
    let filled = crol::Span {
        file: sources.add("<default>", ""),
        range: Default::default(),
    };
    let schema = schema::build::<Definition>();
    let root = data.view().base.clone();
    let root = crol::fill_defaults(&root, &schema, None, filled);
    let text = crol_eval::print::to_document_noted(&root, &Default::default(), &|v| {
        (v.span == filled).then(|| "default".to_owned())
    });
    assert_eq!(
        text,
        "web: Service {\n    replicas: 2,\n    depends_on: [],\n    url: None,\n    \
         tags: [], // default\n    limits: Limits { cpu: 1.0, memory_mb: 512 }, // default\n}\n\
         db: Volume { size_gb: 1 }\n"
    );
}

/// Fields left out take their defaults without `..`.
#[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
#[crol(explicit_defaults = false, defaults)]
pub struct Relaxed {
    pub name: String,
    #[serde(default)]
    pub port: u16,
    pub note: Option<String>,
}

/// Fields left out take their defaults only with `..`, whatever
/// `require_complete` says.
#[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
#[crol(explicit_defaults)]
pub struct Strict {
    pub name: String,
    #[serde(default)]
    pub port: u16,
}

/// Neither: `require_complete` says.
#[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
pub struct Plain {
    pub name: String,
    #[serde(default)]
    pub port: u16,
}

/// Every field has a default, from the struct's.
#[derive(Debug, Default, PartialEq, Deserialize, Serialize, Schema)]
#[serde(default)]
#[crol(explicit_defaults = false)]
pub struct AllDefault {
    pub cpu: u32,
    pub label: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
#[crol(explicit_defaults = false)]
pub enum Task {
    Run {
        #[serde(default)]
        retries: u32,
    },
    #[crol(explicit_defaults)]
    Stop {
        #[serde(default)]
        force: bool,
    },
    Wait(u32),
}

#[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
pub enum Model {
    Relaxed(Relaxed),
    Strict(Strict),
    Plain(Plain),
    AllDefault(AllDefault),
    Task(Task),
}

/// Composes `text`, with `require_complete` as given, with the schema or
/// without, as a `.crod` layer.
fn model_data(text: &str, require_complete: bool, with_schema: bool) -> crol::CrolData {
    let mut composer = crol::CrolComposer::with_cfg(crol::CrolConfig {
        require_complete,
        ..Default::default()
    })
    .load_layer(crol::CrolLayer::from_sources("base", [("a.crod", text)]));
    if with_schema {
        composer = composer.schema(schema::build::<Model>());
    }
    composer.compose_data().unwrap()
}

/// What deserializing the key `a` says, and what the check says.
fn both(text: &str, require_complete: bool) -> (Option<String>, Option<String>) {
    let data = model_data(text, require_complete, true);
    let mut options = crol::CheckOptions::default();
    options.require_complete = require_complete;
    let found = crol::check(&data, &schema::build::<Model>(), None, &options);
    assert!(found.len() < 2, "{found:?}");
    (
        data.get::<Model>("a").err().map(|e| e.message().to_owned()),
        found.first().map(|d| d.message.clone()),
    )
}

#[track_caller]
fn agree_ok(text: &str, require_complete: bool) {
    assert_eq!(both(text, require_complete), (None, None), "{text}");
}

#[track_caller]
fn agree_error(text: &str, require_complete: bool, message: &str) {
    let (deserialized, checked) = both(text, require_complete);
    let deserialized = deserialized.unwrap_or_else(|| panic!("{text}: no error"));
    assert_eq!(Some(&deserialized), checked.as_ref(), "{text}");
    assert!(deserialized.contains(message), "{deserialized}");
}

#[test]
fn explicit_defaults_are_recorded_in_the_schema() {
    let schema = schema::build::<Model>();
    let setting = |path: &str| match schema.get(path) {
        Some(TypeDef::Struct {
            explicit_defaults, ..
        }) => *explicit_defaults,
        other => panic!("{other:?}"),
    };
    assert_eq!(setting("schema::Relaxed"), Some(false));
    assert_eq!(setting("schema::Strict"), Some(true));
    assert_eq!(setting("schema::Plain"), None);
    let Some(TypeDef::Enum { variants, .. }) = schema.get("schema::Task") else {
        panic!()
    };
    // The enum's setting is its struct variants', unless they have their own.
    assert_eq!(variants["Run"].explicit_defaults, Some(false));
    assert_eq!(variants["Stop"].explicit_defaults, Some(true));
    assert_eq!(variants["Wait"].explicit_defaults, None);

    let text = schema.to_text().unwrap();
    assert!(text.contains("explicit_defaults: Some(false)"), "{text}");
    assert_eq!(SchemaFile::from_text(&text).unwrap(), schema);
    // A schema without the attribute does not change.
    let text = schema::build::<Plain>().to_text().unwrap();
    assert!(!text.contains("explicit_defaults"), "{text}");
}

#[test]
fn a_type_can_take_its_defaults_without_the_marker() {
    let text = "+a: Relaxed { name: \"x\" },";
    agree_ok(text, true);
    assert_eq!(
        model_data(text, true, true).get::<Model>("a").unwrap(),
        Model::Relaxed(Relaxed {
            name: "x".into(),
            port: 0,
            note: None,
        })
    );
    // `..` is allowed, and changes nothing.
    agree_ok("+a: Relaxed { name: \"x\", .. },", true);
    agree_ok("+a: Relaxed { name: \"x\", port: 1, note: None },", true);
    // A field without a default is still an error, as with `..`.
    agree_error("+a: Relaxed { port: 1 },", true, "missing field `name`");
    agree_error("+a: Relaxed { port: 1, .. },", true, "missing field `name`");
    // Other types are as they were.
    agree_error(
        "+a: Plain { name: \"x\" },",
        true,
        "`Plain` is missing the field `port`; write it, or end the block with `..`",
    );
    agree_ok("+a: Plain { name: \"x\", .. },", true);
}

#[test]
fn the_setting_applies_to_struct_variants() {
    agree_ok("+a: Task(Run { }),", true);
    agree_error(
        "+a: Task(Stop { }),",
        true,
        "`Stop` is missing the field `force`",
    );
    agree_ok("+a: Task(Stop { .. }),", true);
    agree_error(
        "+a: Task(Stop { }),",
        false,
        "`Stop` is missing the field `force`",
    );
}

#[test]
fn the_setting_comes_before_require_complete() {
    agree_error(
        "+a: Strict { name: \"x\" },",
        false,
        "`Strict` is missing the field `port`",
    );
    agree_ok("+a: Strict { name: \"x\", .. },", false);
    agree_ok("+a: Relaxed { name: \"x\" },", false);
    // Without a setting, the option says.
    agree_ok("+a: Plain { name: \"x\" },", false);
    agree_error("+a: Plain { port: 1 },", false, "missing field `name`");
}

#[test]
fn the_deserializer_needs_the_schema_for_the_setting() {
    // Serde does not tell it, so without a schema the option says: the
    // strict side by default, which fails rather than load other values.
    let text = "+a: Relaxed { name: \"x\" },";
    let error = model_data(text, true, false).get::<Model>("a").unwrap_err();
    assert!(
        error
            .message()
            .contains("`Relaxed` is missing the fields `port`, `note`"),
        "{error}"
    );
    let text = "+a: Strict { name: \"x\" },";
    assert!(model_data(text, false, false).get::<Model>("a").is_ok());

    // Value mode: `from_str` has no schema, `from_str_with_schema` has one.
    let text = "Relaxed { name: \"x\" }";
    let error = crol::from_str::<Relaxed>(text).unwrap_err();
    assert!(error.message().contains("is missing the fields"), "{error}");
    let schema = schema::build::<Relaxed>();
    assert_eq!(
        crol::from_str_with_schema::<Relaxed>(text, &schema).unwrap(),
        Relaxed {
            name: "x".into(),
            port: 0,
            note: None,
        }
    );
    let error = crol::from_str_with_schema::<Relaxed>("Relaxed { port: 1 }", &schema).unwrap_err();
    assert!(error.message().contains("missing field `name`"), "{error}");
    // The value-mode check says the same.
    let value = crol_eval_value(text);
    let checked = crol::check_value(&value, &schema, None, &Default::default());
    assert!(checked.is_empty(), "{checked:?}");
}

fn crol_eval_value(text: &str) -> crol::Value {
    let mut sources = crol::Sources::new();
    let file = sources.add("<string>", text);
    crol_eval::evaluate_value(&sources, file).value.unwrap()
}

#[test]
fn fields_of_a_struct_with_serde_default_have_a_default() {
    let schema = schema::build::<Model>();
    let Some(TypeDef::Struct { fields, .. }) = schema.get("schema::AllDefault") else {
        panic!()
    };
    assert_eq!(fields["cpu"].default, FieldDefault::Unrecorded);
    assert_eq!(fields["label"].default, FieldDefault::Unrecorded);
    agree_ok("+a: AllDefault { },", true);
    agree_ok("+a: AllDefault { .. },", true);
    // The check used to take them for required, and differ from serde.
    let data = crol::CrolComposer::new()
        .load_layer(crol::CrolLayer::from_sources(
            "base",
            [("a.crod", "+a: Limits { .. },")],
        ))
        .compose_data()
        .unwrap();
    assert_eq!(
        data.get::<Limits>("a").unwrap(),
        Limits {
            cpu: 1.0,
            memory_mb: 512,
        }
    );
    let schema = schema::build::<indexmap::IndexMap<String, Limits>>();
    let checked = crol::check(&data, &schema, None, &Default::default());
    assert!(checked.is_empty(), "{checked:?}");
}

#[test]
fn defaults_left_out_without_the_marker_are_filled_in() {
    let data = model_data(
        "+a: Relaxed { name: \"x\" },\n+b: Plain { name: \"x\", port: 1 },",
        true,
        true,
    );
    let mut sources = crol::Sources::new();
    let filled = crol::Span {
        file: sources.add("<default>", ""),
        range: Default::default(),
    };
    let root = crol::fill_defaults(data.view().base, &schema::build::<Model>(), None, filled);
    let text = crol_eval::print::to_document_noted(&root, &Default::default(), &|v| {
        (v.span == filled).then(|| "default".to_owned())
    });
    assert_eq!(
        text,
        "a: Relaxed {\n    name: \"x\",\n    port: 0, // default\n    note: None, // default\n}\n\
         b: Plain { name: \"x\", port: 1 }\n"
    );
}

#[test]
fn the_setting_does_not_change_the_fingerprint() {
    let text = "+a: Relaxed { name: \"x\" },";
    assert_eq!(
        model_data(text, true, true).fingerprint(),
        model_data(text, true, false).fingerprint()
    );
}

#[test]
fn the_value_mode_check_follows_the_setting() {
    let check = |text: &str, schema: &SchemaFile| {
        crol::check_value(&crol_eval_value(text), schema, None, &Default::default())
    };
    let strict = schema::build::<Strict>();
    let found = check("Strict { name: \"x\" }", &strict);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("missing the field `port`"));
    assert!(check("Strict { name: \"x\", .. }", &strict).is_empty());
    let relaxed = schema::build::<Relaxed>();
    let found = check("Relaxed { port: 1 }", &relaxed);
    assert_eq!(found[0].message, "missing field `name`");
}

/// The root of data, deserialized as a struct: its fields are root keys.
#[derive(Debug, PartialEq, Deserialize, Schema)]
#[crol(explicit_defaults = false)]
pub struct RelaxedRoot {
    pub name: String,
    #[serde(default)]
    pub port: u16,
}

#[derive(Debug, PartialEq, Deserialize, Schema)]
#[crol(explicit_defaults)]
pub struct StrictRoot {
    pub name: String,
    #[serde(default)]
    pub port: u16,
}

#[test]
fn the_root_of_data_writes_the_marker_as_a_block_does() {
    let composer = |text: &str| {
        crol::CrolComposer::new()
            .load_layer(crol::CrolLayer::from_sources("base", [("a.crod", text)]))
    };
    let root = composer("+name: \"x\",\n..,")
        .schema(schema::build::<StrictRoot>())
        .compose::<StrictRoot>()
        .unwrap();
    assert_eq!(root.port, 0);
    let error = composer("+name: \"x\",")
        .schema(schema::build::<StrictRoot>())
        .compose::<StrictRoot>()
        .unwrap_err();
    assert!(
        error.message().contains("missing the field `port`"),
        "{error}"
    );
    let root = composer("+name: \"x\",\n+port: 1,")
        .schema(schema::build::<StrictRoot>())
        .compose::<StrictRoot>()
        .unwrap();
    assert_eq!(root.port, 1);
    let root = composer("+name: \"x\",")
        .schema(schema::build::<RelaxedRoot>())
        .compose::<RelaxedRoot>()
        .unwrap();
    assert_eq!(root.port, 0);
}

#[test]
fn the_marker_may_come_from_any_layer_or_spread() {
    let check = |layers: &[&str]| {
        let mut composer = crol::CrolComposer::new();
        for (i, text) in layers.iter().enumerate() {
            composer = composer.load_layer(crol::CrolLayer::from_sources(
                format!("l{i}"),
                [("a.crod", *text)],
            ));
        }
        let data = composer
            .schema(schema::build::<Model>())
            .compose_data()
            .unwrap();
        let found = crol::check(&data, &schema::build::<Model>(), None, &Default::default());
        assert_eq!(
            found.is_empty(),
            data.get::<Model>("a").is_ok(),
            "{found:?}"
        );
        found.is_empty()
    };
    let bare = "+a: Strict { name: \"x\" },";
    assert!(!check(&[bare]));
    // A later patch, or an earlier definition the patch keeps.
    assert!(check(&[bare, "a: & ~ { .. },"]));
    assert!(check(&[
        "+a: Strict { name: \"x\", .. },",
        "a: & ~ { name: \"y\" },"
    ]));
    // A spread brings it along.
    assert!(check(&["t := { .. },\n+a: Strict { ..&t, name: \"x\" },"]));
    // Replacing the whole value starts again.
    assert!(!check(&[
        "+a: Strict { name: \"x\", .. },",
        "a: Strict { name: \"y\" },"
    ]));
}

#[test]
fn written_values_pass_their_own_check() {
    #[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
    #[crol(explicit_defaults)]
    struct Skips {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    }
    #[derive(Debug, PartialEq, Deserialize, Serialize, Schema)]
    #[crol(explicit_defaults)]
    struct SkipsAlways {
        name: String,
        #[serde(default, skip_serializing)]
        note: Option<String>,
    }
    let check = |text: &str, schema: &SchemaFile| {
        crol::check_value(&crol_eval_value(text), schema, None, &Default::default())
    };

    // Every field written, or `..` for the ones left out.
    let value = Strict {
        name: "x".into(),
        port: 1,
    };
    let text = crol::to_string(&value).unwrap();
    assert!(
        check(&text, &schema::build::<Strict>()).is_empty(),
        "{text}"
    );
    let value = Skips {
        name: "x".into(),
        note: None,
    };
    let text = crol::to_string(&value).unwrap();
    assert!(text.contains(".."), "{text}");
    let schema = schema::build::<Skips>();
    assert!(check(&text, &schema).is_empty(), "{text}");
    assert_eq!(
        crol::from_str_with_schema::<Skips>(&text, &schema).unwrap(),
        value
    );
    let value = Relaxed {
        name: "x".into(),
        port: 1,
        note: None,
    };
    let text = crol::to_string(&value).unwrap();
    assert!(
        check(&text, &schema::build::<Relaxed>()).is_empty(),
        "{text}"
    );

    // serde does not tell the serializer about `skip_serializing`.
    let value = SkipsAlways {
        name: "x".into(),
        note: None,
    };
    let text = crol::to_string(&value).unwrap();
    assert!(!text.contains(".."), "{text}");
    assert_eq!(
        check(&text, &schema::build::<SkipsAlways>()).len(),
        1,
        "{text}"
    );
}

/// A type of another crate, as far as `crol` knows: it has no `Schema`.
#[derive(Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Foreign(String);

#[derive(Debug, Deserialize, Serialize, Schema)]
pub struct Stamped {
    #[crol(schema = String)]
    pub at: Foreign,
    #[crol(schema = any)]
    pub anything: Foreign,
    pub ordered: indexmap::IndexMap<String, u8>,
}

#[test]
fn a_type_without_a_schema_is_described_by_the_field() {
    let schema = schema::build::<Stamped>();
    let mut found = schema.by_name("Stamped");
    let Some((_, TypeDef::Struct { fields, .. })) = found.next() else {
        panic!("no struct `Stamped`");
    };
    assert_eq!(fields["at"].ty, TypeExpr::String);
    assert_eq!(fields["anything"].ty, TypeExpr::Any);
    assert!(matches!(fields["ordered"].ty, TypeExpr::Map(..)));

    let check = |text: &str| {
        let value: crol::RawValue = crol::from_str(text).unwrap();
        crol::check_value(&value.0, &schema, None, &Default::default())
    };
    let good = "Stamped { at: \"2026\", anything: 1, ordered: { a: 1 } }";
    assert!(check(good).is_empty());
    let bad = "Stamped { at: 2026, anything: 1, ordered: { a: 1 } }";
    assert_eq!(check(bad).len(), 1);
}

/// The schema of schema files, and every definition in it, as (what, doc).
fn own_docs(schema: &SchemaFile) -> Vec<(String, String)> {
    let mut docs = Vec::new();
    let mut fields = |path: &str, fields: &indexmap::IndexMap<String, schema::Field>| {
        for (name, field) in fields {
            docs.push((format!("{path}.{name}"), field.doc.clone()));
        }
    };
    let mut variants = Vec::new();
    for (path, def) in &schema.types {
        match def {
            TypeDef::Struct { fields: found, .. } => fields(path, found),
            TypeDef::Enum {
                variants: found, ..
            } => {
                for (name, variant) in found {
                    let at = format!("{path}::{name}");
                    if let VariantShape::Struct(found) = &variant.shape {
                        fields(&at, found);
                    }
                    variants.push((at, variant.doc.clone()));
                }
            }
            _ => panic!("{path}"),
        }
        variants.push((path.clone(), def.doc().to_owned()));
    }
    docs.append(&mut variants);
    docs
}

#[test]
fn the_schema_of_schema_files_has_a_doc_at_every_level() {
    let schema = schema::build::<SchemaFile>();
    assert_eq!(schema.root, schema::SCHEMA_PATH);
    for path in [
        "crol::schema::Field",
        "crol::schema::FieldDefault",
        "crol::schema::Repr",
        "crol::schema::Schema",
        "crol::schema::TypeDef",
        "crol::schema::TypeExpr",
        "crol::schema::VariantDef",
        "crol::schema::VariantShape",
    ] {
        assert!(schema.get(path).is_some(), "{path}");
    }
    // What editors show is what the model says, in the comments of its code.
    let source = include_str!("../src/schema.rs");
    let comments: String = source
        .lines()
        .filter_map(|line| line.trim().strip_prefix("///"))
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ");
    for (what, doc) in own_docs(&schema) {
        assert!(!doc.is_empty(), "{what} has no doc");
        assert!(comments.contains(&doc), "{what}: {doc:?} is no doc comment");
    }
}

#[test]
fn schema_files_of_every_shape_pass_their_own_schema() {
    let own = schema::build::<SchemaFile>();
    let check = |text: &str| {
        let value: crol::RawValue = crol::from_str(text).unwrap();
        let root = crol::value_type(&value.0, &own);
        assert_eq!(root.as_deref(), Some(schema::SCHEMA_PATH));
        let found = crol::check_value(&value.0, &own, root.as_deref(), &Default::default());
        assert!(found.is_empty(), "{found:?}\n{text}");
    };
    // Its own, the project file's, and that of a type of every shape.
    check(&own.to_text().unwrap());
    check(&schema::build::<crol::project::Project>().to_text().unwrap());
    let field = |ty| schema::Field::new(ty);
    let mut everything = schema::Field::new(TypeExpr::Tuple(vec![
        TypeExpr::Id(vec!["a".to_owned()]),
        TypeExpr::Array(Box::new(TypeExpr::U8), 3),
        TypeExpr::Set(Box::new(TypeExpr::Bytes)),
        TypeExpr::Map(Box::new(TypeExpr::I64), Box::new(TypeExpr::Any)),
        TypeExpr::Option(Box::new(TypeExpr::Named("a".to_owned()))),
    ]));
    everything.doc = "Doc.".to_owned();
    everything.aliases = vec!["other".to_owned()];
    everything.default = schema::FieldDefault::Unrecorded;
    everything.flatten = true;
    everything.refers = vec!["a".to_owned()];
    let source = ("a.rs".to_owned(), 1);
    let plain = |shape| schema::VariantDef {
        shape,
        doc: String::new(),
        aliases: Vec::new(),
        explicit_defaults: Some(true),
        scope: true,
    };
    let types = [
        TypeDef::Struct {
            name: "S".to_owned(),
            doc: "Doc.".to_owned(),
            source: source.clone(),
            fields: [("x".to_owned(), everything.clone())].into_iter().collect(),
            deny_unknown_fields: true,
            default: crol::schema::default_value(&1),
            explicit_defaults: Some(false),
            scope: true,
        },
        TypeDef::TupleStruct {
            name: "T".to_owned(),
            doc: String::new(),
            source: source.clone(),
            fields: vec![TypeExpr::Bool, TypeExpr::Char],
        },
        TypeDef::Newtype {
            name: "N".to_owned(),
            doc: String::new(),
            source: source.clone(),
            inner: TypeExpr::F64,
            constraint: None,
            scope: true,
        },
        TypeDef::Transparent {
            name: "W".to_owned(),
            doc: String::new(),
            source: source.clone(),
            inner: TypeExpr::Unit,
            constraint: None,
            scope: true,
        },
        TypeDef::UnitStruct {
            name: "U".to_owned(),
            doc: String::new(),
            source: source.clone(),
        },
        TypeDef::Enum {
            name: "E".to_owned(),
            doc: String::new(),
            source: source.clone(),
            repr: schema::Repr::Internal {
                tag: "t".to_owned(),
            },
            variants: [
                ("A".to_owned(), plain(VariantShape::Unit)),
                ("B".to_owned(), plain(VariantShape::Newtype(TypeExpr::I8))),
                (
                    "C".to_owned(),
                    plain(VariantShape::Tuple(vec![TypeExpr::U8, TypeExpr::U16])),
                ),
                (
                    "D".to_owned(),
                    plain(VariantShape::Struct(
                        [("y".to_owned(), field(TypeExpr::Any))]
                            .into_iter()
                            .collect(),
                    )),
                ),
            ]
            .into_iter()
            .collect(),
        },
        TypeDef::Enum {
            name: "F".to_owned(),
            doc: String::new(),
            source: source.clone(),
            repr: schema::Repr::Adjacent {
                tag: "t".to_owned(),
                content: "c".to_owned(),
            },
            variants: Default::default(),
        },
        TypeDef::Enum {
            name: "G".to_owned(),
            doc: String::new(),
            source,
            repr: schema::Repr::Untagged,
            variants: Default::default(),
        },
    ];
    let schema = SchemaFile {
        format: schema::FORMAT,
        root: "a".to_owned(),
        types: types
            .into_iter()
            .map(|def| (def.name().to_owned(), def))
            .collect(),
        constraints: Default::default(),
        constants: Default::default(),
        loaded_with_schema: true,
    };
    check(&schema.to_text().unwrap());
    assert_eq!(
        SchemaFile::from_text(&schema.to_text().unwrap()).unwrap(),
        schema
    );
}

#[test]
fn schema_files_say_so_themselves() {
    let own = schema::build::<SchemaFile>();
    assert!(schema::is_schema_file(&own.to_text().unwrap()));
    assert!(schema::is_schema_file("#![schema(\"crate:crol\")]\n\n1\n"));
    let version = env!("CARGO_PKG_VERSION");
    let exact = format!("#![schema(\"crate:crol@{version}\")]\n\n1\n");
    assert!(schema::is_schema_file(&exact));
    for text in [
        "Schema { format: 1, root: \"a\", types: {} }\n",
        "#![schema(crol::schema)]\n\n1\n",
        "#![schema(\"crate:crol-eval\")]\n\n1\n",
        "#![schema(\"crate:crol@999\")]\n\n1\n",
        "#![schema(\"https://example.com/crate:crol.crol\")]\n\n1\n",
    ] {
        assert!(!schema::is_schema_file(text), "{text}");
    }
}

#[test]
fn scope_types_are_recorded() {
    #[allow(dead_code)]
    #[derive(Deserialize, Schema)]
    #[crol(scope)]
    struct Screen {
        layout: crol::Id,
    }
    #[allow(dead_code)]
    #[derive(Deserialize, Schema)]
    enum Group {
        #[crol(scope)]
        Env {
            db: u8,
        },
        Plain {
            db: u8,
        },
    }
    #[allow(dead_code)]
    #[derive(Deserialize, Schema)]
    struct Root {
        screen: Screen,
        group: Group,
    }
    let schema = schema::build::<Root>();
    let scope_of = |path: &str| match schema.get(path) {
        Some(TypeDef::Struct { scope, .. }) => *scope,
        other => panic!("{path}: {other:?}"),
    };
    assert!(scope_of(&format!("{}::Screen", module_path!())));
    assert!(!scope_of(&format!("{}::Root", module_path!())));
    let Some(TypeDef::Enum { variants, .. }) = schema.get(&format!("{}::Group", module_path!()))
    else {
        panic!()
    };
    assert!(variants["Env"].scope);
    assert!(!variants["Plain"].scope);
    // It survives the schema file.
    let text = schema.to_text().unwrap();
    assert_eq!(SchemaFile::from_text(&text).unwrap(), schema);
}
