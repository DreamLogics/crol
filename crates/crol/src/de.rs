//! The serde `Deserializer` over evaluated values (`SPEC.md` 10.1 to 10.6).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::Arc;

use serde::de::{
    self, DeserializeSeed, EnumAccess, IntoDeserializer, MapAccess, SeqAccess, VariantAccess,
    Visitor,
};

use crol_eval::{IdPath, Key, Keyed, Sources, Value, ValueKind};

use crate::error::Error;
use crate::id::{ID_TOKEN, Id, IdUse};
use crate::id_or::{ID_OR_KEY, ID_OR_TOKEN};
use crate::raw::RAW_TOKEN;
use crate::resolvable::{ParamDeserializer, RESOLVABLE_TOKEN, describe_alternative};
use crate::resolve::{DataPath, DataStep, Resolver};
use crate::schema::{Field, SchemaFile, TypeDef, VariantShape};

/// Options of the deserializer (`SPEC.md` 10.7's `CrolConfig` fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Options {
    /// Any value is accepted where an `Option` is expected, as `Some`.
    pub(crate) implicit_some: bool,
    /// Keys a struct does not have are ignored instead of an error.
    pub(crate) allow_unknown_fields: bool,
    /// Every field must be written unless the value has `..`.
    pub(crate) require_complete: bool,
    /// What the schema says about structs, if there is one.
    pub(crate) structs: Option<Arc<Structs>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            implicit_some: true,
            allow_unknown_fields: false,
            require_complete: true,
            structs: None,
        }
    }
}

/// What a schema says about a struct or struct variant that serde does not
/// tell the deserializer.
#[derive(Debug, PartialEq, Eq)]
struct StructInfo {
    /// The names of each field, its own name first: serde gives every name
    /// a struct accepts, without saying which belong to one field.
    fields: Vec<Vec<String>>,
    /// `#[crol(explicit_defaults)]`.
    explicit_defaults: Option<bool>,
}

/// The structs and struct variants that have serde aliases or
/// `#[crol(explicit_defaults)]`, by serde name (`SPEC.md` 10.2).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Structs(HashMap<String, Vec<StructInfo>>);

impl Structs {
    pub(crate) fn from_schema(schema: &SchemaFile) -> Self {
        let mut structs = Self::default();
        let mut add = |name: &str,
                       fields: &indexmap::IndexMap<String, Field>,
                       explicit_defaults: Option<bool>| {
            if explicit_defaults.is_none() && fields.values().all(|f| f.aliases.is_empty()) {
                return;
            }
            let fields: Vec<Vec<String>> = fields
                .iter()
                .map(|(n, f)| std::iter::once(n).chain(&f.aliases).cloned().collect())
                .collect();
            let known = structs.0.entry(name.to_owned()).or_default();
            // Serde cannot tell types of one name and the same fields
            // apart: of their settings, the one that asks most holds.
            match known.iter_mut().find(|s| s.fields == fields) {
                Some(info) => {
                    info.explicit_defaults = info.explicit_defaults.max(explicit_defaults)
                }
                None => known.push(StructInfo {
                    fields,
                    explicit_defaults,
                }),
            }
        };
        for def in schema.types.values() {
            match def {
                TypeDef::Struct {
                    name,
                    fields,
                    explicit_defaults,
                    ..
                } => add(name, fields, *explicit_defaults),
                TypeDef::Enum { variants, .. } => {
                    for (name, variant) in variants {
                        if let VariantShape::Struct(fields) = &variant.shape {
                            add(name, fields, variant.explicit_defaults);
                        }
                    }
                }
                _ => {}
            }
        }
        structs
    }

    /// The struct `name` that accepts exactly `accepted`.
    fn find(&self, name: &str, accepted: &[&str]) -> Option<&StructInfo> {
        self.0.get(name)?.iter().find(|info| {
            info.fields.iter().map(Vec::len).sum::<usize>() == accepted.len()
                && info
                    .fields
                    .iter()
                    .flatten()
                    .all(|n| accepted.contains(&n.as_str()))
        })
    }
}

/// What names the type of a keyed value, from where its type is known down
/// to the value itself (`SPEC.md` 10.2): the newtype variant it is the
/// payload of, and the newtypes and transparent structs around it. The
/// deserializer gathers these from serde, and `crol::check` and the
/// resolver from the schema.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TypeNames<'n> {
    /// The newtype variant whose payload the value is: `V { ... }`
    /// deserializes as a newtype variant whose payload accepts the name `V`.
    variant: Option<&'n str>,
    /// The outermost newtype or transparent struct around the value.
    wrapper: Option<&'n str>,
    /// Whether one of those wrappers has the name the value is written with.
    fits: bool,
}

/// Whether the type name a keyed value is written with fits its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NameFit {
    /// It is the type's name, a wrapper's, or the newtype variant's.
    Fits,
    /// It is another name than the type's: an error, with its message.
    Mismatch(String),
    /// Nothing names the type: the value is a map and no more.
    Unnamed,
    /// The type is not known, or not one a block's name is checked against.
    Unknown,
}

impl<'n> TypeNames<'n> {
    /// The payload of the newtype variant `variant`.
    pub(crate) fn variant(variant: &'n str) -> Self {
        Self {
            variant: Some(variant),
            ..Self::default()
        }
    }

    /// Inside the newtype or transparent struct `name`, around a value
    /// written with the type name `written`. A wrapper with an empty name
    /// is one data never writes (`SPEC.md` 10.9).
    pub(crate) fn wrap(self, name: &'n str, written: Option<&str>) -> Self {
        if name.is_empty() {
            return self;
        }
        Self {
            wrapper: self.wrapper.or(Some(name)),
            fits: self.fits || written == Some(name),
            ..self
        }
    }

