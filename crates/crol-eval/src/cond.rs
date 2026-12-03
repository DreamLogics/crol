//! Variant conditions (`SPEC.md` 8.2, 8.3), and the conditions on a
//! resolvable's parameters among them (`SPEC.md` 6.8).

use std::cmp::Ordering;
use std::sync::Arc;

use crate::constants::Constants;
use crate::ir::{Comparison, ParamValue};
use crate::source::Span;
use crate::value::ValueKind;
use crate::variants::{Context, VariantId, Variants};

/// A condition as written, with variant names.
#[derive(Debug, Clone)]
pub(crate) enum Cond {
    Name(Arc<str>, Span),
    /// A boolean parameter on its own: `<elite>` (`SPEC.md` 6.8).
    Param(Arc<str>, Span),
    /// `(level >= 1)`
    Compare(Arc<Compare>),
    Not(Box<Cond>),
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
    Xor(Box<Cond>, Box<Cond>),
}

/// A comparison in a condition: `(level + 1 >= $min)`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Compare {
    pub(crate) op: Comparison,
    pub(crate) lhs: Operand,
    pub(crate) rhs: Operand,
    pub(crate) span: Span,
}

/// An operand of a comparison: parameters, literals and constants, with
/// arithmetic. No data: which entries apply must not depend on evaluated
/// values (`SPEC.md` 6.8).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Operand {
    Param(Arc<str>, Span),
    Constant(Arc<str>, Span),
    Literal(Scalar, Span),
    Neg(Box<Operand>, Span),
    Arith(Arith, Box<Operand>, Box<Operand>, Span),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arith {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl Arith {
    fn symbol(self) -> &'static str {
        match self {
            Arith::Add => "+",
            Arith::Sub => "-",
            Arith::Mul => "*",
            Arith::Div => "/",
            Arith::Rem => "%",
        }
    }
}

/// What an operand evaluates to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Scalar {
    Int(i128),
    Float(f64),
    Str(Arc<str>),
    Char(char),
    Bool(bool),
}

impl Scalar {
    fn kind_name(&self) -> &'static str {
        match self {
            Scalar::Int(_) => "an integer",
            Scalar::Float(_) => "a float",
            Scalar::Str(_) => "a string",
            Scalar::Char(_) => "a char",
            Scalar::Bool(_) => "a boolean",
        }
    }

    fn from_param(value: &ParamValue) -> Scalar {
        match value {
            ParamValue::Int(i) => Scalar::Int(*i),
            ParamValue::Str(s) => Scalar::Str(s.clone()),
            ParamValue::Bool(b) => Scalar::Bool(*b),
        }
    }
}

impl std::fmt::Display for Scalar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Scalar::Int(i) => write!(f, "{i}"),
            Scalar::Float(x) => f.write_str(&crate::value::format_float(*x)),
            Scalar::Str(s) => f.write_str(&crate::value::quote(s)),
            Scalar::Char(c) => f.write_str(&crate::value::quote_char(*c)),
            Scalar::Bool(b) => write!(f, "{b}"),
        }
    }
}

impl std::fmt::Display for Operand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Operand::Param(name, _) => f.write_str(name),
            Operand::Constant(name, _) => write!(f, "${name}"),
            Operand::Literal(value, _) => write!(f, "{value}"),
            Operand::Neg(operand, _) => match &**operand {
                Operand::Arith(..) => write!(f, "-({operand})"),
                _ => write!(f, "-{operand}"),
            },
            Operand::Arith(op, a, b, _) => {
                let inner = |o: &Operand, f: &mut std::fmt::Formatter<'_>| match o {
                    Operand::Arith(..) => write!(f, "({o})"),
                    _ => write!(f, "{o}"),
                };
                inner(a, f)?;
                write!(f, " {} ", op.symbol())?;
                inner(b, f)
            }
        }
    }
}

impl std::fmt::Display for Compare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({} {} {})", self.lhs, self.op.symbol(), self.rhs)
    }
}

