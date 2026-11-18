//! Resolvables (`SPEC.md` 6.8): values over a few bounded parameters, in
//! both modes, and over layers.

use crol_eval::{
    Constants, DataOptions, Evaluation, Layer, Sources, evaluate_data, evaluate_value_with,
    fingerprint, print,
};
use expect_test::{Expect, expect};

fn render(sources: &Sources, evaluation: &Evaluation) -> String {
    let mut out = String::new();
    if let Some(value) = &evaluation.value {
        out.push_str(&print::to_document(value, &Default::default()));
    }
    for diagnostic in &evaluation.diagnostics {
        let location = sources.location(diagnostic.span);
        out.push_str(&format!(
            "{:?} {}:{}: {}\n",
            diagnostic.severity, location.line_col.line, location.line_col.col, diagnostic.message
        ));
    }
    out
}

fn check_value(text: &str, expect: Expect) {
    let mut sources = Sources::new();
    let file = sources.add("test.crol", text);
    let evaluation = evaluate_value_with(&sources, file, &Constants::new());
    expect.assert_eq(&render(&sources, &evaluation));
    // What is printed evaluates back to the same value.
    if let Some(value) = &evaluation.value {
        let text = print::to_document(value, &Default::default());
        let mut again = Sources::new();
        let file = again.add("again.crol", text.as_str());
        let back = evaluate_value_with(&again, file, &Constants::new());
        assert!(
            back.diagnostics.is_empty(),
            "{text}\n{}",
            render(&again, &back)
        );
        assert_eq!(
            fingerprint::fingerprint_value(value),
            fingerprint::fingerprint_value(back.value.as_ref().unwrap()),
            "{text}"
        );
    }
}

fn check_data_with(layers: &[&str], options: &DataOptions, expect: Expect) {
    let mut sources = Sources::new();
    let layers: Vec<Layer> = layers
        .iter()
        .enumerate()
        .map(|(i, text)| Layer {
            name: format!("l{i}"),
            documents: vec![("a.crod".into(), sources.add(format!("l{i}/a.crod"), *text))],
        })
        .collect();
    let evaluation = evaluate_data(&sources, &layers, options);
    expect.assert_eq(&render(&sources, &evaluation));
    // What is printed evaluates back to the same data.
    if let Some(value) = &evaluation.value
        && evaluation.contexts.is_empty()
    {
        let text = print::to_document(value, &Default::default());
        let mut again = Sources::new();
        let file = again.add("again.crod", text.as_str());
        let layer = Layer {
            name: "again".into(),
            documents: vec![("again.crod".into(), file)],
        };
        let back = evaluate_data(&again, &[layer], options);
        assert!(
            back.diagnostics.is_empty(),
            "{text}\n{}",
            render(&again, &back)
        );
        let fingerprint = |e: &Evaluation| {
            fingerprint::fingerprint(e.value.as_ref().unwrap(), &e.contexts, &e.variants)
        };
        assert_eq!(fingerprint(&evaluation), fingerprint(&back), "{text}");
    }
}

fn check_data(layers: &[&str], expect: Expect) {
    check_data_with(layers, &DataOptions::default(), expect);
}