    fn accepts(&self, written: &str) -> bool {
        self.fits || self.variant == Some(written)
    }

    /// For a struct, or a variant with named fields, of the name `name`.
    pub(crate) fn of_struct(&self, name: &str, written: &str) -> NameFit {
        if written == name || self.accepts(written) {
            NameFit::Fits
        } else {
            NameFit::Mismatch(format!("expected a `{name}`, found a `{written}`"))
        }
    }

    /// For a map.
    pub(crate) fn of_map(&self, written: &str) -> NameFit {
        match self.wrapper {
            _ if self.accepts(written) => NameFit::Fits,
            Some(wrapper) => {
                NameFit::Mismatch(format!("`{written} {{ ... }}` is not a `{wrapper}`"))
            }
            None => NameFit::Unnamed,
        }
    }
}

/// What a type name on a map that nothing names is told (`SPEC.md` 10.2).
pub(crate) fn unnamed_map(written: &str) -> String {
    format!(
        "the type name `{written}` names nothing: this is a map, which has no type name; \
         write `{{ ... }}`"
    )
}

/// What every deserializer of one value shares.
pub(crate) struct Context<'a> {
    pub(crate) sources: &'a Sources,
    pub(crate) options: Options,
    pub(crate) ids: RefCell<Vec<IdUse>>,
    /// What ids resolve against (`SPEC.md` 10.5); without it, no id
    /// resolves.
    pub(crate) resolver: Option<Resolver<'a>>,
    /// What the schema says the type at each place is, for the type names
    /// serde does not give (`SPEC.md` 10.2): the data and its types, and how
    /// many steps of a place come before the root of that data.
    pub(crate) typed: Option<(Resolver<'a>, usize)>,
}

/// Where in the data we are, which a wrapper such as `Some(x)` adds a step
/// to, though the Rust path stays: `web.depends_on[0]`.
enum Place {
    Root,
    Step(Rc<Place>, DataStep),
}

impl Place {
    fn to_path(&self) -> DataPath {
        let mut steps = Vec::new();
        let mut node = self;
        while let Place::Step(parent, step) = node {
            steps.push(step.clone());
            node = parent;
        }
        steps.reverse();
        DataPath::new(steps)
    }
}

/// Where in the Rust value we are: `web.depends_on[0]`.
enum PathNode {
    Root,
    Key(Rc<PathNode>, Key),
    Index(Rc<PathNode>, usize),
    /// An alternative of a resolvable: `level = 2, elite = true`.
    Alternative(Rc<PathNode>, String),
}

fn describe(path: &PathNode) -> String {
    let mut parts = Vec::new();
    let mut node = path;
    loop {
        match node {
            PathNode::Root => break,
            PathNode::Alternative(parent, alternative) => {
                parts.push(format!(" ({alternative})"));
                node = parent;
            }
            PathNode::Key(parent, key) => {
                parts.push(match key {
                    Key::Str(s) if key.is_identifier() => format!(".{s}"),
                    key => format!("[{key}]"),
                });
                node = parent;
            }
            PathNode::Index(parent, i) => {
                parts.push(format!("[{i}]"));
                node = parent;
            }
        }
    }
    let mut out = String::new();
    for part in parts.iter().rev() {
        out.push_str(part);
    }
    out.strip_prefix('.').map(str::to_owned).unwrap_or(out)
}

/// Deserializes one value.
pub(crate) struct ValueDeserializer<'a> {
    value: &'a Value,
    context: &'a Context<'a>,
    path: Rc<PathNode>,
    place: Rc<Place>,
    /// What names this value's type so far (`SPEC.md` 10.2).
    names: TypeNames<'a>,
}

impl<'a> ValueDeserializer<'a> {
    pub(crate) fn new(value: &'a Value, context: &'a Context<'a>) -> Self {
        Self {
            value,
            context,
            path: Rc::new(PathNode::Root),
            place: Rc::new(Place::Root),
            names: TypeNames::default(),
        }
    }

    /// A deserializer for the value of the root key `key`.
    pub(crate) fn at_key(value: &'a Value, context: &'a Context<'a>, key: &str) -> Self {
        Self {
            value,
            context,
            path: Rc::new(PathNode::Key(Rc::new(PathNode::Root), Key::Str(key.into()))),
            place: Rc::new(Place::Step(
                Rc::new(Place::Root),
                DataStep::Key(Key::Str(key.into())),
            )),
            names: TypeNames::default(),
        }
    }