impl Operand {
    /// The constants it reads.
    pub(crate) fn constants<'a>(&'a self, out: &mut Vec<&'a Arc<str>>) {
        match self {
            Operand::Constant(name, _) => out.push(name),
            Operand::Param(..) | Operand::Literal(..) => {}
            Operand::Neg(o, _) => o.constants(out),
            Operand::Arith(_, a, b, _) => {
                a.constants(out);
                b.constants(out);
            }
        }
    }

    fn value(&self, params: &dyn Fn(&str) -> Option<ParamValue>, constants: &Constants) -> Atom {
        match self {
            Operand::Param(name, _) => match params(name) {
                Some(value) => Atom::Value(Scalar::from_param(&value)),
                None => Atom::Absent,
            },
            Operand::Constant(name, span) => match constants.get(name).map(|v| &v.kind) {
                Some(ValueKind::Int(i)) => Atom::Value(Scalar::Int(*i)),
                Some(ValueKind::Float(x)) => Atom::Value(Scalar::Float(*x)),
                Some(ValueKind::String(s)) => Atom::Value(Scalar::Str(s.clone())),
                Some(ValueKind::Char(c)) => Atom::Value(Scalar::Char(*c)),
                Some(ValueKind::Bool(b)) => Atom::Value(Scalar::Bool(*b)),
                Some(other) => Atom::Error(
                    *span,
                    format!(
                        "a condition compares numbers, strings, chars and booleans; `${name}` is {}",
                        other.kind_name()
                    ),
                ),
                None if constants.is_failed(name) => Atom::Absent,
                None => Atom::Error(*span, constants.absent_message(name)),
            },
            Operand::Literal(value, _) => Atom::Value(value.clone()),
            Operand::Neg(operand, span) => match operand.value(params, constants) {
                Atom::Value(Scalar::Int(i)) => match i.checked_neg() {
                    Some(n) => Atom::Value(Scalar::Int(n)),
                    None => Atom::Error(*span, "-: integer overflow".to_owned()),
                },
                Atom::Value(Scalar::Float(x)) => Atom::Value(Scalar::Float(-x)),
                Atom::Value(other) => {
                    Atom::Error(*span, format!("-: cannot negate {}", other.kind_name()))
                }
                other => other,
            },
            Operand::Arith(op, a, b, span) => {
                let (a, b) = match (a.value(params, constants), b.value(params, constants)) {
                    (Atom::Value(a), Atom::Value(b)) => (a, b),
                    (Atom::Error(s, m), _) | (_, Atom::Error(s, m)) => return Atom::Error(s, m),
                    _ => return Atom::Absent,
                };
                arith(*op, a, b, *span)
            }
        }
    }
}

fn arith(op: Arith, a: Scalar, b: Scalar, span: Span) -> Atom {
    let symbol = op.symbol();
    match (a, b) {
        (Scalar::Int(x), Scalar::Int(y)) => {
            let result = match op {
                Arith::Add => x.checked_add(y),
                Arith::Sub => x.checked_sub(y),
                Arith::Mul => x.checked_mul(y),
                Arith::Div if y == 0 => {
                    return Atom::Error(span, "/: division by zero".to_owned());
                }
                Arith::Rem if y == 0 => {
                    return Atom::Error(span, "%: division by zero".to_owned());
                }
                Arith::Div => x.checked_div(y),
                Arith::Rem => x.checked_rem(y),
            };
            match result {
                Some(n) => Atom::Value(Scalar::Int(n)),
                None => Atom::Error(span, format!("{symbol}: integer overflow")),
            }
        }
        (a @ (Scalar::Int(_) | Scalar::Float(_)), b @ (Scalar::Int(_) | Scalar::Float(_))) => {
            let float = |s: Scalar| match s {
                Scalar::Int(i) => i as f64,
                Scalar::Float(x) => x,
                _ => unreachable!(),
            };
            let (x, y) = (float(a), float(b));
            let result = match op {
                Arith::Add => x + y,
                Arith::Sub => x - y,
                Arith::Mul => x * y,
                Arith::Div => x / y,
                Arith::Rem => x % y,
            };
            if result.is_finite() {
                Atom::Value(Scalar::Float(result))
            } else {
                Atom::Error(span, format!("{symbol}: the result is not a finite number"))
            }
        }
        (Scalar::Str(x), Scalar::Str(y)) if op == Arith::Add => {
            Atom::Value(Scalar::Str(format!("{x}{y}").into()))
        }
        (a, b) => Atom::Error(
            span,
            format!(
                "{symbol}: cannot combine {} with {}",
                a.kind_name(),
                b.kind_name()
            ),
        ),
    }
}

