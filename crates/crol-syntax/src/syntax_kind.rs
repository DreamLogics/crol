//! The kinds of tokens and nodes in the syntax tree.

/// The kind of a token or node.
///
/// Tokens come first, then nodes. The names of nodes follow the grammar of
/// `SPEC.md` section 9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
#[allow(non_camel_case_types, missing_docs)]
pub enum SyntaxKind {
    // Trivia.
    WHITESPACE = 0,
    /// A leading byte order mark (`SPEC.md` 2.1).
    BOM,
    LINE_COMMENT,
    BLOCK_COMMENT,

    // Literals.
    IDENT,
    INT,
    FLOAT,
    STRING,
    RAW_STRING,
    CHAR,

    // Reserved words (`SPEC.md` 2.3).
    TRUE_KW,
    FALSE_KW,
    // Contextual keywords: the lexer produces `IDENT`, the parser remaps it.
    SELF_KW,
    PARENT_KW,
    ROOT_KW,
    TOP_KW,
    DEFAULT_KW,
    USE_KW,
    AS_KW,
    SCHEMA_KW,
    TYPE_KW,
    EXTENDS_KW,
    VARIANT_KW,
    SUPER_KW,
    SCOPE_KW,
    /// `in`, in a resolvable's header (`SPEC.md` 6.8).
    IN_KW,

    // Punctuation (`SPEC.md` 2.5).
    L_BRACE,
    R_BRACE,
    L_BRACK,
    R_BRACK,
    L_PAREN,
    R_PAREN,
    L_ANGLE,
    R_ANGLE,
    COMMA,
    COLON,
    SEMI,
    COLON2,
    COLON_EQ,
    DOT,
    DOT2,
    PLUS,
    MINUS,
    STAR,
    SLASH,
    PERCENT,
    TILDE,
    TILDE_CARET,
    PIPE,
    AMP,
    CARET,
    AT,
    QUESTION,
    QUESTION2,
    EQ,
    POUND,
    BANG,
    /// `$`, before a constant's name (`SPEC.md` 6.1.4).
    DOLLAR,
    /// `\`, which starts a resolvable (`SPEC.md` 6.8).
    BACKSLASH,
    /// `->`, which ends a resolvable's header.
    ARROW,

    /// Text the lexer could not make into a token.
    ERROR_TOKEN,

    // Nodes.
    /// A whole document.
    DOCUMENT,
    /// `#![...]`
    ATTRIBUTE,
    /// `use(a::B, c::D as E)`
    USE_ATTR,
    /// `schema(...)`
    SCHEMA_ATTR,
    /// `type(Name)`
    TYPE_ATTR,
    /// `extends(...)`
    EXTENDS_ATTR,
    /// `variant(group: name)`
    VARIANT_ATTR,
    /// `::a::b`, `super::a`, `a::b`
    MODULE_PATH,
    /// `app::net::Config<u32> as Alias`
    USE_PATH,
    /// `as Alias`
    USE_ALIAS,
    /// `<A, B>` in a use path or type expression.
    TYPE_ARG_LIST,
    /// A type expression: `u32`, `app::Pair<A, B>`, `[T; 3]`, `(A, B)`
    /// (`SPEC.md` 6.1.2).
    TYPE_EXPR,
    /// `#[type(...)]` before a value bind.
    ENTRY_ATTR,
    /// A type expression and the steps into it: `Foo.bar.[]`.
    TYPE_REF,
    /// `.field`, `.0` or `.[]` in a type reference.
    TYPE_STEP,

    /// `target: expr`, `+target: expr` or `?target: expr`, optionally bound.
    ENTRY,
    /// `-target`
    REMOVE_ENTRY,
    /// `name := expr`
    VALUE_BIND,
    /// `<c> { entries }`
    VARIANT_BLOCK,
    /// `..operand`
    SPREAD,
    /// `..`
    DEFAULTS,
    /// `name =` before an entry.
    BIND,

    /// A key followed by selectors.
    TARGET,
    /// The first part of a target: an identifier, string, integer or accessor.
    KEY,
    /// `.name`
    FIELD_SELECTOR,
    /// `.0`
    INDEX_SELECTOR,
    /// `[key]`
    ACCESSOR,
    /// `<condition + condition>` after a target or expression.
    VARIANT,
    /// `.&parent` in a position where it is not allowed.
    PARENT_SELECTOR,

    /// A variant name in a condition.
    COND_NAME,
    /// `!c`
    COND_NOT,
    /// `a & b`, `a | b`, `a ^ b`
    COND_BINARY,
    /// `(c)`
    COND_PAREN,
    /// `(level >= 1)`: a comparison of parameters (`SPEC.md` 6.8).
    COND_COMPARE,

    /// A string, char, integer, float or boolean literal.
    LITERAL,
    /// `@name` or `@"text"`
    ID_EXPR,
    /// `&`, `&name`, `&self`, `&parent.&parent`, `&root`, `&default`
    REFERENCE,
    /// `$name`: a constant the program gives (`SPEC.md` 6.1.4).
    CONSTANT,
    /// `\level in 0..3, elite -> expr`: a resolvable (`SPEC.md` 6.8).
    RESOLVABLE,
    /// `level in 0..3 | 5` or `elite` in a resolvable's header.
    PARAM,
    /// `0..3`, `0..=2`, `5`, `"a"` or `true` in a parameter's bound.
    PARAM_ALT,
    /// `Name? { entries }`
    BLOCK,
    /// `[a, b]`
    LIST_EXPR,
    /// `()`, `(a,)`, `(a, b)`
    TUPLE_EXPR,
    /// `Name(a, b)`
    NAMED_TUPLE,
    MACRO_CALL,
    /// `(a, b)` after a named tuple's name.
    ARG_LIST,
    /// `None`, `Red`
    UNIT_NAME,
    /// `(expr)`
    PAREN_EXPR,
    /// An expression followed by selectors: `&root.web.port`, `[1, 2][0]`.
    PATH_EXPR,
    /// `-expr`
    PREFIX_EXPR,
    /// `a + b`, `a ~ b`, `a | b`, ...
    BINARY_EXPR,