    /// A deserializer for what `path` reaches in this value: a key, an
    /// element, or with `PathNode::Root`, a wrapper's single element.
    fn child(&self, value: &'a Value, path: PathNode) -> ValueDeserializer<'a> {
        let step = match (&path, &self.value.kind) {
            (PathNode::Key(_, key), _) => DataStep::Key(key.clone()),
            (PathNode::Index(_, i), ValueKind::List(_)) => DataStep::Index(*i),
            (PathNode::Index(_, i), _) => DataStep::Element(*i),
            (PathNode::Root | PathNode::Alternative(..), _) => DataStep::Element(0),
        };
        ValueDeserializer {
            value,
            context: self.context,
            path: Rc::new(path),
            place: Rc::new(Place::Step(self.place.clone(), step)),
            names: TypeNames::default(),
        }
    }

    fn error(&self, message: impl Into<String>) -> Error {
        self.attach(Error::new(message))
    }

    /// Adds this value's span and path to an error that has none.
    fn attach(&self, error: Error) -> Error {
        error.at(self.context.sources, self.value.span, || {
            describe(&self.path)
        })
    }

    fn found(&self) -> String {
        match &self.value.kind {
            ValueKind::Int(i) => i.to_string(),
            ValueKind::Float(f) => crol_eval::format_float(*f),
            ValueKind::Bool(b) => b.to_string(),
            ValueKind::String(s) => crol_eval::quote(s),
            ValueKind::Char(c) => crol_eval::quote_char(*c),
            ValueKind::UnitName(n) => format!("`{n}`"),
            ValueKind::NamedTuple(n, _) => format!("`{n}(...)`"),
            ValueKind::Keyed(keyed) if keyed.name.is_some() => {
                format!("`{} {{ ... }}`", keyed.name.as_deref().unwrap_or_default())
            }
            kind => kind.kind_name().to_owned(),
        }
    }

    /// The text of the id this is, without `@`, for a hint.
    fn id_text(&self) -> String {
        match &self.value.kind {
            ValueKind::Id(id) => id.keys().join("."),
            _ => String::new(),
        }
    }

    fn expected(&self, what: &str) -> Error {
        self.error(format!("expected {what}, found {}", self.found()))
    }

    /// Records an id this value is.
    fn record_id(&self, id: &IdPath) {
        self.record_id_at(id, self.place.to_path());
    }

    /// Records an id that is the key of this value, an entry of a map. A key
    /// resolves at the map's place (`SPEC.md` 10.5).
    fn record_key_id(&self, id: &IdPath) {
        let place = match &*self.place {
            Place::Step(map, _) => map.to_path(),
            Place::Root => DataPath::root(),
        };
        self.record_id_at(id, place);
    }

    fn record_id_at(&self, id: &IdPath, place: DataPath) {
        let target = self
            .context
            .resolver
            .and_then(|resolver| resolver.resolve(id, &place));
        self.context.ids.borrow_mut().push(IdUse {
            id: Id::from_path(id),
            span: self.value.span,
            rust_path: describe(&self.path),
            target,
        });
    }

    fn int<T: TryFrom<i128>>(&self, what: &str) -> Result<T, Error> {
        match &self.value.kind {
            ValueKind::Int(i) => T::try_from(*i).map_err(|_| self.expected(what)),
            _ => Err(self.expected(what)),
        }
    }

    fn seq<V: Visitor<'a>>(&self, elements: &'a [Value], visitor: V) -> Result<V::Value, Error> {
        let mut access = SeqDeserializer {
            parent: self,
            elements: elements.iter().enumerate(),
        };
        let value = visitor.visit_seq(&mut access).map_err(|e| self.attach(e))?;
        if access.elements.len() > 0 {
            return Err(self.error(format!(
                "expected {} elements, found {}",
                elements.len() - access.elements.len(),
                elements.len()
            )));
        }
        Ok(value)
    }

    fn map<V: Visitor<'a>>(&self, keyed: &'a Keyed, visitor: V) -> Result<V::Value, Error> {
        let mut access = MapDeserializer {
            parent: self,
            entries: keyed.entries.iter(),
            value: None,
        };
        visitor.visit_map(&mut access).map_err(|e| self.attach(e))
    }

    /// The type name this value is written with, if it is a keyed value.
    fn written(&self) -> Option<&'a str> {
        match &self.value.kind {
            ValueKind::Keyed(keyed) => keyed.name.as_deref(),
            _ => None,
        }
    }

    /// The type name check of a keyed value that serde asks for as a map
    /// (`SPEC.md` 10.2): what it is inside a newtype, a transparent struct,
    /// or a struct with a flattened field. Serde names only the newtypes, so
    /// with a schema, the type the schema gives the place decides.
    fn check_map(&self, keyed: &Keyed) -> Result<(), Error> {
        let Some(written) = keyed.name.as_deref() else {
            return Ok(());
        };
        let fit = match self.names.of_map(written) {
            NameFit::Fits => NameFit::Fits,
            serde => match self.schema_name() {
                NameFit::Unknown => serde,
                schema => schema,
            },
        };
        match fit {
            NameFit::Mismatch(message) => Err(self.error(message)),
            // A name on a plain map is a warning, which the composer and
            // `crol::check` give: the deserializer has only errors.
            NameFit::Fits | NameFit::Unnamed | NameFit::Unknown => Ok(()),
        }
    }

    /// Whether this keyed value's type name fits the type the schema gives
    /// its place, if there is a schema that says.
    fn schema_name(&self) -> NameFit {
        let Some((typed, skip)) = &self.context.typed else {
            return NameFit::Unknown;
        };
        let place = self.place.to_path();
        typed.block_name(&DataPath::new(place.steps().iter().skip(*skip).cloned()))
    }

    /// The struct checks of `SPEC.md` 10.2.
    fn check_struct(&self, keyed: &Keyed, name: &str, fields: &[&str]) -> Result<(), Error> {
        if let Some(written) = &keyed.name
            && let NameFit::Mismatch(message) = self.names.of_struct(name, written)
            // It may be the name of a transparent struct around this one,
            // which only the schema knows.
            && self.schema_name() != NameFit::Fits
        {
            return Err(self.error(message));
        }
        for (key, value) in &keyed.entries {
            let field = match key {
                Key::Str(s) => s,
                Key::Int(i) => {
                    return Err(self
                        .child(value, PathNode::Key(self.path.clone(), key.clone()))
                        .error(format!("`{name}` has named fields; the key {i} is not one")));
                }
                Key::Id(id) => {
                    return Err(self
                        .child(value, PathNode::Key(self.path.clone(), key.clone()))
                        .error(format!(
                            "`{name}` has named fields; the id key `{id}` is not one: only a \
                             map keyed by `crol::Id` takes id keys"
                        )));
                }
            };
            if !self.context.options.allow_unknown_fields && !fields.contains(&field.as_ref()) {
                let mut message = format!("`{name}` has no field `{field}`");
                if !fields.is_empty() {
                    let _ = write!(message, "; its fields are `{}`", fields.join("`, `"));
                }
                return Err(self
                    .child(value, PathNode::Key(self.path.clone(), key.clone()))
                    .error(message));
            }
        }
        let options = &self.context.options;
        let info = options.structs.as_ref().and_then(|s| s.find(name, fields));
        // The type's setting, if the schema gives it, else the option's.
        let explicit = info
            .and_then(|i| i.explicit_defaults)
            .unwrap_or(options.require_complete);
        if explicit && !keyed.defaults {
            let present = |f: &str| {
                let key = Key::Str(f.into());
                keyed.entries.contains_key(&key) || keyed.defaulted.contains(&key)
            };
            // A field is written when one of its names is.
            let missing: Vec<&str> = match info {
                Some(info) => info
                    .fields
                    .iter()
                    .filter(|names| !names.iter().any(|n| present(n)))
                    .map(|names| names[0].as_str())
                    .collect(),
                None => fields.iter().copied().filter(|f| !present(f)).collect(),
            };
            if !missing.is_empty() {
                let s = if missing.len() == 1 { "" } else { "s" };
                return Err(self.error(format!(
                    "`{name}` is missing the field{s} `{}`; write {}, or end the block with `..` to leave out fields that have defaults",
                    missing.join("`, `"),
                    if missing.len() == 1 { "it" } else { "them" },
                )));
            }
        }
        Ok(())
    }
}

