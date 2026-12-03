//! A typed view of the syntax tree.
//!
//! Every AST type wraps a [`SyntaxNode`] of one kind and gives typed access
//! to its parts. Parts are optional because the tree of a document with
//! syntax errors may lack them.

use crate::SyntaxKind::{self, *};
use crate::{SyntaxNode, SyntaxToken};

/// A typed view of a syntax node.
pub trait AstNode: Sized {
    /// Whether nodes of `kind` can be viewed as this type.
    fn can_cast(kind: SyntaxKind) -> bool;
    /// Views `node` as this type, if it has the right kind.
    fn cast(node: SyntaxNode) -> Option<Self>;
    /// The underlying node.
    fn syntax(&self) -> &SyntaxNode;
}

macro_rules! ast_node {
    ($(#[$meta:meta])* $name:ident, $kind:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(SyntaxNode);

        impl AstNode for $name {
            fn can_cast(kind: SyntaxKind) -> bool {
                kind == $kind
            }

            fn cast(node: SyntaxNode) -> Option<Self> {
                Self::can_cast(node.kind()).then(|| Self(node))
            }

            fn syntax(&self) -> &SyntaxNode {
                &self.0
            }
        }
    };
}

macro_rules! ast_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident($ty:ident)),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        #[allow(missing_docs)]
        pub enum $name {
            $($variant($ty),)*
        }

        impl AstNode for $name {
            fn can_cast(kind: SyntaxKind) -> bool {
                $($ty::can_cast(kind))||*
            }

            fn cast(node: SyntaxNode) -> Option<Self> {
                $(if $ty::can_cast(node.kind()) {
                    return Some(Self::$variant($ty(node)));
                })*
                None
            }

            fn syntax(&self) -> &SyntaxNode {
                match self {
                    $(Self::$variant(it) => it.syntax(),)*
                }
            }
        }
    };
}

fn child<N: AstNode>(parent: &SyntaxNode) -> Option<N> {
    parent.children().find_map(N::cast)
}

fn children<N: AstNode>(parent: &SyntaxNode) -> impl Iterator<Item = N> + use<N> {
    parent.children().filter_map(N::cast)
}

fn token(parent: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    parent
        .children_with_tokens()
        .filter_map(|it| it.into_token())
        .find(|it| it.kind() == kind)
}

fn tokens(parent: &SyntaxNode, kind: SyntaxKind) -> impl Iterator<Item = SyntaxToken> + use<> {
    parent
        .children_with_tokens()
        .filter_map(|it| it.into_token())
        .filter(move |it| it.kind() == kind)
}

/// The first token that is not trivia.
fn first_token(parent: &SyntaxNode) -> Option<SyntaxToken> {
    parent
        .children_with_tokens()
        .filter_map(|it| it.into_token())
        .find(|it| !it.kind().is_trivia())
}

// ---- Documents ----

ast_node!(
    /// A whole document: attributes, then entries or one expression.
    Document,
    DOCUMENT
);

impl Document {
    /// The document attributes, `#![...]`, before the first entry.
    pub fn attributes(&self) -> impl Iterator<Item = Attribute> + use<> {
        children(&self.0)
    }

    /// The entries, if the document is written as entries (`SPEC.md` 4).
    pub fn entries(&self) -> impl Iterator<Item = AnyEntry> + use<> {
        children(&self.0)
    }

