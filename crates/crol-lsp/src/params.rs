//! The parameters of resolvables (`SPEC.md` 6.8, 12.5): found in the syntax
//! tree, for completion, hover and semantic tokens.

use crol_syntax::ast::{self, AstNode};
use crol_syntax::{SyntaxKind, SyntaxNode, SyntaxToken, TextSize};

/// The parameters visible at `offset`: those of every resolvable whose body
/// holds it, innermost first.
pub(crate) fn visible(root: &SyntaxNode, offset: TextSize) -> Vec<ast::Param> {
    let token = root
        .token_at_offset(offset)
        .left_biased()
        .or_else(|| root.token_at_offset(offset).right_biased());
    let Some(token) = token else {
        return Vec::new();
    };
    in_bodies_around(&token, offset)
}

fn in_bodies_around(token: &SyntaxToken, offset: TextSize) -> Vec<ast::Param> {
    let mut out = Vec::new();
    for resolvable in token.parent_ancestors().filter_map(ast::Resolvable::cast) {
        let in_body = resolvable
            .arrow()
            .is_some_and(|arrow| arrow.text_range().end() <= offset);
        if in_body {
            out.extend(resolvable.params());
        }
    }
    out
}

/// How a header writes a parameter: `level in 0..3 | 5`, `elite`.
pub(crate) fn describe(param: &ast::Param) -> String {
    let name = param
        .name()
        .map_or_else(String::new, |n| n.text().to_owned());
    if !param.has_bound() {
        return name;
    }
    let alts: Vec<String> = param
        .alts()
        .map(|alt| {
            alt.syntax()
                .children_with_tokens()
                .filter_map(|it| it.into_token())
                .filter(|t| !t.kind().is_trivia())
                .map(|t| t.text().to_owned())
                .collect()
        })
        .collect();
    format!("{name} in {}", alts.join(" | "))
}

/// The header a parameter is in: `\level in 0..3, elite`.
pub(crate) fn header(param: &ast::Param) -> Option<String> {
    let resolvable = param.syntax().parent().and_then(ast::Resolvable::cast)?;
    let params: Vec<String> = resolvable.params().map(|p| describe(&p)).collect();
    Some(format!("\\{}", params.join(", ")))
}

/// What a name token is, if it is a parameter: where it is declared, if a
/// resolvable around it has it, or `None` inside for a comparison's operand
/// with no such resolvable, which names a parameter of what it patches.
pub(crate) fn of_token(token: &SyntaxToken) -> Option<Option<ast::Param>> {
    if token.kind() != SyntaxKind::IDENT {
        return None;
    }
    let parent = token.parent()?;
    let by_name = |name: &str| {
        in_bodies_around(token, token.text_range().start())
            .into_iter()
            .find(|p| p.name().is_some_and(|n| n.text() == name))
    };
    match parent.kind() {
        SyntaxKind::PARAM => {
            let param = ast::Param::cast(parent)?;
            let is_name = param.name().is_some_and(|n| n == *token);
            is_name.then_some(Some(param))
        }
        SyntaxKind::REFERENCE => by_name(token.text()).map(Some),
        SyntaxKind::COND_NAME => by_name(token.text()).map(Some),
        SyntaxKind::UNIT_NAME
            if parent
                .ancestors()
                .any(|n| n.kind() == SyntaxKind::COND_COMPARE) =>
        {
            Some(by_name(token.text()))
        }
        _ => None,
    }
}

/// Hover text for a parameter.
pub(crate) fn about(name: &str, param: Option<&ast::Param>) -> String {
    match param {
        Some(param) => {
            let mut text = format!("```crol\n{}\n```\n\nA parameter", describe(param));
            if let Some(header) = header(param) {
                text.push_str(&format!(" of the resolvable `{header} -> ...`"));
            }
            text.push_str(": in each alternative, one of these values (`SPEC.md` 6.8).");
            text
        }
        None => format!(
            "`{name}`: a parameter of the resolvable this entry patches, compared in each of its alternatives (`SPEC.md` 6.8)."
        ),
    }
}