macro_rules! deserialize_int {
    ($($method:ident => $visit:ident: $ty:ty),* $(,)?) => {
        $(
            fn $method<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
                let value: $ty = self.int(stringify!($ty))?;
                visitor.$visit(value).map_err(|e| self.attach(e))
            }
        )*
    };
}

impl<'a> de::Deserializer<'a> for ValueDeserializer<'a> {
    type Error = Error;

    /// The value's natural form (`SPEC.md` 10.1).
    fn deserialize_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.value.kind {
            ValueKind::Unit => visitor.visit_unit(),
            ValueKind::Bool(b) => visitor.visit_bool(*b),
            ValueKind::Int(i) => match (i64::try_from(*i), u64::try_from(*i)) {
                (Ok(i), _) => visitor.visit_i64(i),
                (_, Ok(u)) => visitor.visit_u64(u),
                _ => visitor.visit_i128(*i),
            },
            ValueKind::Float(f) => visitor.visit_f64(*f),
            ValueKind::Char(c) => visitor.visit_char(*c),
            ValueKind::String(s) => visitor.visit_borrowed_str(s),
            // As its text, `@` included (`SPEC.md` 10.1, 10.5).
            ValueKind::Id(id) => {
                self.record_id(id);
                visitor.visit_string(id.to_string())
            }
            ValueKind::UnitName(name) => visitor.visit_borrowed_str(name),
            ValueKind::List(elements) | ValueKind::Tuple(elements) => {
                return self.seq(elements, visitor);
            }
            ValueKind::NamedTuple(name, elements) => {
                let mut access = NamedTupleMap {
                    parent: &self,
                    name: Some(name),
                    elements,
                };
                visitor.visit_map(&mut access)
            }
            ValueKind::Keyed(keyed) => return self.map(keyed, visitor),
            // A map from each key to its value, a tuple key as a list, as
            // other formats have it (`SPEC.md` 10.8).
            ValueKind::Resolvable(resolvable) => {
                return visitor
                    .visit_map(ResolvableMap {
                        parent: &self,
                        resolvable,
                        keys: resolvable.keys().into_iter(),
                        index: 0,
                    })
                    .map_err(|e| self.attach(e));
            }
        };
        result.map_err(|e| self.attach(e))
    }

    fn deserialize_bool<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Bool(b) => visitor.visit_bool(*b).map_err(|e| self.attach(e)),
            _ => Err(self.expected("a boolean")),
        }
    }

    deserialize_int! {
        deserialize_i8 => visit_i8: i8,
        deserialize_i16 => visit_i16: i16,
        deserialize_i32 => visit_i32: i32,
        deserialize_i64 => visit_i64: i64,
        deserialize_i128 => visit_i128: i128,
        deserialize_u8 => visit_u8: u8,
        deserialize_u16 => visit_u16: u16,
        deserialize_u32 => visit_u32: u32,
        deserialize_u64 => visit_u64: u64,
        deserialize_u128 => visit_u128: u128,
    }

    fn deserialize_f32<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Float(f) => visitor.visit_f32(*f as f32),
            ValueKind::Int(i) => visitor.visit_f32(*i as f32),
            _ => return Err(self.expected("a float")),
        }
        .map_err(|e| self.attach(e))
    }

    fn deserialize_f64<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Float(f) => visitor.visit_f64(*f),
            ValueKind::Int(i) => visitor.visit_f64(*i as f64),
            _ => return Err(self.expected("a float")),
        }
        .map_err(|e| self.attach(e))
    }

    fn deserialize_char<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Char(c) => visitor.visit_char(*c).map_err(|e| self.attach(e)),
            _ => Err(self.expected("a char")),
        }
    }

    fn deserialize_str<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::String(s) => visitor.visit_borrowed_str(s),
            // A string field takes no id (`SPEC.md` 10.1).
            ValueKind::Id(_) => {
                return Err(self.error(format!(
                    "expected a string, found an id; a field that takes ids is a `crol::Id`, \
                     and a string is written `\"{}\"`",
                    self.id_text()
                )));
            }
            _ => return Err(self.expected("a string")),
        }
        .map_err(|e| self.attach(e))
    }

    fn deserialize_string<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        let ValueKind::List(elements) = &self.value.kind else {
            return Err(self.expected("a list of bytes"));
        };
        let mut bytes = Vec::with_capacity(elements.len());
        for (i, element) in elements.iter().enumerate() {
            let byte: u8 = self
                .child(element, PathNode::Index(self.path.clone(), i))
                .int("a byte (0 to 255)")?;
            bytes.push(byte);
        }
        visitor.visit_byte_buf(bytes).map_err(|e| self.attach(e))
    }

    fn deserialize_byte_buf<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_option<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::UnitName(name) if &**name == "None" => visitor.visit_none(),
            ValueKind::NamedTuple(name, elements) if &**name == "Some" && elements.len() == 1 => {
                let inner = self.child(&elements[0], PathNode::Index(self.path.clone(), 0));
                let inner = ValueDeserializer {
                    path: self.path.clone(),
                    ..inner
                };
                visitor.visit_some(inner)
            }
            _ if self.context.options.implicit_some => {
                let inner = ValueDeserializer {
                    value: self.value,
                    context: self.context,
                    path: self.path.clone(),
                    place: self.place.clone(),
                    names: self.names,
                };
                visitor.visit_some(inner)
            }
            _ => return Err(self.expected("`Some(...)` or `None`")),
        }
        .map_err(|e| self.attach(e))
    }

    fn deserialize_unit<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Unit => visitor.visit_unit().map_err(|e| self.attach(e)),
            _ => Err(self.expected("`()`")),
        }
    }

    fn deserialize_unit_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Unit => {}
            ValueKind::UnitName(written) if &**written == name => {}
            _ => return Err(self.expected(&format!("`{name}`"))),
        }
        visitor.visit_unit().map_err(|e| self.attach(e))
    }

    fn deserialize_newtype_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        if name == RAW_TOKEN {
            // The value as CROL text, which `RawValue` reads back.
            let text = crol_eval::print::to_text(self.value);
            let inner: de::value::StringDeserializer<Error> =
                de::value::StringDeserializer::new(text);
            return visitor
                .visit_newtype_struct(inner)
                .map_err(|e| self.attach(e));
        }
        if name == ID_OR_TOKEN {
            // The value's kind decides (`SPEC.md` 10.5). An id goes as its
            // text through `visit_newtype_struct`, which `IdOr` reads as the
            // plain form; anything else through `visit_some`, which `IdOr`
            // gives to `T` as it is. The reserved name is no type name, so
            // the value keeps the names it has.
            if let ValueKind::Id(id) = &self.value.kind {
                self.record_id(id);
                let inner: de::value::StringDeserializer<Error> =
                    de::value::StringDeserializer::new(id.to_string());
                return visitor
                    .visit_newtype_struct(inner)
                    .map_err(|e| self.attach(e));
            }
            let inner = ValueDeserializer {
                value: self.value,
                context: self.context,
                path: self.path.clone(),
                place: self.place.clone(),
                names: self.names,
            };
            return visitor.visit_some(inner).map_err(|e| self.attach(e));
        }
        if name == RESOLVABLE_TOKEN {
            let ValueKind::Resolvable(resolvable) = &self.value.kind else {
                return Err(self.expected("a resolvable (`\\params -> value`)"));
            };
            let mut parts = ResolvableParts {
                parent: &self,
                resolvable,
                next: 0,
            };
            return visitor.visit_seq(&mut parts).map_err(|e| self.attach(e));
        }
        if name == ID_TOKEN {
            let ValueKind::Id(id) = &self.value.kind else {
                return Err(self.expected("an id (`@name`)"));
            };
            self.record_id(id);
            let inner: de::value::StringDeserializer<Error> =
                de::value::StringDeserializer::new(id.to_string());
            return visitor
                .visit_newtype_struct(inner)
                .map_err(|e| self.attach(e));
        }
        match &self.value.kind {
            ValueKind::NamedTuple(written, elements)
                if &**written == name && elements.len() == 1 =>
            {
                let inner = ValueDeserializer {
                    path: self.path.clone(),
                    ..self.child(&elements[0], PathNode::Root)
                };
                visitor.visit_newtype_struct(inner)
            }
            // The value itself: a type name on it may be the newtype's
            // (`SPEC.md` 10.2).
            _ => {
                let inner = ValueDeserializer {
                    value: self.value,
                    context: self.context,
                    path: self.path.clone(),
                    place: self.place.clone(),
                    names: self.names.wrap(name, self.written()),
                };
                visitor.visit_newtype_struct(inner)
            }
        }
        .map_err(|e| self.attach(e))
    }

    fn deserialize_seq<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::List(elements) => self.seq(elements, visitor),
            _ => Err(self.expected("a list")),
        }
    }

    fn deserialize_tuple<V: Visitor<'a>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Tuple(elements) if elements.len() == len => self.seq(elements, visitor),
            ValueKind::Unit if len == 0 => self.seq(&[], visitor),
            _ => Err(self.expected(&format!("a tuple of {len}"))),
        }
    }

    fn deserialize_tuple_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::NamedTuple(written, elements)
                if &**written == name && elements.len() == len =>
            {
                self.seq(elements, visitor)
            }
            ValueKind::Tuple(elements) if elements.len() == len => self.seq(elements, visitor),
            _ => Err(self.expected(&format!("`{name}(...)` with {len} elements"))),
        }
    }

    fn deserialize_map<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match &self.value.kind {
            ValueKind::Keyed(keyed) => {
                self.check_map(keyed)?;
                self.map(keyed, visitor)
            }
            _ => Err(self.expected("a keyed value `{ ... }`")),
        }
    }

    fn deserialize_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let ValueKind::Keyed(keyed) = &self.value.kind else {
            return Err(self.expected(&format!("`{name} {{ ... }}`")));
        };
        self.check_struct(keyed, name, fields)?;
        self.map(keyed, visitor)
    }

    fn deserialize_enum<V: Visitor<'a>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let variant = match &self.value.kind {
            ValueKind::UnitName(variant) | ValueKind::NamedTuple(variant, _) => &**variant,
            ValueKind::Keyed(keyed) if keyed.name.is_some() => {
                keyed.name.as_deref().unwrap_or_default()
            }
            _ => return Err(self.expected(&format!("a `{name}` variant"))),
        };
        if !variants.contains(&variant) {
            return Err(self.error(format!(
                "`{name}` has no variant `{variant}`; its variants are `{}`",
                variants.join("`, `")
            )));
        }
        visitor
            .visit_enum(EnumDeserializer {
                parent: &self,
                variant,
            })
            .map_err(|e| self.attach(e))
    }

    fn deserialize_identifier<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }
}