    /// The expression, if the document is one expression.
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }

    /// The document's doc comment: its `//!` lines before anything but
    /// comments (`SPEC.md` 2.2).
    pub fn docs(&self) -> Option<String> {
        let mut lines = Vec::new();
        for element in self.0.children_with_tokens() {
            let Some(token) = element.as_token() else {
                break;
            };
            if !token.kind().is_trivia() {
                break;
            }
            if token.kind() == LINE_COMMENT
                && let Some(line) = token.text().strip_prefix("//!")
            {
                lines.push(doc_line(line).to_owned());
            }
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// A doc comment's line, after its `///` or `//!`.
fn doc_line(line: &str) -> &str {
    line.strip_prefix(' ').unwrap_or(line).trim_end()
}

/// The doc comment of an entry: the `///` lines directly above it, each on a
/// line of its own (`SPEC.md` 2.2). A blank line or any other comment ends it.
pub fn doc_comment(entry: &SyntaxNode) -> Option<String> {
    let starts_line = |element: Option<crate::SyntaxElement>| {
        element.is_none_or(|e| {
            e.as_token()
                .is_some_and(|t| t.kind() == WHITESPACE && t.text().contains('\n'))
        })
    };
    let mut lines = Vec::new();
    let mut at = entry.prev_sibling_or_token();
    while let Some(element) = at {
        let token = element.as_token()?.clone();
        match token.kind() {
            WHITESPACE if token.text().matches('\n').count() == 1 => {}
            LINE_COMMENT => {
                let doc = token.text().strip_prefix("///");
                let Some(line) = doc.filter(|line| !line.starts_with('/')) else {
                    break;
                };
                if !starts_line(token.prev_sibling_or_token()) {
                    break;
                }
                lines.push(doc_line(line).to_owned());
            }
            _ => break,
        }
        at = token.prev_sibling_or_token();
    }
    lines.reverse();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

ast_node!(
    /// `#![...]`
    Attribute,
    ATTRIBUTE
);

ast_enum!(
    /// What a document attribute is.
    AttributeKind {
        Use(UseAttr),
        Schema(SchemaAttr),
        Type(TypeAttr),
        Extends(ExtendsAttr),
        Variant(VariantAttr),
    }
);

impl Attribute {
    /// The attribute inside the brackets, if it is a known one.
    pub fn kind(&self) -> Option<AttributeKind> {
        child(&self.0)
    }
}

ast_node!(
    /// `use(a::B, c::D as E)`
    UseAttr,
    USE_ATTR
);

impl UseAttr {
    /// The paths in the attribute.
    pub fn paths(&self) -> impl Iterator<Item = UsePath> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `app::net::Config`, `app::Pair<u32, String> as Pair`
    UsePath,
    USE_PATH
);

impl UsePath {
    /// The segments of the path; the last is the type's name.
    pub fn segments(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        tokens(&self.0, IDENT)
    }

    /// The type arguments, for a generic type.
    pub fn type_args(&self) -> Option<TypeArgList> {
        child(&self.0)
    }

    /// The alias after `as`.
    pub fn alias(&self) -> Option<SyntaxToken> {
        child::<UseAlias>(&self.0).and_then(|alias| token(&alias.0, IDENT))
    }
}

ast_node!(
    /// `as Alias`
    UseAlias,
    USE_ALIAS
);

ast_node!(
    /// `<A, B>`
    TypeArgList,
    TYPE_ARG_LIST
);

impl TypeArgList {
    /// The type arguments.
    pub fn args(&self) -> impl Iterator<Item = TypeExpr> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// A type expression: `u32`, `app::Pair<A, B>`, `[T; 3]`, `(A, B)`
    /// (`SPEC.md` 6.1.2).
    TypeExpr,
    TYPE_EXPR
);

/// The form of a type expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeForm {
    /// `a::B<...>`: a name, with type arguments if it has them.
    Path,
    /// `[T; n]`
    Array,
    /// `(A, B)`, `()`, or `(A)`, which is `A`.
    Tuple,
}

impl TypeExpr {
    /// Which form the expression has.
    pub fn form(&self) -> TypeForm {
        match self.0.first_token().map(|t| t.kind()) {
            Some(L_BRACK) => TypeForm::Array,
            Some(L_PAREN) => TypeForm::Tuple,
            _ => TypeForm::Path,
        }
    }

    /// The segments of the type's path, for a path.
    pub fn segments(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        tokens(&self.0, IDENT)
    }

    /// The type arguments of a path.
    pub fn type_args(&self) -> Option<TypeArgList> {
        child(&self.0)
    }

    /// The element type of an array, or the elements of a tuple.
    pub fn elements(&self) -> impl Iterator<Item = TypeExpr> + use<> {
        children(&self.0)
    }

    /// Whether a tuple has a `,`: `(A,)` is a tuple, `(A)` is `A`.
    pub fn has_comma(&self) -> bool {
        token(&self.0, COMMA).is_some()
    }

    /// The length of an array.
    pub fn length(&self) -> Option<SyntaxToken> {
        token(&self.0, INT)
    }
}

ast_node!(
    /// `#[type(...)]` before a value bind, or `#[scope]` before a value bind
    /// or an entry (`SPEC.md` 6.1.2).
    EntryAttr,
    ENTRY_ATTR
);

impl EntryAttr {
    /// Whether it is `#[scope]`.
    pub fn is_scope(&self) -> bool {
        token(&self.0, SCOPE_KW).is_some()
    }

    /// The type, for `#[type(...)]`.
    pub fn type_ref(&self) -> Option<TypeRef> {
        token(&self.0, TYPE_KW)?;
        child(&self.0)
    }
}

ast_node!(
    /// A type expression and the steps into it: `Foo.bar.[]`.
    TypeRef,
    TYPE_REF
);

impl TypeRef {
    /// The type the steps start from.
    pub fn ty(&self) -> Option<TypeExpr> {
        child(&self.0)
    }

    /// The steps, in order.
    pub fn steps(&self) -> impl Iterator<Item = TypeStep> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `.field`, `.0` or `.[]` in a type reference.
    TypeStep,
    TYPE_STEP
);

/// What a [`TypeStep`] steps into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeStepKind {
    /// `.field`
    Field(SyntaxToken),
    /// `.0`
    Index(SyntaxToken),
    /// `.[]`
    Element,
}

impl TypeStep {
    /// What the step steps into; `None` if it is incomplete.
    pub fn kind(&self) -> Option<TypeStepKind> {
        if let Some(name) = token(&self.0, IDENT) {
            Some(TypeStepKind::Field(name))
        } else if let Some(index) = token(&self.0, INT) {
            Some(TypeStepKind::Index(index))
        } else {
            (token(&self.0, L_BRACK).is_some() && token(&self.0, R_BRACK).is_some())
                .then_some(TypeStepKind::Element)
        }
    }
}

ast_node!(
    /// `schema(::crol::schema)` or `schema("https://...")`
    SchemaAttr,
    SCHEMA_ATTR
);

impl SchemaAttr {
    /// The schema's module path, for a file.
    pub fn module_path(&self) -> Option<ModulePath> {
        child(&self.0)
    }

    /// The string, for a URL or a crate.
    pub fn string(&self) -> Option<SyntaxToken> {
        token(&self.0, STRING).or_else(|| token(&self.0, RAW_STRING))
    }
}

ast_node!(
    /// `type(Name)`
    TypeAttr,
    TYPE_ATTR
);

impl TypeAttr {
    /// The type name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }
}

ast_node!(
    /// `extends(super::defaults)`
    ExtendsAttr,
    EXTENDS_ATTR
);

impl ExtendsAttr {
    /// The module path of the extended documents.
    pub fn module_path(&self) -> Option<ModulePath> {
        child(&self.0)
    }
}

ast_node!(
    /// `variant(civ: empire)`
    VariantAttr,
    VARIANT_ATTR
);

impl VariantAttr {
    /// The open group the variant joins.
    pub fn group(&self) -> Option<SyntaxToken> {
        tokens(&self.0, IDENT).next()
    }

    /// The variant's name.
    pub fn name(&self) -> Option<SyntaxToken> {
        tokens(&self.0, IDENT).nth(1)
    }
}

ast_node!(
    /// A module path (`SPEC.md` 4.2): `::a::b`, `super::a`, `a::b`.
    ModulePath,
    MODULE_PATH
);

/// Where a module path starts (`SPEC.md` 4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModulePathStart {
    /// `::a`: the root directory.
    Root,
    /// `a`: the directory of the document.
    Here,
    /// `super::a`, `super::super::a`, ...: that many directories up.
    Super(usize),
}