#[test]
fn a_later_layer_patches_every_alternative() {
    check_data(
        &[
            r"+u: \level in 0..3 -> { hp: 10 + &level, name: 'u' }",
            "u.armour: 3, u.hp<(level == 2)>: & * 10",
        ],
        expect![[r#"
            u: \level in 0..3 -> {
                hp: 10,
                name: 'u',
                armour: 3,
                ^hp<(level == 1)>: 11,
                ^hp<(level == 2)>: 120,
            }
        "#]],
    );
}

#[test]
fn a_later_header_widens_the_domain() {
    check_data(
        &[
            r"+u: \level in 0..3 -> { hp: 10 + &level * 10 }",
            r"u: \level in 0..4 -> & ~ { tier: &level }",
        ],
        expect![[r#"
            u: \level in 0..4 -> {
                hp: 10,
                tier: 0,
                ^hp<(level == 1)>: 20,
                ^tier<(level == 1)>: 1,
                ^hp<(level == 2)>: 30,
                ^tier<(level == 2)>: 2,
                ^hp<(level == 3)>: 40,
                ^tier<(level == 3)>: 3,
            }
        "#]],
    );
}

#[test]
fn a_later_header_removes_a_parameter() {
    check_data(
        &[
            r"+u: \level in 0..2, elite -> { hp: 10 + &level, fast: false, fast<elite>: true }",
            r"u: \level in 0..2 -> & ~ { tier: &level }",
        ],
        expect![[r#"
            u: \level in 0..2 -> {
                hp: 10,
                fast: false,
                tier: 0,
                ^hp<(level == 1)>: 11,
                ^tier<(level == 1)>: 1,
            }
            Warning 1:62: this entry applies in no alternative: no resolvable here has values of its parameters that make its condition hold
        "#]],
    );
}

#[test]
fn a_gone_parameter_is_an_error_where_it_is_read() {
    check_data(
        &[
            r"+u: \level in 0..2, elite -> { hp: 10, e: &elite }",
            r"u: \level in 0..2 -> & ~ { tier: &level }",
        ],
        expect![[r#"
            Error 1:43: &elite: this alternative gives no parameter `elite`; the last header of the resolvable decides its parameters
        "#]],
    );
}

#[test]
fn a_plain_value_replaces_a_resolvable() {
    check_data(
        &[r"+u: \level in 0..2 -> &level", "u: 5"],
        expect![[r#"
            u: 5
        "#]],
    );
}

#[test]
fn a_resolvable_over_a_plain_value() {
    check_data(
        &["+u: 1", r"u: \n in 0..3 -> & + &n"],
        expect![[r#"
            u: \n in 0..3 -> { v: 1, ^v<(n == 1)>: 2, ^v<(n == 2)>: 3 }.v
        "#]],
    );
}

#[test]
fn a_field_that_is_a_resolvable() {
    check_data(
        &[
            r#"+u: { name: "u", stats: \l in 0..2 -> { hp: 10 + &l } }"#,
            "u.stats.hp<(l == 1)>: 99, u.stats.mp: 1",
        ],
        expect![[r#"
            u: { name: "u", stats: \l in 0..2 -> { hp: 10, mp: 1, ^hp<(l == 1)>: 99 } }
        "#]],
    );
}

#[test]
fn reading_a_resolvable_lifts_what_reads_it() {
    check_data(
        &[r"
        +a: \l in 0..2 -> &l * 10,
        +b: &root.a + 1,
        +c: &root.a,
        +d: { v: &root.a, w: 2 },
        +e: \l in 0..2 -> &root.a + &l,
        "],
        expect![[r#"
            a: \l in 0..2 -> { v: 0, ^v<(l == 1)>: 10 }.v
            b: \l in 0..2 -> { v: 1, ^v<(l == 1)>: 11 }.v
            c: \l in 0..2 -> { v: 0, ^v<(l == 1)>: 10 }.v
            d: { v: \l in 0..2 -> { v: 0, ^v<(l == 1)>: 10 }.v, w: 2 }
            e: \l in 0..2 -> { v: 0, ^v<(l == 1)>: 11 }.v
        "#]],
    );
}

#[test]
fn two_resolvables_over_one_parameter() {
    check_data(
        &[r"
        +a: \l in 0..2 -> &l * 10,
        +f: \l in 0..2 -> &l + 1,
        +sum: &root.a + &root.f,
        "],
        expect![[r#"
            a: \l in 0..2 -> { v: 0, ^v<(l == 1)>: 10 }.v
            f: \l in 0..2 -> { v: 1, ^v<(l == 1)>: 2 }.v
            sum: \l in 0..2 -> { v: 1, ^v<(l == 1)>: 12 }.v
        "#]],
    );
}

#[test]
fn templates_are_resolvables_too() {
    check_data(
        &[r"
        t := \l in 0..2 -> { v: &l },
        +g: &t,
        +h: { ..&t, w: 1 },
        +i: &t ~ { w: 2 },
        "],
        expect![[r#"
            g: \l in 0..2 -> { v: 0, ^v<(l == 1)>: 1 }
            h: \l in 0..2 -> { v: 0, w: 1, ^v<(l == 1)>: 1 }
            i: \l in 0..2 -> { v: 0, w: 2, ^v<(l == 1)>: 1 }
        "#]],
    );
}

#[test]
fn strings_and_booleans() {
    check_data(
        &[r#"
        +k: \kind in "a" | "b", on -> { name: "k-" + &kind, on: &on },
        +k.extra<(kind != "a") & (on == true)>: 1,
        "#],
        expect![[r#"
            k: \kind in "a" | "b", on -> {
                name: "k-a",
                on: false,
                ^on<(kind == "a") & (on == true)>: true,
                ^name<(kind == "b") & (on == false)>: "k-b",
                ^name<(kind == "b") & (on == true)>: "k-b",
                ^on<(kind == "b") & (on == true)>: true,
                ^extra<(kind == "b") & (on == true)>: 1,
            }
        "#]],
    );
}

#[test]
fn conditions_read_constants() {
    let mut constants = Constants::new();
    constants.insert(
        "max",
        crol_eval::Value::new(crol_eval::ValueKind::Int(1), crol_eval::Span::detached()),
    );
    check_data_with(
        &[r"+u: \l in 0..3 -> { capped: false, capped<(l >= $max)>: true }"],
        &DataOptions::default().with_constants(constants),
        expect![[r#"
            u: \l in 0..3 -> {
                capped: false,
                ^capped<(l == 1)>: true,
                ^capped<(l == 2)>: true,
            }
        "#]],
    );
}

#[test]
fn with_variants() {
    check_data(
        &[
            r#"+u: \l in 0..2 -> { name: "u", name<civ_x & (l == 1)>: "X" }"#,
            "<civ_x> { u.civ: true }",
        ],
        expect![[r#"
            u: \l in 0..2 -> { name: "u" }
        "#]],
    );
}

#[test]
fn comparison_macros() {
    check_value(
        r#"
        a: eq!(1, 1), b: ne!(1, 2), c: lt!(1, 2.5), d: le!(2, 2),
        e: gt!("b", "a"), f: ge!('a', 'b'), g: eq!(true, false),
        h: eq!(1, "a"),
        "#,
        expect![[r#"
            Error 4:12: eq!: cannot compare an integer with a string
        "#]],
    );
}

#[test]
fn value_mode() {
    check_value(
        r"\level in 0..3 -> { hp: 10 + &level * 2 }",
        expect![[r#"
            \level in 0..3 -> { hp: 10, ^hp<(level == 1)>: 12, ^hp<(level == 2)>: 14 }
        "#]],
    );
    check_value(
        r"{ a: \x in 1 | 5 -> &x * 2, b: 1 }",
        expect![[r#"
            a: \x in 1 | 5 -> { v: 2, ^v<(x == 5)>: 10 }.v
            b: 1
        "#]],
    );
}

#[test]
fn conditions_where_the_location_is_not_fixed() {
    check_data(
        &[r#"
        t := \l in 0..3 -> { hp: 10, hp<(l >= 1)>: 20, hp<(l == 2)>: 30 },
        +a: &t,
        +b: [\k in "x" | "y" -> { n: 1, <(k == "y")> { n: 2, m: 3 } }],
        "#],
        expect![[r#"
            a: \l in 0..3 -> { hp: 10, ^hp<(l == 1)>: 20, ^hp<(l == 2)>: 30 }
            b: [\k in "x" | "y" -> { n: 1, ^n<(k == "y")>: 2, ^m<(k == "y")>: 3 }]
        "#]],
    );
}

#[test]
fn conditions_in_value_mode() {
    check_value(
        r"\level in 0..3, elite -> { hp: 10 + &level, fast: false, fast<elite & (level > 0)>: true }",
        expect![[r#"
            \level in 0..3, elite -> {
                hp: 10,
                fast: false,
                ^hp<(level == 1) & (elite == false)>: 11,
                ^hp<(level == 1) & (elite == true)>: 11,
                ^fast<(level == 1) & (elite == true)>: true,
                ^hp<(level == 2) & (elite == false)>: 12,
                ^hp<(level == 2) & (elite == true)>: 12,
                ^fast<(level == 2) & (elite == true)>: true,
            }
        "#]],
    );
}

#[test]
fn a_variant_where_the_location_is_not_fixed_is_still_an_error() {
    check_data(
        &[r"t := \l in 0..2 -> { a: 1, a<prod & (l == 1)>: 2 }, +x: &t"],
        expect![[r#"
            Error 1:28: a variant entry is only allowed in a block whose location is fixed: an entry's value, the right side of `~` there, or a field value in such a block
        "#]],
    );
}

#[test]
fn comparison_macros_compare() {
    check_value(
        r#"
        a: eq!(1, 1), b: ne!(1, 2), c: lt!(1, 2.5), d: le!(2, 2),
        e: gt!("b", "a"), f: ge!('a', 'b'), g: eq!(true, false),
        "#,
        expect![[r#"
            a: true
            b: true
            c: true
            d: true
            e: true
            f: false
            g: false
        "#]],
    );
}

#[test]
fn a_parameter_named_like_a_variant() {
    check_data(
        &[r"+c: \prod in 0..2 -> 1, +d<prod>: 1"],
        expect![[r#"
            Error 1:6: the parameter `prod` is named like a variant
        "#]],
    );
}

const COMPILED: &str = r#"
t := \k in "x" | "y" -> { n: 1, <(k == "y")> { n: 2 } },
+u: \level in -1..2 | 7, elite -> {
    hp: 10 + &level,
    fast: lt!(&level, 1),
    hp<elite & (level >= 1 + $bonus)>: & * 2,
},
+v: &t,
"#;

#[test]
fn a_compiled_layer_evaluates_as_its_text_does() {
    let mut constants = Constants::new();
    constants.insert(
        "bonus",
        crol_eval::Value::new(crol_eval::ValueKind::Int(0), crol_eval::Span::detached()),
    );
    let options = DataOptions::default().with_constants(constants);
    let mut sources = Sources::new();
    let file = sources.add("l/a.crod", COMPILED);
    let layer = Layer {
        name: "l".into(),
        documents: vec![("a.crod".into(), file)],
    };
    let text = evaluate_data(&sources, std::slice::from_ref(&layer), &options);
    assert!(text.diagnostics.is_empty(), "{}", render(&sources, &text));
    let bytes = crol_eval::lower_layer(&sources, &layer).expect("the layer stands alone");
    let (compiled, diagnostics) =
        crol_eval::compile_binary(&sources, std::slice::from_ref(&layer), &[Some(&bytes)]);
    assert!(diagnostics.is_empty());
    let binary = crol_eval::evaluate_compiled(&compiled.unwrap(), &options);
    let fingerprint = |e: &Evaluation| {
        fingerprint::fingerprint(e.value.as_ref().unwrap(), &e.contexts, &e.variants)
    };
    assert_eq!(fingerprint(&text), fingerprint(&binary));
}

#[test]
fn explain_in_an_alternative() {
    let mut sources = Sources::new();
    let layers: Vec<Layer> = [
        r"+u: \level in 0..3, elite -> { hp: 10 + &level, hp<elite & (level == 2)>: & * 2 }",
        "u.hp: & + 1",
    ]
    .iter()
    .enumerate()
    .map(|(i, text)| Layer {
        name: format!("l{i}"),
        documents: vec![("a.crod".into(), sources.add(format!("l{i}/a.crod"), *text))],
    })
    .collect();
    let explain = |path: &str| {
        let steps =
            crol_eval::explain(&sources, &layers, &DataOptions::default(), path, &[]).unwrap();
        steps
            .iter()
            .map(|step| {
                let value = step.value.as_ref().map_or_else(
                    || "-".to_owned(),
                    |v| print::to_document(v, &Default::default()).trim().to_owned(),
                );
                format!("{} {}: {value}\n", step.layer, step.entry)
            })
            .collect::<String>()
    };
    expect![[r#"
        l0 +u: 12
        l1 u.hp: 13
        l0 u<elite & (level == 2)>.hp: 26
    "#]]
    .assert_eq(&explain("u<(level == 2) & (elite == true)>.hp"));
    expect![[r#"
        l0 +u: -
        l1 u.hp: -
    "#]]
    .assert_eq(&explain("u.hp"));
    let error = crol_eval::parse_path("u<prod>.hp").unwrap_err();
    expect!["`u<prod>.hp`: an alternative is written `<(level == 1) & (elite == true)>`, a value for each parameter"].assert_eq(&error);
}

#[test]
fn an_entry_that_applies_in_no_alternative_is_a_warning() {
    check_data(
        &[
            r"+u: \level in 0..3, elite -> { hp: 10, hp<elite & (level == 2)>: 20 }",
            r"u: \level in 0..2 -> &",
            "+plain: 1, plain<(level == 1)>: 2",
        ],
        expect![[r#"
            u: \level in 0..2 -> { hp: 10 }
            plain: 1
            Warning 1:40: this entry applies in no alternative: no resolvable here has values of its parameters that make its condition hold
            Warning 1:12: this entry applies in no alternative: no resolvable here has values of its parameters that make its condition hold
        "#]],
    );
}

#[test]
fn header_errors() {
    check_data(
        &[r#"
        +a: \l in 0..10 | 5 -> 1,
        +b: \l in "a" | "a" -> 1,
        +c: \l in 3..3 -> 1,
        +d: \l in 0..2 | "a" -> 1,
        +e: \l in 0..5000 -> 1,
        +f: \l in 0..100, m in 0..100 -> 1,
        +g: \l, l -> 1,
        +h: \self -> 1,
        "#],
        expect![[r#"
            Error 2:27: the alternatives overlap: `5` is in the bound already
            Error 3:25: the alternatives overlap: `"a"` is in the bound already
            Error 4:19: the range `3..3` is empty
            Error 5:26: a parameter's values are of one kind: this is a string, the first is an integer
            Error 6:19: the range `0..5000` has more than the 4096 values a resolvable may have
            Error 7:13: the header has 10000 alternatives, more than the 4096 allowed
            Error 8:17: the parameter `l` is in the header twice
            Error 9:14: `self` cannot be a parameter name
        "#]],
    );
}

#[test]
fn name_errors() {
    check_data(
        &[r"
        +a: \l in 0..2 -> { l = x: 1, y: \l in 0..2 -> 2 },
        +b: { p = q: 1, r: \p in 0..2 -> 3 },
        +c: \prod in 0..2 -> 1,
        +d<prod>: 1,
        "],
        expect![[r#"
            Error 2:29: `l` is already a parameter of a resolvable around this
            Error 2:43: `l` is already a parameter of a resolvable around this
            Error 3:29: `p` is already bound, so it cannot name a parameter
        "#]],
    );
}

#[test]
fn comparison_errors_at_evaluation() {
    check_data(
        &[r#"+u: \l in 0..2 -> { a: 1, a<(l == "x")>: 2 }"#],
        expect![[r#"
            Error 1:29: ==: cannot compare an integer with a string
        "#]],
    );
}

#[test]
fn the_example_of_the_issue() {
    check_data(
        &[r#"
        +artillery: \level in 0..3, elite -> Unit {
            name: "Artillery",
            hit_points: 120 + &level * 30,
            speed: 1.0,
            is_heavy: ge!(&level, 1),
            is_base: eq!(&level, 0),
            name<(level >= 1)>: "Hvy Artillery",
            speed<elite & (level == 2)>: & * 1.1,
        },
        +plain: 5,
        "#],
        expect![[r#"
            artillery: \level in 0..3, elite -> Unit {
                name: "Artillery",
                hit_points: 120,
                speed: 1.0,
                is_heavy: false,
                is_base: true,
                ^name<(level == 1) & (elite == false)>: "Hvy Artillery",
                ^hit_points<(level == 1) & (elite == false)>: 150,
                ^is_heavy<(level == 1) & (elite == false)>: true,
                ^is_base<(level == 1) & (elite == false)>: false,
                ^name<(level == 1) & (elite == true)>: "Hvy Artillery",
                ^hit_points<(level == 1) & (elite == true)>: 150,
                ^is_heavy<(level == 1) & (elite == true)>: true,
                ^is_base<(level == 1) & (elite == true)>: false,
                ^name<(level == 2) & (elite == false)>: "Hvy Artillery",
                ^hit_points<(level == 2) & (elite == false)>: 180,
                ^is_heavy<(level == 2) & (elite == false)>: true,
                ^is_base<(level == 2) & (elite == false)>: false,
                ^name<(level == 2) & (elite == true)>: "Hvy Artillery",
                ^hit_points<(level == 2) & (elite == true)>: 180,
                ^speed<(level == 2) & (elite == true)>: 1.1,
                ^is_heavy<(level == 2) & (elite == true)>: true,
                ^is_base<(level == 2) & (elite == true)>: false,
            }
            plain: 5
        "#]],
    );
}