/// Orders two scalars as a comparison does (`SPEC.md` 6.7): numbers as
/// numbers, an integer and a float as floats, strings and chars by code
/// point, booleans with booleans.
pub(crate) fn compare_scalars(a: &Scalar, b: &Scalar) -> Result<Ordering, String> {
    Ok(match (a, b) {
        (Scalar::Int(x), Scalar::Int(y)) => x.cmp(y),
        (Scalar::Int(_) | Scalar::Float(_), Scalar::Int(_) | Scalar::Float(_)) => {
            let float = |s: &Scalar| match *s {
                Scalar::Int(i) => i as f64,
                Scalar::Float(x) => x,
                _ => unreachable!(),
            };
            float(a).total_cmp(&float(b))
        }
        (Scalar::Str(x), Scalar::Str(y)) => x.cmp(y),
        (Scalar::Char(x), Scalar::Char(y)) => x.cmp(y),
        (Scalar::Bool(x), Scalar::Bool(y)) => x.cmp(y),
        _ => {
            return Err(format!(
                "cannot compare {} with {}",
                a.kind_name(),
                b.kind_name()
            ));
        }
    })
}

/// What an atom of a condition comes to.
enum Atom {
    Value(Scalar),
    /// A parameter the alternative does not have.
    Absent,
    Error(Span, String),
}

impl Cond {
    /// `a & b`, where `None` is the base condition that always holds.
    pub(crate) fn and(a: Option<&Cond>, b: Option<&Cond>) -> Option<Cond> {
        match (a, b) {
            (None, None) => None,
            (Some(c), None) | (None, Some(c)) => Some(c.clone()),
            (Some(a), Some(b)) => Some(Cond::And(Box::new(a.clone()), Box::new(b.clone()))),
        }
    }

    /// Every variant name in the condition, with its span.
    pub(crate) fn names(&self, out: &mut Vec<(Arc<str>, Span)>) {
        match self {
            Cond::Name(name, span) => out.push((name.clone(), *span)),
            Cond::Param(..) | Cond::Compare(_) => {}
            Cond::Not(c) => c.names(out),
            Cond::And(a, b) | Cond::Or(a, b) | Cond::Xor(a, b) => {
                a.names(out);
                b.names(out);
            }
        }
    }

    /// Every constant a comparison in the condition reads.
    pub(crate) fn constants(&self, out: &mut Vec<Arc<str>>) {
        match self {
            Cond::Compare(compare) => {
                let mut found = Vec::new();
                compare.lhs.constants(&mut found);
                compare.rhs.constants(&mut found);
                out.extend(found.into_iter().cloned());
            }
            Cond::Name(..) | Cond::Param(..) => {}
            Cond::Not(c) => c.constants(out),
            Cond::And(a, b) | Cond::Or(a, b) | Cond::Xor(a, b) => {
                a.constants(out);
                b.constants(out);
            }
        }
    }

    /// Resolves names to variants; every name must be declared.
    pub(crate) fn resolve(&self, variants: &Variants) -> Option<Resolved> {
        Some(match self {
            Cond::Name(name, _) => Resolved::Name(variants.id(name)?),
            Cond::Param(name, _) => Resolved::Param(name.clone()),
            Cond::Compare(compare) => Resolved::Compare(compare.clone()),
            Cond::Not(c) => Resolved::Not(Box::new(c.resolve(variants)?)),
            Cond::And(a, b) => Resolved::And(
                Box::new(a.resolve(variants)?),
                Box::new(b.resolve(variants)?),
            ),
            Cond::Or(a, b) => Resolved::Or(
                Box::new(a.resolve(variants)?),
                Box::new(b.resolve(variants)?),
            ),
            Cond::Xor(a, b) => Resolved::Xor(
                Box::new(a.resolve(variants)?),
                Box::new(b.resolve(variants)?),
            ),
        })
    }
}

