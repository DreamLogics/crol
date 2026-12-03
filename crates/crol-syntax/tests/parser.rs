//! Tree snapshots for the parser. Run with `UPDATE_EXPECT=1` to update them,
//! then review the diff.

use expect_test::{Expect, expect};

fn check(text: &str, expect: Expect) {
    let parse = crol_syntax::parse(text);
    assert_eq!(
        parse.syntax().to_string(),
        text,
        "the tree must be lossless"
    );
    let mut out = parse.debug_tree();
    for error in parse.errors() {
        out.push_str(&format!("error {:?}: {}\n", error.range(), error.message()));
    }
    expect.assert_eq(&out);
}

#[test]
fn data_mode_entries() {
    check(
        "+a: 1, ?b: 2, c.d: 3, -e,",
        expect![[r#"
            DOCUMENT@0..25
              ENTRY@0..5
                PLUS@0..1 "+"
                TARGET@1..2
                  KEY@1..2
                    IDENT@1..2 "a"
                COLON@2..3 ":"
                WHITESPACE@3..4 " "
                LITERAL@4..5
                  INT@4..5 "1"
              COMMA@5..6 ","
              WHITESPACE@6..7 " "
              ENTRY@7..12
                QUESTION@7..8 "?"
                TARGET@8..9
                  KEY@8..9
                    IDENT@8..9 "b"
                COLON@9..10 ":"
                WHITESPACE@10..11 " "
                LITERAL@11..12
                  INT@11..12 "2"
              COMMA@12..13 ","
              WHITESPACE@13..14 " "
              ENTRY@14..20
                TARGET@14..17
                  KEY@14..15
                    IDENT@14..15 "c"
                  FIELD_SELECTOR@15..17
                    DOT@15..16 "."
                    IDENT@16..17 "d"
                COLON@17..18 ":"
                WHITESPACE@18..19 " "
                LITERAL@19..20
                  INT@19..20 "3"
              COMMA@20..21 ","
              WHITESPACE@21..22 " "
              REMOVE_ENTRY@22..24
                MINUS@22..23 "-"
                TARGET@23..24
                  KEY@23..24
                    IDENT@23..24 "e"
              COMMA@24..25 ","
        "#]],
    );
}

#[test]
fn value_mode_expression() {
    check(
        "Service { port: 80, .. }",
        expect![[r#"
            DOCUMENT@0..24
              BLOCK@0..24
                IDENT@0..7 "Service"
                WHITESPACE@7..8 " "
                L_BRACE@8..9 "{"
                WHITESPACE@9..10 " "
                ENTRY@10..18
                  TARGET@10..14
                    KEY@10..14
                      IDENT@10..14 "port"
                  COLON@14..15 ":"
                  WHITESPACE@15..16 " "
                  LITERAL@16..18
                    INT@16..18 "80"
                COMMA@18..19 ","
                WHITESPACE@19..20 " "
                DEFAULTS@20..22
                  DOT2@20..22 ".."
                WHITESPACE@22..23 " "
                R_BRACE@23..24 "}"
        "#]],
    );
}

#[test]
fn operator_precedence() {
    // `??` is loosest, then `~`, then `+`, `-` and `|`, then `*`; `-` before
    // a number is a prefix.
    check(
        "x: & ~ { a: 1 } ?? -2 * 3 + 4",
        expect![[r#"
            DOCUMENT@0..29
              ENTRY@0..29
                TARGET@0..1
                  KEY@0..1
                    IDENT@0..1 "x"
                COLON@1..2 ":"
                WHITESPACE@2..3 " "
                BINARY_EXPR@3..29
                  BINARY_EXPR@3..15
                    REFERENCE@3..4
                      AMP@3..4 "&"
                    WHITESPACE@4..5 " "
                    TILDE@5..6 "~"
                    WHITESPACE@6..7 " "
                    BLOCK@7..15
                      L_BRACE@7..8 "{"
                      WHITESPACE@8..9 " "
                      ENTRY@9..13
                        TARGET@9..10
                          KEY@9..10
                            IDENT@9..10 "a"
                        COLON@10..11 ":"
                        WHITESPACE@11..12 " "
                        LITERAL@12..13
                          INT@12..13 "1"
                      WHITESPACE@13..14 " "
                      R_BRACE@14..15 "}"
                  WHITESPACE@15..16 " "
                  QUESTION2@16..18 "??"
                  WHITESPACE@18..19 " "
                  BINARY_EXPR@19..29
                    BINARY_EXPR@19..25
                      PREFIX_EXPR@19..21
                        MINUS@19..20 "-"
                        LITERAL@20..21
                          INT@20..21 "2"
                      WHITESPACE@21..22 " "
                      STAR@22..23 "*"
                      WHITESPACE@23..24 " "
                      LITERAL@24..25
                        INT@24..25 "3"
                    WHITESPACE@25..26 " "
                    PLUS@26..27 "+"
                    WHITESPACE@27..28 " "
                    LITERAL@28..29
                      INT@28..29 "4"
        "#]],
    );
}

#[test]
fn references() {
    check(
        "a: &self.port + &parent.&parent.x + &root.web<prod> + &tpl + &default + &-1",
        expect![[r#"
            DOCUMENT@0..75
              ENTRY@0..75
                TARGET@0..1
                  KEY@0..1
                    IDENT@0..1 "a"
                COLON@1..2 ":"
                WHITESPACE@2..3 " "
                BINARY_EXPR@3..75
                  BINARY_EXPR@3..73
                    BINARY_EXPR@3..69
                      BINARY_EXPR@3..58
                        BINARY_EXPR@3..51
                          BINARY_EXPR@3..33
                            PATH_EXPR@3..13
                              REFERENCE@3..8
                                AMP@3..4 "&"
                                SELF_KW@4..8 "self"
                              FIELD_SELECTOR@8..13
                                DOT@8..9 "."
                                IDENT@9..13 "port"
                            WHITESPACE@13..14 " "
                            PLUS@14..15 "+"
                            WHITESPACE@15..16 " "
                            PATH_EXPR@16..33
                              REFERENCE@16..31
                                AMP@16..17 "&"
                                PARENT_KW@17..23 "parent"
                                DOT@23..24 "."
                                AMP@24..25 "&"
                                PARENT_KW@25..31 "parent"
                              FIELD_SELECTOR@31..33
                                DOT@31..32 "."
                                IDENT@32..33 "x"
                          WHITESPACE@33..34 " "
                          PLUS@34..35 "+"
                          WHITESPACE@35..36 " "
                          PATH_EXPR@36..51
                            REFERENCE@36..41
                              AMP@36..37 "&"
                              ROOT_KW@37..41 "root"
                            FIELD_SELECTOR@41..45
                              DOT@41..42 "."
                              IDENT@42..45 "web"
                            VARIANT@45..51
                              L_ANGLE@45..46 "<"
                              COND_NAME@46..50
                                IDENT@46..50 "prod"
                              R_ANGLE@50..51 ">"
                        WHITESPACE@51..52 " "
                        PLUS@52..53 "+"
                        WHITESPACE@53..54 " "
                        REFERENCE@54..58
                          AMP@54..55 "&"
                          IDENT@55..58 "tpl"
                      WHITESPACE@58..59 " "
                      PLUS@59..60 "+"
                      WHITESPACE@60..61 " "
                      REFERENCE@61..69
                        AMP@61..62 "&"
                        DEFAULT_KW@62..69 "default"
                    WHITESPACE@69..70 " "
                    PLUS@70..71 "+"
                    WHITESPACE@71..72 " "
                    REFERENCE@72..73
                      AMP@72..73 "&"
                  MINUS@73..74 "-"
                  LITERAL@74..75
                    INT@74..75 "1"
        "#]],
    );
}

#[test]
fn top_and_super_references() {
    check(
        "a: &top.port + &super.&parent.x + &topic + &superb + &root.&super",
        expect![[r#"
            DOCUMENT@0..65
              ENTRY@0..65
                TARGET@0..1
                  KEY@0..1
                    IDENT@0..1 "a"
                COLON@1..2 ":"
                WHITESPACE@2..3 " "
                BINARY_EXPR@3..65
                  BINARY_EXPR@3..50
                    BINARY_EXPR@3..40
                      BINARY_EXPR@3..31
                        PATH_EXPR@3..12
                          REFERENCE@3..7
                            AMP@3..4 "&"
                            TOP_KW@4..7 "top"
                          FIELD_SELECTOR@7..12
                            DOT@7..8 "."
                            IDENT@8..12 "port"
                        WHITESPACE@12..13 " "
                        PLUS@13..14 "+"
                        WHITESPACE@14..15 " "
                        PATH_EXPR@15..31
                          REFERENCE@15..29
                            AMP@15..16 "&"
                            PARENT_KW@16..21 "super"
                            DOT@21..22 "."
                            AMP@22..23 "&"
                            PARENT_KW@23..29 "parent"
                          FIELD_SELECTOR@29..31
                            DOT@29..30 "."
                            IDENT@30..31 "x"
                      WHITESPACE@31..32 " "
                      PLUS@32..33 "+"
                      WHITESPACE@33..34 " "
                      REFERENCE@34..40
                        AMP@34..35 "&"
                        IDENT@35..40 "topic"
                    WHITESPACE@40..41 " "
                    PLUS@41..42 "+"
                    WHITESPACE@42..43 " "
                    REFERENCE@43..50
                      AMP@43..44 "&"
                      IDENT@44..50 "superb"
                  WHITESPACE@50..51 " "
                  PLUS@51..52 "+"
                  WHITESPACE@52..53 " "
                  PATH_EXPR@53..65
                    REFERENCE@53..58
                      AMP@53..54 "&"
                      ROOT_KW@54..58 "root"
                    PARENT_SELECTOR@58..65
                      DOT@58..59 "."
                      AMP@59..60 "&"
                      PARENT_KW@60..65 "super"
            error 58..59: `.&parent` and `.&super` are only allowed directly after `&parent` or `&super`
        "#]],
    );
}

#[test]
fn reference_kinds() {
    use crol_syntax::ast::{self, AstNode, ReferenceKind};
    let parse = crol_syntax::parse("a: [&top, &super, &super.&parent.&super, &parent, &topic]");
    let kinds: Vec<String> = parse
        .syntax()
        .descendants()
        .filter_map(ast::Reference::cast)
        .map(|r| match r.kind() {
            ReferenceKind::Bind(name) => format!("Bind({})", name.text()),
            kind => format!("{kind:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        ["Top", "Parent(1)", "Parent(3)", "Parent(1)", "Bind(topic)"]
    );
}

#[test]
fn variants() {
    check(
        "<prod & !cache> { web.replicas<a + (b | c)>: 1 }, x: &root.db<dev & !cache>,",
        expect![[r#"
            DOCUMENT@0..76
              VARIANT_BLOCK@0..48
                VARIANT@0..15
                  L_ANGLE@0..1 "<"
                  COND_BINARY@1..14
                    COND_NAME@1..5
                      IDENT@1..5 "prod"
                    WHITESPACE@5..6 " "
                    AMP@6..7 "&"
                    WHITESPACE@7..8 " "
                    COND_NOT@8..14
                      BANG@8..9 "!"
                      COND_NAME@9..14
                        IDENT@9..14 "cache"
                  R_ANGLE@14..15 ">"
                WHITESPACE@15..16 " "
                L_BRACE@16..17 "{"
                WHITESPACE@17..18 " "
                ENTRY@18..46
                  TARGET@18..43
                    KEY@18..21
                      IDENT@18..21 "web"
                    FIELD_SELECTOR@21..30
                      DOT@21..22 "."
                      IDENT@22..30 "replicas"
                    VARIANT@30..43
                      L_ANGLE@30..31 "<"
                      COND_NAME@31..32
                        IDENT@31..32 "a"
                      WHITESPACE@32..33 " "
                      PLUS@33..34 "+"
                      WHITESPACE@34..35 " "
                      COND_PAREN@35..42
                        L_PAREN@35..36 "("
                        COND_BINARY@36..41
                          COND_NAME@36..37
                            IDENT@36..37 "b"
                          WHITESPACE@37..38 " "
                          PIPE@38..39 "|"
                          WHITESPACE@39..40 " "
                          COND_NAME@40..41
                            IDENT@40..41 "c"
                        R_PAREN@41..42 ")"
                      R_ANGLE@42..43 ">"
                  COLON@43..44 ":"
                  WHITESPACE@44..45 " "
                  LITERAL@45..46
                    INT@45..46 "1"
                WHITESPACE@46..47 " "
                R_BRACE@47..48 "}"
              COMMA@48..49 ","
              WHITESPACE@49..50 " "
              ENTRY@50..75
                TARGET@50..51
                  KEY@50..51
                    IDENT@50..51 "x"
                COLON@51..52 ":"
                WHITESPACE@52..53 " "
                PATH_EXPR@53..75
                  REFERENCE@53..58
                    AMP@53..54 "&"
                    ROOT_KW@54..58 "root"
                  FIELD_SELECTOR@58..61
                    DOT@58..59 "."
                    IDENT@59..61 "db"
                  VARIANT@61..75
                    L_ANGLE@61..62 "<"
                    COND_BINARY@62..74
                      COND_NAME@62..65
                        IDENT@62..65 "dev"
                      WHITESPACE@65..66 " "
                      AMP@66..67 "&"
                      WHITESPACE@67..68 " "
                      COND_NOT@68..74
                        BANG@68..69 "!"
                        COND_NAME@69..74
                          IDENT@69..74 "cache"
                    R_ANGLE@74..75 ">"
              COMMA@75..76 ","
        "#]],
    );
}

#[test]
fn ids_tuples_and_named_tuples() {
    check(
        r#"a: [@web, @"odd id", (), (1), (1,), Some(1), Rgb(1, 2, 3).0, None]"#,
        expect![[r#"
            DOCUMENT@0..66
              ENTRY@0..66
                TARGET@0..1
                  KEY@0..1
                    IDENT@0..1 "a"
                COLON@1..2 ":"
                WHITESPACE@2..3 " "
                LIST_EXPR@3..66
                  L_BRACK@3..4 "["
                  ID_EXPR@4..8
                    AT@4..5 "@"
                    IDENT@5..8 "web"
                  COMMA@8..9 ","
                  WHITESPACE@9..10 " "
                  ID_EXPR@10..19
                    AT@10..11 "@"
                    STRING@11..19 "\"odd id\""
                  COMMA@19..20 ","
                  WHITESPACE@20..21 " "
                  TUPLE_EXPR@21..23
                    L_PAREN@21..22 "("
                    R_PAREN@22..23 ")"
                  COMMA@23..24 ","
                  WHITESPACE@24..25 " "
                  PAREN_EXPR@25..28
                    L_PAREN@25..26 "("
                    LITERAL@26..27
                      INT@26..27 "1"
                    R_PAREN@27..28 ")"
                  COMMA@28..29 ","
                  WHITESPACE@29..30 " "
                  TUPLE_EXPR@30..34
                    L_PAREN@30..31 "("
                    LITERAL@31..32
                      INT@31..32 "1"
                    COMMA@32..33 ","
                    R_PAREN@33..34 ")"
                  COMMA@34..35 ","
                  WHITESPACE@35..36 " "
                  NAMED_TUPLE@36..43
                    IDENT@36..40 "Some"
                    ARG_LIST@40..43
                      L_PAREN@40..41 "("
                      LITERAL@41..42
                        INT@41..42 "1"
                      R_PAREN@42..43 ")"
                  COMMA@43..44 ","
                  WHITESPACE@44..45 " "
                  PATH_EXPR@45..59
                    NAMED_TUPLE@45..57
                      IDENT@45..48 "Rgb"
                      ARG_LIST@48..57
                        L_PAREN@48..49 "("
                        LITERAL@49..50
                          INT@49..50 "1"
                        COMMA@50..51 ","
                        WHITESPACE@51..52 " "
                        LITERAL@52..53
                          INT@52..53 "2"
                        COMMA@53..54 ","
                        WHITESPACE@54..55 " "
                        LITERAL@55..56
                          INT@55..56 "3"
                        R_PAREN@56..57 ")"
                    INDEX_SELECTOR@57..59
                      DOT@57..58 "."
                      INT@58..59 "0"
                  COMMA@59..60 ","
                  WHITESPACE@60..61 " "
                  UNIT_NAME@61..65
                    IDENT@61..65 "None"
                  R_BRACK@65..66 "]"
        "#]],
    );
}

#[test]
fn binds_and_spreads() {
    check(
        "t := { port = port: 80, ..&base, .. }, +web: Service { ..&t, }",
        expect![[r#"
            DOCUMENT@0..62
              VALUE_BIND@0..37
                IDENT@0..1 "t"
                WHITESPACE@1..2 " "
                COLON_EQ@2..4 ":="
                WHITESPACE@4..5 " "
                BLOCK@5..37
                  L_BRACE@5..6 "{"
                  WHITESPACE@6..7 " "
                  ENTRY@7..22
                    BIND@7..13
                      IDENT@7..11 "port"
                      WHITESPACE@11..12 " "
                      EQ@12..13 "="
                    WHITESPACE@13..14 " "
                    TARGET@14..18
                      KEY@14..18
                        IDENT@14..18 "port"
                    COLON@18..19 ":"
                    WHITESPACE@19..20 " "
                    LITERAL@20..22
                      INT@20..22 "80"
                  COMMA@22..23 ","
                  WHITESPACE@23..24 " "
                  SPREAD@24..31
                    DOT2@24..26 ".."
                    REFERENCE@26..31
                      AMP@26..27 "&"
                      IDENT@27..31 "base"
                  COMMA@31..32 ","
                  WHITESPACE@32..33 " "
                  DEFAULTS@33..35
                    DOT2@33..35 ".."
                  WHITESPACE@35..36 " "
                  R_BRACE@36..37 "}"
              COMMA@37..38 ","
              WHITESPACE@38..39 " "
              ENTRY@39..62
                PLUS@39..40 "+"
                TARGET@40..43
                  KEY@40..43
                    IDENT@40..43 "web"
                COLON@43..44 ":"
                WHITESPACE@44..45 " "
                BLOCK@45..62
                  IDENT@45..52 "Service"
                  WHITESPACE@52..53 " "
                  L_BRACE@53..54 "{"
                  WHITESPACE@54..55 " "
                  SPREAD@55..59
                    DOT2@55..57 ".."
                    REFERENCE@57..59
                      AMP@57..58 "&"
                      IDENT@58..59 "t"
                  COMMA@59..60 ","
                  WHITESPACE@60..61 " "
                  R_BRACE@61..62 "}"
        "#]],
    );
}

#[test]
fn accessors_and_negative_keys() {
    check(
        r#"m: { [-3]: "a", 12: "b", "x y": 1 }, -m[-3],"#,
        expect![[r#"
        DOCUMENT@0..44
          ENTRY@0..35
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "m"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            BLOCK@3..35
              L_BRACE@3..4 "{"
              WHITESPACE@4..5 " "
              ENTRY@5..14
                TARGET@5..9
                  KEY@5..9
                    ACCESSOR@5..9
                      L_BRACK@5..6 "["
                      MINUS@6..7 "-"
                      INT@7..8 "3"
                      R_BRACK@8..9 "]"
                COLON@9..10 ":"
                WHITESPACE@10..11 " "
                LITERAL@11..14
                  STRING@11..14 "\"a\""
              COMMA@14..15 ","
              WHITESPACE@15..16 " "
              ENTRY@16..23
                TARGET@16..18
                  KEY@16..18
                    INT@16..18 "12"
                COLON@18..19 ":"
                WHITESPACE@19..20 " "
                LITERAL@20..23
                  STRING@20..23 "\"b\""
              COMMA@23..24 ","
              WHITESPACE@24..25 " "
              ENTRY@25..33
                TARGET@25..30
                  KEY@25..30
                    STRING@25..30 "\"x y\""
                COLON@30..31 ":"
                WHITESPACE@31..32 " "
                LITERAL@32..33
                  INT@32..33 "1"
              WHITESPACE@33..34 " "
              R_BRACE@34..35 "}"
          COMMA@35..36 ","
          WHITESPACE@36..37 " "
          REMOVE_ENTRY@37..43
            MINUS@37..38 "-"
            TARGET@38..43
              KEY@38..39
                IDENT@38..39 "m"
              ACCESSOR@39..43
                L_BRACK@39..40 "["
                MINUS@40..41 "-"
                INT@41..42 "3"
                R_BRACK@42..43 "]"
          COMMA@43..44 ","
    "#]],
    );
}

#[test]
fn attributes() {
    check(
        "#![use(app::net::Config, app::Pair<u32, Vec<String>> as P)]\n\
         #![schema(\"crate:app@2.1\")]\n\
         #![extends(super::super::defaults::services)]\n\
         #![type(Config)]\n\
         port := 8080,",
        expect![[r##"
            DOCUMENT@0..164
              ATTRIBUTE@0..59
                POUND@0..1 "#"
                BANG@1..2 "!"
                L_BRACK@2..3 "["
                USE_ATTR@3..58
                  USE_KW@3..6 "use"
                  L_PAREN@6..7 "("
                  USE_PATH@7..23
                    IDENT@7..10 "app"
                    COLON2@10..12 "::"
                    IDENT@12..15 "net"
                    COLON2@15..17 "::"
                    IDENT@17..23 "Config"
                  COMMA@23..24 ","
                  WHITESPACE@24..25 " "
                  USE_PATH@25..57
                    IDENT@25..28 "app"
                    COLON2@28..30 "::"
                    IDENT@30..34 "Pair"
                    TYPE_ARG_LIST@34..52
                      L_ANGLE@34..35 "<"
                      TYPE_EXPR@35..38
                        IDENT@35..38 "u32"
                      COMMA@38..39 ","
                      WHITESPACE@39..40 " "
                      TYPE_EXPR@40..51
                        IDENT@40..43 "Vec"
                        TYPE_ARG_LIST@43..51
                          L_ANGLE@43..44 "<"
                          TYPE_EXPR@44..50
                            IDENT@44..50 "String"
                          R_ANGLE@50..51 ">"
                      R_ANGLE@51..52 ">"
                    WHITESPACE@52..53 " "
                    USE_ALIAS@53..57
                      AS_KW@53..55 "as"
                      WHITESPACE@55..56 " "
                      IDENT@56..57 "P"
                  R_PAREN@57..58 ")"
                R_BRACK@58..59 "]"
              WHITESPACE@59..60 "\n"
              ATTRIBUTE@60..87
                POUND@60..61 "#"
                BANG@61..62 "!"
                L_BRACK@62..63 "["
                SCHEMA_ATTR@63..86
                  SCHEMA_KW@63..69 "schema"
                  L_PAREN@69..70 "("
                  STRING@70..85 "\"crate:app@2.1\""
                  R_PAREN@85..86 ")"
                R_BRACK@86..87 "]"
              WHITESPACE@87..88 "\n"
              ATTRIBUTE@88..133
                POUND@88..89 "#"
                BANG@89..90 "!"
                L_BRACK@90..91 "["
                EXTENDS_ATTR@91..132
                  EXTENDS_KW@91..98 "extends"
                  L_PAREN@98..99 "("
                  MODULE_PATH@99..131
                    SUPER_KW@99..104 "super"
                    COLON2@104..106 "::"
                    SUPER_KW@106..111 "super"
                    COLON2@111..113 "::"
                    IDENT@113..121 "defaults"
                    COLON2@121..123 "::"
                    IDENT@123..131 "services"
                  R_PAREN@131..132 ")"
                R_BRACK@132..133 "]"
              WHITESPACE@133..134 "\n"
              ATTRIBUTE@134..150
                POUND@134..135 "#"
                BANG@135..136 "!"
                L_BRACK@136..137 "["
                TYPE_ATTR@137..149
                  TYPE_KW@137..141 "type"
                  L_PAREN@141..142 "("
                  IDENT@142..148 "Config"
                  R_PAREN@148..149 ")"
                R_BRACK@149..150 "]"
              WHITESPACE@150..151 "\n"
              VALUE_BIND@151..163
                IDENT@151..155 "port"
                WHITESPACE@155..156 " "
                COLON_EQ@156..158 ":="
                WHITESPACE@158..159 " "
                LITERAL@159..163
                  INT@159..163 "8080"
              COMMA@163..164 ","
        "##]],
    );
}

// ---- Errors and recovery ----

#[test]
fn missing_separator_between_entries() {
    check(
        "a: 1 b: 2",
        expect![[r#"
            DOCUMENT@0..9
              ENTRY@0..4
                TARGET@0..1
                  KEY@0..1
                    IDENT@0..1 "a"
                COLON@1..2 ":"
                WHITESPACE@2..3 " "
                LITERAL@3..4
                  INT@3..4 "1"
              WHITESPACE@4..5 " "
              ENTRY@5..9
                TARGET@5..6
                  KEY@5..6
                    IDENT@5..6 "b"
                COLON@6..7 ":"
                WHITESPACE@7..8 " "
                LITERAL@8..9
                  INT@8..9 "2"
            error 4..4: expected `,` or a line break between entries
        "#]],
    );
}

#[test]
fn unclosed_block() {
    check(
        "+web: Service { port: 80,\n+db: 1,",
        expect![[r#"
        DOCUMENT@0..33
          ENTRY@0..33
            PLUS@0..1 "+"
            TARGET@1..4
              KEY@1..4
                IDENT@1..4 "web"
            COLON@4..5 ":"
            WHITESPACE@5..6 " "
            BLOCK@6..33
              IDENT@6..13 "Service"
              WHITESPACE@13..14 " "
              L_BRACE@14..15 "{"
              WHITESPACE@15..16 " "
              ENTRY@16..24
                TARGET@16..20
                  KEY@16..20
                    IDENT@16..20 "port"
                COLON@20..21 ":"
                WHITESPACE@21..22 " "
                LITERAL@22..24
                  INT@22..24 "80"
              COMMA@24..25 ","
              WHITESPACE@25..26 "\n"
              ENTRY@26..32
                PLUS@26..27 "+"
                TARGET@27..29
                  KEY@27..29
                    IDENT@27..29 "db"
                COLON@29..30 ":"
                WHITESPACE@30..31 " "
                LITERAL@31..32
                  INT@31..32 "1"
              COMMA@32..33 ","
        error 33..33: expected `}`
    "#]],
    );
}

#[test]
fn adjacency_errors() {
    check(
        "a: & port + @ web,",
        expect![[r#"
        DOCUMENT@0..18
          ENTRY@0..17
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            BINARY_EXPR@3..17
              REFERENCE@3..9
                AMP@3..4 "&"
                WHITESPACE@4..5 " "
                IDENT@5..9 "port"
              WHITESPACE@9..10 " "
              PLUS@10..11 "+"
              WHITESPACE@11..12 " "
              ID_EXPR@12..17
                AT@12..13 "@"
                WHITESPACE@13..14 " "
                IDENT@14..17 "web"
          COMMA@17..18 ","
        error 5..9: a reference name must follow `&` directly
        error 14..17: an id's name must follow `@` directly
    "#]],
    );
}

#[test]
fn identifier_in_brackets() {
    check(
        "a: &self[port],",
        expect![[r#"
        DOCUMENT@0..15
          ENTRY@0..14
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            PATH_EXPR@3..14
              REFERENCE@3..8
                AMP@3..4 "&"
                SELF_KW@4..8 "self"
              ACCESSOR@8..14
                L_BRACK@8..9 "["
                IDENT@9..13 "port"
                R_BRACK@13..14 "]"
          COMMA@14..15 ","
        error 9..13: an identifier in brackets is not a lookup; write `.port`, or `["port"]` for the key
    "#]],
    );
}

#[test]
fn misplaced_parent_and_plus_list() {
    check(
        "a: &self.&parent, b<(x + y)>: 1,",
        expect![[r#"
        DOCUMENT@0..32
          ENTRY@0..16
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            PATH_EXPR@3..16
              REFERENCE@3..8
                AMP@3..4 "&"
                SELF_KW@4..8 "self"
              PARENT_SELECTOR@8..16
                DOT@8..9 "."
                AMP@9..10 "&"
                PARENT_KW@10..16 "parent"
          COMMA@16..17 ","
          WHITESPACE@17..18 " "
          ENTRY@18..31
            TARGET@18..28
              KEY@18..19
                IDENT@18..19 "b"
              VARIANT@19..28
                L_ANGLE@19..20 "<"
                COND_PAREN@20..27
                  L_PAREN@20..21 "("
                  COND_NAME@21..22
                    IDENT@21..22 "x"
                  WHITESPACE@22..23 " "
                  PLUS@23..24 "+"
                  WHITESPACE@24..25 " "
                  COND_NAME@25..26
                    IDENT@25..26 "y"
                  R_PAREN@26..27 ")"
                R_ANGLE@27..28 ">"
            COLON@28..29 ":"
            WHITESPACE@29..30 " "
            LITERAL@30..31
              INT@30..31 "1"
          COMMA@31..32 ","
        error 8..9: `.&parent` and `.&super` are only allowed directly after `&parent` or `&super`
        error 23..24: a `+` list is only allowed as the outermost operator of a condition
    "#]],
    );
}

#[test]
fn reserved_words_and_garbage() {
    check(
        "true: 1, ` x: 2, y: }",
        expect![[r#"
            DOCUMENT@0..21
              ENTRY@0..7
                TARGET@0..4
                  KEY@0..4
                    TRUE_KW@0..4 "true"
                COLON@4..5 ":"
                WHITESPACE@5..6 " "
                LITERAL@6..7
                  INT@6..7 "1"
              COMMA@7..8 ","
              WHITESPACE@8..9 " "
              ERROR@9..10
                ERROR_TOKEN@9..10 "`"
              WHITESPACE@10..11 " "
              ENTRY@11..15
                TARGET@11..12
                  KEY@11..12
                    IDENT@11..12 "x"
                COLON@12..13 ":"
                WHITESPACE@13..14 " "
                LITERAL@14..15
                  INT@14..15 "2"
              COMMA@15..16 ","
              WHITESPACE@16..17 " "
              ENTRY@17..20
                TARGET@17..18
                  KEY@17..18
                    IDENT@17..18 "y"
                COLON@18..19 ":"
                WHITESPACE@19..20 " "
              ERROR@20..21
                R_BRACE@20..21 "}"
            error 0..4: `true` is reserved; write the key as `"true"`
            error 9..10: unexpected character ```
            error 19..19: expected an expression
            error 20..21: unexpected `}`
        "#]],
    );
}

#[test]
fn attribute_errors() {
    check(
        "#[derive(X)]\n#![nope]\na: 1,\n#![type(T)]",
        expect![[r##"
        DOCUMENT@0..39
          ATTRIBUTE@0..12
            POUND@0..1 "#"
            L_BRACK@1..2 "["
            ERROR@2..11
              IDENT@2..8 "derive"
              L_PAREN@8..9 "("
              IDENT@9..10 "X"
              R_PAREN@10..11 ")"
            R_BRACK@11..12 "]"
          WHITESPACE@12..13 "\n"
          ATTRIBUTE@13..21
            POUND@13..14 "#"
            BANG@14..15 "!"
            L_BRACK@15..16 "["
            ERROR@16..20
              IDENT@16..20 "nope"
            R_BRACK@20..21 "]"
          WHITESPACE@21..22 "\n"
          ENTRY@22..26
            TARGET@22..23
              KEY@22..23
                IDENT@22..23 "a"
            COLON@23..24 ":"
            WHITESPACE@24..25 " "
            LITERAL@25..26
              INT@25..26 "1"
          COMMA@26..27 ","
          WHITESPACE@27..28 "\n"
          ATTRIBUTE@28..39
            POUND@28..29 "#"
            BANG@29..30 "!"
            L_BRACK@30..31 "["
            TYPE_ATTR@31..38
              TYPE_KW@31..35 "type"
              L_PAREN@35..36 "("
              IDENT@36..37 "T"
              R_PAREN@37..38 ")"
            R_BRACK@38..39 "]"
        error 1..1: expected `!` after `#`: attributes are written `#![...]`
        error 2..8: unknown attribute `derive`; the attributes are `use`, `schema`, `type`, `extends` and `variant`
        error 16..20: unknown attribute `nope`; the attributes are `use`, `schema`, `type`, `extends` and `variant`
        error 28..29: attributes must come before the first entry
    "##]],
    );
}

#[test]
fn doc_comments_belong_to_the_entry_below_them() {
    use crol_syntax::ast::{self, AstNode, doc_comment};
    let text = "//! The file.\n//! Second.\n\n// plain\n\n\
                /// Rocket.\n///\n/// Second.\n+rocket: 1,\n\
                a: 1, /// not of `b`\nb: 2,\n\
                /// Apart.\n\nc: 3,\n\
                /// Interrupted.\n// plain\nd: 4,\n\
                //// Rule.\ne: 5,\n\
                f: {\n    /// Inner.\n    g: 6,\n}\n";
    let parse = crol_syntax::parse(text);
    assert!(parse.errors().is_empty());
    let document = ast::Document::cast(parse.syntax()).unwrap();
    assert_eq!(document.docs().as_deref(), Some("The file.\nSecond."));
    let docs: Vec<(String, Option<String>)> = parse
        .syntax()
        .descendants()
        .filter_map(ast::Entry::cast)
        .map(|e| {
            let target = e.target().unwrap().syntax().text().to_string();
            (target, doc_comment(e.syntax()))
        })
        .collect();
    let doc = |key: &str| docs.iter().find(|(k, _)| k == key).unwrap().1.as_deref();
    assert_eq!(doc("rocket"), Some("Rocket.\n\nSecond."));
    assert_eq!(doc("a"), None);
    assert_eq!(doc("b"), None);
    assert_eq!(doc("c"), None);
    assert_eq!(doc("d"), None);
    assert_eq!(doc("e"), None);
    assert_eq!(doc("g"), Some("Inner."));
}

#[test]
fn entry_attributes() {
    check(
        "#[type(Foo.c.[].0)]\nx := 1\ny: { #[type([u8; 2])] z := [1, 2] }",
        expect![[r##"
            DOCUMENT@0..62
              VALUE_BIND@0..26
                ENTRY_ATTR@0..19
                  POUND@0..1 "#"
                  L_BRACK@1..2 "["
                  TYPE_KW@2..6 "type"
                  L_PAREN@6..7 "("
                  TYPE_REF@7..17
                    TYPE_EXPR@7..10
                      IDENT@7..10 "Foo"
                    TYPE_STEP@10..12
                      DOT@10..11 "."
                      IDENT@11..12 "c"
                    TYPE_STEP@12..15
                      DOT@12..13 "."
                      L_BRACK@13..14 "["
                      R_BRACK@14..15 "]"
                    TYPE_STEP@15..17
                      DOT@15..16 "."
                      INT@16..17 "0"
                  R_PAREN@17..18 ")"
                  R_BRACK@18..19 "]"
                WHITESPACE@19..20 "\n"
                IDENT@20..21 "x"
                WHITESPACE@21..22 " "
                COLON_EQ@22..24 ":="
                WHITESPACE@24..25 " "
                LITERAL@25..26
                  INT@25..26 "1"
              WHITESPACE@26..27 "\n"
              ENTRY@27..62
                TARGET@27..28
                  KEY@27..28
                    IDENT@27..28 "y"
                COLON@28..29 ":"
                WHITESPACE@29..30 " "
                BLOCK@30..62
                  L_BRACE@30..31 "{"
                  WHITESPACE@31..32 " "
                  VALUE_BIND@32..60
                    ENTRY_ATTR@32..48
                      POUND@32..33 "#"
                      L_BRACK@33..34 "["
                      TYPE_KW@34..38 "type"
                      L_PAREN@38..39 "("
                      TYPE_REF@39..46
                        TYPE_EXPR@39..46
                          L_BRACK@39..40 "["
                          TYPE_EXPR@40..42
                            IDENT@40..42 "u8"
                          SEMI@42..43 ";"
                          WHITESPACE@43..44 " "
                          INT@44..45 "2"
                          R_BRACK@45..46 "]"
                      R_PAREN@46..47 ")"
                      R_BRACK@47..48 "]"
                    WHITESPACE@48..49 " "
                    IDENT@49..50 "z"
                    WHITESPACE@50..51 " "
                    COLON_EQ@51..53 ":="
                    WHITESPACE@53..54 " "
                    LIST_EXPR@54..60
                      L_BRACK@54..55 "["
                      LITERAL@55..56
                        INT@55..56 "1"
                      COMMA@56..57 ","
                      WHITESPACE@57..58 " "
                      LITERAL@58..59
                        INT@58..59 "2"
                      R_BRACK@59..60 "]"
                  WHITESPACE@60..61 " "
                  R_BRACE@61..62 "}"
        "##]],
    );
}

#[test]
fn entry_attribute_errors() {
    check(
        "#[type(u8)]\na: 1\n#[type(Foo.)] #[type(u8)] b := 1\n#[serde(x)] c := 1",
        expect![[r##"
            DOCUMENT@0..68
              ENTRY_ATTR@0..11
                POUND@0..1 "#"
                L_BRACK@1..2 "["
                TYPE_KW@2..6 "type"
                L_PAREN@6..7 "("
                TYPE_REF@7..9
                  TYPE_EXPR@7..9
                    IDENT@7..9 "u8"
                R_PAREN@9..10 ")"
                R_BRACK@10..11 "]"
              WHITESPACE@11..12 "\n"
              ENTRY@12..16
                TARGET@12..13
                  KEY@12..13
                    IDENT@12..13 "a"
                COLON@13..14 ":"
                WHITESPACE@14..15 " "
                LITERAL@15..16
                  INT@15..16 "1"
              WHITESPACE@16..17 "\n"
              VALUE_BIND@17..49
                ENTRY_ATTR@17..30
                  POUND@17..18 "#"
                  L_BRACK@18..19 "["
                  TYPE_KW@19..23 "type"
                  L_PAREN@23..24 "("
                  TYPE_REF@24..28
                    TYPE_EXPR@24..27
                      IDENT@24..27 "Foo"
                    TYPE_STEP@27..28
                      DOT@27..28 "."
                  R_PAREN@28..29 ")"
                  R_BRACK@29..30 "]"
                WHITESPACE@30..31 " "
                ENTRY_ATTR@31..42
                  POUND@31..32 "#"
                  L_BRACK@32..33 "["
                  TYPE_KW@33..37 "type"
                  L_PAREN@37..38 "("
                  TYPE_REF@38..40
                    TYPE_EXPR@38..40
                      IDENT@38..40 "u8"
                  R_PAREN@40..41 ")"
                  R_BRACK@41..42 "]"
                WHITESPACE@42..43 " "
                IDENT@43..44 "b"
                WHITESPACE@44..45 " "
                COLON_EQ@45..47 ":="
                WHITESPACE@47..48 " "
                LITERAL@48..49
                  INT@48..49 "1"
              WHITESPACE@49..50 "\n"
              VALUE_BIND@50..68
                ENTRY_ATTR@50..61
                  POUND@50..51 "#"
                  L_BRACK@51..52 "["
                  ERROR@52..60
                    IDENT@52..57 "serde"
                    L_PAREN@57..58 "("
                    IDENT@58..59 "x"
                    R_PAREN@59..60 ")"
                  R_BRACK@60..61 "]"
                WHITESPACE@61..62 " "
                IDENT@62..63 "c"
                WHITESPACE@63..64 " "
                COLON_EQ@64..66 ":="
                WHITESPACE@66..67 " "
                LITERAL@67..68
                  INT@67..68 "1"
            error 11..11: expected a value bind after `#[type(...)]`: `name := value`
            error 28..28: expected a field, an index or `[]` after `.`
            error 31..32: a value bind takes one `#[type(...)]`
            error 52..57: unknown entry attribute `serde`; there are `type`, before a value bind, and `scope`
        "##]],
    );
}

#[test]
fn id_keys() {
    // An id as a key, in brackets, and after a dot (`SPEC.md` 3.1, 5.1).
    check(
        "a: { @x: 1, [@::a.b].c: 2 }\na.@x: 3",
        expect![[r#"
        DOCUMENT@0..35
          ENTRY@0..27
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            BLOCK@3..27
              L_BRACE@3..4 "{"
              WHITESPACE@4..5 " "
              ENTRY@5..10
                TARGET@5..7
                  KEY@5..7
                    ID_EXPR@5..7
                      AT@5..6 "@"
                      IDENT@6..7 "x"
                COLON@7..8 ":"
                WHITESPACE@8..9 " "
                LITERAL@9..10
                  INT@9..10 "1"
              COMMA@10..11 ","
              WHITESPACE@11..12 " "
              ENTRY@12..25
                TARGET@12..22
                  KEY@12..20
                    ACCESSOR@12..20
                      L_BRACK@12..13 "["
                      ID_EXPR@13..17
                        AT@13..14 "@"
                        COLON2@14..16 "::"
                        IDENT@16..17 "a"
                      FIELD_SELECTOR@17..19
                        DOT@17..18 "."
                        IDENT@18..19 "b"
                      R_BRACK@19..20 "]"
                  FIELD_SELECTOR@20..22
                    DOT@20..21 "."
                    IDENT@21..22 "c"
                COLON@22..23 ":"
                WHITESPACE@23..24 " "
                LITERAL@24..25
                  INT@24..25 "2"
              WHITESPACE@25..26 " "
              R_BRACE@26..27 "}"
          WHITESPACE@27..28 "\n"
          ENTRY@28..35
            TARGET@28..32
              KEY@28..29
                IDENT@28..29 "a"
              FIELD_SELECTOR@29..32
                DOT@29..30 "."
                ID_EXPR@30..32
                  AT@30..31 "@"
                  IDENT@31..32 "x"
            COLON@32..33 ":"
            WHITESPACE@33..34 " "
            LITERAL@34..35
              INT@34..35 "3"
    "#]],
    );
}

#[test]
fn an_id_key_has_a_name_and_only_keys() {
    check(
        "a: { @: 1 }",
        expect![[r#"
        DOCUMENT@0..11
          ENTRY@0..11
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            BLOCK@3..11
              L_BRACE@3..4 "{"
              WHITESPACE@4..5 " "
              ENTRY@5..9
                TARGET@5..6
                  KEY@5..6
                    ID_EXPR@5..6
                      AT@5..6 "@"
                COLON@6..7 ":"
                WHITESPACE@7..8 " "
                LITERAL@8..9
                  INT@8..9 "1"
              WHITESPACE@9..10 " "
              R_BRACE@10..11 "}"
        error 6..6: expected a name or string after `@`
    "#]],
    );
    check(
        "a: { [@x.0]: 1 }",
        expect![[r#"
        DOCUMENT@0..16
          ENTRY@0..16
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            BLOCK@3..16
              L_BRACE@3..4 "{"
              WHITESPACE@4..5 " "
              ENTRY@5..14
                TARGET@5..11
                  KEY@5..11
                    ACCESSOR@5..11
                      L_BRACK@5..6 "["
                      ID_EXPR@6..8
                        AT@6..7 "@"
                        IDENT@7..8 "x"
                      ERROR@8..10
                        DOT@8..9 "."
                        INT@9..10 "0"
                      R_BRACK@10..11 "]"
                COLON@11..12 ":"
                WHITESPACE@12..13 " "
                LITERAL@13..14
                  INT@13..14 "1"
              WHITESPACE@14..15 " "
              R_BRACE@15..16 "}"
        error 8..9: unexpected `.`
    "#]],
    );
}

#[test]
fn constants() {
    check(
        "a: $foo_count + $limits.cpu, b: $root",
        expect![[r#"
        DOCUMENT@0..37
          ENTRY@0..27
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            BINARY_EXPR@3..27
              CONSTANT@3..13
                DOLLAR@3..4 "$"
                IDENT@4..13 "foo_count"
              WHITESPACE@13..14 " "
              PLUS@14..15 "+"
              WHITESPACE@15..16 " "
              PATH_EXPR@16..27
                CONSTANT@16..23
                  DOLLAR@16..17 "$"
                  IDENT@17..23 "limits"
                FIELD_SELECTOR@23..27
                  DOT@23..24 "."
                  IDENT@24..27 "cpu"
          COMMA@27..28 ","
          WHITESPACE@28..29 " "
          ENTRY@29..37
            TARGET@29..30
              KEY@29..30
                IDENT@29..30 "b"
            COLON@30..31 ":"
            WHITESPACE@31..32 " "
            CONSTANT@32..37
              DOLLAR@32..33 "$"
              IDENT@33..37 "root"
    "#]],
    );
}

#[test]
fn constant_errors() {
    check(
        "a: $ x, $k: 1, b[$k]: 2, c<$x>: 3, d: $true",
        expect![[r#"
        DOCUMENT@0..43
          ENTRY@0..6
            TARGET@0..1
              KEY@0..1
                IDENT@0..1 "a"
            COLON@1..2 ":"
            WHITESPACE@2..3 " "
            CONSTANT@3..6
              DOLLAR@3..4 "$"
              WHITESPACE@4..5 " "
              IDENT@5..6 "x"
          COMMA@6..7 ","
          WHITESPACE@7..8 " "
          ERROR@8..9
            DOLLAR@8..9 "$"
          ENTRY@9..13
            TARGET@9..10
              KEY@9..10
                IDENT@9..10 "k"
            COLON@10..11 ":"
            WHITESPACE@11..12 " "
            LITERAL@12..13
              INT@12..13 "1"
          COMMA@13..14 ","
          WHITESPACE@14..15 " "
          ENTRY@15..23
            TARGET@15..20
              KEY@15..16
                IDENT@15..16 "b"
              ACCESSOR@16..20
                L_BRACK@16..17 "["
                DOLLAR@17..18 "$"
                IDENT@18..19 "k"
                R_BRACK@19..20 "]"
            COLON@20..21 ":"
            WHITESPACE@21..22 " "
            LITERAL@22..23
              INT@22..23 "2"
          COMMA@23..24 ","
          WHITESPACE@24..25 " "
          ENTRY@25..33
            TARGET@25..30
              KEY@25..26
                IDENT@25..26 "c"
              VARIANT@26..30
                L_ANGLE@26..27 "<"
                ERROR@27..29
                  DOLLAR@27..28 "$"
                  IDENT@28..29 "x"
                R_ANGLE@29..30 ">"
            COLON@30..31 ":"
            WHITESPACE@31..32 " "
            LITERAL@32..33
              INT@32..33 "3"
          COMMA@33..34 ","
          WHITESPACE@34..35 " "
          ENTRY@35..43
            TARGET@35..36
              KEY@35..36
                IDENT@35..36 "d"
            COLON@36..37 ":"
            WHITESPACE@37..38 " "
            CONSTANT@38..43
              DOLLAR@38..39 "$"
              TRUE_KW@39..43 "true"
        error 5..6: a constant's name must follow `$` directly
        error 8..9: a key cannot be a constant: keys are fixed when a document is read (SPEC.md 6.1.4)
        error 17..18: a key in a path cannot be a constant: keys are fixed when a document is read
        error 27..28: a condition names variants; a constant cannot be one
        error 39..43: `true` and `false` cannot be constant names
    "#]],
    );
}

#[test]
fn a_constant_as_a_key_on_its_own_line() {
    let parse = crol_syntax::parse("a: 1\n$k: 2\nb: 3");
    let errors: Vec<&str> = parse.errors().iter().map(|e| e.message()).collect();
    assert_eq!(
        errors,
        ["a key cannot be a constant: keys are fixed when a document is read (SPEC.md 6.1.4)"]
    );
}

#[test]
fn resolvables() {
    check(
        "+a: \\level in 0..3 | 5, kind in \"x\" | \"y\", elite -> Unit { hp: &level * 2, n<(level >= 1) & elite>: 1 },",
        expect![[r#"
            DOCUMENT@0..104
              ENTRY@0..103
                PLUS@0..1 "+"
                TARGET@1..2
                  KEY@1..2
                    IDENT@1..2 "a"
                COLON@2..3 ":"
                WHITESPACE@3..4 " "
                RESOLVABLE@4..103
                  BACKSLASH@4..5 "\\"
                  PARAM@5..22
                    IDENT@5..10 "level"
                    WHITESPACE@10..11 " "
                    IN_KW@11..13 "in"
                    WHITESPACE@13..14 " "
                    PARAM_ALT@14..18
                      INT@14..15 "0"
                      DOT2@15..17 ".."
                      INT@17..18 "3"
                    WHITESPACE@18..19 " "
                    PIPE@19..20 "|"
                    WHITESPACE@20..21 " "
                    PARAM_ALT@21..22
                      INT@21..22 "5"
                  COMMA@22..23 ","
                  WHITESPACE@23..24 " "
                  PARAM@24..41
                    IDENT@24..28 "kind"
                    WHITESPACE@28..29 " "
                    IN_KW@29..31 "in"
                    WHITESPACE@31..32 " "
                    PARAM_ALT@32..35
                      STRING@32..35 "\"x\""
                    WHITESPACE@35..36 " "
                    PIPE@36..37 "|"
                    WHITESPACE@37..38 " "
                    PARAM_ALT@38..41
                      STRING@38..41 "\"y\""
                  COMMA@41..42 ","
                  WHITESPACE@42..43 " "
                  PARAM@43..48
                    IDENT@43..48 "elite"
                  WHITESPACE@48..49 " "
                  ARROW@49..51 "->"
                  WHITESPACE@51..52 " "
                  BLOCK@52..103
                    IDENT@52..56 "Unit"
                    WHITESPACE@56..57 " "
                    L_BRACE@57..58 "{"
                    WHITESPACE@58..59 " "
                    ENTRY@59..73
                      TARGET@59..61
                        KEY@59..61
                          IDENT@59..61 "hp"
                      COLON@61..62 ":"
                      WHITESPACE@62..63 " "
                      BINARY_EXPR@63..73
                        REFERENCE@63..69
                          AMP@63..64 "&"
                          IDENT@64..69 "level"
                        WHITESPACE@69..70 " "
                        STAR@70..71 "*"
                        WHITESPACE@71..72 " "
                        LITERAL@72..73
                          INT@72..73 "2"
                    COMMA@73..74 ","
                    WHITESPACE@74..75 " "
                    ENTRY@75..101
                      TARGET@75..98
                        KEY@75..76
                          IDENT@75..76 "n"
                        VARIANT@76..98
                          L_ANGLE@76..77 "<"
                          COND_BINARY@77..97
                            COND_COMPARE@77..89
                              L_PAREN@77..78 "("
                              UNIT_NAME@78..83
                                IDENT@78..83 "level"
                              WHITESPACE@83..84 " "
                              R_ANGLE@84..85 ">"
                              EQ@85..86 "="
                              WHITESPACE@86..87 " "
                              LITERAL@87..88
                                INT@87..88 "1"
                              R_PAREN@88..89 ")"
                            WHITESPACE@89..90 " "
                            AMP@90..91 "&"
                            WHITESPACE@91..92 " "
                            COND_NAME@92..97
                              IDENT@92..97 "elite"
                          R_ANGLE@97..98 ">"
                      COLON@98..99 ":"
                      WHITESPACE@99..100 " "
                      LITERAL@100..101
                        INT@100..101 "1"
                    WHITESPACE@101..102 " "
                    R_BRACE@102..103 "}"
              COMMA@103..104 ","
        "#]],
    );
}

#[test]
fn resolvable_bounds() {
    check(
        "a: \\l in 0..=2 | -1..1 | -4, b in true -> 1",
        expect![[r#"
            DOCUMENT@0..43
              ENTRY@0..43
                TARGET@0..1
                  KEY@0..1
                    IDENT@0..1 "a"
                COLON@1..2 ":"
                WHITESPACE@2..3 " "
                RESOLVABLE@3..43
                  BACKSLASH@3..4 "\\"
                  PARAM@4..27
                    IDENT@4..5 "l"
                    WHITESPACE@5..6 " "
                    IN_KW@6..8 "in"
                    WHITESPACE@8..9 " "
                    PARAM_ALT@9..14
                      INT@9..10 "0"
                      DOT2@10..12 ".."
                      EQ@12..13 "="
                      INT@13..14 "2"
                    WHITESPACE@14..15 " "
                    PIPE@15..16 "|"
                    WHITESPACE@16..17 " "
                    PARAM_ALT@17..22
                      MINUS@17..18 "-"
                      INT@18..19 "1"
                      DOT2@19..21 ".."
                      INT@21..22 "1"
                    WHITESPACE@22..23 " "
                    PIPE@23..24 "|"
                    WHITESPACE@24..25 " "
                    PARAM_ALT@25..27
                      MINUS@25..26 "-"
                      INT@26..27 "4"
                  COMMA@27..28 ","
                  WHITESPACE@28..29 " "
                  PARAM@29..38
                    IDENT@29..30 "b"
                    WHITESPACE@30..31 " "
                    IN_KW@31..33 "in"
                    WHITESPACE@33..34 " "
                    PARAM_ALT@34..38
                      TRUE_KW@34..38 "true"
                  WHITESPACE@38..39 " "
                  ARROW@39..41 "->"
                  WHITESPACE@41..42 " "
                  LITERAL@42..43
                    INT@42..43 "1"
        "#]],
    );
}

#[test]
fn resolvable_errors() {
    check(
        "a: \\l in 1.5, m in 'c' -> 1, b: \\ -> 2, c: \\x in 1 2",
        expect![[r#"
            DOCUMENT@0..52
              ENTRY@0..27
                TARGET@0..1
                  KEY@0..1
                    IDENT@0..1 "a"
                COLON@1..2 ":"
                WHITESPACE@2..3 " "
                RESOLVABLE@3..27
                  BACKSLASH@3..4 "\\"
                  PARAM@4..12
                    IDENT@4..5 "l"
                    WHITESPACE@5..6 " "
                    IN_KW@6..8 "in"
                    WHITESPACE@8..9 " "
                    PARAM_ALT@9..12
                      FLOAT@9..12 "1.5"
                  COMMA@12..13 ","
                  WHITESPACE@13..14 " "
                  PARAM@14..22
                    IDENT@14..15 "m"
                    WHITESPACE@15..16 " "
                    IN_KW@16..18 "in"
                    WHITESPACE@18..19 " "
                    PARAM_ALT@19..22
                      CHAR@19..22 "'c'"
                  WHITESPACE@22..23 " "
                  ARROW@23..25 "->"
                  WHITESPACE@25..26 " "
                  LITERAL@26..27
                    INT@26..27 "1"
              COMMA@27..28 ","
              WHITESPACE@28..29 " "
              ENTRY@29..38
                TARGET@29..30
                  KEY@29..30
                    IDENT@29..30 "b"
                COLON@30..31 ":"
                WHITESPACE@31..32 " "
                RESOLVABLE@32..38
                  BACKSLASH@32..33 "\\"
                  WHITESPACE@33..34 " "
                  ARROW@34..36 "->"
                  WHITESPACE@36..37 " "
                  LITERAL@37..38
                    INT@37..38 "2"
              COMMA@38..39 ","
              WHITESPACE@39..40 " "
              ENTRY@40..52
                TARGET@40..41
                  KEY@40..41
                    IDENT@40..41 "c"
                COLON@41..42 ":"
                WHITESPACE@42..43 " "
                RESOLVABLE@43..52
                  BACKSLASH@43..44 "\\"
                  PARAM@44..50
                    IDENT@44..45 "x"
                    WHITESPACE@45..46 " "
                    IN_KW@46..48 "in"
                    WHITESPACE@48..49 " "
                    PARAM_ALT@49..50
                      INT@49..50 "1"
                  WHITESPACE@50..51 " "
                  ERROR@51..52
                    INT@51..52 "2"
            error 9..12: a parameter cannot take floats: its values must be few and exact
            error 19..22: a parameter takes integers, strings or booleans, not chars
            error 33..33: expected a parameter name
            error 50..50: expected `->`
            error 52..52: expected the resolvable's value after `->`
        "#]],
    );
}

#[test]
fn a_resolvable_header_over_lines() {
    let parse = crol_syntax::parse("a: \\level in 0..3,\n    elite\n    -> 1\nb: 2");
    assert!(parse.errors().is_empty(), "{:?}", parse.errors());
}

#[test]
fn comparisons_in_conditions() {
    check(
        "a<(l == 2) | (k != \"a\") | (l + 1 < $max * 2) | (-l <= 0) | (l > 1) | (l >= 1)>: 1, b<(a | b)>: 2",
        expect![[r#"
            DOCUMENT@0..96
              ENTRY@0..81
                TARGET@0..78
                  KEY@0..1
                    IDENT@0..1 "a"
                  VARIANT@1..78
                    L_ANGLE@1..2 "<"
                    COND_BINARY@2..77
                      COND_BINARY@2..66
                        COND_BINARY@2..56
                          COND_BINARY@2..44
                            COND_BINARY@2..23
                              COND_COMPARE@2..10
                                L_PAREN@2..3 "("
                                UNIT_NAME@3..4
                                  IDENT@3..4 "l"
                                WHITESPACE@4..5 " "
                                EQ@5..6 "="
                                EQ@6..7 "="
                                WHITESPACE@7..8 " "
                                LITERAL@8..9
                                  INT@8..9 "2"
                                R_PAREN@9..10 ")"
                              WHITESPACE@10..11 " "
                              PIPE@11..12 "|"
                              WHITESPACE@12..13 " "
                              COND_COMPARE@13..23
                                L_PAREN@13..14 "("
                                UNIT_NAME@14..15
                                  IDENT@14..15 "k"
                                WHITESPACE@15..16 " "
                                BANG@16..17 "!"
                                EQ@17..18 "="
                                WHITESPACE@18..19 " "
                                LITERAL@19..22
                                  STRING@19..22 "\"a\""
                                R_PAREN@22..23 ")"
                            WHITESPACE@23..24 " "
                            PIPE@24..25 "|"
                            WHITESPACE@25..26 " "
                            COND_COMPARE@26..44
                              L_PAREN@26..27 "("
                              BINARY_EXPR@27..32
                                UNIT_NAME@27..28
                                  IDENT@27..28 "l"
                                WHITESPACE@28..29 " "
                                PLUS@29..30 "+"
                                WHITESPACE@30..31 " "
                                LITERAL@31..32
                                  INT@31..32 "1"
                              WHITESPACE@32..33 " "
                              L_ANGLE@33..34 "<"
                              WHITESPACE@34..35 " "
                              BINARY_EXPR@35..43
                                CONSTANT@35..39
                                  DOLLAR@35..36 "$"
                                  IDENT@36..39 "max"
                                WHITESPACE@39..40 " "
                                STAR@40..41 "*"
                                WHITESPACE@41..42 " "
                                LITERAL@42..43
                                  INT@42..43 "2"
                              R_PAREN@43..44 ")"
                          WHITESPACE@44..45 " "
                          PIPE@45..46 "|"
                          WHITESPACE@46..47 " "
                          COND_COMPARE@47..56
                            L_PAREN@47..48 "("
                            PREFIX_EXPR@48..50
                              MINUS@48..49 "-"
                              UNIT_NAME@49..50
                                IDENT@49..50 "l"
                            WHITESPACE@50..51 " "
                            L_ANGLE@51..52 "<"
                            EQ@52..53 "="
                            WHITESPACE@53..54 " "
                            LITERAL@54..55
                              INT@54..55 "0"
                            R_PAREN@55..56 ")"
                        WHITESPACE@56..57 " "
                        PIPE@57..58 "|"
                        WHITESPACE@58..59 " "
                        COND_COMPARE@59..66
                          L_PAREN@59..60 "("
                          UNIT_NAME@60..61
                            IDENT@60..61 "l"
                          WHITESPACE@61..62 " "
                          R_ANGLE@62..63 ">"
                          WHITESPACE@63..64 " "
                          LITERAL@64..65
                            INT@64..65 "1"
                          R_PAREN@65..66 ")"
                      WHITESPACE@66..67 " "
                      PIPE@67..68 "|"
                      WHITESPACE@68..69 " "
                      COND_COMPARE@69..77
                        L_PAREN@69..70 "("
                        UNIT_NAME@70..71
                          IDENT@70..71 "l"
                        WHITESPACE@71..72 " "
                        R_ANGLE@72..73 ">"
                        EQ@73..74 "="
                        WHITESPACE@74..75 " "
                        LITERAL@75..76
                          INT@75..76 "1"
                        R_PAREN@76..77 ")"
                    R_ANGLE@77..78 ">"
                COLON@78..79 ":"
                WHITESPACE@79..80 " "
                LITERAL@80..81
                  INT@80..81 "1"
              COMMA@81..82 ","
              WHITESPACE@82..83 " "
              ENTRY@83..96
                TARGET@83..93
                  KEY@83..84
                    IDENT@83..84 "b"
                  VARIANT@84..93
                    L_ANGLE@84..85 "<"
                    COND_PAREN@85..92
                      L_PAREN@85..86 "("
                      COND_BINARY@86..91
                        COND_NAME@86..87
                          IDENT@86..87 "a"
                        WHITESPACE@87..88 " "
                        PIPE@88..89 "|"
                        WHITESPACE@89..90 " "
                        COND_NAME@90..91
                          IDENT@90..91 "b"
                      R_PAREN@91..92 ")"
                    R_ANGLE@92..93 ">"
                COLON@93..94 ":"
                WHITESPACE@94..95 " "
                LITERAL@95..96
                  INT@95..96 "2"
        "#]],
    );
}

#[test]
fn comparison_errors() {
    check(
        "a<(l = 2)>: 1, b<(1 < l < 3)>: 2, c<(&l > 1)>: 3, d<(l)>: 4",
        expect![[r#"
            DOCUMENT@0..59
              ENTRY@0..13
                TARGET@0..10
                  KEY@0..1
                    IDENT@0..1 "a"
                  VARIANT@1..10
                    L_ANGLE@1..2 "<"
                    COND_COMPARE@2..9
                      L_PAREN@2..3 "("
                      UNIT_NAME@3..4
                        IDENT@3..4 "l"
                      WHITESPACE@4..5 " "
                      EQ@5..6 "="
                      WHITESPACE@6..7 " "
                      LITERAL@7..8
                        INT@7..8 "2"
                      R_PAREN@8..9 ")"
                    R_ANGLE@9..10 ">"
                COLON@10..11 ":"
                WHITESPACE@11..12 " "
                LITERAL@12..13
                  INT@12..13 "1"
              COMMA@13..14 ","
              WHITESPACE@14..15 " "
              ENTRY@15..32
                TARGET@15..29
                  KEY@15..16
                    IDENT@15..16 "b"
                  VARIANT@16..29
                    L_ANGLE@16..17 "<"
                    COND_COMPARE@17..28
                      L_PAREN@17..18 "("
                      LITERAL@18..19
                        INT@18..19 "1"
                      WHITESPACE@19..20 " "
                      L_ANGLE@20..21 "<"
                      WHITESPACE@21..22 " "
                      UNIT_NAME@22..23
                        IDENT@22..23 "l"
                      WHITESPACE@23..24 " "
                      ERROR@24..27
                        L_ANGLE@24..25 "<"
                        WHITESPACE@25..26 " "
                        INT@26..27 "3"
                      R_PAREN@27..28 ")"
                    R_ANGLE@28..29 ">"
                COLON@29..30 ":"
                WHITESPACE@30..31 " "
                LITERAL@31..32
                  INT@31..32 "2"
              COMMA@32..33 ","
              WHITESPACE@33..34 " "
              ENTRY@34..48
                TARGET@34..45
                  KEY@34..35
                    IDENT@34..35 "c"
                  VARIANT@35..45
                    L_ANGLE@35..36 "<"
                    COND_COMPARE@36..44
                      L_PAREN@36..37 "("
                      REFERENCE@37..39
                        AMP@37..38 "&"
                        IDENT@38..39 "l"
                      WHITESPACE@39..40 " "
                      R_ANGLE@40..41 ">"
                      WHITESPACE@41..42 " "
                      LITERAL@42..43
                        INT@42..43 "1"
                      R_PAREN@43..44 ")"
                    R_ANGLE@44..45 ">"
                COLON@45..46 ":"
                WHITESPACE@46..47 " "
                LITERAL@47..48
                  INT@47..48 "3"
              COMMA@48..49 ","
              WHITESPACE@49..50 " "
              ENTRY@50..59
                TARGET@50..56
                  KEY@50..51
                    IDENT@50..51 "d"
                  VARIANT@51..56
                    L_ANGLE@51..52 "<"
                    COND_PAREN@52..55
                      L_PAREN@52..53 "("
                      COND_NAME@53..54
                        IDENT@53..54 "l"
                      R_PAREN@54..55 ")"
                    R_ANGLE@55..56 ">"
                COLON@56..57 ":"
                WHITESPACE@57..58 " "
                LITERAL@58..59
                  INT@58..59 "4"
            error 5..6: equality is written `==`
            error 24..25: comparisons do not chain: write `(a < b) & (b < c)`
            error 37..38: a condition names a parameter bare: write `level`, not `&level`; data cannot be compared there
        "#]],
    );
}