/// A resolvable's parts, as `Resolvable` reads them: the names, the
/// domains, each alternative's key, the distinct values and each
/// alternative's index into them.
struct ResolvableParts<'p, 'a> {
    parent: &'p ValueDeserializer<'a>,
    resolvable: &'a crol_eval::Resolvable,
    next: usize,
}

impl<'a> SeqAccess<'a> for ResolvableParts<'_, 'a> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'a>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        let resolvable = self.resolvable;
        let part = self.next;
        self.next += 1;
        let names = || resolvable.params.iter().map(|p| &*p.name);
        Ok(Some(match part {
            0 => seed.deserialize(de::value::SeqDeserializer::new(names()))?,
            1 => seed.deserialize(Domains(resolvable))?,
            2 => seed.deserialize(Keys(resolvable))?,
            3 => seed.deserialize(Alternatives {
                parent: self.parent,
                resolvable,
            })?,
            4 => seed.deserialize(de::value::SeqDeserializer::new(
                resolvable.alternatives.iter().map(|&i| i as u64),
            ))?,
            _ => return Ok(None),
        }))
    }
}

/// Each parameter's values.
struct Domains<'a>(&'a crol_eval::Resolvable);

impl<'de> de::Deserializer<'de> for Domains<'_> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_seq(de::value::SeqDeserializer::new(
            self.0.params.iter().map(|p| Domain(&p.values)),
        ))
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