impl std::fmt::Display for Cond {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let operand = |c: &Cond, f: &mut std::fmt::Formatter<'_>| match c {
            Cond::Name(..) | Cond::Param(..) | Cond::Compare(_) | Cond::Not(_) => write!(f, "{c}"),
            _ => write!(f, "({c})"),
        };
        match self {
            Cond::Name(name, _) | Cond::Param(name, _) => f.write_str(name),
            Cond::Compare(compare) => write!(f, "{compare}"),
            Cond::Not(c) => {
                f.write_str("!")?;
                operand(c, f)
            }
            Cond::And(a, b) | Cond::Or(a, b) | Cond::Xor(a, b) => {
                let op = match self {
                    Cond::And(..) => "&",
                    Cond::Or(..) => "|",
                    _ => "^",
                };
                operand(a, f)?;
                write!(f, " {op} ")?;
                operand(b, f)
            }
        }
    }
}

/// A condition with names resolved to variants.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Resolved {
    Name(VariantId),
    Param(Arc<str>),
    Compare(Arc<Compare>),
    Not(Box<Resolved>),
    And(Box<Resolved>, Box<Resolved>),
    Or(Box<Resolved>, Box<Resolved>),
    Xor(Box<Resolved>, Box<Resolved>),
}

/// The parameters a condition is evaluated with.
#[derive(Clone, Copy)]
pub(crate) enum Params<'a> {
    /// None: a condition on a parameter does not hold.
    None,
    /// Not known: a condition on a parameter may hold or not.
    Unknown,
    /// An alternative's: the value of each parameter it has, and the
    /// constants comparisons read.
    Given(&'a dyn Fn(&str) -> Option<ParamValue>, &'a Constants),
}

/// A comparison that could not be evaluated: its span and why.
pub(crate) type CondError = (Span, String);

impl Resolved {
    /// Whether the condition holds in a context, where no parameter is
    /// given.
    pub(crate) fn holds(&self, context: &Context) -> bool {
        self.eval(context, Params::None, &mut None) == Some(true)
    }

    /// Whether the condition can hold in a context, for some values of the
    /// parameters it names.
    pub(crate) fn may_hold(&self, context: &Context) -> bool {
        self.eval(context, Params::Unknown, &mut None) != Some(false)
    }

    /// Whether the condition holds in a context and an alternative; a
    /// comparison that fails is false, and its error is in `error`.
    pub(crate) fn holds_with(
        &self,
        context: &Context,
        params: &dyn Fn(&str) -> Option<ParamValue>,
        constants: &Constants,
        error: &mut Option<CondError>,
    ) -> bool {
        self.eval(context, Params::Given(params, constants), error) == Some(true)
    }

    /// Whether the condition names a parameter.
    pub(crate) fn has_params(&self) -> bool {
        match self {
            Resolved::Param(_) | Resolved::Compare(_) => true,
            Resolved::Name(_) => false,
            Resolved::Not(c) => c.has_params(),
            Resolved::And(a, b) | Resolved::Or(a, b) | Resolved::Xor(a, b) => {
                a.has_params() || b.has_params()
            }
        }
    }

    /// Whether the condition names a variant.
    pub(crate) fn has_variants(&self) -> bool {
        match self {
            Resolved::Name(_) => true,
            Resolved::Param(_) | Resolved::Compare(_) => false,
            Resolved::Not(c) => c.has_variants(),
            Resolved::And(a, b) | Resolved::Or(a, b) | Resolved::Xor(a, b) => {
                a.has_variants() || b.has_variants()
            }
        }
    }