    /// Tokens the parser skipped while recovering from an error.
    ERROR,

    #[doc(hidden)]
    __LAST,
}

use SyntaxKind::*;

impl SyntaxKind {
    /// Whitespace, comments and the byte order mark.
    pub fn is_trivia(self) -> bool {
        matches!(self, WHITESPACE | BOM | LINE_COMMENT | BLOCK_COMMENT)
    }

    /// Reserved words and contextual keywords.
    pub fn is_keyword(self) -> bool {
        (TRUE_KW as u16..=SUPER_KW as u16).contains(&(self as u16))
    }

    /// Tokens, as opposed to nodes.
    pub fn is_token(self) -> bool {
        (self as u16) <= ERROR_TOKEN as u16
    }

    /// The contextual keyword spelled `text` that may follow `&`.
    pub(crate) fn reference_keyword(text: &str) -> Option<SyntaxKind> {
        Some(match text {
            "self" => SELF_KW,
            // `&super` is another spelling of `&parent`.
            "parent" | "super" => PARENT_KW,
            "root" => ROOT_KW,
            "top" => TOP_KW,
            "default" => DEFAULT_KW,
            _ => return None,
        })
    }
}

impl From<SyntaxKind> for rowan::SyntaxKind {
    fn from(kind: SyntaxKind) -> Self {
        rowan::SyntaxKind(kind as u16)
    }
}

/// The rowan language of CROL syntax trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CrolLanguage {}

impl rowan::Language for CrolLanguage {
    type Kind = SyntaxKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> SyntaxKind {
        assert!(raw.0 < __LAST as u16, "invalid syntax kind {}", raw.0);
        // Kinds are dense from 0 to `__LAST`; map through a table rather than
        // transmuting, since the crate forbids unsafe code.
        KINDS[raw.0 as usize]
    }

    fn kind_to_raw(kind: SyntaxKind) -> rowan::SyntaxKind {
        kind.into()
    }
}

const KINDS: [SyntaxKind; __LAST as usize] = [
    WHITESPACE,
    BOM,
    LINE_COMMENT,
    BLOCK_COMMENT,
    IDENT,
    INT,
    FLOAT,
    STRING,
    RAW_STRING,
    CHAR,
    TRUE_KW,
    FALSE_KW,
    SELF_KW,
    PARENT_KW,
    ROOT_KW,
    TOP_KW,
    DEFAULT_KW,
    USE_KW,
    AS_KW,
    SCHEMA_KW,
    TYPE_KW,
    EXTENDS_KW,
    VARIANT_KW,
    SUPER_KW,
    SCOPE_KW,
    IN_KW,
    L_BRACE,
    R_BRACE,
    L_BRACK,
    R_BRACK,
    L_PAREN,
    R_PAREN,
    L_ANGLE,
    R_ANGLE,
    COMMA,
    COLON,
    SEMI,
    COLON2,
    COLON_EQ,
    DOT,
    DOT2,
    PLUS,
    MINUS,
    STAR,
    SLASH,
    PERCENT,
    TILDE,
    TILDE_CARET,
    PIPE,
    AMP,
    CARET,
    AT,
    QUESTION,
    QUESTION2,
    EQ,
    POUND,
    BANG,
    DOLLAR,
    BACKSLASH,
    ARROW,
    ERROR_TOKEN,
    DOCUMENT,
    ATTRIBUTE,
    USE_ATTR,
    SCHEMA_ATTR,
    TYPE_ATTR,
    EXTENDS_ATTR,
    VARIANT_ATTR,
    MODULE_PATH,
    USE_PATH,
    USE_ALIAS,
    TYPE_ARG_LIST,
    TYPE_EXPR,
    ENTRY_ATTR,
    TYPE_REF,
    TYPE_STEP,
    ENTRY,
    REMOVE_ENTRY,
    VALUE_BIND,
    VARIANT_BLOCK,
    SPREAD,
    DEFAULTS,
    BIND,
    TARGET,
    KEY,
    FIELD_SELECTOR,
    INDEX_SELECTOR,
    ACCESSOR,
    VARIANT,
    PARENT_SELECTOR,
    COND_NAME,
    COND_NOT,
    COND_BINARY,
    COND_PAREN,
    COND_COMPARE,
    LITERAL,
    ID_EXPR,
    REFERENCE,
    CONSTANT,
    RESOLVABLE,
    PARAM,
    PARAM_ALT,
    BLOCK,
    LIST_EXPR,
    TUPLE_EXPR,
    NAMED_TUPLE,
    MACRO_CALL,
    ARG_LIST,
    UNIT_NAME,
    PAREN_EXPR,
    PATH_EXPR,
    PREFIX_EXPR,
    BINARY_EXPR,
    ERROR,
];

/// A node of the CROL syntax tree.
pub type SyntaxNode = rowan::SyntaxNode<CrolLanguage>;
/// A token of the CROL syntax tree.
pub type SyntaxToken = rowan::SyntaxToken<CrolLanguage>;
/// A node or a token.
pub type SyntaxElement = rowan::SyntaxElement<CrolLanguage>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_table_is_dense() {
        for (i, kind) in KINDS.iter().enumerate() {
            assert_eq!(*kind as usize, i, "{kind:?} is out of place");
        }
    }
}