impl ModulePath {
    /// Where the path starts.
    pub fn start(&self) -> ModulePathStart {
        if first_token(&self.0).is_some_and(|t| t.kind() == COLON2) {
            return ModulePathStart::Root;
        }
        match tokens(&self.0, SUPER_KW).count() {
            0 => ModulePathStart::Here,
            n => ModulePathStart::Super(n),
        }
    }

    /// The names after the start; every one but the last is a directory.
    pub fn segments(&self) -> impl Iterator<Item = SyntaxToken> + use<> {
        tokens(&self.0, IDENT)
    }
}

// ---- Entries ----

ast_enum!(
    /// Any entry of a document, block or variant block (`SPEC.md` 5).
    AnyEntry {
        Entry(Entry),
        Remove(RemoveEntry),
        ValueBind(ValueBind),
        VariantBlock(VariantBlock),
        Spread(Spread),
        Defaults(Defaults),
    }
);

ast_node!(
    /// `target: expr`, `+target: expr`, `?target: expr` or `^target: expr`,
    /// optionally with a bind before it.
    Entry,
    ENTRY
);

/// The operation of an [`Entry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryOp {
    /// `target: expr`
    Set,
    /// `+target: expr`
    Declare,
    /// `?target: expr`
    Ensure,
    /// `^target: expr`: a set that never merges (`SPEC.md` 5.2).
    Replace,
}

impl Entry {
    /// The bind, `name =`, before the entry.
    pub fn bind(&self) -> Option<Bind> {
        child(&self.0)
    }