    /// Three-valued: `None` where it depends on parameters not known.
    fn eval(
        &self,
        context: &Context,
        params: Params<'_>,
        error: &mut Option<CondError>,
    ) -> Option<bool> {
        match self {
            Resolved::Name(id) => Some(context.is_active(*id)),
            Resolved::Param(name) => match params {
                Params::None => Some(false),
                Params::Unknown => None,
                Params::Given(lookup, _) => Some(match lookup(name) {
                    Some(ParamValue::Bool(b)) => b,
                    Some(other) => {
                        error.get_or_insert_with(|| {
                            (
                                Span::detached(),
                                format!(
                                    "the parameter `{name}` is {}, not a boolean, so it is no condition on its own; compare it: `({name} == ...)`",
                                    other.kind_name()
                                ),
                            )
                        });
                        false
                    }
                    None => false,
                }),
            },
            Resolved::Compare(compare) => match params {
                Params::None => Some(false),
                Params::Unknown => None,
                Params::Given(lookup, constants) => {
                    let lhs = compare.lhs.value(lookup, constants);
                    let rhs = compare.rhs.value(lookup, constants);
                    Some(match (lhs, rhs) {
                        (Atom::Value(a), Atom::Value(b)) => match compare_scalars(&a, &b) {
                            Ok(ordering) => compare.op.holds(ordering),
                            Err(message) => {
                                let symbol = compare.op.symbol();
                                error.get_or_insert((compare.span, format!("{symbol}: {message}")));
                                false
                            }
                        },
                        (Atom::Error(span, message), _) | (_, Atom::Error(span, message)) => {
                            error.get_or_insert((span, message));
                            false
                        }
                        _ => false,
                    })
                }
            },
            Resolved::Not(c) => c.eval(context, params, error).map(|b| !b),
            Resolved::And(a, b) => {
                match (
                    a.eval(context, params, error),
                    b.eval(context, params, error),
                ) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                }
            }
            Resolved::Or(a, b) => {
                match (
                    a.eval(context, params, error),
                    b.eval(context, params, error),
                ) {
                    (Some(true), _) | (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                }
            }
            Resolved::Xor(a, b) => {
                match (
                    a.eval(context, params, error),
                    b.eval(context, params, error),
                ) {
                    (Some(x), Some(y)) => Some(x != y),
                    _ => None,
                }
            }
        }
    }

    /// Specificity, like CSS selectors (`SPEC.md` 8.3). A parameter or a
    /// comparison counts 1, like a variant with no parent (`SPEC.md` 6.8).
    pub(crate) fn specificity(&self, variants: &Variants) -> usize {
        match self {
            Resolved::Name(id) => 1 + variants.depth(*id),
            Resolved::Param(_) | Resolved::Compare(_) => 1,
            Resolved::Not(_) => 0,
            Resolved::And(a, b) => a.specificity(variants) + b.specificity(variants),
            Resolved::Or(a, b) | Resolved::Xor(a, b) => {
                a.specificity(variants).min(b.specificity(variants))
            }
        }
    }

    /// A canonical text for the condition, the same for conditions that
    /// differ only in the order of operands and in parentheses.
    pub(crate) fn normalized(&self) -> String {
        fn flatten<'a>(c: &'a Resolved, op: u8, out: &mut Vec<&'a Resolved>) {
            match (c, op) {
                (Resolved::And(a, b), 0) | (Resolved::Or(a, b), 1) | (Resolved::Xor(a, b), 2) => {
                    flatten(a, op, out);
                    flatten(b, op, out);
                }
                _ => out.push(c),
            }
        }
        let (op, symbol) = match self {
            Resolved::Name(id) => return id.to_string(),
            Resolved::Param(name) => return format!("${name}"),
            Resolved::Compare(compare) => return compare.to_string(),
            Resolved::Not(c) => return format!("!({})", c.normalized()),
            Resolved::And(..) => (0, "&"),
            Resolved::Or(..) => (1, "|"),
            Resolved::Xor(..) => (2, "^"),
        };
        let mut operands = Vec::new();
        flatten(self, op, &mut operands);
        let mut parts: Vec<String> = operands.iter().map(|c| c.normalized()).collect();
        parts.sort();
        format!("({})", parts.join(symbol))
    }
}