struct Domain<'a>(&'a [crol_eval::ParamValue]);

impl<'de> de::IntoDeserializer<'de, Error> for Domain<'_> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

impl<'de> de::Deserializer<'de> for Domain<'_> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_seq(de::value::SeqDeserializer::new(
            self.0.iter().map(ParamDeserializer),
        ))
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

/// Each alternative's key: the value of its one parameter, or a tuple of
/// them in header order.
struct Keys<'a>(&'a crol_eval::Resolvable);

impl<'de> de::Deserializer<'de> for Keys<'_> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_seq(KeySeq {
            resolvable: self.0,
            keys: self.0.keys().into_iter(),
        })
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

struct KeySeq<'a> {
    resolvable: &'a crol_eval::Resolvable,
    keys: std::vec::IntoIter<Vec<crol_eval::ParamValue>>,
}

impl<'de> SeqAccess<'de> for KeySeq<'_> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        let Some(key) = self.keys.next() else {
            return Ok(None);
        };
        let result = match key.as_slice() {
            [one] => seed.deserialize(ParamDeserializer(one)),
            many => seed.deserialize(de::value::SeqDeserializer::new(
                many.iter().map(ParamDeserializer),
            )),
        };
        result.map(Some).map_err(|e| {
            let alternative = describe_alternative(&self.resolvable.params, &key);
            Error::new(format!(
                "the alternative ({alternative}) does not fit the key's type: {}",
                e.message()
            ))
        })
    }
}

/// The distinct values, each deserialized where its first alternative is.
struct Alternatives<'p, 'a> {
    parent: &'p ValueDeserializer<'a>,
    resolvable: &'a crol_eval::Resolvable,
}

impl<'de> de::Deserializer<'de> for Alternatives<'_, 'de> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let keys = self.resolvable.keys();
        let mut first = vec![0; self.resolvable.values.len()];
        for (alternative, &index) in self.resolvable.alternatives.iter().enumerate().rev() {
            first[index] = alternative;
        }
        let deserializers: Vec<ValueDeserializer<'de>> = self
            .resolvable
            .values
            .iter()
            .zip(first)
            .map(|(value, alternative)| ValueDeserializer {
                value,
                context: self.parent.context,
                path: Rc::new(PathNode::Alternative(
                    self.parent.path.clone(),
                    describe_alternative(&self.resolvable.params, &keys[alternative]),
                )),
                // An alternative is where the resolvable is.
                place: self.parent.place.clone(),
                names: TypeNames::default(),
            })
            .collect();
        visitor.visit_seq(de::value::SeqDeserializer::new(deserializers.into_iter()))
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