    /// Whether `#[scope]` is before the entry (`SPEC.md` 6.1.2).
    pub fn is_scope(&self) -> bool {
        children::<EntryAttr>(&self.0).any(|attr| attr.is_scope())
    }

    /// The entry's operation.
    pub fn op(&self) -> EntryOp {
        match self.op_token().map(|t| t.kind()) {
            Some(PLUS) => EntryOp::Declare,
            Some(QUESTION) => EntryOp::Ensure,
            Some(CARET) => EntryOp::Replace,
            _ => EntryOp::Set,
        }
    }

    /// The `+`, `?` or `^` token, if any.
    pub fn op_token(&self) -> Option<SyntaxToken> {
        let mut found: Option<SyntaxToken> = None;
        for token in self
            .0
            .children_with_tokens()
            .filter_map(|it| it.into_token())
        {
            let rank = |kind| [CARET, QUESTION, PLUS].iter().position(|k| *k == kind);
            if let Some(new) = rank(token.kind())
                && found.as_ref().is_none_or(|f| rank(f.kind()) < Some(new))
            {
                found = Some(token);
            }
        }
        found
    }

    /// The `!` that seals the target (`SPEC.md` 5.4), if any.
    pub fn seal_token(&self) -> Option<SyntaxToken> {
        token(&self.0, BANG)
    }

    /// Whether the entry seals its target (`SPEC.md` 5.4): `!key: e`,
    /// `+!key: e`, `?!key: e` or `^!key: e`.
    pub fn is_sealed(&self) -> bool {
        self.seal_token().is_some()
    }

    /// The target.
    pub fn target(&self) -> Option<Target> {
        child(&self.0)
    }

    /// The value.
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

ast_node!(
    /// `name =`, before an entry (`SPEC.md` 6.1.1).
    Bind,
    BIND
);

impl Bind {
    /// The bind's name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }
}

ast_node!(
    /// `-target`, or `-?target`
    RemoveEntry,
    REMOVE_ENTRY
);

impl RemoveEntry {
    /// `-?target`: the target need not be set.
    pub fn if_set(&self) -> bool {
        token(&self.0, QUESTION).is_some()
    }

    /// `-!target`, `-?!target`: the target is sealed as unset (`SPEC.md`
    /// 5.4).
    pub fn is_sealed(&self) -> bool {
        token(&self.0, BANG).is_some()
    }

    /// A bind before the entry, which is an error.
    pub fn bind(&self) -> Option<Bind> {
        child(&self.0)
    }

    /// The target to remove.
    pub fn target(&self) -> Option<Target> {
        child(&self.0)
    }
}

ast_node!(
    /// `name := expr` (`SPEC.md` 6.1.2)
    ValueBind,
    VALUE_BIND
);

impl ValueBind {
    /// The `#[type(...)]` before the bind; the first, if there are more.
    pub fn attr(&self) -> Option<EntryAttr> {
        children::<EntryAttr>(&self.0).find(|attr| !attr.is_scope())
    }

    /// Whether `#[scope]` is before the bind (`SPEC.md` 6.1.2).
    pub fn is_scope(&self) -> bool {
        children::<EntryAttr>(&self.0).any(|attr| attr.is_scope())
    }

    /// The bound name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }

    /// The bound value.
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

ast_node!(
    /// `<c> { entries }` (`SPEC.md` 8.2)
    VariantBlock,
    VARIANT_BLOCK
);

impl VariantBlock {
    /// A bind before the block, which is an error.
    pub fn bind(&self) -> Option<Bind> {
        child(&self.0)
    }

    /// The condition.
    pub fn variant(&self) -> Option<Variant> {
        child(&self.0)
    }

    /// The entries inside the braces.
    pub fn entries(&self) -> impl Iterator<Item = AnyEntry> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `..operand` (`SPEC.md` 5.2)
    Spread,
    SPREAD
);

impl Spread {
    /// A bind before the spread, which is an error.
    pub fn bind(&self) -> Option<Bind> {
        child(&self.0)
    }

    /// The value spread in.
    pub fn operand(&self) -> Option<Expr> {
        child(&self.0)
    }
}

ast_node!(
    /// `..`: fields left out take their defaults (`SPEC.md` 10.3).
    Defaults,
    DEFAULTS
);

impl Defaults {
    /// A bind before the marker, which is an error.
    pub fn bind(&self) -> Option<Bind> {
        child(&self.0)
    }
}

// ---- Targets and selectors ----

ast_node!(
    /// A key followed by selectors (`SPEC.md` 5.1).
    Target,
    TARGET
);

/// Whether a `?` directly follows a step of a target (`SPEC.md` 5.1).
fn before_question(node: &SyntaxNode) -> bool {
    node.next_sibling_or_token()
        .is_some_and(|next| next.kind() == QUESTION)
}

impl Target {
    /// The key.
    pub fn key(&self) -> Option<Key> {
        child(&self.0)
    }

    /// The selectors after the key.
    pub fn selectors(&self) -> impl Iterator<Item = Selector> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// The key a target starts with: an identifier, a string, an integer,
    /// an accessor or an id.
    Key,
    KEY
);

impl Key {
    /// Whether the key has a `?` after it: `a?.b` (`SPEC.md` 5.1).
    pub fn is_optional(&self) -> bool {
        before_question(self.syntax())
    }

    /// The identifier, string or integer token, if the key is not an
    /// accessor.
    pub fn token(&self) -> Option<SyntaxToken> {
        first_token(&self.0)
    }

    /// The accessor, for a key written `[...]`.
    pub fn accessor(&self) -> Option<Accessor> {
        child(&self.0)
    }

    /// The id, for an id key: `@name` (`SPEC.md` 3.1). In `@a.b: 1`, the
    /// selectors after the key are the id's own keys.
    pub fn id(&self) -> Option<IdExpr> {
        child(&self.0)
    }
}

ast_enum!(
    /// A selector in a target or after an expression.
    Selector {
        Field(FieldSelector),
        Index(IndexSelector),
        Accessor(Accessor),
        Variant(Variant),
        Parent(ParentSelector),
    }
);

ast_node!(
    /// `.name`
    FieldSelector,
    FIELD_SELECTOR
);

impl Selector {
    /// Whether the selector has a `?` after it: `a.b?.c` (`SPEC.md` 5.1).
    pub fn is_optional(&self) -> bool {
        before_question(self.syntax())
    }
}

impl FieldSelector {
    /// The field's name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }

    /// The id, for an id key: `.@name` (`SPEC.md` 5.1). The selectors after
    /// it are the id's own keys.
    pub fn id(&self) -> Option<IdExpr> {
        child(&self.0)
    }
}

ast_node!(
    /// `.0`
    IndexSelector,
    INDEX_SELECTOR
);

impl IndexSelector {
    /// The index token.
    pub fn index(&self) -> Option<SyntaxToken> {
        token(&self.0, INT)
    }
}

ast_node!(
    /// `[key]`
    Accessor,
    ACCESSOR
);

impl Accessor {
    /// The string or integer inside the brackets.
    pub fn key(&self) -> Option<SyntaxToken> {
        [STRING, RAW_STRING, INT]
            .into_iter()
            .find_map(|kind| token(&self.0, kind))
    }

    /// Whether the integer inside has a `-`.
    pub fn is_negative(&self) -> bool {
        token(&self.0, MINUS).is_some()
    }

    /// The id inside the brackets, for an id key: `[@name]` (`SPEC.md`
    /// 5.1).
    pub fn id(&self) -> Option<IdExpr> {
        child(&self.0)
    }

    /// The id's own keys, after it inside the brackets: `.b` in `[@a.b]`.
    pub fn id_selectors(&self) -> impl Iterator<Item = Selector> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `.&parent` where it is not allowed; always an error.
    ParentSelector,
    PARENT_SELECTOR
);

// ---- Variants ----

ast_node!(
    /// `<condition + condition>` (`SPEC.md` 8.2, 8.4)
    Variant,
    VARIANT
);

impl Variant {
    /// The conditions of the `+` list; usually just one.
    pub fn conditions(&self) -> impl Iterator<Item = Condition> + use<> {
        children(&self.0)
    }
}

ast_enum!(
    /// A variant condition.
    Condition {
        Name(CondName),
        Not(CondNot),
        Binary(CondBinary),
        Paren(CondParen),
        Compare(CondCompare),
    }
);

ast_node!(
    /// `(level >= 1)`: a comparison of parameters, literals and constants
    /// (`SPEC.md` 6.8). A parameter in it is a [`UnitName`].
    CondCompare,
    COND_COMPARE
);

/// The operator of a [`CondCompare`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CompareOp {
    /// How the operator is written: `==`, `<=`.
    pub fn symbol(self) -> &'static str {
        match self {
            CompareOp::Eq => "==",
            CompareOp::Ne => "!=",
            CompareOp::Lt => "<",
            CompareOp::Le => "<=",
            CompareOp::Gt => ">",
            CompareOp::Ge => ">=",
        }
    }
}