impl<'a> de::IntoDeserializer<'a, Error> for ValueDeserializer<'a> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

struct SeqDeserializer<'p, 'a> {
    parent: &'p ValueDeserializer<'a>,
    elements: std::iter::Enumerate<std::slice::Iter<'a, Value>>,
}

impl<'a> SeqAccess<'a> for SeqDeserializer<'_, 'a> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'a>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        match self.elements.next() {
            None => Ok(None),
            Some((i, element)) => seed
                .deserialize(
                    self.parent
                        .child(element, PathNode::Index(self.parent.path.clone(), i)),
                )
                .map(Some),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.elements.len())
    }
}

struct MapDeserializer<'p, 'a> {
    parent: &'p ValueDeserializer<'a>,
    entries: indexmap::map::Iter<'a, Key, Value>,
    value: Option<(&'a Key, &'a Value)>,
}

impl<'a> MapAccess<'a> for MapDeserializer<'_, 'a> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'a>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        let Some((key, value)) = self.entries.next() else {
            return Ok(None);
        };
        self.value = Some((key, value));
        let at_value = self
            .parent
            .child(value, PathNode::Key(self.parent.path.clone(), key.clone()));
        seed.deserialize(KeyDeserializer { key, at: &at_value })
            .map(Some)
            .map_err(|e| at_value.attach(e))
    }

    fn next_value_seed<V: DeserializeSeed<'a>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let (key, value) = self.value.take().expect("next_value follows next_key");
        seed.deserialize(
            self.parent
                .child(value, PathNode::Key(self.parent.path.clone(), key.clone())),
        )
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.entries.len())
    }
}

/// A resolvable in `deserialize_any`: a map from each key to its value.
struct ResolvableMap<'p, 'a> {
    parent: &'p ValueDeserializer<'a>,
    resolvable: &'a crol_eval::Resolvable,
    keys: std::vec::IntoIter<Vec<crol_eval::ParamValue>>,
    index: usize,
}

impl<'a> MapAccess<'a> for ResolvableMap<'_, 'a> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'a>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        let Some(key) = self.keys.next() else {
            return Ok(None);
        };
        match key.as_slice() {
            [one] => seed.deserialize(ParamDeserializer(one)),
            many => seed.deserialize(de::value::SeqDeserializer::new(
                many.iter().map(ParamDeserializer),
            )),
        }
        .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'a>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let resolvable = self.resolvable;
        let alternative = self.index;
        self.index += 1;
        let keys = resolvable.keys();
        let value = &resolvable.values[resolvable.alternatives[alternative]];
        seed.deserialize(ValueDeserializer {
            value,
            context: self.parent.context,
            path: Rc::new(PathNode::Alternative(
                self.parent.path.clone(),
                describe_alternative(&resolvable.params, &keys[alternative]),
            )),
            place: self.parent.place.clone(),
            names: TypeNames::default(),
        })
    }
}

/// A named tuple in `deserialize_any`: a map from its name to its payload.
struct NamedTupleMap<'p, 'a> {
    parent: &'p ValueDeserializer<'a>,
    name: Option<&'a str>,
    elements: &'a [Value],
}

impl<'a> MapAccess<'a> for NamedTupleMap<'_, 'a> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'a>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        match self.name {
            None => Ok(None),
            Some(name) => seed
                .deserialize(de::value::BorrowedStrDeserializer::<Error>::new(name))
                .map(Some),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'a>>(&mut self, seed: V) -> Result<V::Value, Error> {
        self.name = None;
        match self.elements {
            [single] => seed.deserialize(
                self.parent
                    .child(single, PathNode::Index(self.parent.path.clone(), 0)),
            ),
            elements => {
                let mut access = SeqDeserializer {
                    parent: self.parent,
                    elements: elements.iter().enumerate(),
                };
                seed.deserialize(de::value::SeqAccessDeserializer::new(&mut access))
            }
        }
    }
}

/// A key of a keyed value (`SPEC.md` 10.1): string keys deserialize into
/// strings and unit enum variants, integer keys into integers, and id keys
/// into `crol::Id`, which takes no other key (`SPEC.md` 10.5).
struct KeyDeserializer<'p, 'a> {
    key: &'a Key,
    /// The entry's value, for spans and paths in errors and id uses.
    at: &'p ValueDeserializer<'a>,
}

macro_rules! key_int {
    ($($method:ident => $visit:ident: $ty:ty),* $(,)?) => {
        $(
            fn $method<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
                match self.key {
                    Key::Int(i) => match <$ty>::try_from(*i) {
                        Ok(value) => visitor.$visit(value),
                        Err(_) => Err(Error::new(format!("expected a {} key, found {i}", stringify!($ty)))),
                    },
                    Key::Str(s) => Err(Error::new(format!(
                        "expected an integer key, found the string key {}",
                        crol_eval::quote(s)
                    ))),
                    Key::Id(id) => Err(Error::new(format!(
                        "expected an integer key, found the id key `{id}`"
                    ))),
                }
            }
        )*
    };
}