impl CondCompare {
    /// The left operand.
    pub fn lhs(&self) -> Option<Expr> {
        children(&self.0).next()
    }

    /// The right operand.
    pub fn rhs(&self) -> Option<Expr> {
        children(&self.0).nth(1)
    }

    /// The operator's tokens: one, or two for `==`, `!=`, `<=` and `>=`.
    pub fn op_tokens(&self) -> Vec<SyntaxToken> {
        self.0
            .children_with_tokens()
            .filter_map(|it| it.into_token())
            .filter(|t| matches!(t.kind(), L_ANGLE | R_ANGLE | EQ | BANG))
            .collect()
    }

    /// The operator.
    pub fn op(&self) -> Option<CompareOp> {
        let kinds: Vec<SyntaxKind> = self.op_tokens().iter().map(|t| t.kind()).collect();
        Some(match kinds.as_slice() {
            [EQ, EQ] => CompareOp::Eq,
            [BANG, EQ] => CompareOp::Ne,
            [L_ANGLE] => CompareOp::Lt,
            [L_ANGLE, EQ] => CompareOp::Le,
            [R_ANGLE] => CompareOp::Gt,
            [R_ANGLE, EQ] => CompareOp::Ge,
            _ => return None,
        })
    }
}

ast_node!(
    /// A variant name.
    CondName,
    COND_NAME
);

impl CondName {
    /// The name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }
}

ast_node!(
    /// `!c`
    CondNot,
    COND_NOT
);

impl CondNot {
    /// The negated condition.
    pub fn operand(&self) -> Option<Condition> {
        child(&self.0)
    }
}

ast_node!(
    /// `a & b`, `a | b` or `a ^ b`
    CondBinary,
    COND_BINARY
);

/// The operator of a [`CondBinary`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CondOp {
    /// `&`: both hold.
    And,
    /// `|`: either holds.
    Or,
    /// `^`: exactly one holds.
    Xor,
}

impl CondBinary {
    /// The left operand.
    pub fn lhs(&self) -> Option<Condition> {
        children(&self.0).next()
    }

    /// The right operand.
    pub fn rhs(&self) -> Option<Condition> {
        children(&self.0).nth(1)
    }

    /// The operator.
    pub fn op(&self) -> Option<CondOp> {
        self.0
            .children_with_tokens()
            .filter_map(|it| it.into_token())
            .find_map(|t| match t.kind() {
                AMP => Some(CondOp::And),
                PIPE => Some(CondOp::Or),
                CARET => Some(CondOp::Xor),
                _ => None,
            })
    }
}

ast_node!(
    /// `(c)`
    CondParen,
    COND_PAREN
);

impl CondParen {
    /// The condition inside.
    pub fn inner(&self) -> Option<Condition> {
        child(&self.0)
    }
}

// ---- Expressions ----

ast_enum!(
    /// An expression (`SPEC.md` 6).
    Expr {
        Literal(Literal),
        Id(IdExpr),
        Reference(Reference),
        Constant(Constant),
        Resolvable(Resolvable),
        Block(Block),
        List(ListExpr),
        Tuple(TupleExpr),
        NamedTuple(NamedTuple),
        MacroCall(MacroCall),
        UnitName(UnitName),
        Paren(ParenExpr),
        Path(PathExpr),
        Prefix(PrefixExpr),
        Binary(BinaryExpr),
    }
);

ast_node!(
    /// A string, char, integer, float or boolean literal.
    Literal,
    LITERAL
);

impl Literal {
    /// The literal's token.
    pub fn token(&self) -> Option<SyntaxToken> {
        first_token(&self.0)
    }
}

ast_node!(
    /// `@name`, `@"text"` or `@::name` (`SPEC.md` 3.2). In `@a.b`, the
    /// selectors are a [`PathExpr`] around it.
    IdExpr,
    ID_EXPR
);

impl IdExpr {
    /// Whether it starts from the root: `@::name`.
    pub fn is_rooted(&self) -> bool {
        token(&self.0, COLON2).is_some()
    }

    /// The identifier or string after `@`.
    pub fn name(&self) -> Option<SyntaxToken> {
        [IDENT, STRING, RAW_STRING]
            .into_iter()
            .find_map(|kind| token(&self.0, kind))
    }
}

ast_node!(
    /// `&`, `&name`, `&self`, `&parent` (or `&super`), `&top`, `&root` or
    /// `&default` (`SPEC.md` 6.1)
    Reference,
    REFERENCE
);

/// What a [`Reference`] refers to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReferenceKind {
    /// `&`: the value below.
    Below,
    /// `&self`
    SelfValue,
    /// `&parent`, `&parent.&parent`, ...: the number of `parent`s. `&super`
    /// is another spelling of `&parent`.
    Parent(usize),
    /// `&top`: the root entry the reference is in.
    Top,
    /// `&root`
    Root,
    /// `&default`
    Default,
    /// `&name`: a bind or template.
    Bind(SyntaxToken),
}

impl Reference {
    /// What the reference refers to.
    pub fn kind(&self) -> ReferenceKind {
        let parents = tokens(&self.0, PARENT_KW).count();
        if parents > 0 {
            return ReferenceKind::Parent(parents);
        }
        let name = self
            .0
            .children_with_tokens()
            .filter_map(|it| it.into_token())
            .find(|t| matches!(t.kind(), IDENT | SELF_KW | TOP_KW | ROOT_KW | DEFAULT_KW));
        match name {
            None => ReferenceKind::Below,
            Some(t) => match t.kind() {
                SELF_KW => ReferenceKind::SelfValue,
                TOP_KW => ReferenceKind::Top,
                ROOT_KW => ReferenceKind::Root,
                DEFAULT_KW => ReferenceKind::Default,
                _ => ReferenceKind::Bind(t),
            },
        }
    }
}

ast_node!(
    /// `$name`: a constant the program gives (`SPEC.md` 6.1.4). In
    /// `$limits.cpu`, the selectors are a [`PathExpr`] around it.
    Constant,
    CONSTANT
);

impl Constant {
    /// The name after `$`.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }
}

ast_node!(
    /// `\level in 0..3, elite -> expr`: a value for every combination of a
    /// few bounded parameters (`SPEC.md` 6.8).
    Resolvable,
    RESOLVABLE
);

impl Resolvable {
    /// The parameters of the header, in order.
    pub fn params(&self) -> impl Iterator<Item = Param> + use<> {
        children(&self.0)
    }

    /// `->`
    pub fn arrow(&self) -> Option<SyntaxToken> {
        token(&self.0, ARROW)
    }

    /// The body, evaluated once for each alternative.
    pub fn body(&self) -> Option<Expr> {
        child(&self.0)
    }
}

ast_node!(
    /// `level in 0..3 | 5`, or a boolean's bare `elite`, in a resolvable's
    /// header.
    Param,
    PARAM
);

impl Param {
    /// The name.
    pub fn name(&self) -> Option<SyntaxToken> {
        first_token(&self.0).filter(|t| t.kind() == IDENT)
    }

    /// Whether it has `in` and a bound.
    pub fn has_bound(&self) -> bool {
        token(&self.0, IN_KW).is_some()
    }

    /// The alternatives of its bound, joined with `|`.
    pub fn alts(&self) -> impl Iterator<Item = ParamAlt> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `0..3`, `0..=2`, `-1`, `"a"` or `true` in a parameter's bound.
    ParamAlt,
    PARAM_ALT
);

/// What a [`ParamAlt`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamAltKind {
    /// An integer, as written, with its sign.
    Int(SyntaxToken, bool),
    /// `a..b` or `a..=b`: the bounds, each with its sign, and whether the
    /// end is in it.
    Range {
        /// The first value.
        start: (SyntaxToken, bool),
        /// The end.
        end: (SyntaxToken, bool),
        /// `..=`
        inclusive: bool,
    },
    /// A string, `true` or `false`, or a token that cannot bound a
    /// parameter, such as a float.
    Token(SyntaxToken),
}

impl ParamAlt {
    /// What it is; `None` where its tokens are missing.
    pub fn kind(&self) -> Option<ParamAltKind> {
        let tokens: Vec<SyntaxToken> = self
            .0
            .children_with_tokens()
            .filter_map(|it| it.into_token())
            .filter(|t| !t.kind().is_trivia())
            .collect();
        let mut ints = Vec::new();
        let mut negative = false;
        let mut dots = false;
        let mut inclusive = false;
        for token in &tokens {
            match token.kind() {
                MINUS => negative = true,
                INT => ints.push((token.clone(), std::mem::take(&mut negative))),
                DOT2 => dots = true,
                EQ => inclusive = true,
                _ => return Some(ParamAltKind::Token(token.clone())),
            }
        }
        match (ints.as_slice(), dots) {
            ([one], false) => Some(ParamAltKind::Int(one.0.clone(), one.1)),
            ([start, end], true) => Some(ParamAltKind::Range {
                start: start.clone(),
                end: end.clone(),
                inclusive,
            }),
            _ => None,
        }
    }
}