impl<'a> de::Deserializer<'a> for KeyDeserializer<'_, 'a> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.key {
            Key::Str(s) => visitor.visit_borrowed_str(s),
            Key::Int(i) => match i64::try_from(*i) {
                Ok(i) => visitor.visit_i64(i),
                Err(_) => visitor.visit_i128(*i),
            },
            // As its text, `@` included, like an id value (`SPEC.md` 10.5).
            Key::Id(id) => {
                self.at.record_key_id(id);
                visitor.visit_string(id.to_string())
            }
        }
    }

    fn deserialize_str<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.key {
            // Only where the type is not known is an id key its text.
            Key::Id(id) => Err(self.no_id_key("a string key", id)),
            _ => self.deserialize_any(visitor),
        }
    }

    fn deserialize_string<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }

    key_int! {
        deserialize_i8 => visit_i8: i8,
        deserialize_i16 => visit_i16: i16,
        deserialize_i32 => visit_i32: i32,
        deserialize_i64 => visit_i64: i64,
        deserialize_i128 => visit_i128: i128,
        deserialize_u8 => visit_u8: u8,
        deserialize_u16 => visit_u16: u16,
        deserialize_u32 => visit_u32: u32,
        deserialize_u64 => visit_u64: u64,
        deserialize_u128 => visit_u128: u128,
    }

    fn deserialize_newtype_struct<V: Visitor<'a>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        if name == ID_OR_TOKEN {
            return Err(Error::new(ID_OR_KEY));
        }
        match self.key {
            // `Id` takes an id key, as its text with the `@`, and no other
            // key (`SPEC.md` 10.5).
            Key::Id(id) if name == ID_TOKEN => {
                self.at.record_key_id(id);
                visitor.visit_newtype_struct(de::value::StringDeserializer::<Error>::new(
                    id.to_string(),
                ))
            }
            Key::Str(s) if name == ID_TOKEN => {
                let hint = IdPath::key(s.clone());
                Err(Error::new(format!(
                    "expected an id key, found the string key {}; write `{hint}`",
                    Key::Str(s.clone())
                )))
            }
            Key::Int(i) if name == ID_TOKEN => Err(Error::new(format!(
                "expected an id key, found the integer key {i}"
            ))),
            Key::Str(s) => {
                visitor.visit_newtype_struct(de::value::BorrowedStrDeserializer::<Error>::new(s))
            }
            Key::Int(_) | Key::Id(_) => visitor.visit_newtype_struct(self),
        }
    }

    fn deserialize_enum<V: Visitor<'a>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match self.key {
            Key::Str(s) => (&**s)
                .into_deserializer()
                .deserialize_enum(name, variants, visitor),
            Key::Int(i) => Err(Error::new(format!(
                "expected a `{name}` variant as the key, found {i}"
            ))),
            Key::Id(id) => Err(self.no_id_key(&format!("a `{name}` variant as the key"), id)),
        }
    }

    fn deserialize_option<V: Visitor<'a>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_some(self)
    }

    serde::forward_to_deserialize_any! {
        <W: Visitor<'a>>
        bool f32 f64 char bytes byte_buf unit unit_struct seq tuple
        tuple_struct map struct identifier ignored_any
    }
}

impl KeyDeserializer<'_, '_> {
    /// The error for an id key where the type takes another kind of key.
    fn no_id_key(&self, expected: &str, id: &IdPath) -> Error {
        Error::new(format!(
            "expected {expected}, found the id key `{id}`; only a map keyed by `crol::Id` takes \
             id keys"
        ))
    }
}

struct EnumDeserializer<'p, 'a> {
    parent: &'p ValueDeserializer<'a>,
    variant: &'a str,
}

impl<'p, 'a> EnumAccess<'a> for EnumDeserializer<'p, 'a> {
    type Error = Error;
    type Variant = Self;

    fn variant_seed<T: DeserializeSeed<'a>>(self, seed: T) -> Result<(T::Value, Self), Error> {
        let variant = seed.deserialize(de::value::BorrowedStrDeserializer::<Error>::new(
            self.variant,
        ))?;
        Ok((variant, self))
    }
}

impl<'a> VariantAccess<'a> for EnumDeserializer<'_, 'a> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        match &self.parent.value.kind {
            ValueKind::UnitName(_) => Ok(()),
            _ => Err(self
                .parent
                .expected(&format!("the unit variant `{}`", self.variant))),
        }
    }

    fn newtype_variant_seed<T: DeserializeSeed<'a>>(self, seed: T) -> Result<T::Value, Error> {
        let parent = self.parent;
        match &parent.value.kind {
            ValueKind::NamedTuple(_, elements) if elements.len() == 1 => {
                seed.deserialize(ValueDeserializer {
                    path: parent.path.clone(),
                    ..parent.child(&elements[0], PathNode::Root)
                })
            }
            // `V { ... }` as a newtype variant: its payload is the block,
            // whose type name check accepts `V` (`SPEC.md` 10.4).
            ValueKind::Keyed(_) => seed.deserialize(ValueDeserializer {
                value: parent.value,
                context: parent.context,
                path: parent.path.clone(),
                place: parent.place.clone(),
                names: TypeNames::variant(self.variant),
            }),
            _ => Err(parent.expected(&format!("`{}(...)` with one element", self.variant))),
        }
    }

    fn tuple_variant<V: Visitor<'a>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        match &self.parent.value.kind {
            ValueKind::NamedTuple(_, elements) if elements.len() == len => {
                self.parent.seq(elements, visitor)
            }
            _ => Err(self
                .parent
                .expected(&format!("`{}(...)` with {len} elements", self.variant))),
        }
    }

    fn struct_variant<V: Visitor<'a>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        match &self.parent.value.kind {
            ValueKind::Keyed(keyed) => {
                self.parent.check_struct(keyed, self.variant, fields)?;
                self.parent.map(keyed, visitor)
            }
            _ => Err(self
                .parent
                .expected(&format!("`{} {{ ... }}`", self.variant))),
        }
    }
}