ast_node!(
    /// `Name? { entries }` (`SPEC.md` 5.2)
    Block,
    BLOCK
);

impl Block {
    /// The type name before the braces.
    pub fn type_name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }

    /// The entries inside the braces.
    pub fn entries(&self) -> impl Iterator<Item = AnyEntry> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `[a, b]`
    ListExpr,
    LIST_EXPR
);

impl ListExpr {
    /// The elements.
    pub fn elements(&self) -> impl Iterator<Item = Expr> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `()`, `(a,)`, `(a, b)`
    TupleExpr,
    TUPLE_EXPR
);

impl TupleExpr {
    /// The elements; none for the unit value `()`.
    pub fn elements(&self) -> impl Iterator<Item = Expr> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `round!(a)`
    MacroCall,
    MACRO_CALL
);

impl MacroCall {
    /// The macro's name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }

    /// The arguments.
    pub fn args(&self) -> impl Iterator<Item = Expr> + use<> {
        child::<ArgList>(&self.0)
            .into_iter()
            .flat_map(|args| children::<Expr>(&args.0))
    }
}

ast_node!(
    /// `Name(a, b)`
    NamedTuple,
    NAMED_TUPLE
);

impl NamedTuple {
    /// The name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }

    /// The elements of the payload.
    pub fn elements(&self) -> impl Iterator<Item = Expr> + use<> {
        child::<ArgList>(&self.0)
            .into_iter()
            .flat_map(|args| children::<Expr>(&args.0))
    }
}

ast_node!(
    /// The parenthesised payload of a [`NamedTuple`] or [`MacroCall`].
    ArgList,
    ARG_LIST
);

ast_node!(
    /// `None`, `Red`: a unit variant or unit struct.
    UnitName,
    UNIT_NAME
);

impl UnitName {
    /// The name.
    pub fn name(&self) -> Option<SyntaxToken> {
        token(&self.0, IDENT)
    }
}

ast_node!(
    /// `(expr)`
    ParenExpr,
    PAREN_EXPR
);

impl ParenExpr {
    /// The expression inside.
    pub fn inner(&self) -> Option<Expr> {
        child(&self.0)
    }
}

ast_node!(
    /// An expression followed by selectors: `&root.web.port`, `[1, 2][0]`.
    PathExpr,
    PATH_EXPR
);

impl PathExpr {
    /// The expression the selectors apply to.
    pub fn base(&self) -> Option<Expr> {
        child(&self.0)
    }

    /// The selectors.
    pub fn selectors(&self) -> impl Iterator<Item = Selector> + use<> {
        children(&self.0)
    }
}

ast_node!(
    /// `-expr` or `!expr`
    PrefixExpr,
    PREFIX_EXPR
);

impl PrefixExpr {
    /// The expression the operator applies to.
    pub fn operand(&self) -> Option<Expr> {
        child(&self.0)
    }

    /// Whether this is `!expr`, rather than `-expr`.
    pub fn is_not(&self) -> bool {
        self.0
            .children_with_tokens()
            .any(|element| element.kind() == SyntaxKind::BANG)
    }
}

ast_node!(
    /// `a op b`
    BinaryExpr,
    BINARY_EXPR
);

/// The operator of a [`BinaryExpr`] (`SPEC.md` 6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    /// `~`
    Merge,
    /// `~^`
    MergeShallow,
    /// `|`
    Union,
    /// `??`
    Fallback,
}

impl BinaryExpr {
    /// The left operand.
    pub fn lhs(&self) -> Option<Expr> {
        children(&self.0).next()
    }

    /// The right operand.
    pub fn rhs(&self) -> Option<Expr> {
        children(&self.0).nth(1)
    }

    /// The operator's token.
    pub fn op_token(&self) -> Option<SyntaxToken> {
        self.0
            .children_with_tokens()
            .filter_map(|it| it.into_token())
            .find(|t| !t.kind().is_trivia())
    }

    /// The operator.
    pub fn op(&self) -> Option<BinaryOp> {
        Some(match self.op_token()?.kind() {
            PLUS => BinaryOp::Add,
            MINUS => BinaryOp::Sub,
            STAR => BinaryOp::Mul,
            SLASH => BinaryOp::Div,
            PERCENT => BinaryOp::Rem,
            TILDE => BinaryOp::Merge,
            TILDE_CARET => BinaryOp::MergeShallow,
            PIPE => BinaryOp::Union,
            QUESTION2 => BinaryOp::Fallback,
            _ => return None,
        })
    }
}
